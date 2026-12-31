//! Business e2e: helm's side of an opencode TUI's plugin connection
//! (specs/conversation-agents.md §5), against a fake plugin on a socket pair;
//! its waits and Stop answered from the phone, a fake `opencode` in the pane.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use helm::child_session::children::Children;
use helm::child_session::ChildRef;
use helm::conversation::agent::Agent;
use helm::conversation::command::{Aim, ChatCommand, PaneInput};
use helm::conversation::entry::Entry;
use helm::conversation::feed::TurnEnd;
use helm::conversation::opencode::connection::{serve, Hello, PROTOCOL};
use helm::conversation::store::Conversations;
use helm::ipc::server::{await_child, Sinks};
use helm::ipc::Response;
use helm::workflow::runner::{RunnerConfig, WorkflowRunner};
use portable_pty::CommandBuilder;
use tungstenite::{Message, WebSocket};

use crate::agent_watch_e2e::{compile_agent, wait_until};
use crate::remote_e2e::{wait_for, Fixture};

const PANE: u64 = 21;
/// Sleeps in the pane: the watcher sees an opencode there.
const IDLE_AGENT: &str = "#include <unistd.h>\nint main(void) { for (;;) pause(); }\n";
const SESSION: &str = "ses_d675a45afffeEVpbd5krt3SPna";

/// The plugin's end of the connection.
struct FakePlugin {
    stream: UnixStream,
    commands: BufReader<UnixStream>,
    helm: JoinHandle<()>,
}

impl FakePlugin {
    fn connect(conversations: &Conversations) -> Self {
        Self::connect_in(PANE, conversations)
    }

    fn connect_in(pane: u64, conversations: &Conversations) -> Self {
        Self::greeting(hello(pane), conversations)
    }

    fn greeting(hello: Hello, conversations: &Conversations) -> Self {
        let (helm_end, stream) = UnixStream::pair().unwrap();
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
fn the_model_selected_in_the_tui_shows_in_whatever_session_it_attaches() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    let model_in = |session: &str| {
        let status = conversations.read(PANE, |c| {
            (c.session_id == session).then(|| c.told_status.clone())
        });
        status.flatten().flatten().and_then(|status| status.model)
    };
    plugin.send(json!({"type": "attach", "session": null}));
    plugin.send(json!({"type": "model", "name": "GPT-6.3 Astra", "effort": "medium"}));
    assert!(eventually(
        || model_in("").as_deref() == Some("GPT-6.3 Astra")
    ));

    plugin.attach(SESSION);
    plugin.send(json!({"type": "history", "session": SESSION, "messages": [], "running": false}));

    assert!(eventually(
        || model_in(SESSION).as_deref() == Some("GPT-6.3 Astra")
    ));
    plugin.exit();
}

#[test]
fn a_dialog_open_in_the_tui_shows_through_events_and_sessions_until_it_closes() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    let asks = |session: &str| {
        conversations.read(PANE, |c| {
            (c.session_id == session).then(|| c.asks_in_terminal(false))
        })
    };
    plugin.send(json!({"type": "attach", "session": null}));
    plugin.send(json!({"type": "dialog", "open": true}));
    assert!(eventually(|| asks("") == Some(Some(true))));

    plugin.attach(SESSION);
    plugin.send(json!({"type": "history", "session": SESSION, "messages": [], "running": false}));
    plugin.event(&fixture_events()[0]);
    assert!(eventually(|| asks(SESSION) == Some(Some(true))));

    plugin.send(json!({"type": "dialog", "open": false}));
    assert!(eventually(|| asks(SESSION) == Some(Some(false))));
    plugin.exit();
}

#[test]
fn an_attached_session_shows_its_history_then_its_live_events_once() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach(SESSION);
    let events = fixture_events();
    plugin.event(&events[0]);

    plugin.send(
        json!({"type": "history", "session": SESSION, "messages": history(), "running": false}),
    );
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

fn prompts(conversations: &Conversations) -> Vec<String> {
    entries(conversations)
        .iter()
        .filter_map(|entry| entry.prompt().map(|prompt| prompt.into_owned()))
        .collect()
}

