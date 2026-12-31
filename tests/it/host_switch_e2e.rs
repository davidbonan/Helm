//! A pane whose session moves to a host and back (specs/hosts.md §2, §9.1): the one it has
//! goes on where it is until the one to replace it is up.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::Duration;

use helm::host::exchange::Side;
use helm::host::following::FollowNews;
use helm::host::kept::KeptSessions;
use helm::host::moving::Step;
use helm::host::switches::{Leave, Outcome, Position, Rest, Switches};
use helm::host::wire::{Reply, Request};
use helm::terminal::pane::Pane;
use serde_json::json;

use crate::agent_watch_e2e::{wait_until, wait_until_within};
use crate::host_exchange_e2e::{git, project, read, write};
use crate::two_macs::{shown, FakeHelm, TwoMacs};

/// Ready as Claude Code is: its session told in a file, a pasted text taken whole.
const UP: &str = r#"
mkdir -p "$CLAUDE_CONFIG_DIR/sessions"
echo "{\"sessionId\":\"$PPID\",\"cwd\":\"$PWD\"}" > "$CLAUDE_CONFIG_DIR/sessions/$PPID.json"
printf '\033[?2004h'
echo "up in $PWD as $2"
echo "asked $*"
"#;
/// Echoes each line typed until `quit`.
const ECHOING: &str = r#"
while read -r line; do
  [ "$line" = quit ] && exit 0
  echo "$line" >> said.log
  echo "heard $line"
done
"#;

/// A pane of this Mac whose Claude Code is up, one that echoes awaiting it there.
struct Switching {
    macs: TwoMacs,
    helm: FakeHelm,
    root: std::path::PathBuf,
    pane: Pane,
    switches: Switches,
    /// What the chat of its session says.
    rest: Rest,
}

impl Switching {
    fn new() -> Self {
        let macs = TwoMacs::served();
        let root = project(&macs);
        macs.agent(&macs.here, &format!("{UP}{ECHOING}"));
        fs::write(macs.there.join("agent.sh"), format!("{UP}{ECHOING}")).unwrap();
        let config = macs.here.join(".claude-work");
        let env = [("CLAUDE_CONFIG_DIR", config.to_str().unwrap())];
        let pane = macs.run_here(&root, &env, &["--name", "it's mine"]);
        assert!(wait_until(|| shown(&pane).contains("as it's mine")));
        let helm = macs.helm();
        let switches = Switches::new(helm.hosted.clone(), kept(&macs));
        Self {
            macs,
            helm,
            root,
            pane,
            switches,
            rest: Rest::Untouched,
        }
    }

    fn leave(&mut self) {
        let leave = Leave {
            host: self.macs.host(),
            entry: self.root.clone(),
            root: self.root.clone(),
            large: Vec::new(),
            extra_paths: Vec::new(),
            post_create: None,
        };
        self.switches.leave(&self.pane, leave, || {});
    }

    /// Settled there, the user's first message sent.
    fn begins_there(&mut self) {
        self.leave();
        assert_eq!(self.outcome(), READY);
        let prompt = json!({ "hook_event_name": "UserPromptSubmit" });
        let uid = self.pane.uid().get();
        self.helm.hosted.pace(uid, &prompt);
    }

    /// Another helm takes the place of this one, without a goodbye.
    fn starts_again(&mut self) {
        self.switches = Switches::new(self.helm.hosted.clone(), kept(&self.macs));
        let left = self.switches.left_there();
        let [session] = &left[..] else {
            panic!("{left:?}");
        };
        self.pane = self.macs.attach(&session.name, &self.helm);
        let uid = self.pane.uid();
        self.switches.find_again(uid, session.clone(), || {});
    }

    fn settle(&mut self) -> Option<Outcome> {
        self.switches.hear(self.pane.uid(), self.rest.clone());
        self.switches.settle(&mut self.pane)
    }

    fn reaches(&mut self, position: Position) -> bool {
        wait_until_within(Duration::from_secs(20), || {
            assert_eq!(self.settle(), None);
            self.position() == position
        })
    }

    fn comes_back(&mut self) {
        let refused = self.switches.come_back(self.pane.uid(), || {});
        assert_eq!(refused, None);
    }

    /// Claude Code's own files of the session `s1` in that home.
    fn transcript(&self, home: &Path) -> std::path::PathBuf {
        home.join(".claude-work/projects/x/s1.jsonl")
    }

