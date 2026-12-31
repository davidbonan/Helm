//! Business e2e: helm as a client of the Codex app-server daemon
//! (specs/conversation-agents.md §4.1–§4.3), against a fake daemon speaking
//! JSON-RPC over a WebSocket on a Unix socket.

use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::{Message, WebSocket};

use helm::child_session::children::Children;
use helm::child_session::report::{await_report, NoReport, Patience, Report};
use helm::child_session::ChildRef;
use helm::conversation::agent::Agent;
use helm::conversation::codex::client::{CodexClient, CodexPane, CodexPanes};
use helm::conversation::codex::report::ReportedThread;
use helm::conversation::command::{Aim, ChatCommand, PaneInput};
use helm::conversation::entry::Entry;
use helm::conversation::feed::TurnEnd;
use helm::conversation::message::Message as ChatMessage;
use helm::conversation::store::Conversations;
use helm::conversation::wait::Button;

const PANE: u64 = 7;
const OTHER_PANE: u64 = 8;
const THREAD: &str = "01a298ac-c973-77f2-80e8-79d5e8ab7bde";
const OTHER_THREAD: &str = "01a298b0-6fdf-78e3-a0ef-686fd0f57b9f";

struct FakeDaemon {
    listener: UnixListener,
    socket: PathBuf,
    _dir: tempfile::TempDir,
}