#[test]
fn a_prompt_taken_back_leaves_the_chat() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach(SESSION);
    let prompt = |id: &str, text: &str| json!({"type": "user", "id": id, "text": text});
    let (kept, wrong) = (prompt("m1", "Kept"), prompt("m2", "Wrong"));
    let read = |messages: &[&Value]| json!({"type": "history", "session": SESSION, "messages": messages, "running": false});
    plugin.send(read(&[&kept, &wrong]));
    assert!(eventually(|| prompts(&conversations) == ["Kept", "Wrong"]));

    plugin.event(&json!({"type": "session.revert.committed",
                         "data": {"sessionID": SESSION, "to": "m2"}}));
    assert_eq!(
        plugin.command(),
        json!({"op": "history", "session": SESSION})
    );
    plugin.event(&json!({"type": "session.inbox.enqueued",
                         "data": {"sessionID": SESSION, "inboxID": "m3",
                                  "item": {"type": "user", "payload": {"text": "Right"}}}}));
    plugin.send(read(&[&kept]));

    assert!(eventually(|| prompts(&conversations) == ["Kept", "Right"]));
    plugin.exit();
}

#[test]
fn the_context_used_shows_against_the_model_s_window() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    let shows = |label: &str| {
        let status = conversations.read(PANE, |c| c.told_status.clone());
        let shown = status.flatten().and_then(|status| status.context_label());
        shown.as_deref() == Some(label)
    };
    plugin.send(json!({"type": "model", "name": "Luna", "window": 200_000}));
    plugin.attach(SESSION);
    let answer = json!({"type": "assistant", "id": "m1", "content": [],
                        "tokens": {"input": 10_000, "output": 500, "reasoning": 500,
                                   "cache": {"read": 9_000, "write": 0}}});
    plugin.send(
        json!({"type": "history", "session": SESSION, "messages": [answer], "running": false}),
    );
    assert!(eventually(|| shows("20k / 200k")));

    plugin.event(&json!({"type": "session.step.ended", "data": {"sessionID": SESSION,
        "tokens": {"input": 30_000, "output": 0, "reasoning": 0, "cache": {"read": 0, "write": 0}}}}));

    assert!(eventually(|| shows("30k / 200k")));
    plugin.exit();
}

#[test]
fn the_tui_exiting_ends_the_pane_s_chat() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach(SESSION);
    plugin.send(json!({"type": "history", "session": SESSION, "messages": [], "running": false}));
    assert!(eventually(|| conversations.read(PANE, |_| ()).is_some()));

    plugin.exit();

    assert!(conversations.read(PANE, |c| c.ended).unwrap());
}

#[test]
fn a_session_whose_plugin_reconnects_is_a_live_chat_again() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut first = FakePlugin::connect(&conversations);
    first.attach(SESSION);
    first.send(json!({"type": "history", "session": SESSION, "messages": [], "running": false}));
    assert!(eventually(|| conversations.read(PANE, |_| ()).is_some()));
    first.exit();

    let mut second = FakePlugin::connect(&conversations);
    second.attach(SESSION);
    second.send(
        json!({"type": "history", "session": SESSION, "messages": history(), "running": false}),
    );

    assert!(eventually(|| !entries(&conversations).is_empty()));
    assert!(!conversations.read(PANE, |c| c.ended).unwrap());
    let stop = conversations.command(PANE, Aim::Session(SESSION), ChatCommand::Stop);
    assert_eq!(stop, Ok(PaneInput::Nothing));
    assert_eq!(second.command()["op"], "interrupt");
    second.exit();
}

#[test]
fn a_history_for_a_session_left_meanwhile_is_dropped() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach("ses_first");
    plugin.attach(SESSION);

    plugin.send(
        json!({"type": "history", "session": "ses_first", "messages": history(), "running": false}),
    );
    plugin.send(json!({"type": "history", "session": SESSION, "messages": [], "running": false}));

    assert!(eventually(|| conversations
        .read(PANE, |c| c.session_id == SESSION)
        .unwrap_or(false)));
    assert!(entries(&conversations).is_empty());
    plugin.exit();
}