    fn outcome(&mut self) -> Outcome {
        let mut outcome = None;
        wait_until_within(Duration::from_secs(20), || {
            outcome = self.settle();
            outcome.is_some()
        });
        outcome.unwrap_or_else(|| panic!("{}", shown(&self.pane)))
    }

    fn position(&self) -> Position {
        self.switches.position(self.pane.uid())
    }

    fn is_up_in(&self, home: &Path) -> bool {
        let up = format!("up in {} as it's mine", home.join("my project").display());
        wait_until(|| shown(&self.pane).replace('\n', "").contains(&up))
    }

    fn types(&self, line: &str) {
        self.pane.feed(format!("{line}\n").as_bytes()).unwrap();
    }

    fn sessions_there(&self) -> Vec<String> {
        match self.macs.ask(&Request::Hello) {
            Reply::Hello(hello) => hello.sessions,
            reply => panic!("{reply:?}"),
        }
    }
}

/// What a helm of this Mac finds of the one before.
fn kept(macs: &TwoMacs) -> KeptSessions {
    KeptSessions::in_file(macs.here.join("sessions.json"))
}

const READY: Outcome = Outcome::Settled { is_ready: true };

#[test]
fn a_session_has_its_pane_on_a_host_then_here_again() {
    let mut switching = Switching::new();
    let uid = switching.pane.uid();
    let owner = switching.macs.host().owner().unwrap();
    switching.macs.open(&format!("{owner}-left"), &[]);
    switching.macs.open("other-mac", &[]);

    switching.leave();
    assert_eq!(switching.position(), Position::Leaving(Step::Connecting));
    assert_eq!(switching.outcome(), READY);

    let is_out_of_reach = false;
    assert_eq!(switching.position(), Position::There { is_out_of_reach });
    assert_eq!(switching.pane.uid(), uid);
    assert!(switching.is_up_in(&switching.macs.there));
    assert!(!shown(&switching.pane).contains("host attach"));
    // The one a helm of this Mac left there is stopped, not another Mac's.
    let sessions = switching.sessions_there();
    assert_eq!(sessions.len(), 2);
    assert!(sessions.contains(&"other-mac".to_owned()));
    switching.types("hello");
    assert!(wait_until(|| shown(&switching.pane).contains("heard hello")));

    switching.comes_back();
    assert!(matches!(switching.position(), Position::Returning(_)));
    assert_eq!(switching.outcome(), READY);

    assert_eq!(switching.position(), Position::Here);
    assert_eq!(switching.pane.uid(), uid);
    assert!(switching.is_up_in(&switching.macs.here));
    assert!(wait_until(|| switching.sessions_there() == ["other-mac"]));
    assert!(wait_until(|| switching.root.join("said.log").exists()));
}

#[test]
fn a_session_that_cannot_start_there_keeps_its_pane_here() {
    let mut switching = Switching::new();
    let refusal = "echo 'helm: no sign-in there'; exit 1";
    fs::write(switching.macs.there.join("agent.sh"), refusal).unwrap();

    switching.leave();

    let stayed = Outcome::Stayed {
        host: "M1".to_owned(),
        why: "no sign-in there".to_owned(),
    };
    assert_eq!(switching.outcome(), stayed);
    assert_eq!(switching.position(), Position::Here);
    switching.types("hello");
    assert!(wait_until(|| shown(&switching.pane).contains("heard hello")));
    assert!(switching.is_up_in(&switching.macs.here));
}

#[test]
fn a_host_that_does_not_know_the_user_has_them_sign_in_at_once_in_the_pane() {
    let mut switching = Switching::new();
    let auth = r#"
case $2 in
  status) [ -e ~/signed-in ] ;;
  login) echo "Paste code here"; read -r code; echo "$code" > ~/signed-in ;;
esac
"#;
    fs::write(switching.macs.there.join("auth.sh"), auth).unwrap();

    switching.leave();

    assert_eq!(switching.outcome(), Outcome::Settled { is_ready: false });
    assert!(shown(&switching.pane).contains("Paste code here"));
    switching.types("a code");
    assert!(switching.is_up_in(&switching.macs.there));
    assert_eq!(read(&switching.macs.there, "signed-in"), "a code\n");
}

#[test]
fn a_move_given_up_starts_nothing_there() {
    let mut switching = Switching::new();
    fs::write(switching.macs.there.join("agent.sh"), "touch ~/started").unwrap();
    let slow = "#!/bin/sh\nsleep 0.5\nexec git receive-pack \"$@\"\n";
    switching.macs.program_there("git-receive-pack", slow);

    switching.leave();
    assert!(switching.reaches(Position::Leaving(Step::SendingProject)));
    switching.switches.give_up(switching.pane.uid());

    assert_eq!(switching.position(), Position::Here);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(switching.sessions_there(), [""; 0]);
    assert!(!switching.macs.there.join("started").exists());
}