impl FakeDaemon {
    fn listen() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("app-server-control.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        Self {
            listener,
            socket,
            _dir: dir,
        }
    }

    /// The next client, initialized, with no thread loaded before it.
    fn accept(&self) -> Connection {
        self.accept_loaded(&[])
    }

    /// The next client, initialized, told the threads `loaded` before it.
    fn accept_loaded(&self, loaded: &[&str]) -> Connection {
        let deadline = Instant::now() + Duration::from_secs(5);
        let stream = loop {
            match self.listener.accept() {
                Ok((stream, _)) => break stream,
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(error) => panic!("no client connected: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut connection = Connection {
            ws: tungstenite::accept(stream).unwrap(),
        };
        let initialize = connection.next_message();
        assert_eq!(initialize["method"], "initialize");
        assert_eq!(
            initialize["params"]["capabilities"]["experimentalApi"],
            true
        );
        connection.answer(&initialize, json!({"userAgent": "codex-tui/0.179.0"}));
        assert_eq!(connection.next_message(), json!({"method": "initialized"}));
        let list = connection.next_message();
        assert_eq!(list["method"], "thread/loaded/list");
        connection.answer(&list, json!({"data": loaded, "nextCursor": null}));
        connection
    }
}

struct Connection {
    ws: WebSocket<UnixStream>,
}

impl Connection {
    fn next_message(&mut self) -> Value {
        loop {
            match self.ws.read().expect("a message from helm") {
                Message::Text(text) => return serde_json::from_str(text.as_str()).unwrap(),
                Message::Close(_) => panic!("helm closed the connection"),
                _ => {}
            }
        }
    }

    fn answer(&mut self, request: &Value, result: Value) {
        let answer = json!({"id": request["id"], "result": result});
        self.ws.send(Message::text(answer.to_string())).unwrap();
    }

    /// helm's next request, which must be `method` on `thread`.
    fn expect(&mut self, method: &str, thread: &str) -> Value {
        let request = self.next_message();
        assert_eq!(request["method"], method, "{request}");
        assert_eq!(request["params"]["threadId"], thread, "{request}");
        self.answer(&request, json!({}));
        request
    }

    /// helm's next request, which must be `method` on `thread`, refused.
    fn refuse(&mut self, method: &str, thread: &str) {
        let request = self.next_message();
        assert_eq!(request["method"], method, "{request}");
        assert_eq!(request["params"]["threadId"], thread, "{request}");
        let error =
            json!({"code": -32600, "message": format!("no rollout found for thread id {thread}")});
        let refusal = json!({"id": request["id"], "error": error});
        self.ws.send(Message::text(refusal.to_string())).unwrap();
    }

    fn expect_followed(&mut self, thread: &str) {
        let resumed = self.expect("thread/resume", thread);
        assert_eq!(resumed["params"]["excludeTurns"], true);
        let read = self.expect("thread/read", thread);
        assert_eq!(read["params"]["includeTurns"], true);
    }

    /// What helm sends within `quiet`, if anything.
    fn sent_within(&mut self, quiet: Duration) -> Option<Value> {
        self.ws.get_ref().set_read_timeout(Some(quiet)).unwrap();
        let sent = loop {
            match self.ws.read() {
                Ok(Message::Text(text)) => break serde_json::from_str(text.as_str()).ok(),
                Ok(_) => {}
                Err(_) => break None,
            }
        };
        self.ws
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        sent
    }

    fn closed_by_helm(&mut self) -> bool {
        loop {
            match self.ws.read() {
                Ok(Message::Close(_)) | Err(_) => return true,
                Ok(Message::Text(text)) => panic!("helm sent {text}"),
                Ok(_) => {}
            }
        }
    }
}

struct Followed {
    _client: CodexClient,
    shown: Arc<Mutex<CodexPanes>>,
    conversations: Conversations,
}

fn client(daemon: &FakeDaemon, bindings: &[(u64, &str)]) -> Followed {
    following(daemon, bound(bindings))
}

fn following(daemon: &FakeDaemon, panes: CodexPanes) -> Followed {
    let shown = Arc::new(Mutex::new(panes));
    let read = Arc::clone(&shown);
    let conversations = Conversations::new(None, "/Users/me".into());
    let client = CodexClient::spawn(daemon.socket.clone(), conversations.clone(), move || {
        read.lock().unwrap().clone()
    });
    Followed {
        _client: client,
        shown,
        conversations,
    }
}

/// Panes running a Codex that reports `thread`.
fn bound(bindings: &[(u64, &str)]) -> CodexPanes {
    bindings
        .iter()
        .map(|(pane, thread)| {
            let codex = CodexPane {
                processes: Vec::new(),
                started: None,
                reported: Some(ReportedThread {
                    thread_id: (*thread).to_owned(),
                    pid: 1,
                    in_process: false,
                    cwd: None,
                }),
                launched_in_process: false,
                rollouts: Vec::new(),
            };
            (*pane, codex)
        })
        .collect()
}

#[test]
fn a_pane_s_thread_is_resumed_then_read_on_an_initialized_connection() {
    let daemon = FakeDaemon::listen();
    let _followed = client(&daemon, &[(PANE, THREAD)]);

    let mut connection = daemon.accept();

    connection.expect_followed(THREAD);
}

#[test]
fn a_thread_no_pane_shows_any_more_is_unsubscribed() {
    let daemon = FakeDaemon::listen();
    let followed = client(&daemon, &[(PANE, THREAD), (OTHER_PANE, OTHER_THREAD)]);
    let mut connection = daemon.accept();
    let mut resumed = Vec::new();
    for _ in 0..4 {
        let request = connection.next_message();
        connection.answer(&request, json!({}));
        if request["method"] == "thread/resume" {
            resumed.push(request["params"]["threadId"].as_str().unwrap().to_owned());
        }
    }
    resumed.sort();

    *followed.shown.lock().unwrap() = bound(&[(PANE, THREAD)]);

    connection.expect("thread/unsubscribe", OTHER_THREAD);
    assert_eq!(resumed, [THREAD, OTHER_THREAD]);
}

#[test]
fn a_thread_another_pane_still_shows_stays_subscribed() {
    let daemon = FakeDaemon::listen();
    let followed = client(&daemon, &[(PANE, THREAD), (OTHER_PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.expect_followed(THREAD);
    connection.expect_followed(THREAD);

    *followed.shown.lock().unwrap() = bound(&[(PANE, THREAD)]);

    assert_eq!(connection.sent_within(Duration::from_millis(500)), None);
}

#[test]
fn the_connection_closes_once_no_pane_runs_codex() {
    let daemon = FakeDaemon::listen();
    let followed = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.expect_followed(THREAD);

    followed.shown.lock().unwrap().clear();

    assert!(connection.closed_by_helm());
}

#[test]
fn a_restarted_daemon_is_reconnected_to_and_its_threads_followed_again() {
    let daemon = FakeDaemon::listen();
    let _followed = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.expect_followed(THREAD);

    drop(connection);
    let mut reconnected = daemon.accept();

    reconnected.expect_followed(THREAD);
}

#[test]
fn a_chat_whose_daemon_dropped_says_so_until_its_thread_is_read_again() {
    let daemon = FakeDaemon::listen();
    let followed = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.expect("thread/resume", THREAD);
    let read = connection.next_message();
    connection.answer(&read, json!({"thread": thread()}));
    let conversations = &followed.conversations;
    let reconnecting = || {
        conversations
            .read(PANE, |c| c.reconnecting)
            .unwrap_or_default()
    };
    assert!(eventually(|| conversations.read(PANE, |_| ()).is_some()));

    drop(connection);
    let mut reconnected = daemon.accept();
    assert!(eventually(reconnecting), "said while the daemon is away");
    reconnected.expect("thread/resume", THREAD);
    let read = reconnected.next_message();
    reconnected.answer(&read, json!({"thread": thread()}));

    assert!(
        eventually(|| !reconnecting()),
        "read again, the chat is back"
    );
}

fn thread() -> Value {
    serde_json::from_str(include_str!("../fixtures/conversation/codex/thread.json")).unwrap()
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

fn user_texts(conversations: &Conversations) -> Vec<String> {
    conversations
        .read(PANE, |conversation| {
            conversation
                .feed
                .entries()
                .iter()
                .filter_map(|entry| match entry {
                    Entry::User { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

impl Connection {
    fn notify(&mut self, method: &str, params: Value) {
        let notification = json!({"method": method, "params": params});
        self.ws
            .send(Message::text(notification.to_string()))
            .unwrap();
    }
}

#[test]
fn a_thread_s_history_then_what_came_meanwhile_fill_its_pane_s_chat() {
    let daemon = FakeDaemon::listen();
    let followed = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.expect("thread/resume", THREAD);
    let read = connection.next_message();

    connection.notify(
        "item/started",
        json!({"threadId": THREAD, "item": {"type": "userMessage", "id": "u-new",
               "content": [{"type": "text", "text": "One more thing"}]}}),
    );
    connection.answer(&read, json!({"thread": thread()}));

    let conversations = &followed.conversations;
    assert!(eventually(|| user_texts(conversations).len() == 9));
    let texts = user_texts(conversations);
    assert_eq!(texts.last().unwrap(), "One more thing");
    assert!(texts[0].starts_with("First write one short sentence."));
    let (agent, session) = conversations
        .read(PANE, |c| (c.agent, c.session_id.clone()))
        .unwrap();
    assert_eq!((agent, session.as_str()), (Agent::Codex, THREAD));
}

#[test]
fn a_thread_s_model_shows_from_its_resume_then_follows_its_settings() {
    let daemon = FakeDaemon::listen();
    let followed = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    let resume = connection.next_message();
    connection.answer(
        &resume,
        json!({"model": "gpt-6-luna", "reasoningEffort": "medium"}),
    );
    let read = connection.next_message();
    connection.answer(&read, json!({"thread": thread()}));
    let runs = |model: &str, effort: &str| {
        let status = followed.conversations.read(PANE, |c| c.told_status.clone());
        status.flatten().is_some_and(|status| {
            status.model.as_deref() == Some(model) && status.effort.as_deref() == Some(effort)
        })
    };
    assert!(eventually(|| runs("gpt-6-luna", "medium")));

    connection.notify(
        "thread/settings/updated",
        json!({"threadId": THREAD, "threadSettings": {"model": "gpt-6.3-astra", "effort": "high"}}),
    );

    assert!(eventually(|| runs("gpt-6.3-astra", "high")));
}

#[test]
fn the_context_a_thread_holds_shows_beside_its_model() {
    let daemon = FakeDaemon::listen();
    let followed = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    let resume = connection.next_message();
    connection.answer(&resume, json!({"model": "gpt-6-luna"}));
    let read = connection.next_message();
    connection.answer(&read, json!({"thread": thread()}));

    connection.notify(
        "thread/tokenUsage/updated",
        json!({"threadId": THREAD, "tokenUsage": {"total": {"totalTokens": 900_000},
               "last": {"totalTokens": 64_600}, "modelContextWindow": 258_400}}),
    );

    assert!(eventually(|| {
        let status = followed.conversations.read(PANE, |c| c.told_status.clone());
        status.flatten().is_some_and(|status| {
            status.model.as_deref() == Some("gpt-6-luna") && status.context_percent() == Some(25)
        })
    }));
}

#[test]
fn a_prompt_taken_back_leaves_the_chat() {
    let daemon = FakeDaemon::listen();
    let (followed, mut connection) = followed_and_read(&daemon);
    let conversations = &followed.conversations;
    let before = user_texts(conversations);
    let mut kept = thread();
    kept["turns"].as_array_mut().unwrap().truncate(1);

    connection.notify("thread/reverted", json!({"threadId": THREAD}));
    let read = connection.next_message();
    assert_eq!(read["method"], "thread/read");
    connection.answer(&read, json!({"thread": kept}));

    assert!(eventually(|| user_texts(conversations) == before[..1]));
}

#[test]
fn a_thread_read_in_the_middle_of_a_turn_is_working() {
    let daemon = FakeDaemon::listen();
    let followed = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.expect("thread/resume", THREAD);
    let read = connection.next_message();
    let mut thread = thread();
    let turns = thread["turns"].as_array_mut().unwrap();
    turns.last_mut().unwrap()["status"] = json!("inProgress");

    connection.answer(&read, json!({"thread": thread}));

    assert!(eventually(|| followed
        .conversations
        .read(PANE, |c| c.feed.is_working())
        == Some(true)));
}

#[test]
fn a_pane_that_stops_showing_its_thread_ends_its_chat() {
    let daemon = FakeDaemon::listen();
    let followed = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.expect("thread/resume", THREAD);
    let read = connection.next_message();
    connection.answer(&read, json!({"thread": thread()}));
    let conversations = &followed.conversations;
    assert!(eventually(|| conversations.read(PANE, |_| ()).is_some()));

    followed.shown.lock().unwrap().clear();

    assert!(eventually(|| conversations
        .read(PANE, |c| c.ended)
        .unwrap()));
}

fn approval() -> Value {
    json!({"id": 0, "method": "item/commandExecution/requestApproval",
           "params": {"threadId": THREAD, "itemId": "exec-9", "reason": "May I?",
                      "command": "/bin/zsh -lc 'touch x'",
                      "commandActions": [{"type": "unknown", "command": "touch x"}],
                      "availableDecisions": ["accept", "cancel"]}})
}

/// A pane's thread followed and read, its connection on the fake daemon.
fn followed_and_read(daemon: &FakeDaemon) -> (Followed, Connection) {
    let followed = client(daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.expect("thread/resume", THREAD);
    let read = connection.next_message();
    connection.answer(&read, json!({"thread": thread()}));
    let conversations = &followed.conversations;
    assert!(eventually(|| conversations.read(PANE, |_| ()).is_some()));
    (followed, connection)
}

fn waiting(conversations: &Conversations) -> Option<u64> {
    conversations
        .read(PANE, |c| c.wait().map(|wait| wait.request))
        .flatten()
}

impl Connection {
    fn ask(&mut self, request: &Value) {
        self.ws.send(Message::text(request.to_string())).unwrap();
    }
}

#[test]
fn an_approval_answered_in_the_chat_reaches_the_daemon() {
    let daemon = FakeDaemon::listen();
    let (followed, mut connection) = followed_and_read(&daemon);
    let conversations = &followed.conversations;

    connection.ask(&approval());
    assert!(eventually(|| waiting(conversations).is_some()));
    let request = waiting(conversations).unwrap();
    conversations
        .answer(PANE, request, Button::Allow, None, None)
        .unwrap();

    assert_eq!(
        connection.next_message(),
        json!({"id": 0, "result": {"decision": "accept"}})
    );
}

#[test]
fn an_mcp_call_allowed_for_the_session_reaches_the_daemon() {
    let daemon = FakeDaemon::listen();
    let (followed, mut connection) = followed_and_read(&daemon);
    let conversations = &followed.conversations;

    connection.ask(
        &json!({"id": 3, "method": "mcpServer/elicitation/request", "params": {
        "threadId": THREAD, "serverName": "echo", "mode": "form",
        "_meta": {"codex_approval_kind": "mcp_tool_call", "persist": ["session", "always"],
                  "tool_name": "save_note", "tool_params": {"text": "hello"}},
        "message": "Allow the echo MCP server to run tool \"save_note\"?",
        "requestedSchema": {"type": "object", "properties": {}}}}),
    );
    assert!(eventually(|| waiting(conversations).is_some()));
    let request = waiting(conversations).unwrap();
    conversations
        .answer(PANE, request, Button::AlwaysAllow, None, None)
        .unwrap();

    assert_eq!(
        connection.next_message(),
        json!({"id": 3, "result": {"action": "accept", "content": {},
                                   "_meta": {"persist": "session"}}})
    );
}

/// The chat's `command`, given in the pane's thread.
fn command(conversations: &Conversations, command: ChatCommand) -> PaneInput {
    conversations
        .command(PANE, Aim::Session(THREAD), command)
        .unwrap()
}

fn failures(conversations: &Conversations) -> Vec<String> {
    let entries = conversations.read(PANE, |c| c.feed.entries().to_vec());
    entries
        .into_iter()
        .flatten()
        .filter_map(|entry| match entry {
            Entry::CommandFailed(said) => Some(said),
            _ => None,
        })
        .collect()
}

#[test]
fn a_message_is_sent_as_a_turn_with_its_images_and_no_setting() {
    let daemon = FakeDaemon::listen();
    let (followed, mut connection) = followed_and_read(&daemon);
    let message = ChatMessage {
        text: "See [Image #1]".to_owned(),
        images: vec!["/tmp/shot.png".into()],
    };

    let typed = command(&followed.conversations, ChatCommand::Send(message));

    assert_eq!(typed, PaneInput::Nothing);
    let sent = connection.next_message();
    assert_eq!(sent["method"], "turn/start");
    assert_eq!(
        sent["params"],
        json!({"threadId": THREAD, "input": [
            {"type": "localImage", "path": "/tmp/shot.png"},
            {"type": "text", "text": "See [Image #1]"},
        ]})
    );
}

#[test]
fn a_command_of_the_tui_is_typed() {
    let daemon = FakeDaemon::listen();
    let (followed, _connection) = followed_and_read(&daemon);

    for line in ["/compact", "!git status"] {
        let message = ChatMessage::from(line.to_owned());
        let typed = command(&followed.conversations, ChatCommand::Send(message.clone()));
        assert_eq!(typed, PaneInput::Message(message));
    }
}

#[test]
fn a_message_codex_refuses_stays_in_the_chat_with_why() {
    let daemon = FakeDaemon::listen();
    let (followed, mut connection) = followed_and_read(&daemon);
    let conversations = &followed.conversations;
    command(
        conversations,
        ChatCommand::Send(ChatMessage::from("Go on".to_owned())),
    );
    let sent = connection.next_message();

    connection.ask(&json!({"id": sent["id"], "error": {"code": -32600, "message": "draining"}}));

    assert!(eventually(
        || failures(conversations) == ["Codex did not take this message: draining"]
    ));
    assert_eq!(user_texts(conversations).last().unwrap(), "Go on");
}

#[test]
fn a_message_the_connection_lost_is_told_and_not_sent_again() {
    let daemon = FakeDaemon::listen();
    let (followed, mut connection) = followed_and_read(&daemon);
    let conversations = &followed.conversations;
    command(
        conversations,
        ChatCommand::Send(ChatMessage::from("Go on".to_owned())),
    );
    assert_eq!(connection.next_message()["method"], "turn/start");

    drop(connection);

    assert!(eventually(|| failures(conversations).len() == 1));
    let mut again = daemon.accept();
    again.expect("thread/resume", THREAD);
    assert_eq!(again.next_message()["method"], "thread/read");
}

#[test]
fn a_stop_interrupts_the_turn_that_runs_and_nothing_between_turns() {
    let daemon = FakeDaemon::listen();
    let (followed, mut connection) = followed_and_read(&daemon);
    let conversations = &followed.conversations;
    let turn =
        |status: &str| json!({"threadId": THREAD, "turn": {"id": "turn-9", "status": status}});

    command(conversations, ChatCommand::Stop);
    connection.notify("turn/started", turn("inProgress"));
    connection.notify(
        "item/started",
        json!({"threadId": THREAD, "item": {"type": "userMessage", "id": "u-9",
               "content": [{"type": "text", "text": "Run it"}]}}),
    );
    assert!(eventually(
        || user_texts(conversations).last().unwrap() == "Run it"
    ));
    command(conversations, ChatCommand::Stop);

    let interrupt = connection.next_message();
    assert_eq!(interrupt["method"], "turn/interrupt");
    assert_eq!(
        interrupt["params"],
        json!({"threadId": THREAD, "turnId": "turn-9"})
    );
    connection.notify("turn/completed", turn("interrupted"));
    assert!(eventually(|| conversations
        .read(PANE, |c| c.feed.is_working())
        == Some(false)));
}

#[test]
fn an_approval_the_tui_answered_leaves_the_chat() {
    let daemon = FakeDaemon::listen();
    let (followed, mut connection) = followed_and_read(&daemon);
    let conversations = &followed.conversations;
    connection.ask(&approval());
    assert!(eventually(|| waiting(conversations).is_some()));

    connection.notify(
        "serverRequest/resolved",
        json!({"threadId": THREAD, "requestId": 0}),
    );

    assert!(eventually(|| waiting(conversations).is_none()));
}

#[test]
fn an_approval_on_a_lost_connection_leaves_the_chat() {
    let daemon = FakeDaemon::listen();
    let (followed, mut connection) = followed_and_read(&daemon);
    let conversations = &followed.conversations;
    connection.ask(&approval());
    assert!(eventually(|| waiting(conversations).is_some()));

    drop(connection);

    assert!(eventually(|| waiting(conversations).is_none()));
}

/// A pane running a Codex that reports nothing, its TUI this process, its
/// `codex_tui` server the listener returned.
fn unreported_tui() -> (CodexPanes, std::net::TcpListener) {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let codex = CodexPane {
        processes: vec![std::process::id() as i32],
        started: None,
        reported: None,
        launched_in_process: false,
        rollouts: Vec::new(),
    };
    (CodexPanes::from([(PANE, codex)]), server)
}

fn tui_status(server: &std::net::TcpListener) -> Value {
    let port = server.local_addr().unwrap().port();
    json!({"data": [{"name": "codex_tui", "httpUrl": format!("http://127.0.0.1:{port}/mcp")}]})
}

fn tui_thread(id: &str) -> Value {
    json!({"id": id, "originator": "codex-tui", "ephemeral": false, "updatedAt": 5})
}

impl Connection {
    /// The `codex_tui` status helm asks of `thread`, answered with `status`.
    fn tell_owner(&mut self, thread: &str, status: Value) {
        let asked = self.next_message();
        assert_eq!(asked["method"], "mcpServerStatus/list", "{asked}");
        assert_eq!(asked["params"]["threadId"], thread);
        assert_eq!(asked["params"]["serverName"], "codex_tui");
        self.answer(&asked, status);
    }
}

#[test]
fn a_thread_a_pane_s_tui_starts_is_followed_without_its_report() {
    let daemon = FakeDaemon::listen();
    let (panes, server) = unreported_tui();
    let _followed = following(&daemon, panes);
    let mut connection = daemon.accept();

    connection.notify("thread/started", json!({"thread": tui_thread(THREAD)}));
    connection.tell_owner(THREAD, tui_status(&server));

    connection.expect_followed(THREAD);
}

#[test]
fn a_thread_a_pane_s_tui_loaded_before_helm_connected_is_followed() {
    let daemon = FakeDaemon::listen();
    let (panes, server) = unreported_tui();
    let _followed = following(&daemon, panes);
    let mut connection = daemon.accept_loaded(&[THREAD]);

    let described = connection.next_message();
    assert_eq!(described["method"], "thread/read");
    assert_eq!(described["params"]["includeTurns"], false);
    connection.answer(&described, json!({"thread": tui_thread(THREAD)}));
    connection.tell_owner(THREAD, tui_status(&server));

    connection.expect_followed(THREAD);
}

#[test]
fn a_thread_whose_server_nobody_in_the_pane_serves_is_not_followed() {
    let daemon = FakeDaemon::listen();
    let (panes, server) = unreported_tui();
    let _followed = following(&daemon, panes);
    let mut connection = daemon.accept();
    let exited = tui_status(&server);
    drop(server);

    connection.notify("thread/started", json!({"thread": tui_thread(THREAD)}));
    connection.tell_owner(THREAD, exited);
    connection.notify(
        "thread/started",
        json!({"thread": tui_thread(OTHER_THREAD)}),
    );

    let next = connection.next_message();
    assert_eq!(next["method"], "mcpServerStatus/list", "no resume: {next}");
    assert_eq!(next["params"]["threadId"], OTHER_THREAD);
}

#[test]
fn a_thread_the_daemon_cannot_resume_yet_is_followed_again() {
    let daemon = FakeDaemon::listen();
    let followed = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.refuse("thread/resume", THREAD);
    connection.expect("thread/read", THREAD);

    connection.expect_followed(THREAD);
    connection.notify(
        "item/started",
        json!({"threadId": THREAD, "turnId": "t1",
        "item": {"type": "userMessage", "id": "u1", "content": [{"type": "text", "text": "hi"}]}}),
    );

    assert!(eventually(|| user_texts(&followed.conversations) == ["hi"]));
}

#[test]
fn a_thread_whose_server_was_not_added_yet_is_found_again() {
    let daemon = FakeDaemon::listen();
    let (panes, server) = unreported_tui();
    let _followed = following(&daemon, panes);
    let mut connection = daemon.accept();

    connection.notify("thread/started", json!({"thread": tui_thread(THREAD)}));
    connection.tell_owner(THREAD, json!({"data": []}));
    let list = connection.next_message();
    assert_eq!(list["method"], "thread/loaded/list", "{list}");
    connection.answer(&list, json!({"data": [THREAD], "nextCursor": null}));
    let described = connection.next_message();
    connection.answer(&described, json!({"thread": tui_thread(THREAD)}));
    connection.tell_owner(THREAD, tui_status(&server));

    connection.expect_followed(THREAD);
}

#[test]
fn a_pane_whose_codex_runs_its_thread_itself_is_not_looked_for() {
    let daemon = FakeDaemon::listen();
    let codex = CodexPane {
        processes: vec![std::process::id() as i32],
        started: None,
        reported: None,
        launched_in_process: true,
        rollouts: Vec::new(),
    };
    let _followed = following(&daemon, CodexPanes::from([(PANE, codex)]));
    let mut connection = daemon.accept();

    assert_eq!(connection.sent_within(Duration::from_secs(4)), None);
}

#[test]
fn a_pane_that_binds_to_nothing_is_looked_for_less_and_less_often() {
    let daemon = FakeDaemon::listen();
    let (panes, _server) = unreported_tui();
    let _followed = following(&daemon, panes);
    let mut connection = daemon.accept();
    let again = connection.next_message();
    assert_eq!(again["method"], "thread/loaded/list", "{again}");
    connection.answer(&again, json!({"data": [], "nextCursor": null}));

    assert_eq!(connection.sent_within(Duration::from_secs(5)), None);
}

#[test]
fn a_history_answered_once_its_pane_moved_on_stays_out_of_its_chat() {
    let daemon = FakeDaemon::listen();
    let followed = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.expect("thread/resume", THREAD);
    let late = connection.next_message();
    *followed.shown.lock().unwrap() = bound(&[(PANE, OTHER_THREAD)]);
    connection.expect("thread/unsubscribe", THREAD);
    connection.expect("thread/resume", OTHER_THREAD);
    let read = connection.next_message();

    connection.answer(&late, json!({"thread": thread()}));
    connection.answer(&read, json!({"thread": {"id": OTHER_THREAD, "turns": []}}));

    let conversations = &followed.conversations;
    assert!(eventually(|| conversations
        .read(PANE, |c| c.session_id == OTHER_THREAD)
        .unwrap_or(false)));
    assert_eq!(user_texts(conversations), Vec::<String>::new());
}

#[test]
fn a_thread_the_daemon_cannot_read_is_asked_for_less_and_less_often() {
    let daemon = FakeDaemon::listen();
    let _followed = client(&daemon, &[(PANE, THREAD)]);
    let mut connection = daemon.accept();
    connection.refuse("thread/resume", THREAD);
    connection.refuse("thread/read", THREAD);
    assert_eq!(connection.sent_within(Duration::from_millis(1500)), None);

    connection.refuse("thread/resume", THREAD);
    connection.refuse("thread/read", THREAD);

    assert_eq!(connection.sent_within(Duration::from_secs(3)), None);
}

const CHILD: ChildRef = ChildRef {
    pane: OTHER_PANE,
    child: PANE,
};

/// A child's report, waited for in the background.
fn waited(
    children: &Children,
    conversations: &Conversations,
) -> JoinHandle<Result<Report, NoReport>> {
    let (children, conversations) = (children.clone(), conversations.clone());
    std::thread::spawn(move || {
        await_report(
            CHILD,
            (&children, &conversations),
            &Patience::default(),
            || false,
        )
    })
}

/// A turn of the thread, as the daemon tells it.
fn turn(connection: &mut Connection, id: &str, (prompt, answer): (&str, &str), end: Value) {
    let item = |item: Value| json!({"threadId": THREAD, "item": item});
    let user = json!({"type": "userMessage", "id": format!("u-{id}"),
                      "content": [{"type": "text", "text": prompt}]});
    let said = json!({"type": "agentMessage", "id": format!("a-{id}"), "text": answer});
    connection.notify("item/started", item(user));
    connection.notify("item/completed", item(said));
    connection.notify("turn/completed", json!({"threadId": THREAD, "turn": end}));
}

#[test]
fn a_child_reports_each_of_its_turns_to_its_parent() {
    let daemon = FakeDaemon::listen();
    let children = Children::default();
    children.add(CHILD);
    let followed = client(&daemon, &[(PANE, THREAD)]);
    let conversations = &followed.conversations;
    let mut connection = daemon.accept();
    connection.expect("thread/resume", THREAD);
    let read = connection.next_message();
    connection.answer(
        &read,
        json!({"thread": {"id": THREAD, "cwd": "/repo", "turns": []}}),
    );

    let task = waited(&children, conversations);
    let done = json!({"id": "t-1", "status": "completed"});
    turn(&mut connection, "1", ("Run the tests", "All green."), done);
    let first = task.join().unwrap().unwrap();
    assert_eq!(first.end, TurnEnd::Completed);
    assert_eq!(first.text.as_deref(), Some("All green."));

    children.expect_prompts(PANE, 2);
    let follow_up = waited(&children, conversations);
    let failed = json!({"id": "t-2", "status": "failed", "error": {"message": "usage limit"}});
    turn(&mut connection, "2", ("Now lint", "Linting."), failed);
    let second = follow_up.join().unwrap().unwrap();
    assert_eq!(second.end, TurnEnd::Failed("usage limit".to_owned()));
    assert_eq!(second.text.as_deref(), Some("Linting."));
}