#[test]
fn a_history_the_tui_could_not_read_still_opens_the_chat_on_its_live_events() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach(SESSION);

    plugin.send(json!({"type": "history", "session": SESSION, "messages": null, "running": false}));
    for event in &fixture_events() {
        plugin.event(event);
    }

    assert!(eventually(|| {
        let shown = entries(&conversations);
        shown.first() == Some(&Entry::EarlierInTerminal)
            && shown
                .iter()
                .any(|entry| matches!(entry, Entry::User { .. }))
    }));
    plugin.exit();
}

/// A supported opencode's hello from `pane`.
fn hello(pane: u64) -> Hello {
    Hello {
        pane,
        pid: std::process::id() as i32,
        cwd: "/repo".into(),
        version: "2.6.6".to_owned(),
        supported: true,
        protocol: PROTOCOL,
    }
}

/// A pane running opencode, seen by the phone's server, and its conversations.
fn opencode_pane() -> (Fixture, Conversations) {
    let fixture = Fixture::with_agent_command(|dir| {
        CommandBuilder::new(compile_agent(dir, "opencode", IDLE_AGENT))
    });
    assert!(wait_until(|| !fixture.registry.agents().is_empty()));
    let conversations = Conversations::new(None, "/Users/me".into());
    fixture.registry.attach_conversations(conversations.clone());
    (fixture, conversations)
}

/// Why the phone is told the fixture's pane has no chat.
fn phone_reason(fixture: &Fixture) -> Value {
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);
    let id = fixture.agent.uid().get();
    ws.send(Message::text(json!({"type": "chat", "id": id}).to_string()))
        .unwrap();
    let meta = wait_for(&mut ws, "chat_meta", |m| m["state"] == "terminal_only");
    meta.expect("the phone learns why")["reason"].clone()
}

/// The phone's chat of a pane running opencode, its plugin connected.
struct PhoneChat {
    fixture: Fixture,
    plugin: FakePlugin,
    conversations: Conversations,
    ws: WebSocket<crate::remote_e2e::TlsStream>,
}

impl PhoneChat {
    fn attached() -> Self {
        let (fixture, conversations) = opencode_pane();
        let mut plugin = FakePlugin::connect_in(fixture.agent.uid().get(), &conversations);
        plugin.attach(SESSION);
        plugin
            .send(json!({"type": "history", "session": SESSION, "messages": [], "running": false}));
        let cookie = fixture.pair();
        let mut ws = fixture.connect(&cookie);
        let id = fixture.agent.uid().get();
        ws.send(Message::text(json!({"type": "chat", "id": id}).to_string()))
            .unwrap();
        let meta = wait_for(&mut ws, "chat_meta", |m| m["state"] == "chat");
        assert_eq!(meta.expect("the chat is available")["agent"], "opencode");
        Self {
            fixture,
            plugin,
            conversations,
            ws,
        }
    }

    fn id(&self) -> u64 {
        self.fixture.agent.uid().get()
    }

    fn phone(&mut self, mut message: Value) {
        message["id"] = json!(self.id());
        self.ws.send(Message::text(message.to_string())).unwrap();
    }

    fn offered(&mut self, kind: &str) -> Value {
        let offered = wait_for(&mut self.ws, "chat_prompt", |m| m["prompt"]["kind"] == kind);
        offered.expect("the wait is offered")["prompt"].clone()
    }

    fn close(self) {
        self.plugin.exit();
        self.fixture.close();
    }
}

/// Indices in `turns.jsonl`: the Write's permission, its reply in the terminal,
/// then the question form.
const EDIT_ASKED: usize = 9;
const EDIT_REPLIED: usize = 10;
const FORM_CREATED: usize = 60;

