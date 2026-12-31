//! Business e2e: the chat of a Codex running its thread itself
//! (specs/conversation-agents.md §4.6), read from the rollout it writes, no daemon
//! listening.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde_json::{json, Value};

use helm::conversation::codex::client::{CodexClient, CodexPane, CodexPanes};
use helm::conversation::codex::report::ReportedThread;
use helm::conversation::command::{Aim, ChatCommand, PaneInput};
use helm::conversation::entry::{Entry, Subject};
use helm::conversation::message::Message;
use helm::conversation::store::Conversations;

const PANE: u64 = 7;
const THREAD: &str = "01a298ac-c973-77f2-80e8-79d5e8ab7bde";
const OTHER_THREAD: &str = "01a298b0-6fdf-78e3-a0ef-686fd0f57b9f";
const REVERTED: &str = "01a298c4-11aa-7c02-9c55-0f6f3c1b7a10";

/// A Codex home's sessions, and a pane whose TUI runs its thread itself.
struct Tui {
    sessions: tempfile::TempDir,
    pane: Arc<Mutex<CodexPane>>,
    conversations: Conversations,
    _client: CodexClient,
}

impl Tui {
    /// A TUI that reports `thread` and holds no rollout yet.
    fn showing(thread: &str) -> Self {
        let sessions = tempfile::tempdir().unwrap();
        let pane = Arc::new(Mutex::new(CodexPane {
            processes: Vec::new(),
            started: None,
            reported: Some(reported(thread)),
            launched_in_process: true,
            rollouts: Vec::new(),
        }));
        let conversations = Conversations::new(None, "/Users/me".into());
        let shown = Arc::clone(&pane);
        let client = CodexClient::spawn(
            sessions.path().join("no-daemon.sock"),
            conversations.clone(),
            move || CodexPanes::from([(PANE, shown.lock().unwrap().clone())]),
        );
        Self {
            sessions,
            pane,
            conversations,
            _client: client,
        }
    }

    /// The rollout of `ids`, its header written with `meta` over the usual one.
    fn rollout(&self, ids: &str, meta: Value) -> Rollout {
        let day = self.sessions.path().join("2026/12/22");
        std::fs::create_dir_all(&day).unwrap();
        let path = day.join(format!("rollout-2026-12-22T10-00-00-{ids}.jsonl"));
        let mut header = json!({"id": THREAD, "thread_source": "user", "cwd": "/repo", "history_mode": "paginated"});
        let over = meta.as_object().unwrap().clone();
        header.as_object_mut().unwrap().extend(over);
        let rollout = Rollout { path };
        rollout.line("session_meta", header);
        rollout
    }

    fn holds(&self, rollouts: &[&Rollout]) {
        self.pane.lock().unwrap().rollouts = rollouts.iter().map(|r| r.path.clone()).collect();
    }

    /// The chat as lines: `user …`, `text …`, a tool as `Bash Done …`.
    fn chat(&self) -> Vec<String> {
        self.conversations
            .read(PANE, |c| c.feed.entries().iter().map(line).collect())
            .unwrap_or_default()
    }

    fn shows(&self, expected: &[&str]) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.chat() != expected && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(self.chat(), expected);
    }

    fn working(&self) -> Option<bool> {
        self.conversations.read(PANE, |c| c.feed.is_working())
    }
}