#[test]
fn a_session_that_ends_there_leaves_its_work_and_the_shell_here() {
    let mut switching = Switching::new();
    switching.leave();
    assert_eq!(switching.outcome(), READY);
    let there = switching.macs.there.join("my project");
    write(&there, "out/render.png", "render");

    switching.types("quit");

    assert_eq!(switching.outcome(), Outcome::Ended);
    assert_eq!(switching.position(), Position::Here);
    assert!(switching
        .helm
        .hosted
        .get(switching.pane.uid().get())
        .is_none());
    let rendered = switching.root.join("out/render.png");
    assert!(wait_until(|| rendered.exists()));
    switching.types("echo 'a shell' again");
    assert!(wait_until(
        || shown(&switching.pane).contains("\na shell again")
    ));
}

#[test]
fn a_closed_pane_stops_its_session_once_its_work_is_back() {
    let mut switching = Switching::new();
    switching.leave();
    assert_eq!(switching.outcome(), READY);
    let there = switching.macs.there.join("my project");
    write(&there, "agent.rs", "agent\n");

    switching.switches.retain(&HashSet::new());
    switching.switches.finish(Duration::from_secs(10));

    assert_eq!(switching.sessions_there(), [""; 0]);
    assert_eq!(read(&switching.root, "agent.rs"), "agent\n");
}

#[test]
fn a_session_written_to_as_it_comes_back_stays_where_it_is() {
    let mut switching = Switching::new();
    switching.leave();
    assert_eq!(switching.outcome(), READY);
    switching.comes_back();
    assert_eq!(switching.settle(), None);

    switching.rest = Rest::Answering;

    let (host, side) = ("M1".to_owned(), Side::Host);
    assert_eq!(switching.outcome(), Outcome::Spoken { host, side });
    let is_out_of_reach = false;
    assert_eq!(switching.position(), Position::There { is_out_of_reach });
    assert_eq!(switching.sessions_there().len(), 1);
    switching.types("hello");
    assert!(wait_until(|| shown(&switching.pane).contains("heard hello")));
}

#[test]
fn a_session_at_work_goes_on_without_helm_and_the_next_one_has_it_whole() {
    let mut switching = Switching::new();
    switching.begins_there();
    let there = switching.macs.there.join("my project");

    switching.switches.part(Duration::from_secs(10));
    assert_eq!(switching.sessions_there().len(), 1);
    write(&there, "meanwhile.rs", "meanwhile\n");
    write(&there, "out/render.png", "render");
    switching.starts_again();

    let is_out_of_reach = false;
    assert_eq!(switching.position(), Position::There { is_out_of_reach });
    let is_back = |switching: &mut Switching| {
        assert_eq!(switching.settle(), None);
        switching.root.join("out/render.png").exists()
    };
    assert!(wait_until(|| is_back(&mut switching)));
    assert_eq!(read(&switching.root, "meanwhile.rs"), "meanwhile\n");
    switching.types("hello");
    assert!(wait_until(|| shown(&switching.pane).contains("heard hello")));

    // A move of another session stops those nobody has: not this one.
    let owner = switching.macs.host().owner().unwrap();
    assert!(switching.sessions_there()[0].starts_with(&owner));
    switching.types("quit");
    assert_eq!(switching.outcome(), Outcome::Ended);
    assert!(wait_until(|| kept(&switching.macs).all().is_empty()));
}

#[test]
fn a_session_nobody_wrote_to_ends_with_helm() {
    let mut switching = Switching::new();
    switching.leave();
    assert_eq!(switching.outcome(), READY);

    switching.switches.part(Duration::from_secs(10));

    assert_eq!(switching.sessions_there(), [""; 0]);
    assert_eq!(kept(&switching.macs).all(), []);
}

#[test]
fn a_session_closed_while_its_host_is_out_of_reach_is_stopped_by_the_next_helm() {
    let mut switching = Switching::new();
    switching.begins_there();
    switching.macs.cut();
    switching.switches.retain(&HashSet::new());
    // The link is tried once, then not for long.
    std::thread::sleep(Duration::from_millis(500));
    switching.macs.mend();
    assert_eq!(switching.sessions_there().len(), 1);

    let mut next = Switches::new(switching.helm.hosted.clone(), kept(&switching.macs));

    assert_eq!(next.left_there(), []);
    assert!(wait_until(|| switching.sessions_there().is_empty()));
}