#[test]
fn a_permission_is_answered_from_the_phone_through_the_plugin() {
    let mut chat = PhoneChat::attached();
    let events = fixture_events();
    for event in &events[..=EDIT_ASKED] {
        chat.plugin.event(event);
    }
    let prompt = chat.offered("permission");

    chat.phone(json!({"type": "answer", "request": prompt["request"], "button": "always_allow"}));
    let reply = chat.plugin.command();
    chat.plugin.event(&events[EDIT_REPLIED]);
    let closed = wait_for(&mut chat.ws, "chat_prompt", |m| m["prompt"].is_null());

    chat.close();
    let buttons: Vec<&Value> = prompt["buttons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| &b["button"])
        .collect();
    assert_eq!(buttons, ["allow", "always_allow", "deny", "deny_with_note"]);
    assert_eq!(
        reply,
        json!({"op": "permission.reply", "wait": prompt["request"], "session": SESSION,
               "id": "per_298a5ca7e001zjHBdWJ57C28rw", "reply": "always"})
    );
    assert!(closed.is_some(), "the sheet closes once answered");
}

#[test]
fn a_stop_opencode_refuses_says_so_in_the_phone_s_feed() {
    let mut chat = PhoneChat::attached();

    chat.phone(json!({"type": "stop"}));
    chat.plugin.command();
    chat.plugin
        .send(json!({"type": "failed", "op": "interrupt", "error": "Server offline"}));
    let said = wait_for(&mut chat.ws, "chat_entries", |m| {
        m["entries"][0]["kind"] == "command-failed"
    });

    chat.close();
    let html = said.expect("the feed says so")["entries"][0]["html"].clone();
    assert_eq!(
        html,
        "<div class=sep>opencode did not stop: Server offline</div>"
    );
}

#[test]
fn a_session_opened_in_the_middle_of_a_turn_is_working() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach(SESSION);

    plugin.send(
        json!({"type": "history", "session": SESSION, "messages": history(), "running": true}),
    );

    let working = || conversations.read(PANE, |c| c.feed.is_working());
    assert!(eventually(|| working() == Some(true)));
    plugin.event(&json!({"type": "session.execution.succeeded", "data": {"sessionID": SESSION}}));
    assert!(eventually(|| working() == Some(false)));
    plugin.exit();
}

#[test]
fn a_session_read_just_before_its_turn_begins_works_once_it_does() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach(SESSION);
    plugin.send(
        json!({"type": "history", "session": SESSION, "running": false,
        "messages": [{"type": "user", "id": "msg_1", "text": "Run the tests"}]}),
    );
    assert!(eventually(|| !entries(&conversations).is_empty()));

    plugin.event(&json!({"id": "evt_1", "type": "session.execution.started",
        "data": {"sessionID": SESSION}}));

    assert!(eventually(|| conversations
        .read(PANE, |c| c.feed.is_working())
        .unwrap()));
    plugin.exit();
}

#[test]
fn a_wait_sent_again_on_the_attach_is_asked_once() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach(SESSION);
    let events = fixture_events();
    plugin.event(&events[EDIT_ASKED]);
    plugin.send(json!({"type": "history", "session": SESSION, "messages": [], "running": false}));
    let waiting = || conversations.read(PANE, |c| c.wait().map(|wait| wait.request));
    assert!(eventually(|| waiting().flatten().is_some()));
    let asked = waiting();

    plugin.event(&events[EDIT_ASKED]);
    plugin.event(
        &json!({"type": "session.text.ended", "data": {"sessionID": SESSION,
        "assistantMessageID": "msg_after", "ordinal": 0, "text": "after"}}),
    );

    assert!(eventually(|| !entries(&conversations).is_empty()));
    assert_eq!(waiting(), asked, "the same request stays open");
    plugin.exit();
}

