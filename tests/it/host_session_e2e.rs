//! A session of a host in a pane of this Mac (specs/hosts.md §4, §8): its
//! terminal, its hooks, a link that drops.

use std::time::Duration;

use helm::agent_watch::claude_session::TurnStatus;
use helm::agent_watch::probe;
use helm::agent_watch::watcher::{AgentWatcher, PaneOrigin, Track, WatchedPane};
use helm::host::wire::{Reply, Request};

use crate::agent_watch_e2e::{wait_until, wait_until_within};
use crate::two_macs::{shown, TwoMacs};

/// Echoes each line typed, `quit` ending it with 7.
const ECHOING: &str = r#"
echo "ready in $PWD with $*"
stty -echo
while read -r line; do
  [ "$line" = quit ] && exit 7
  echo "heard $line $(stty size)"
done
"#;

#[test]
fn a_hosted_agent_is_driven_from_a_pane_of_this_mac() {
    let macs = TwoMacs::served();
    macs.agent(&macs.there, ECHOING);
    macs.open("s1", &["--model", "opus 5"]);

    let helm = macs.helm();
    let mut pane = macs.attach("s1", &helm);

    let ready = format!("ready in {} with --model opus 5", macs.there.display());
    assert!(
        wait_until(|| shown(&pane).contains(&ready)),
        "{}",
        shown(&pane)
    );
    pane.feed(b"hello\n").unwrap();
    assert!(wait_until(|| shown(&pane).contains("heard hello 24 80")));
    let wider = helm::terminal::sizing::GridSize { rows: 30, cols: 90 };
    pane.fit_desktop(wider).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    pane.feed(b"again\n").unwrap();
    assert!(wait_until(|| shown(&pane).contains("heard again 30 90")));
    pane.feed(b"quit\n").unwrap();
    assert!(wait_until(|| pane.has_exited()));
    assert_eq!(pane.exit_code(), Some(7));
    assert_eq!(
        macs.ask(&Request::Stop {
            session: "s1".to_owned()
        }),
        Reply::Unknown
    );
}

#[test]
fn a_session_outlives_its_link_and_shows_what_was_missed() {
    let macs = TwoMacs::served();
    macs.agent(
        &macs.there,
        "stty -echo; echo before; read -r _; sleep 1; echo meanwhile; read -r _; echo after; read -r _",
    );
    macs.open("s1", &[]);
    let helm = macs.helm();
    let pane = macs.attach("s1", &helm);
    assert!(wait_until(|| shown(&pane).contains("before")));

    pane.feed(b"\n").unwrap();
    std::thread::sleep(Duration::from_millis(300));
    macs.cut();
    let is_out = |news: &str| {
        let requests = helm.requests.lock().unwrap();
        requests
            .iter()
            .any(|request| request["news"]["news"] == news)
    };
    assert!(wait_until(|| is_out("out_of_reach")));
    std::thread::sleep(Duration::from_millis(1200));
    assert!(!shown(&pane).contains("meanwhile"));
    macs.mend();

    assert!(wait_until_within(Duration::from_secs(10), || {
        shown(&pane).contains("meanwhile")
    }));
    pane.feed(b"\n").unwrap();
    assert!(wait_until(|| shown(&pane).contains("after")));
    assert_eq!(shown(&pane).matches("before").count(), 1);
}

#[test]
fn a_pane_opened_later_shows_the_session_again_and_answers_nothing_twice() {
    let macs = TwoMacs::served();
    // Asks where the cursor is, then prints what it reads from then on.
    macs.agent(
        &macs.there,
        r#"stty raw -echo; printf 'first\033[6n'; dd bs=1 count=6 2>/dev/null | od -An -c; exec cat -v"#,
    );
    macs.open("s1", &[]);
    let helm = macs.helm();
    let pane = macs.attach("s1", &helm);
    assert!(
        wait_until(|| shown(&pane).contains("033   [")),
        "{}",
        shown(&pane)
    );
    drop(pane);

    let again = macs.attach("s1", &helm);

    assert!(wait_until(|| shown(&again).contains("first")));
    std::thread::sleep(Duration::from_millis(300));
    again.feed(b"typed").unwrap();
    assert!(
        wait_until(|| shown(&again).contains("typed")),
        "{}",
        shown(&again)
    );
    assert!(!shown(&again).contains("^["), "{}", shown(&again));
}

