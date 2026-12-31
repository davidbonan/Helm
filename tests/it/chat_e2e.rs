//! Business E2E for the phone's chat (specs/conversation.md §11): the phone server
//! on the loopback, a fake `claude` logging what it is typed, and its session's
//! hooks delivered as the control socket delivers them — a permission request
//! held on a socket of its own until the phone, the terminal or its end decides.

use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

use helm::conversation::store::Conversations;
use helm::ipc::server::{deliver_hook, Sinks};
use helm::ipc::Response;
use helm::workflow::runner::{RunnerConfig, WorkflowRunner};
use portable_pty::CommandBuilder;
use serde_json::{json, Value};
use tungstenite::{Message, WebSocket};

use crate::agent_watch_e2e::{compile_agent, wait_until};
use crate::remote_e2e::{body_of, columns, wait_for, wait_for_each, wait_for_within, Fixture};

/// Raw mode; every byte read is appended to `argv[1]`, Ctrl+D quits it.
const LOGGING_AGENT: &str = r#"#include <fcntl.h>
#include <string.h>
#include <termios.h>
#include <unistd.h>
int main(int argc, char **argv) {
  struct termios raw;
  tcgetattr(0, &raw);
  cfmakeraw(&raw);
  tcsetattr(0, TCSANOW, &raw);
  char b[64];
  ssize_t n;
  while ((n = read(0, b, sizeof b)) > 0) {
    int log = open(argv[1], O_WRONLY | O_CREAT | O_APPEND, 0644);
    write(log, b, n);
    close(log);
    if (memchr(b, 4, n)) return 0;
  }
  return 0;
}
"#;

const INPUT_LOG: &str = "input.log";
const CTRL_D: &[u8] = b"\x04";
const SESSION: &str = "4f1c2b9e-0000-4000-8000-000000000001";
const CLAUDE_CONFIG: &str = ".claude-perso";

fn send(ws: &mut WebSocket<crate::remote_e2e::TlsStream>, message: Value) {
    ws.send(Message::text(message.to_string())).unwrap();
}

struct ChatFixture {
    fixture: Fixture,
    sinks: std::sync::Arc<Sinks>,
    cookie: String,
}

/// A permission request's hook, waiting on its socket.
struct WaitingHook {
    client: UnixStream,
    answer: JoinHandle<Response>,
}

impl WaitingHook {
    fn decision(self) -> Option<Value> {
        let answer = self.answer.join().unwrap();
        drop(self.client);
        match answer {
            Response::Decision { output } => output,
            other => panic!("a permission request is decided: {other:?}"),
        }
    }
}

impl ChatFixture {
    fn new() -> Self {
        let fixture = Fixture::with_agent_command(|dir| {
            let mut cmd = CommandBuilder::new(compile_agent(dir, "claude", LOGGING_AGENT));
            cmd.arg(dir.join(INPUT_LOG));
            cmd.env("CLAUDE_CONFIG_DIR", dir.join(CLAUDE_CONFIG));
            cmd
        });
        assert!(wait_until(|| !fixture.registry.agents().is_empty()));
        let conversations = Conversations::new(None, PathBuf::from("/Users/me"));
        fixture.registry.attach_conversations(conversations.clone());
        let workflows = WorkflowRunner::new(
            RunnerConfig {
                claude: "claude".to_owned(),
            },
            || {},
        );
        let cookie = fixture.pair();
        Self {
            fixture,
            sinks: std::sync::Arc::new(Sinks {
                workflows,
                children: Default::default(),
                conversations,
                hosted: Default::default(),
            }),
            cookie,
        }
    }

    fn id(&self) -> u64 {
        self.fixture.agent.uid().get()
    }

    fn input(&self, event: &str, fields: Value) -> Value {
        let mut input = json!({
            "hook_event_name": event,
            "session_id": SESSION,
            "cwd": self.fixture.worktree(),
            "transcript_path": self.transcript(),
        });
        input
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        input
    }