#[test]
fn a_subagent_s_permission_outlives_the_main_turn_and_goes_with_its_own() {
    let conversations = Conversations::new(None, "/Users/me".into());
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach(SESSION);
    plugin.send(json!({"type": "history", "session": SESSION, "messages": [], "running": true}));
    plugin.event(
        &json!({"type": "permission.asked", "data": {"id": "per_child",
        "sessionID": "ses_child", "action": "shell", "resources": ["ls"]}}),
    );
    let waits = || conversations.read(PANE, |c| c.wait().is_some());
    assert!(eventually(|| waits() == Some(true)));

    plugin.event(&json!({"type": "session.execution.succeeded", "data": {"sessionID": SESSION}}));
    assert!(eventually(|| conversations
        .read(PANE, |c| c.feed.is_working())
        == Some(false)));
    assert_eq!(waits(), Some(true), "the subagent still waits");
    plugin.event(
        &json!({"type": "session.execution.interrupted", "data": {"sessionID": "ses_child"}}),
    );

    assert!(eventually(|| waits() == Some(false)));
    plugin.exit();
}

#[test]
fn a_question_cancelled_in_the_terminal_leaves_the_phone() {
    let mut chat = PhoneChat::attached();
    let created = &fixture_events()[FORM_CREATED];
    chat.plugin.event(created);
    chat.offered("questions");

    chat.plugin.event(&json!({"type": "form.cancelled",
        "data": {"id": created["data"]["form"]["id"], "sessionID": SESSION}}));
    let closed = wait_for(&mut chat.ws, "chat_prompt", |m| m["prompt"].is_null());

    chat.close();
    assert!(closed.is_some(), "the questions go");
}

#[test]
fn a_session_reopened_in_the_pane_starts_the_phone_s_feed_over() {
    let mut chat = PhoneChat::attached();
    for event in &fixture_events()[..=EDIT_ASKED] {
        chat.plugin.event(event);
    }
    chat.offered("permission");
    chat.plugin.exit();

    chat.plugin = FakePlugin::connect_in(chat.fixture.agent.uid().get(), &chat.conversations);
    chat.plugin.attach(SESSION);
    chat.plugin.send(
        json!({"type": "history", "session": SESSION, "messages": history(), "running": false}),
    );
    let reset = wait_for(&mut chat.ws, "chat_reset", |_| true);
    let entries = wait_for(&mut chat.ws, "chat_entries", |_| true);

    chat.close();
    assert!(reset.is_some(), "the phone drops what it held");
    assert_eq!(entries.expect("the history")["entries"][0]["index"], 0);
}

#[test]
fn an_answer_opencode_refuses_after_its_terminal_s_is_told_to_the_phone() {
    let mut chat = PhoneChat::attached();
    for event in &fixture_events()[..=EDIT_ASKED] {
        chat.plugin.event(event);
    }
    let prompt = chat.offered("permission");

    chat.phone(json!({"type": "answer", "request": prompt["request"], "button": "deny"}));
    let reply = chat.plugin.command();
    chat.plugin
        .send(json!({"type": "failed", "op": "permission.reply", "wait": prompt["request"], "error": "Not found"}));
    let refused = wait_for(&mut chat.ws, "choose_failed", |_| true);

    chat.close();
    assert_eq!(reply["reply"], "reject");
    let refused = refused.expect("the phone is told");
    assert!(
        refused["reason"].as_str().unwrap().contains("opencode"),
        "{refused}"
    );
}

#[test]
fn a_question_form_is_answered_from_the_phone_by_its_options_values() {
    let mut chat = PhoneChat::attached();
    for event in &fixture_events()[..=FORM_CREATED] {
        chat.plugin.event(event);
    }
    let prompt = chat.offered("questions");

    chat.phone(
        json!({"type": "answer", "request": prompt["request"], "button": "submit",
                      "answers": {"Which color do you prefer?": "Neither, I like teal",
                                  "Which pets do you like? (several allowed)": ["Cat", "Fish"]}}),
    );
    let reply = chat.plugin.command();

    chat.close();
    assert_eq!(
        reply,
        json!({"op": "form.reply", "wait": prompt["request"], "session": SESSION,
               "id": "frm_298a78e8d001ZaUKBWTcLisZ4i",
               "answer": {"q0": "Neither, I like teal", "q1": ["Cat", "Fish"]}})
    );
}

