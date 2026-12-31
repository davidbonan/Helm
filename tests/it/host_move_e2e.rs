//! An agent session of this Mac started on a host instead, and its worktree followed on
//! both while it runs (specs/hosts.md §3, §9.1).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use helm::agent_watch::probe;
use helm::host::departure::Departure;
use helm::host::exchange::Exchange;
use helm::host::following::{FollowNews, Following, SessionFiles};
use helm::host::hosting::Hosting;
use helm::host::moving::{luggage, Move, Ready, Step};
use helm::host::post_create::{self, Ran};
use helm::host::setup::login_shell::LoginShell;
use helm::host::wire::Opening;
use helm::terminal::pane::Pane;
use helm::terminal::sizing::GridSize;
use serde_json::{json, Value};

use crate::agent_watch_e2e::{wait_until, wait_until_within};
use crate::host_exchange_e2e::{project, read, write};
use crate::two_macs::{permissions, shown, TwoMacs};

/// The Claude Code of `pane`, as it would leave.
fn departure(pane: &Pane, root: &Path, shell: &LoginShell) -> Departure {
    let mut found = None;
    assert!(wait_until(|| {
        let agent = pane.foreground_pgid().and_then(probe::foreground_agent_pid);
        found = agent.and_then(|(pid, _)| Departure::of(pid, root, shell));
        found.is_some()
    }));
    found.unwrap()
}

struct Started {
    session: String,
    following: Following,
}

fn moved(
    macs: &TwoMacs,
    departure: &Departure,
    (shell, hosting): (&LoginShell, &mut Hosting),
) -> (Started, Vec<Step>) {
    let steps = std::cell::RefCell::new(Vec::new());
    let moving = Move {
        host: &macs.host(),
        departure,
        shell,
        large: &[],
        post_create: None,
        size: GridSize { rows: 24, cols: 80 },
    };
    let tell = |step| {
        steps.borrow_mut().push(step);
        true
    };
    let ready = moving.prepare(hosting, tell);
    let ready = ready.unwrap_or_else(|why| panic!("{why:?}"));
    let session = moving.start((hosting, &ready), None).unwrap();
    let Ready { following, .. } = ready;
    (Started { session, following }, steps.into_inner())
}

fn hosting() -> Hosting {
    Hosting::new(|_, _| {})
}