    /// A hook of the fake's session, delivered as `helm hook` would.
    fn hook(&self, event: &str, fields: Value) {
        let input = self.input(event, fields);
        let (server, _client) = UnixStream::pair().unwrap();
        let answered = deliver_hook(&self.sinks, (Some(self.id()), None), &input, &server);
        assert_eq!(answered, Response::Accepted, "{event} does not wait");
    }

    fn permission_request(&self, fields: Value) -> WaitingHook {
        let input = self.input("PermissionRequest", fields);
        let (server, client) = UnixStream::pair().unwrap();
        let sinks = std::sync::Arc::clone(&self.sinks);
        let pane = self.id();
        let answer =
            std::thread::spawn(move || deliver_hook(&sinks, (Some(pane), None), &input, &server));
        WaitingHook { client, answer }
    }

    fn started(self) -> Self {
        self.hook("SessionStart", json!({"source": "startup"}));
        self
    }

    /// Claude Code quits as on `/exit`: its last hook, then the pane is left without it.
    fn exit_claude(&self) {
        self.hook("SessionEnd", json!({"reason": "prompt_input_exit"}));
        self.fixture.agent.input(CTRL_D).unwrap();
        assert!(wait_until(|| self.fixture.registry.agents().is_empty()));
    }

    fn follow(&self) -> WebSocket<crate::remote_e2e::TlsStream> {
        let mut ws = self.fixture.connect(&self.cookie);
        send(&mut ws, json!({"type": "chat", "id": self.id()}));
        ws
    }

    fn transcript(&self) -> PathBuf {
        self.config_file(&format!("projects/p/{SESSION}.jsonl"))
    }

    /// A file of the fake's Claude config dir, its folders made.
    fn config_file(&self, path: &str) -> PathBuf {
        let file = self.fixture.dir.path().join(CLAUDE_CONFIG).join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        file
    }

    fn typed(&self) -> String {
        std::fs::read_to_string(self.fixture.dir.path().join(INPUT_LOG)).unwrap_or_default()
    }

    fn close(self) {
        self.fixture.close();
    }
}

fn bash_call(chat: &ChatFixture) {
    chat.hook(
        "PreToolUse",
        json!({"tool_name": "Bash", "tool_use_id": "toolu_1",
               "tool_input": {"command": "echo hi > out.txt", "description": "Write hi"}}),
    );
}

fn bash_request() -> Value {
    json!({"tool_name": "Bash", "tool_input": {"command": "echo hi > out.txt"},
           "permission_suggestions": []})
}

#[test]
fn following_a_chat_sends_its_meta_and_entries_then_the_new_ones() {
    let chat = ChatFixture::new().started();
    chat.hook("UserPromptSubmit", json!({"prompt": "Say hi"}));
    chat.hook(
        "MessageDisplay",
        json!({"message_id": "m1", "index": 0, "final": true, "delta": "Hi!"}),
    );
    let mut ws = chat.follow();

    let [meta, first] = wait_for_each(
        &mut ws,
        [
            ("chat_meta", &|m: &Value| m["state"] == "chat"),
            ("chat_entries", &|_: &Value| true),
        ],
    );
    bash_call(&chat);
    let added = wait_for(&mut ws, "chat_entries", |_| true);

    chat.close();
    let meta = meta.expect("the chat is available");
    assert!(meta["commands"]
        .as_array()
        .unwrap()
        .iter()
        .any(|command| command["name"] == "clear"));
    let first = first.expect("the entries so far");
    assert_eq!(first["total"], 2);
    assert_eq!(first["entries"][0]["kind"], "user");
    assert_eq!(first["entries"][1]["kind"], "assistant");
    let added = added.expect("a new hook becomes an entry");
    assert_eq!(added["entries"][0]["index"], 2);
    assert_eq!(added["entries"][0]["kind"], "tool");
}