#[test]
fn stop_from_the_phone_interrupts_opencode_s_turn() {
    let mut chat = PhoneChat::attached();

    chat.phone(json!({"type": "stop"}));
    let command = chat.plugin.command();

    chat.close();
    assert_eq!(command, json!({"op": "interrupt", "session": SESSION}));
}

#[test]
fn an_opencode_whose_plugin_never_said_hello_tells_the_phone_to_restart_it() {
    let (fixture, _conversations) = opencode_pane();

    let reason = phone_reason(&fixture);

    fixture.close();
    assert_eq!(
        reason,
        "This opencode has no chat — restart opencode in this pane"
    );
}

#[test]
fn an_opencode_without_the_plugin_api_tells_the_phone_to_update_it() {
    let (fixture, conversations) = opencode_pane();
    let outdated = Hello {
        supported: false,
        ..hello(fixture.agent.uid().get())
    };
    let pane = outdated.pane;
    let plugin = FakePlugin::greeting(outdated, &conversations);
    assert!(wait_until(|| conversations.no_chat_said(pane).is_some()));

    let reason = phone_reason(&fixture);

    plugin.exit();
    fixture.close();
    assert_eq!(reason, "This opencode has no chat — update opencode");
}

#[test]
fn a_plugin_of_another_helm_version_tells_the_phone_to_restart_opencode() {
    let (fixture, conversations) = opencode_pane();
    let older = Hello {
        protocol: PROTOCOL - 1,
        ..hello(fixture.agent.uid().get())
    };
    let pane = older.pane;
    let plugin = FakePlugin::greeting(older, &conversations);
    assert!(wait_until(|| conversations.no_chat_said(pane).is_some()));

    let reason = phone_reason(&fixture);

    plugin.exit();
    fixture.close();
    assert_eq!(
        reason,
        "This opencode has no chat — restart opencode in this pane"
    );
}

#[test]
fn a_claude_chat_left_in_a_pane_now_running_opencode_gives_way_to_opencode_on_the_phone() {
    let (fixture, conversations) = opencode_pane();
    let pane = fixture.agent.uid().get();
    conversations.deliver(
        pane,
        &json!({"hook_event_name": "SessionStart", "session_id": "claude-session",
                "cwd": "/tmp", "transcript_path": "/nowhere/session.jsonl", "source": "startup"}),
    );

    let reason = phone_reason(&fixture);

    fixture.close();
    assert_eq!(
        reason,
        "This opencode has no chat — restart opencode in this pane"
    );
}

#[test]
fn a_child_whose_turn_opencode_gave_up_reports_why() {
    let children = Children::default();
    let child = ChildRef {
        pane: PANE + 1,
        child: PANE,
    };
    children.add(child);
    let conversations = Conversations::new(None, "/Users/me".into());
    let sinks = Sinks {
        workflows: WorkflowRunner::new(
            RunnerConfig {
                claude: "claude".to_owned(),
            },
            || {},
        ),
        conversations: conversations.clone(),
        children,
        hosted: Default::default(),
    };
    let (helm_end, _parent) = UnixStream::pair().unwrap();
    let waited = std::thread::spawn(move || await_child(&sinks, child, &helm_end));
    let mut plugin = FakePlugin::connect(&conversations);
    plugin.attach(SESSION);
    plugin.send(json!({"type": "history", "session": SESSION, "messages": [], "running": false}));
    let events = fixture_events();
    let ends = |event: &&Value| event["type"] == "session.execution.succeeded";

    for event in events.iter().take_while(|event| !ends(event)) {
        plugin.event(event);
    }
    plugin.event(
        &json!({"id": "evt_failed", "type": "session.execution.failed",
        "data": {"sessionID": SESSION, "error": {"type": "unknown", "message": "overloaded"}}}),
    );

    let Some(Response::Report { report }) = waited.join().unwrap() else {
        panic!("a report");
    };
    assert_eq!(report.end, TurnEnd::Failed("overloaded".to_owned()));
    assert!(report.text.is_some());
    plugin.exit();
}