#[test]
fn the_agents_hooks_reach_this_macs_helm_in_order_and_its_answer_comes_back() {
    let macs = TwoMacs::served();
    macs.agent(
        &macs.there,
        r#"
hook() { printf '{"hook_event_name":"%s","session_id":"abc"}' "$1" | "$HELM" hook; }
HELM="$HOME/Library/Application Support/helm-dev/host/helm"
hook UserPromptSubmit
read -r _
hook PreToolUse
hook PostToolUse
echo "decided: $(hook PermissionRequest)"
read -r _
"#,
    );
    macs.open("s1", &[]);
    let helm = macs.helm();
    let pane = macs.attach("s1", &helm);
    assert!(wait_until(|| helm.hooks() == ["UserPromptSubmit"]));
    pane.feed(b"\n").unwrap();

    assert!(wait_until(
        || shown(&pane).contains(r#"decided: {"allowed":"from this Mac"}"#)
    ));
    assert_eq!(
        helm.hooks(),
        [
            "UserPromptSubmit",
            "PreToolUse",
            "PostToolUse",
            "PermissionRequest"
        ]
    );
    let requests = helm.requests.lock().unwrap();
    let mut hooks = requests.iter().filter(|request| request["op"] == "hook");
    assert!(hooks.all(|hook| hook["pane"] == pane.uid().get()));
}

#[test]
fn hooks_of_a_cut_link_arrive_when_it_is_back() {
    let macs = TwoMacs::served();
    macs.agent(
        &macs.there,
        r#"
hook() { printf '{"hook_event_name":"%s","session_id":"abc"}' "$1" | "$HELM" hook; }
HELM="$HOME/Library/Application Support/helm-dev/host/helm"
echo ready
while [ ! -e "$HOME/go" ]; do sleep 0.1; done
hook PreToolUse
hook Stop
touch "$HOME/told"
read -r _
"#,
    );
    macs.open("s1", &[]);
    let helm = macs.helm();
    let pane = macs.attach("s1", &helm);
    assert!(wait_until(|| shown(&pane).contains("ready")));
    macs.cut();
    std::fs::write(macs.there.join("go"), "").unwrap();

    // The agent goes on without waiting for this Mac.
    assert!(wait_until(|| macs.there.join("told").exists()));
    assert_eq!(helm.hooks(), [""; 0]);
    macs.mend();

    assert!(wait_until_within(Duration::from_secs(10), || {
        helm.hooks() == ["PreToolUse", "Stop"]
    }));
}

#[test]
fn an_agent_of_a_host_reads_like_one_of_this_mac_until_it_ends() {
    let macs = TwoMacs::served();
    macs.agent(
        &macs.there,
        r#"
mkdir -p "$HOME/.claude/sessions"
echo '{"sessionId":"abc","cwd":"/w","status":"busy"}' > "$HOME/.claude/sessions/$PPID.json"
read -r _
"#,
    );
    // Brought back at the last turn's end.
    let transcript = macs.there.join(".claude/projects/-w/abc.jsonl");
    std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    let prompt = r#"{"type":"last-prompt","lastPrompt":"render it"}"#;
    std::fs::write(transcript, prompt).unwrap();
    macs.open("s1", &[]);
    let helm = macs.helm();
    let pane = macs.attach("s1", &helm);
    let watcher = AgentWatcher::spawn(|| {}, |_| {});
    watcher.track(Track {
        hosted: helm.hosted.clone(),
        ..Track::new(vec![WatchedPane::of(&pane, PaneOrigin::default())])
    });
    let link = watcher.link();

    let reads = |agent: Option<&str>, turn: Option<TurnStatus>| {
        let reading = link.get(pane.uid());
        reading.is_some_and(|reading| (reading.agent, reading.turn) == (agent, turn))
    };
    assert!(wait_until(|| reads(
        Some("claude"),
        Some(TurnStatus::Running)
    )));
    let readings = watcher.changed_since(0).unwrap();
    assert_eq!(readings.prompts[&pane.uid()], "render it");
    pane.feed(b"\n").unwrap();
    assert!(wait_until(|| reads(None, None)));
}

#[test]
fn a_service_that_dies_ends_its_sessions_and_gives_the_prompt_back() {
    let mut macs = TwoMacs::served();
    macs.agent(
        &macs.there,
        "echo $$ > \"$HOME/pid\"; echo ready; read -r _",
    );
    macs.open("s1", &[]);
    let helm = macs.helm();
    let mut pane = macs.attach("s1", &helm);
    assert!(wait_until(|| shown(&pane).contains("ready")));
    let agent = std::fs::read_to_string(macs.there.join("pid")).unwrap();
    let agent: i32 = agent.trim().parse().unwrap();

    macs.stop_service();

    assert!(wait_until(|| probe::name(agent).is_none()));
    assert!(wait_until_within(Duration::from_secs(20), || {
        pane.has_exited()
    }));
    assert!(
        shown(&pane).contains("the host restarted"),
        "{}",
        shown(&pane)
    );
}

#[test]
fn a_long_session_keeps_nothing_open_of_what_was_answered() {
    let macs = TwoMacs::served();
    // More than the files a pane's program may have open.
    macs.agent(
        &macs.there,
        r#"
HELM="$HOME/Library/Application Support/helm-dev/host/helm"
i=0
while [ $i -lt 80 ]; do
  printf '{"hook_event_name":"UserPromptSubmit","session_id":"abc"}' | "$HELM" hook
  i=$((i + 1))
done
echo asked
read -r _
"#,
    );
    macs.open("s1", &[]);
    let helm = macs.helm();
    let pane = macs.attach("s1", &helm);

    assert!(wait_until_within(Duration::from_secs(40), || {
        shown(&pane).contains("asked")
    }));
    assert_eq!(helm.hooks().len(), 80);
}

#[test]
fn a_permission_asked_while_helm_is_closed_waits_for_the_next_one() {
    let macs = TwoMacs::served();
    macs.agent(
        &macs.there,
        r#"
HELM="$HOME/Library/Application Support/helm-dev/host/helm"
echo ready
read -r _
echo "decided: $(printf '{"hook_event_name":"PermissionRequest"}' | "$HELM" hook)"
read -r _
"#,
    );
    macs.open("s1", &[]);
    let helm = macs.helm();
    let pane = macs.attach("s1", &helm);
    assert!(wait_until(|| shown(&pane).contains("ready")));
    helm.quit();
    pane.feed(b"\n").unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(!shown(&pane).contains("decided"), "{}", shown(&pane));
    drop(pane);

    let next = macs.helm();
    let pane = macs.attach("s1", &next);

    assert!(wait_until(
        || shown(&pane).contains(r#"decided: {"allowed":"from this Mac"}"#)
    ));
}