#[test]
fn an_agent_of_this_mac_runs_on_a_blank_one_as_it_did_here() {
    let macs = TwoMacs::new();
    let root = project(&macs);
    write(&root, "secret.key", "key");
    write(&macs.here, ".claude-work/skills/x/SKILL.md", "skill");
    let state = json!({
        "userID": "here",
        "projects": { root.to_str().unwrap(): { "hasTrustDialogAccepted": true } },
    });
    write(&macs.here, ".claude-work/.claude.json", &state.to_string());
    write(
        &macs.there,
        ".claude-work/.claude.json",
        r#"{"userID":"there"}"#,
    );
    macs.agent(&macs.here, "read -r _");
    let said = r#"echo "$PWD|$2|$TOKEN|$(cat secret.key)|$(cat "$CLAUDE_CONFIG_DIR/skills/x/SKILL.md")"; read -r _"#;
    fs::write(macs.there.join("agent.sh"), said).unwrap();
    let config = macs.here.join(".claude-work");
    let env = [
        ("TOKEN", "a b"),
        ("CLAUDE_CONFIG_DIR", config.to_str().unwrap()),
    ];
    let pane = macs.run_here(&root, &env, &["--name", "it's mine"]);
    let shell = LoginShell::read(&macs.here);
    let departure = departure(&pane, &root, &shell);

    let (moved, steps) = moved(&macs, &departure, (&shell, &mut hosting()));

    let helm = macs.helm();
    let there = macs.attach(&moved.session, &helm);
    let root_there = macs.there.join("my project");
    let expected = format!("{}|it's mine|a b|key|skill", root_there.display());
    assert!(
        wait_until_within(Duration::from_secs(15), || shown(&there)
            .replace('\n', "")
            .contains(&expected)),
        "{}",
        shown(&there)
    );
    assert_eq!(steps[0], Step::Connecting);
    assert!(
        matches!(steps[3], Step::SendingFiles { bytes: 3, .. }),
        "{steps:?}"
    );
    let state: Value =
        serde_json::from_str(&read(&macs.there, ".claude-work/.claude.json")).unwrap();
    assert_eq!(state["userID"], "there");
    // The host's path is this Mac's: only this test tells the two apart.
    let trusted = state["projects"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap();
    assert_eq!(trusted["hasTrustDialogAccepted"], true);
}

#[test]
fn what_was_built_for_this_mac_is_no_luggage_for_another_system() {
    let macs = TwoMacs::new();
    macs.program_there(
        "uname",
        "#!/bin/sh\n[ $1 = -s ] && echo Linux || echo Linux aarch64\n",
    );
    let root = project(&macs);
    write(&root, "node_modules/dep/index.js", "built here");
    write(&root, "secret.key", "key");

    let luggage = luggage(&macs.host(), &root).unwrap();

    let [taken] = &luggage.taken[..] else {
        panic!("{luggage:?}");
    };
    assert_eq!(taken.path, Path::new("secret.key"));
    let [left] = &luggage.left[..] else {
        panic!("{luggage:?}");
    };
    assert_eq!(left.path, Path::new("node_modules"));
}

/// `script`, as a post-create of the home there.
fn ran(macs: &TwoMacs, script: &str, goes_on: &dyn Fn() -> bool) -> Ran {
    let opening = Opening {
        session: "script".to_owned(),
        cwd: macs.here.clone(),
        argv: ["bash", "-c", script].map(str::to_owned).into(),
        environment: Default::default(),
        size: GridSize { rows: 24, cols: 80 },
        departure: None,
    };
    post_create::run(&macs.host(), opening, goes_on).unwrap()
}

#[test]
fn a_post_create_script_is_waited_for_and_its_failure_told_in_its_own_words() {
    let macs = TwoMacs::served();

    let whole = ran(&macs, "sleep 0.5; echo done > made", &|| true);
    assert!(matches!(whole, Ran::Whole));
    assert_eq!(read(&macs.there, "made"), "done\n");
    assert_eq!(permissions(&macs.there.join("made")), 0o644);

    let failed = ran(
        &macs,
        "echo installing; echo 'no such package'; exit 3",
        &|| true,
    );
    let Ran::Failed(said) = failed else {
        panic!("it failed");
    };
    assert_eq!(said.told().as_deref(), Some("no such package"));
}

#[test]
fn a_post_create_script_given_up_ends_there() {
    let macs = TwoMacs::served();
    let script =
        "trap 'echo ended > ended; exit' HUP TERM; touch started; while :; do sleep 0.1; done";

    let given_up = ran(&macs, script, &|| !macs.there.join("started").exists());

    assert!(matches!(given_up, Ran::GivenUp));
    assert!(wait_until(|| macs.there.join("ended").exists()));
}

#[test]
fn a_program_the_host_does_not_have_says_so_in_the_pane() {
    let macs = TwoMacs::served();
    let root = project(&macs);
    macs.agent(&macs.here, "read -r _");
    let pane = macs.run_here(&root, &[], &[]);
    let shell = LoginShell::read(&macs.here);
    let mut departure = departure(&pane, &root, &shell);
    departure.argv[0] = "claude-nowhere".to_owned();

    let (moved, _) = moved(&macs, &departure, (&shell, &mut hosting()));

    let helm = macs.helm();
    let there = macs.attach(&moved.session, &helm);
    let why = "helm: command not found: claude-nowhere";
    assert!(
        wait_until(|| shown(&there).contains(why)),
        "{}",
        shown(&there)
    );
}

#[test]
fn a_followed_worktree_is_ready_before_a_turn_and_brings_its_work_back() {
    let macs = TwoMacs::served();
    macs.empty_there();
    let root = project(&macs);
    let there = macs.there.join("my project");
    write(&macs.here, ".claude/settings.json", "{}");
    macs.agent(&macs.here, "read -r _");
    fs::write(macs.there.join("agent.sh"), "read -r _").unwrap();
    let pane = macs.run_here(&root, &[], &[]);
    let shell = LoginShell::read(&macs.here);
    let (news, told) = mpsc::channel();
    let mut hosting = Hosting::new(move |_, new| {
        let _ = news.send(new);
    });
    let departure = departure(&pane, &root, &shell);
    let (moved, _) = moved(&macs, &departure, (&shell, &mut hosting));
    let following = moved.following;

    write(&root, "lib.rs", "one\nmine\nthree\n");
    write(&root, "secret.key", "new key");
    following.turn_started();
    assert_eq!(read(&there, "lib.rs"), "one\nmine\nthree\n");
    assert_eq!(read(&there, "secret.key"), "new key");

    write(&there, "agent.rs", "agent\n");
    following.changed();
    assert!(wait_until(|| root.join("agent.rs").exists()));

    write(&there, "out/render.png", "render");
    let project = ".claude/projects/-my-project";
    write(&macs.there, &format!("{project}/s1.jsonl"), "{}\n");
    write(&macs.there, &format!("{project}/s2.jsonl"), "{}\n");
    following.turn_ended(Some(SessionFiles {
        config: macs.here.join(".claude"),
        session: "s1".to_owned(),
    }));
    assert!(wait_until(|| macs
        .here
        .join(project)
        .join("s1.jsonl")
        .exists()));
    assert_eq!(read(&root, "out/render.png"), "render");
    assert!(!macs.here.join(project).join("s2.jsonl").exists());
    write(&macs.there, ".claude/skills/x/SKILL.md", "made there");
    following.turn_ended(None);
    let skill = PathBuf::from(".claude/skills/x/SKILL.md");
    let news = told.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(news, FollowNews::SetupBrought(vec![skill]));

    macs.cut();
    following.changed();
    let paused = told.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(paused, FollowNews::Paused(Some(_))), "{paused:?}");
    macs.mend();
    write(&there, "later.rs", "later\n");
    following.catch_up();
    assert_eq!(read(&root, "later.rs"), "later\n");
    assert_eq!(told.try_iter().last(), Some(FollowNews::Paused(None)));
}