fn eventually(mut check: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !check() {
        if Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

fn reported(thread: &str) -> ReportedThread {
    ReportedThread {
        thread_id: thread.to_owned(),
        pid: 1,
        in_process: true,
        cwd: None,
    }
}

fn line(entry: &Entry) -> String {
    match entry {
        Entry::User { text, .. } => format!("user {text}"),
        Entry::Assistant(text) => format!("text {text}"),
        Entry::Tool(call) => {
            let subject = match &call.subject {
                Some(
                    Subject::File { shown, .. } | Subject::Prose(shown) | Subject::Code(shown),
                ) => shown.as_str(),
                None => "",
            };
            format!("{} {:?} {subject}", call.name, call.status)
        }
        Entry::EarlierInTerminal => "earlier in the terminal".to_owned(),
        other => format!("{other:?}"),
    }
}

struct Rollout {
    path: PathBuf,
}

impl Rollout {
    fn write(&self, text: &str) {
        let options = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.path);
        options.unwrap().write_all(text.as_bytes()).unwrap();
    }

    fn line(&self, kind: &str, payload: Value) {
        self.write(&format!("{}\n", json!({"type": kind, "payload": payload})));
    }

    fn event(&self, kind: &str, turn: &str) {
        self.line("event_msg", json!({"type": kind, "turn_id": turn}));
    }

    fn item(&self, item: Value) {
        self.line("event_msg", json!({"type": "item_completed", "item": item}));
    }

    /// A whole turn: `user`'s message, answered by `text`.
    fn turn(&self, id: &str, user: &str, text: &str) {
        self.event("task_started", id);
        self.item(user_message(&format!("u-{id}"), user));
        self.item(agent_message(&format!("a-{id}"), text));
        self.event("task_complete", id);
    }

    fn len(&self) -> u64 {
        std::fs::metadata(Path::new(&self.path)).unwrap().len()
    }
}

fn user_message(id: &str, text: &str) -> Value {
    json!({"type": "UserMessage", "id": id, "content": [{"type": "text", "text": text}]})
}

fn agent_message(id: &str, text: &str) -> Value {
    json!({"type": "AgentMessage", "id": id, "content": [{"type": "Text", "text": text}]})
}

#[test]
fn a_chat_opens_on_the_rollout_and_follows_what_is_added() {
    let tui = Tui::showing(THREAD);
    let rollout = tui.rollout(THREAD, json!({}));
    rollout.turn("1", "Hello", "Hi.");
    tui.holds(&[&rollout]);
    tui.shows(&["user Hello", "text Hi."]);
    assert_eq!(tui.working(), Some(false));

    rollout.event("task_started", "2");
    rollout.item(user_message("u-2", "Go on"));
    tui.shows(&["user Hello", "text Hi.", "user Go on"]);
    assert_eq!(tui.working(), Some(true));
    let answer = json!({"type": "event_msg", "payload":
        {"type": "item_completed", "item": agent_message("a-2", "Done.")}})
    .to_string();
    let (start, end) = answer.split_at(40);
    rollout.write(start);
    std::thread::sleep(Duration::from_millis(400));
    rollout.write(&format!("{end}\n"));
    rollout.event("turn_aborted", "2");

    tui.shows(&["user Hello", "text Hi.", "user Go on", "text Done."]);
    assert!(eventually(|| tui.working() == Some(false)));
}

#[test]
fn commands_and_file_changes_show_as_on_the_daemon() {
    let tui = Tui::showing(THREAD);
    let rollout = tui.rollout(THREAD, json!({}));
    rollout.event("task_started", "1");
    rollout.item(
        json!({"type": "CommandExecution", "id": "c-1", "status": "failed",
        "command": ["/bin/zsh", "-lc", "cat nope"], "exit_code": 1,
        "parsed_cmd": [{"type": "unknown", "cmd": "cat nope"}]}),
    );
    rollout.item(
        json!({"type": "FileChange", "id": "f-1", "status": "completed", "changes": {
        "/repo/b.rs": {"type": "update", "unified_diff": "@@ -1 +1,2 @@\n-a\n+b\n+c\n", "move_path": null},
        "/repo/a.rs": {"type": "add", "content": "x\n"}}}),
    );
    tui.holds(&[&rollout]);

    tui.shows(&["Bash Error cat nope", "Write Done a.rs", "Edit Done b.rs"]);
}

#[test]
fn a_revert_keeps_what_came_before_the_prompt_taken_back() {
    let tui = Tui::showing(THREAD);
    let first = tui.rollout(THREAD, json!({}));
    first.turn("1", "Hello", "Hi.");
    let kept = first.len();
    first.turn("2", "Wrong", "Sorry.");
    tui.holds(&[&first]);
    tui.shows(&["user Hello", "text Hi.", "user Wrong", "text Sorry."]);

    let base = json!({"thread_id": THREAD, "end_ordinal_exclusive": 5, "end_byte_offset": kept});
    let second = tui.rollout(
        &format!("{THREAD}_{REVERTED}"),
        json!({"history_base": base}),
    );
    tui.holds(&[&second]);
    tui.shows(&["user Hello", "text Hi."]);
    second.turn("3", "Right", "Good.");

    tui.shows(&["user Hello", "text Hi.", "user Right", "text Good."]);
}

#[test]
fn a_thread_shows_the_model_of_its_last_turn() {
    let tui = Tui::showing(THREAD);
    let rollout = tui.rollout(THREAD, json!({}));
    rollout.line(
        "turn_context",
        json!({"model": "gpt-6-luna", "effort": "medium"}),
    );
    tui.holds(&[&rollout]);
    let runs = |model: &str| {
        let status = tui.conversations.read(PANE, |c| c.told_status.clone());
        status.flatten().and_then(|status| status.model).as_deref() == Some(model)
    };
    assert!(eventually(|| runs("gpt-6-luna")));

    rollout.line(
        "turn_context",
        json!({"model": "gpt-6.3-astra", "effort": "high"}),
    );

    assert!(eventually(|| runs("gpt-6.3-astra")));
}

#[test]
fn a_rollout_tells_its_context_and_its_subagents() {
    let tui = Tui::showing(THREAD);
    let rollout = tui.rollout(THREAD, json!({}));
    rollout.turn("1", "Hello", "Hi.");
    let subagent = |id: &str, kind: &str| {
        json!({"type": "item_completed", "item": {"type": "SubAgentActivity", "id": id,
               "kind": kind, "agent_thread_id": OTHER_THREAD, "agent_path": "/root/checks"}})
    };
    rollout.line("event_msg", subagent("a1", "started"));
    rollout.line(
        "event_msg",
        json!({"type": "token_count", "info": {"last_token_usage": {"total_tokens": 64_600},
               "model_context_window": 258_400}}),
    );
    tui.holds(&[&rollout]);
    let has_subagent = || {
        tui.conversations
            .read(PANE, |c| c.feed.has_running_subagent())
    };
    assert!(eventually(|| has_subagent() == Some(true)));
    let status = tui.conversations.read(PANE, |c| c.told_status.clone());
    assert_eq!(status.flatten().unwrap().context_percent(), Some(25));

    rollout.line("event_msg", subagent("a2", "completed"));

    assert!(eventually(|| has_subagent() == Some(false)));
}

/// Recorded on 0.179.0 by `codex_off_daemon_canary`: a prompt taken back, then the
/// thread resumed.
#[test]
fn a_recorded_thread_builds_its_chat_across_its_two_rollouts() {
    const RECORDED: &str = "01a29b21-0882-7a53-8a36-c68612112a1f";
    let day = Path::new("tests/fixtures/conversation/codex/sessions/2026/12/22");
    let path = day.join(format!(
        "rollout-2026-12-22T01-23-21-{RECORDED}_01a29b21-9d0f-7630-a9fd-afcc742c379d.jsonl"
    ));
    let tui = Tui::showing(RECORDED);
    tui.holds(&[&Rollout { path }]);

    tui.shows(&[
        "user Reply with the single word ready.",
        "text ready",
        "user Run the shell command: date. Then reply with the single word dated.",
        "Bash Done date",
        "text dated",
        "user Run exactly this shell command and wait for it: sleep 90",
        "text I’ll run the requested `sleep 90` and wait for it to finish.",
        "user Run exactly this shell command, asking for escalated permissions since it writes outside the workspace: touch ../allowed.txt",
        "Bash Done touch ../allowed.txt",
        "text Created `../allowed.txt`.",
        "user Reply with the single word mistaken.",
        "text mistaken",
        "user Reply with the single word resumed.",
        "text resumed",
    ]);
    assert_eq!(tui.working(), Some(false));
}

#[test]
fn a_start_that_is_gone_is_said_to_be_in_the_terminal() {
    let tui = Tui::showing(THREAD);
    let base = json!({"thread_id": OTHER_THREAD, "end_ordinal_exclusive": 5, "end_byte_offset": 9});
    let rollout = tui.rollout(THREAD, json!({"history_base": base}));
    rollout.turn("1", "Hello", "Hi.");
    tui.holds(&[&rollout]);

    tui.shows(&["earlier in the terminal", "user Hello", "text Hi."]);
}

#[test]
fn the_reported_thread_is_shown_among_the_rollouts_held_and_left_for_the_next() {
    let tui = Tui::showing(THREAD);
    let (own, other) = (
        tui.rollout(THREAD, json!({})),
        tui.rollout(
            OTHER_THREAD,
            json!({"id": OTHER_THREAD, "thread_source": "subagent"}),
        ),
    );
    own.turn("1", "Mine", "Yes.");
    other.turn("9", "Its subagent's", "No.");
    tui.holds(&[&other, &own]);
    tui.shows(&["user Mine", "text Yes."]);

    tui.pane.lock().unwrap().reported = Some(reported(OTHER_THREAD));

    tui.shows(&["user Its subagent's", "text No."]);
}

#[test]
fn a_tui_that_reports_nothing_shows_the_user_s_thread_until_the_next() {
    let tui = Tui::showing(THREAD);
    tui.pane.lock().unwrap().reported = None;
    let (own, subagent) = (
        tui.rollout(THREAD, json!({})),
        tui.rollout(
            OTHER_THREAD,
            json!({"id": OTHER_THREAD, "thread_source": "subagent"}),
        ),
    );
    own.turn("1", "Mine", "Yes.");
    subagent.turn("9", "Its subagent's", "No.");
    tui.holds(&[&own, &subagent]);
    tui.shows(&["user Mine", "text Yes."]);

    let next = tui.rollout(REVERTED, json!({"id": REVERTED}));
    next.turn("1", "Fresh", "New.");
    tui.holds(&[&next]);

    tui.shows(&["user Fresh", "text New."]);
}

#[test]
fn a_turn_a_killed_tui_left_unfinished_does_not_run_in_the_next() {
    for (began, runs) in [(1_000, false), (3_000, true)] {
        let tui = Tui::showing(THREAD);
        tui.pane.lock().unwrap().started = Some(UNIX_EPOCH + Duration::from_secs(2_000));
        let rollout = tui.rollout(THREAD, json!({}));
        let turn = json!({"type": "task_started", "turn_id": "1", "started_at": began});
        rollout.line("event_msg", turn);
        rollout.item(user_message("u-1", "Hello"));
        tui.holds(&[&rollout]);

        tui.shows(&["user Hello"]);

        assert_eq!(tui.working(), Some(runs), "begun at {began}");
    }
}

#[test]
fn a_rollout_without_whole_items_opens_no_chat() {
    let tui = Tui::showing(THREAD);
    let rollout = tui.rollout(THREAD, json!({"history_mode": "legacy"}));
    rollout.turn("1", "Hello", "Hi.");
    tui.holds(&[&rollout]);

    std::thread::sleep(Duration::from_millis(700));

    assert!(tui.conversations.read(PANE, |_| ()).is_none());
}

#[test]
fn what_the_chat_sends_and_stops_is_typed() {
    let tui = Tui::showing(THREAD);
    let rollout = tui.rollout(THREAD, json!({}));
    rollout.turn("1", "Hello", "Hi.");
    tui.holds(&[&rollout]);
    tui.shows(&["user Hello", "text Hi."]);
    let command = |command| {
        tui.conversations
            .command(PANE, Aim::Session(THREAD), command)
            .unwrap()
    };
    let message = Message::from("Go on".to_owned());

    assert_eq!(
        command(ChatCommand::Send(message.clone())),
        PaneInput::Message(message)
    );
    assert_eq!(
        command(ChatCommand::Stop),
        PaneInput::Keys(b"\x1b".to_vec())
    );
}