#[test]
fn a_background_shell_reaches_the_phone_until_its_notification() {
    let chat = ChatFixture::new().started();
    chat.hook(
        "UserPromptSubmit",
        json!({"prompt": "Run the tests in the background"}),
    );
    chat.hook(
        "PreToolUse",
        json!({"tool_name": "Bash", "tool_use_id": "toolu_1",
               "tool_input": {"command": "cargo test", "description": "Run the tests",
                              "run_in_background": true}}),
    );
    chat.hook(
        "PostToolUse",
        json!({"tool_name": "Bash", "tool_use_id": "toolu_1",
               "tool_response": {"stdout": "", "backgroundTaskId": "b1"}}),
    );
    chat.hook(
        "Stop",
        json!({"background_tasks": [{"id": "b1", "type": "shell", "status": "running",
                                     "description": "Run the tests"}],
               "session_crons": []}),
    );
    let mut ws = chat.follow();

    let running = wait_for(&mut ws, "chat_background", |m| m["tasks"] != json!([]));
    chat.hook(
        "UserPromptSubmit",
        json!({"prompt": "<task-notification>\n<task-id>b1</task-id>\n<tool-use-id>toolu_1</tool-use-id>\n<status>completed</status>\n<summary>Background command \"Run the tests\" completed (exit code 0)</summary>\n</task-notification>"}),
    );
    let [ended, over] = wait_for_each(
        &mut ws,
        [
            ("chat_entries", &|m: &Value| m["total"] == 3),
            ("chat_background", &|m: &Value| m["tasks"] == json!([])),
        ],
    );

    chat.close();
    let running = running.expect("the phone lists the shell");
    assert_eq!(running["headline"], "1 running in background");
    assert_eq!(running["headline_at_rest"], "Waiting on 1 background task");
    assert_eq!(
        (
            &running["tasks"][0]["label"],
            &running["tasks"][0]["description"]
        ),
        (&json!("Shell"), &json!("Run the tests"))
    );
    let ended = ended.expect("the notification is an entry");
    let row = ended["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["index"] == 2)
        .expect("the entry of the task's end");
    assert_eq!(row["kind"], "tool");
    let html = row["html"].as_str().unwrap();
    assert!(
        html.contains("<span class=tname>Background</span>") && html.contains("Run the tests"),
        "{html}"
    );
    assert_eq!(over.expect("nothing runs any more")["waiting"], Value::Null);
}

#[test]
fn a_message_queued_while_claude_works_reaches_the_phone_until_taken_back() {
    let chat = ChatFixture::new().started();
    chat.hook(
        "UserPromptSubmit",
        json!({"prompt": "Run the tests", "prompt_id": "p1"}),
    );
    chat.hook(
        "UserPromptSubmit",
        json!({"prompt": "Also lint", "prompt_id": "p1"}),
    );
    let mut ws = chat.follow();

    let queued = wait_for(&mut ws, "chat_queued", |m| m["messages"] != json!([]));
    send(&mut ws, json!({"type": "withdraw_queued", "id": chat.id()}));
    let taken_back = wait_for(&mut ws, "chat_queued", |m| m["messages"] == json!([]));
    let cleared = wait_until(|| chat.typed() == "\x1b[A\x15\x7f");
    let typed = chat.typed();

    chat.close();
    assert_eq!(
        queued.expect("the phone lists it")["messages"],
        json!(["Also lint"])
    );
    assert!(taken_back.is_some(), "the queue empties");
    assert!(cleared, "↑ then Claude Code's field cleared: {typed:?}");
}

#[test]
fn claude_codes_suggestion_reaches_the_phone_until_the_next_prompt() {
    let chat = ChatFixture::new().started();
    chat.hook("Stop", json!({}));
    let mut ws = chat.follow();

    chat.hook("PromptSuggestion", json!({"text": "run the tests"}));
    let suggested = wait_for(&mut ws, "chat_suggestion", |m| !m["text"].is_null());
    chat.hook("UserPromptSubmit", json!({"prompt": "run the tests"}));
    let cleared = wait_for(&mut ws, "chat_suggestion", |m| m["text"].is_null());

    chat.close();
    assert_eq!(
        suggested.expect("the phone gets it")["text"],
        "run the tests"
    );
    assert!(cleared.is_some(), "the next prompt takes it away");
}

#[test]
fn a_claude_launched_without_helms_hooks_is_terminal_only() {
    let chat = ChatFixture::new();
    let mut ws = chat.follow();

    let meta = wait_for(&mut ws, "chat_meta", |_| true);

    chat.close();
    let meta = meta.expect("the phone learns why");
    assert_eq!(
        (&meta["state"], &meta["reason"]),
        (
            &json!("terminal_only"),
            &json!("This Claude session has no chat — restart Claude in this pane")
        )
    );
}

#[test]
fn a_chat_turns_read_only_once_its_claude_exits() {
    let chat = ChatFixture::new().started();
    let mut ws = chat.follow();
    let running = wait_for(&mut ws, "chat_meta", |m| m["writable"] == true);

    chat.exit_claude();
    let exited = wait_for(&mut ws, "chat_meta", |m| m["writable"] == false);

    chat.close();
    assert_eq!(
        running.expect("the phone types while Claude runs")["product"],
        "Claude Code"
    );
    assert_eq!(
        exited.expect("the phone learns Claude left")["state"],
        "chat",
        "the feed stays"
    );
}

#[test]
fn the_chat_of_a_claude_that_exited_is_followed_again_read_only() {
    let chat = ChatFixture::new().started();
    chat.hook("UserPromptSubmit", json!({"prompt": "Say hi"}));
    chat.exit_claude();

    let mut ws = chat.follow();
    let [meta, entries] = wait_for_each(
        &mut ws,
        [
            ("chat_meta", &|_: &Value| true),
            ("chat_entries", &|_: &Value| true),
        ],
    );

    chat.close();
    let meta = meta.expect("a pane no longer listed still gives its conversation");
    assert_eq!(
        (&meta["state"], &meta["writable"]),
        (&json!("chat"), &json!(false))
    );
    assert_eq!(entries.expect("the feed as it was left")["total"], 1);
}

#[test]
fn the_screen_of_a_claude_that_exited_is_watched_again_named_and_read_only() {
    let chat = ChatFixture::new().started();
    chat.exit_claude();

    let mut ws = chat.fixture.connect(&chat.cookie);
    send(
        &mut ws,
        json!({"type": "watch", "id": chat.id(), "rows": 30, "cols": 50}),
    );
    let [pane, screen] = wait_for_each(
        &mut ws,
        [("pane", &|_: &Value| true), ("screen", &|_: &Value| true)],
    );

    chat.close();
    assert_eq!(
        pane.expect("the pane the agents list no longer names")["tab"],
        "Tab 1"
    );
    assert_eq!(screen.expect("its screen")["writable"], false);
}

fn watch(chat: &ChatFixture) -> WebSocket<crate::remote_e2e::TlsStream> {
    let mut ws = chat.fixture.connect(&chat.cookie);
    send(
        &mut ws,
        json!({"type": "watch", "id": chat.id(), "rows": 30, "cols": 50}),
    );
    wait_for(&mut ws, "screen", |_| true).expect("the pane is watched");
    ws
}

#[test]
fn a_session_starting_in_the_watched_pane_is_told_to_the_phone() {
    let chat = ChatFixture::new();
    let mut ws = watch(&chat);

    chat.hook("SessionStart", json!({"source": "startup"}));
    let started = wait_for(&mut ws, "session_started", |m| m["id"] == chat.id());

    chat.close();
    assert!(started.is_some(), "the phone may open the chat");
}

#[test]
fn a_session_already_running_when_watched_is_not_told_again() {
    let chat = ChatFixture::new().started();
    let mut ws = watch(&chat);

    let started = wait_for_within(
        &mut ws,
        Duration::from_millis(500),
        "session_started",
        |_| true,
    );

    chat.close();
    assert!(started.is_none(), "a terminal the user chose stays shown");
}

#[test]
fn a_chat_gives_the_mac_its_size_back_and_typing_does_not_claim_it() {
    let chat = ChatFixture::new().started();
    let mut ws = chat.fixture.connect(&chat.cookie);
    send(
        &mut ws,
        json!({"type": "watch", "id": chat.id(), "rows": 30, "cols": 50}),
    );
    let watched = wait_for(&mut ws, "screen", |m| m["cols"] == 50);

    send(&mut ws, json!({"type": "chat", "id": chat.id()}));
    wait_for(&mut ws, "chat_meta", |_| true);
    send(
        &mut ws,
        json!({"type": "key", "id": chat.id(), "key": "escape"}),
    );
    let typed = wait_until(|| chat.typed() == "\x1b");
    let cols = columns(&chat.fixture.agent);

    chat.close();
    assert!(watched.is_some(), "the watch claimed the phone's size");
    assert!(typed, "a key reaches the followed pane");
    assert_eq!(cols, 80, "the chat never claims the phone's size");
}

#[test]
fn a_command_only_the_terminal_shows_is_typed_then_shows_the_terminal() {
    let chat = ChatFixture::new().started();
    let mut ws = chat.follow();
    let meta = wait_for(&mut ws, "chat_meta", |_| true);

    send(
        &mut ws,
        json!({"type": "send", "id": chat.id(), "text": "/help"}),
    );
    let shown = wait_for(&mut ws, "show_terminal", |m| m["id"] == chat.id());
    let typed = wait_until(|| chat.typed().contains("/help"));

    chat.close();
    assert!(shown.is_some(), "the phone is sent to the terminal");
    assert!(typed, "the command still reaches Claude");
    let meta = meta.expect("the chat is available");
    assert!(meta["models"]
        .as_array()
        .unwrap()
        .iter()
        .any(|model| model["label"] == "Sonnet" && model["command"] == "/model sonnet"));
    assert!(meta["efforts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|effort| effort["label"] == "xhigh" && effort["command"] == "/effort xhigh"));
}

#[test]
fn a_shell_command_sent_from_the_phone_is_typed_and_joins_the_feed() {
    let chat = ChatFixture::new().started();
    let mut ws = chat.follow();
    wait_for(&mut ws, "chat_meta", |_| true);

    send(
        &mut ws,
        json!({"type": "send", "id": chat.id(), "text": "!git status"}),
    );
    let added = wait_for(&mut ws, "chat_entries", |m| {
        m["entries"][0]["kind"] == "user"
    });
    let typed = wait_until(|| chat.typed().contains("!git status"));

    chat.close();
    assert!(typed, "the command reaches Claude Code");
    let added = added.expect("no hook reports it: helm adds it");
    let html = added["entries"][0]["html"].as_str().unwrap();
    assert!(html.contains("<code>! git status\n</code>"), "{html}");
}

#[test]
fn the_phone_s_stop_reaches_claude_as_esc() {
    let chat = ChatFixture::new().started();
    let mut ws = chat.follow();
    wait_for(&mut ws, "chat_meta", |m| m["writable"] == true);

    send(&mut ws, json!({"type": "stop", "id": chat.id()}));
    let typed = wait_until(|| chat.typed().contains('\x1b'));

    chat.close();
    assert!(typed, "Claude Code gets its Esc");
}

#[test]
fn resume_alone_lists_the_folders_other_sessions_and_types_nothing() {
    let chat = ChatFixture::new().started();
    let folder = format!(
        "projects/{}",
        helm::agent_watch::claude_session::project_dir_name(&chat.fixture.worktree())
    );
    std::fs::write(
        chat.config_file(&format!("{folder}/old.jsonl")),
        "{\"type\":\"ai-title\",\"aiTitle\":\"Pager fix\",\"gitBranch\":\"main\"}\n",
    )
    .unwrap();
    let mut ws = chat.follow();
    wait_for(&mut ws, "chat_meta", |_| true);

    send(
        &mut ws,
        json!({"type": "send", "id": chat.id(), "text": "/resume"}),
    );
    let sessions = wait_for(&mut ws, "sessions", |m| m["id"] == chat.id());

    let typed = chat.typed();
    chat.close();
    assert_eq!(
        sessions.expect("the phone gets the sessions")["sessions"],
        json!([{"title": "Pager fix", "meta": "just now · main", "command": "/resume old"}])
    );
    assert!(typed.is_empty(), "nothing reaches Claude");
}

#[test]
fn a_permission_is_answered_from_the_phone_through_its_hook() {
    let chat = ChatFixture::new().started();
    bash_call(&chat);
    let hook = chat.permission_request(bash_request());
    let mut ws = chat.follow();

    let offered = wait_for(&mut ws, "chat_prompt", |m| {
        m["prompt"]["kind"] == "permission"
    })
    .expect("the request is offered");
    let prompt = &offered["prompt"];
    send(
        &mut ws,
        json!({"type": "answer", "id": chat.id(), "request": prompt["request"], "button": "allow"}),
    );
    let decision = hook.decision();
    let closed = wait_for(&mut ws, "chat_prompt", |m| m["prompt"].is_null());

    chat.close();
    let buttons: Vec<&Value> = prompt["buttons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| &b["button"])
        .collect();
    assert_eq!(buttons, ["allow", "deny", "deny_with_note"]);
    assert!(
        prompt["head_html"]
            .as_str()
            .unwrap()
            .contains("<p class=ask>Allow Bash?</p>"),
        "{prompt}"
    );
    assert_eq!(
        decision,
        Some(
            json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest",
            "decision": {"behavior": "allow"}}})
        )
    );
    assert!(closed.is_some(), "the sheet closes once answered");
}

#[test]
fn the_terminal_answering_first_closes_the_prompt_and_a_late_answer_is_refused() {
    let chat = ChatFixture::new().started();
    bash_call(&chat);
    let hook = chat.permission_request(bash_request());
    let mut ws = chat.follow();
    let offered = wait_for(&mut ws, "chat_prompt", |m| {
        m["prompt"]["kind"] == "permission"
    })
    .expect("the request is offered");

    chat.hook(
        "PostToolUse",
        json!({"tool_name": "Bash", "tool_use_id": "toolu_1", "tool_response": {}}),
    );
    let decision = hook.decision();
    let closed = wait_for(&mut ws, "chat_prompt", |m| m["prompt"].is_null());
    send(
        &mut ws,
        json!({"type": "answer", "id": chat.id(), "request": offered["prompt"]["request"], "button": "deny"}),
    );
    let refused = wait_for(&mut ws, "choose_failed", |_| true);

    chat.close();
    assert_eq!(decision, None, "Claude Code's dialog decided: no output");
    assert!(closed.is_some());
    assert!(refused.is_some(), "an answer to a request that is over");
}

#[test]
fn a_killed_hook_drops_its_wait() {
    let chat = ChatFixture::new().started();
    bash_call(&chat);
    let hook = chat.permission_request(bash_request());
    let mut ws = chat.follow();
    wait_for(&mut ws, "chat_prompt", |m| {
        m["prompt"]["kind"] == "permission"
    })
    .expect("the request is offered");

    drop(hook.client);
    let answer = hook.answer.join().unwrap();
    let closed = wait_for(&mut ws, "chat_prompt", |m| m["prompt"].is_null());

    chat.close();
    assert_eq!(answer, Response::Decision { output: None });
    assert!(
        closed.is_some(),
        "Esc in the terminal ends the phone's prompt"
    );
}

#[test]
fn questions_are_offered_with_their_options_and_submitted_with_the_answers() {
    let chat = ChatFixture::new().started();
    let questions = json!({"questions": [
        {"question": "Which color?", "header": "Color", "multiSelect": false,
         "options": [{"label": "Red", "description": "Warm"}, {"label": "Blue", "description": "Cold"}]},
        {"question": "Which pets?", "header": "Pets", "multiSelect": true,
         "options": [{"label": "Cat", "description": ""}, {"label": "Dog", "description": ""}]}
    ]});
    chat.hook(
        "PreToolUse",
        json!({"tool_name": "AskUserQuestion", "tool_use_id": "toolu_q", "tool_input": questions}),
    );
    let hook =
        chat.permission_request(json!({"tool_name": "AskUserQuestion", "tool_input": questions}));
    let mut ws = chat.follow();

    let offered = wait_for(&mut ws, "chat_prompt", |m| {
        m["prompt"]["kind"] == "questions"
    })
    .expect("the questions are offered");
    send(
        &mut ws,
        json!({"type": "answer", "id": chat.id(), "request": offered["prompt"]["request"],
               "button": "submit",
               "answers": {"Which color?": "Teal, honestly", "Which pets?": ["Cat", "Dog"]}}),
    );
    let decision = hook.decision().expect("submitted");

    chat.close();
    let wired = &offered["prompt"]["questions"];
    assert_eq!(
        wired[0]["options"][1],
        json!({"label": "Blue", "description": "Cold"})
    );
    assert_eq!(wired[1]["multi_select"], true);
    assert_eq!(
        decision["hookSpecificOutput"]["decision"]["updatedInput"]["answers"],
        json!({"Which color?": "Teal, honestly", "Which pets?": "Cat, Dog"})
    );
}

#[test]
fn an_image_sent_from_the_phone_shows_in_its_message() {
    let chat = ChatFixture::new().started();
    let headers = chat.fixture.page_headers(&chat.cookie);
    let sent = chat
        .fixture
        .upload(&chat.fixture.agent, &headers, b"PNGDATA");
    chat.hook(
        "UserPromptSubmit",
        json!({"prompt": "[Image #1] What is it?"}),
    );
    let mut ws = chat.follow();

    let entries = wait_for(&mut ws, "chat_entries", |_| true);

    chat.close();
    assert!(sent.starts_with("HTTP/1.1 200"), "{sent}");
    let html = entries.expect("the message")["entries"][0]["html"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        html.contains("class=thumb data-link=0") && html.contains("-shot-1.png'"),
        "the sent file, not a placeholder: {html}"
    );
}

#[test]
fn a_chat_link_outside_the_worktree_opens_by_a_grant() {
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().canonicalize().unwrap().join("secret.txt");
    let shot = dir.path().canonicalize().unwrap().join("shot.png");
    std::fs::write(&secret, "outside").unwrap();
    std::fs::write(&shot, "PNGDATA").unwrap();
    let text = format!("See {} and {}", secret.display(), shot.display());
    let chat = ChatFixture::new().started();
    chat.hook("UserPromptSubmit", json!({"prompt": "Where?"}));
    chat.hook(
        "MessageDisplay",
        json!({"message_id": "m1", "index": 0, "final": true, "delta": text}),
    );
    let mut ws = chat.follow();
    let entries = wait_for(&mut ws, "chat_entries", |_| true).expect("the entries");

    send(
        &mut ws,
        json!({"type": "open_chat_link", "id": chat.id(), "link": 0}),
    );
    let link = wait_for(&mut ws, "link", |_| true);
    send(
        &mut ws,
        json!({"type": "chat_thumb", "id": chat.id(), "link": 0}),
    );
    let not_an_image = wait_for_within(&mut ws, Duration::from_millis(500), "chat_thumb", |_| true);
    send(
        &mut ws,
        json!({"type": "chat_thumb", "id": chat.id(), "link": 1}),
    );
    let thumb = wait_for(&mut ws, "chat_thumb", |_| true);
    let cookie = format!("Cookie: {}\r\n", chat.cookie);
    let served = |grant: &Value| {
        let query = format!("/file?pane={}&grant={}", chat.id(), grant.as_str().unwrap());
        chat.fixture.get_with(&query, &cookie)
    };
    let link = link.expect("a link outside the worktree opens");
    let file = served(&link["grant"]);
    let thumb = thumb.expect("an image thumbnail gets its grant");
    let image = served(&thumb["grant"]);

    chat.close();
    let html = entries["entries"][1]["html"].as_str().unwrap();
    assert!(html.contains("data-link=0"), "{html}");
    assert_eq!(link["name"], "secret.txt");
    assert_eq!(link.get("path"), None, "no path outside the worktree");
    assert!(file.starts_with("HTTP/1.1 200"), "{file}");
    assert_eq!(body_of(&file), "outside");
    assert_eq!(not_an_image, None, "only images get a thumbnail grant");
    assert_eq!(thumb["link"], 1);
    assert_eq!(body_of(&image), "PNGDATA");
}

#[test]
fn the_phone_shows_the_model_and_effort_before_the_first_message() {
    let chat = ChatFixture::new();
    std::fs::write(
        chat.config_file("settings.json"),
        r#"{"effortLevel": "high"}"#,
    )
    .unwrap();
    chat.hook(
        "SessionStart",
        json!({"source": "startup", "model": "claude-opus-5-5"}),
    );

    let mut ws = chat.follow();
    let status = wait_for(&mut ws, "chat_status", |m| !m["status"].is_null());

    chat.close();
    let status = &status.expect("no transcript is needed")["status"];
    assert_eq!(status["model"], "Opus 5.5");
    assert_eq!(status["effort"], "high");
    assert_eq!(status["account"], "PERSO");
}

#[test]
fn the_phone_shows_the_status_line_of_the_session_it_follows() {
    let chat = ChatFixture::new().started();
    let pid = chat.fixture.agent.shell_pid().unwrap();
    let session = json!({"sessionId": SESSION, "cwd": chat.fixture.worktree()});
    std::fs::write(
        chat.config_file(&format!("sessions/{pid}.json")),
        session.to_string(),
    )
    .unwrap();
    std::fs::write(
        chat.config_file("settings.json"),
        r#"{"autoCompactWindow": 400000}"#,
    )
    .unwrap();
    let transcript = [
        json!({"type": "api-request", "querySource": "repl_main_thread", "params": {"output_config": {"effort": "high"}}}),
        json!({"type": "assistant", "message": {"model": "claude-opus-5-5", "usage": {"input_tokens": 2, "cache_read_input_tokens": 339_998}}}),
        json!({"type": "permission-mode", "permissionMode": "plan"}),
    ]
    .map(|entry| format!("{entry}\n"))
    .concat();
    std::fs::write(chat.transcript(), transcript).unwrap();

    let mut ws = chat.follow();
    let status = wait_for(&mut ws, "chat_status", |m| !m["status"].is_null());

    chat.close();
    assert_eq!(
        status.expect("the watcher reads the transcript")["status"],
        json!({
            "model": "Opus 5.5",
            "effort": "high",
            "context_percent": 85,
            "context_label": "340k / 400k",
            "context_high": true,
            "account": "PERSO",
            "limits": [],
        })
    );
}

#[test]
fn the_accounts_usage_limits_reach_the_phone() {
    let chat = ChatFixture::new().started();
    let mut ws = chat.follow();
    let in_2100 = 4_102_444_800_000_u64;

    chat.hook(
        "UsageLimits",
        json!({"limits": [{"window": "five_hour", "used_percent": 92, "resets_at_ms": in_2100}]}),
    );
    let status = wait_for(&mut ws, "chat_status", |m| {
        m["status"]["limits"][0]["label"] == "5h 92%"
    });

    chat.close();
    let limit = &status.expect("the phone gets them")["status"]["limits"][0];
    assert_eq!(limit["high"], true);
    assert!(limit["reset"].as_str().unwrap().starts_with("resets in "));
}