/// A project followed on both, and what is told of it.
fn followed(macs: &TwoMacs) -> (PathBuf, Following, mpsc::Receiver<FollowNews>) {
    let root = project(macs);
    let (news, told) = mpsc::channel();
    let mut hosting = Hosting::new(move |_, new| {
        let _ = news.send(new);
    });
    let begun = Exchange::begin(&macs.host(), &root).unwrap();
    // As the project gets ready there.
    write(&root, "secret.key", "fixed meanwhile");
    let following = hosting.follow(&macs.host(), begun);
    (root, following, told)
}

#[test]
fn what_git_ignores_edited_during_a_move_goes_along_at_the_first_turn() {
    let macs = TwoMacs::served();
    let (_, following, _) = followed(&macs);

    following.turn_started();

    let there = macs.there.join("my project");
    assert_eq!(read(&there, "secret.key"), "fixed meanwhile");
}

#[test]
fn a_burst_of_tool_calls_does_not_hold_the_next_turn() {
    let macs = TwoMacs::served();
    let (root, following, _) = followed(&macs);
    following.turn_started();
    let round = Instant::now();
    following.turn_started();
    let round = round.elapsed();

    for _ in 0..40 {
        following.changed();
    }
    write(&root, "lib.rs", "just before\n");
    let asked = Instant::now();
    following.turn_started();

    let there = macs.there.join("my project");
    assert_eq!(read(&there, "lib.rs"), "just before\n");
    let waited = asked.elapsed();
    assert!(waited < 10 * round, "{waited:?}, a round taking {round:?}");
}

#[test]
fn a_pause_is_told_once_and_ends_only_when_both_sides_follow_again() {
    let macs = TwoMacs::served();
    let (root, following, told) = followed(&macs);
    following.catch_up();
    let merging = root.join(".git/MERGE_HEAD");
    fs::copy(root.join(".git/refs/heads/main"), &merging).unwrap();

    for _ in 0..2 {
        following.turn_started();
        following.turn_ended(None);
    }
    following.turn_started();
    let news: Vec<_> = told.try_iter().collect();
    assert!(
        matches!(&news[..], [FollowNews::Paused(Some(_))]),
        "{news:?}"
    );

    fs::remove_file(merging).unwrap();
    following.catch_up();
    assert_eq!(told.try_iter().last(), Some(FollowNews::Paused(None)));
}

#[test]
fn a_service_that_ends_is_told_once() {
    let mut macs = TwoMacs::served();
    let (_, following, told) = followed(&macs);
    following.catch_up();

    macs.stop_service();
    for _ in 0..2 {
        following.catch_up();
    }

    let why = "helm's service there ended".to_owned();
    let news: Vec<_> = told.try_iter().collect();
    assert_eq!(news, [FollowNews::Paused(Some(why))]);
}
