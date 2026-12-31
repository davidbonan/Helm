//! A pane whose session moves to a host and back (specs/hosts.md §2, §9.1): the one it has
//! goes on where it is until the one to replace it is up.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::Duration;

use helm::host::moving::Step;
use helm::host::switches::{Leave, Outcome, Position, Switches};
use helm::host::wire::{Reply, Request};
use helm::terminal::pane::Pane;

use crate::agent_watch_e2e::{wait_until, wait_until_within};
use crate::host_exchange_e2e::{project, read, write};
use crate::two_macs::{shown, FakeHelm, TwoMacs};

/// Ready as Claude Code is: its session told in a file, a pasted text taken whole.
const UP: &str = r#"
mkdir -p "$CLAUDE_CONFIG_DIR/sessions"
echo "{\"sessionId\":\"$PPID\",\"cwd\":\"$PWD\"}" > "$CLAUDE_CONFIG_DIR/sessions/$PPID.json"
printf '\033[?2004h'
echo "up in $PWD as $2"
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
        let switches = Switches::new(helm.hosted.clone());
        Self {
            macs,
            helm,
            root,
            pane,
            switches,
        }
    }

    fn leave(&mut self) {
        let leave = Leave {
            host: self.macs.host(),
            root: self.root.clone(),
            large: Vec::new(),
            extra_paths: Vec::new(),
            post_create: None,
        };
        self.switches.leave(&self.pane, leave, || {});
    }

    fn outcome(&mut self) -> Outcome {
        let mut outcome = None;
        wait_until_within(Duration::from_secs(20), || {
            outcome = self.switches.settle(&mut self.pane);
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

    assert_eq!(switching.switches.come_back(&switching.pane), None);
    assert_eq!(switching.position(), Position::Returning);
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
    let sends = |switching: &mut Switching| {
        assert_eq!(switching.switches.settle(&mut switching.pane), None);
        switching.position() == Position::Leaving(Step::SendingProject)
    };
    let patience = Duration::from_secs(20);
    assert!(wait_until_within(patience, || sends(&mut switching)));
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
    assert_eq!(switching.switches.come_back(&switching.pane), None);

    let prompt = serde_json::json!({ "hook_event_name": "UserPromptSubmit" });
    let uid = switching.pane.uid().get();
    switching.helm.hosted.pace(uid, &prompt);

    let host = "M1".to_owned();
    assert_eq!(switching.outcome(), Outcome::Begun { host });
    let is_out_of_reach = false;
    assert_eq!(switching.position(), Position::There { is_out_of_reach });
    assert_eq!(switching.sessions_there().len(), 1);
    switching.types("hello");
    assert!(wait_until(|| shown(&switching.pane).contains("heard hello")));
}