#[test]
fn a_session_at_work_moves_when_its_turn_ends_and_comes_back_with_what_it_did() {
    let mut switching = Switching::new();
    let transcript = switching.transcript(&switching.macs.here);
    write(
        &switching.macs.here,
        ".claude-work/projects/x/s1.jsonl",
        "asked\n",
    );
    write(
        &switching.macs.here,
        ".claude-work/projects/x/s1/agent.jsonl",
        "{}",
    );
    switching.rest = Rest::Answering;

    switching.leave();
    assert!(switching.reaches(Position::Leaving(Step::AwaitingTurn)));
    assert!(!switching.switches.has_gone(switching.pane.uid()));
    switching.types("said here");
    assert!(wait_until(
        || shown(&switching.pane).contains("heard said here")
    ));
    fs::write(&transcript, "asked\nanswered\n").unwrap();
    switching.rest = Rest::Idle("s1".to_owned());
    assert_eq!(switching.outcome(), READY);

    let there = switching.macs.there.clone();
    assert!(switching.is_up_in(&there));
    let resumes = |pane: &Pane| shown(pane).contains("asked --name it's mine --resume s1");
    assert!(wait_until(|| resumes(&switching.pane)));
    assert_eq!(
        read(&there, ".claude-work/projects/x/s1.jsonl"),
        "asked\nanswered\n"
    );
    assert!(there
        .join(".claude-work/projects/x/s1/agent.jsonl")
        .exists());
    assert_eq!(read(&there, "my project/said.log"), "said here\n");

    let longer = "asked\nanswered\nagain\n";
    fs::write(switching.transcript(&there), longer).unwrap();
    write(&there, "my project/out/render.png", "render");
    switching.comes_back();
    assert_eq!(switching.outcome(), READY);

    assert_eq!(switching.position(), Position::Here);
    assert!(switching.is_up_in(&switching.macs.here));
    assert!(wait_until(|| resumes(&switching.pane)));
    assert_eq!(fs::read_to_string(transcript).unwrap(), longer);
    assert!(switching.root.join("out/render.png").exists());
    assert!(wait_until(|| switching.sessions_there().is_empty()));
}

#[test]
fn a_session_written_to_as_it_leaves_stays_on_this_mac() {
    let mut switching = Switching::new();
    switching.leave();
    assert_eq!(switching.settle(), None);

    switching.rest = Rest::Answering;

    let (host, side) = ("M1".to_owned(), Side::ThisMac);
    assert_eq!(switching.outcome(), Outcome::Spoken { host, side });
    assert_eq!(switching.position(), Position::Here);
    switching.types("hello");
    assert!(wait_until(|| shown(&switching.pane).contains("heard hello")));
}

#[test]
fn a_session_whose_host_is_lost_goes_on_here_and_its_later_work_stays_apart() {
    let mut switching = Switching::new();
    write(
        &switching.macs.here,
        ".claude-work/projects/x/s1.jsonl",
        "asked\n",
    );
    switching.begins_there();
    let there = switching.macs.there.join("my project");
    switching.macs.cut();
    write(&there, "later.rs", "later\n");
    switching.rest = Rest::Answering;

    assert_eq!(switching.switches.go_on_here(&switching.pane, "s1"), None);
    // Answers again before the first try to stop it: the next is long after.
    switching.macs.mend();
    assert_eq!(switching.outcome(), READY);

    assert_eq!(switching.position(), Position::Here);
    assert!(switching.is_up_in(&switching.macs.here));
    assert!(wait_until(|| shown(&switching.pane).contains("--resume s1")));
    let mut told = Vec::new();
    assert!(wait_until_within(Duration::from_secs(20), || {
        let news = switching.switches.news().into_iter().map(|news| news.news);
        told.extend(news.filter(|news| matches!(news, FollowNews::LeftBehind(_))));
        !told.is_empty()
    }));
    let [FollowNews::LeftBehind(Ok(aside))] = &told[..] else {
        panic!("{told:?}");
    };
    let later = format!("{}:later.rs", aside.reference);
    assert_eq!(git(&switching.root, &["show", &later]), "later\n");
    assert!(!switching.root.join("later.rs").exists());
    assert!(!there.join("later.rs").exists());
    assert_eq!(switching.sessions_there(), [""; 0]);
    assert!(wait_until(|| kept(&switching.macs).all().is_empty()));
}
