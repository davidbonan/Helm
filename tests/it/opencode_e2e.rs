//! Business e2e: helm's side of an opencode TUI's plugin connection
//! (specs/conversation-agents.md §5), against a fake plugin on a socket pair.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use helm::conversation::agent::Agent;
use helm::conversation::entry::Entry;
use helm::conversation::opencode::connection::{serve, Hello};
use helm::conversation::store::Conversations;

const PANE: u64 = 21;
const SESSION: &str = "ses_d675a45afffeEVpbd5krt3SPna";

/// The plugin's end of the connection.
struct FakePlugin {
    stream: UnixStream,
    commands: BufReader<UnixStream>,
    helm: JoinHandle<()>,
}

impl FakePlugin {
    fn connect(conversations: &Conversations) -> Self {
        let (helm_end, stream) = UnixStream::pair().unwrap();
        let hello = Hello {
            pane: PANE,
            pid: std::process::id() as i32,
            cwd: "/repo".into(),
            version: "2.6.6".to_owned(),
            supported: true,
        };
        let conversations = conversations.clone();
        let helm =
            std::thread::spawn(move || serve(hello, BufReader::new(helm_end), &conversations));
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        Self {
            commands: BufReader::new(stream.try_clone().unwrap()),
            stream,
            helm,
        }
    }

    fn send(&mut self, message: Value) {
        writeln!(self.stream, "{message}").unwrap();
    }

    fn command(&mut self) -> Value {
        let mut line = String::new();
        self.commands.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn attach(&mut self, session: &str) {
        self.send(json!({"type": "attach", "session": session}));
        assert_eq!(self.command(), json!({"op": "history", "session": session}));
    }

    fn event(&mut self, event: &Value) {
        self.send(json!({"type": "event", "event": event}));
    }

    fn exit(self) {
        drop(self.stream);
        drop(self.commands);
        self.helm.join().unwrap();
    }
}

fn fixture_events() -> Vec<Value> {
    include_str!("../fixtures/conversation/opencode/turns.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn history() -> Value {
    serde_json::from_str(include_str!(
        "../fixtures/conversation/opencode/history.json"
    ))
    .unwrap()
}

fn eventually(mut check: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn entries(conversations: &Conversations) -> Vec<Entry> {
    conversations
        .read(PANE, |conversation| conversation.feed.entries().to_vec())
        .unwrap_or_default()
}

#[test]
fn a_tui_on_its_home_screen_has_an_empty_chat() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);

    plugin.send(json!({"type": "attach", "session": null}));

    assert!(eventually(|| conversations
        .read(PANE, |c| c.agent == Agent::Opencode
            && c.feed.entries().is_empty())
        .unwrap_or(false)));
    plugin.exit();
}

#[test]
fn an_attached_session_shows_its_history_then_its_live_events_once() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach(SESSION);
    let events = fixture_events();
    plugin.event(&events[0]);

    plugin.send(json!({"type": "history", "session": SESSION, "messages": history()}));
    for event in &events {
        plugin.event(event);
    }

    let from_history = |entries: &[Entry]| entries.len() >= 20;
    assert!(eventually(|| from_history(&entries(&conversations))));
    std::thread::sleep(Duration::from_millis(50));
    let shown = entries(&conversations);
    let prompts = shown
        .iter()
        .filter(|entry| matches!(entry, Entry::User { .. }))
        .count();
    assert_eq!(prompts, 6, "each user message once");
    plugin.exit();
}

#[test]
fn the_tui_exiting_ends_the_pane_s_chat() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach(SESSION);
    plugin.send(json!({"type": "history", "session": SESSION, "messages": []}));
    assert!(eventually(|| conversations.read(PANE, |_| ()).is_some()));

    plugin.exit();

    assert!(conversations.read(PANE, |c| c.ended).unwrap());
}

#[test]
fn a_history_for_a_session_left_meanwhile_is_dropped() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach("ses_first");
    plugin.attach(SESSION);

    plugin.send(json!({"type": "history", "session": "ses_first", "messages": history()}));
    plugin.send(json!({"type": "history", "session": SESSION, "messages": []}));

    assert!(eventually(|| conversations
        .read(PANE, |c| c.session_id == SESSION)
        .unwrap_or(false)));
    assert!(entries(&conversations).is_empty());
    plugin.exit();
}
