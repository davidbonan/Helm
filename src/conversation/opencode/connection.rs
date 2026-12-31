//! One opencode TUI's connection to helm (specs/conversation-agents.md §5.1):
//! helm's plugin says which session the pane shows and forwards its events, and
//! helm's commands go back on it. It lasts as long as the TUI: closed, the pane's
//! chat ends.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::agent_watch::claude_status::SessionStatus;
use crate::conversation::agent::{Agent, NoChat};
use crate::conversation::capabilities::Capabilities;
use crate::conversation::event::FeedEvent;
use crate::conversation::link::AgentLink;
use crate::conversation::message::Message;
use crate::conversation::opencode::events::{context_of, Told, Translator};
use crate::conversation::store::{Conversations, Opened};

/// The session of a pane on opencode's home screen: none yet.
const HOME: &str = "";

/// The command that stops the session's turn.
const INTERRUPT: &str = "interrupt";

/// The user's messages taken back (`/undo`) left the session for good.
const REVERTED: &str = "session.revert.committed";

/// The version of the messages helm and its plugin exchange
/// (specs/conversation-agents.md §5.1), the plugin's `PROTOCOL`.
pub const PROTOCOL: u32 = 2;

/// The plugin's first line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub pane: u64,
    pub pid: i32,
    pub cwd: PathBuf,
    pub version: String,
    /// The TUI offers the plugin API helm's plugin uses.
    pub supported: bool,
    /// The plugin's [`PROTOCOL`]; none before helm versioned it.
    #[serde(default)]
    pub protocol: u32,
}

/// What the plugin sends after its hello.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum FromPlugin {
    Attach {
        session: Option<String>,
    },
    Event {
        event: Value,
    },
    History(History),
    /// The model and effort selected in the TUI, whatever it shows, and the tokens
    /// its context can hold when the catalog tells.
    Model {
        name: String,
        effort: Option<String>,
        window: Option<u64>,
    },
    /// A dialog of the TUI opened or closed: `/models`, the session list.
    Dialog {
        open: bool,
    },
    /// A command of helm's that the TUI could not run: a reply to `wait` opencode
    /// refused, its terminal having answered first, or a Stop.
    Failed {
        op: String,
        wait: Option<u64>,
        error: String,
    },
}

#[derive(Debug, Deserialize)]
struct History {
    session: String,
    /// `None` when the TUI could not read them.
    messages: Option<Vec<Value>>,
    /// opencode is in a turn of the session.
    running: bool,
}

/// Where the pane's session stands.
enum Attached {
    Home,
    /// Its history asked for: the events meanwhile wait for it.
    Reading {
        session: String,
        held: Vec<Value>,
        /// The chat shows the session already, with messages taken back since.
        outdated: bool,
    },
    Following(Translator),
}

struct Connection<'a> {
    hello: Hello,
    conversations: &'a Conversations,
    /// What the writer sends to the plugin.
    commands: Sender<Value>,
    attached: Attached,
    /// The session the pane's conversation shows.
    shown: String,
    status: SessionStatus,
    dialog_open: bool,
}

struct PluginLink(Sender<Value>);

impl AgentLink for PluginLink {
    fn answer(&self, decision: Value) -> bool {
        self.0.send(decision).is_ok()
    }

    fn interrupt(&self, session: &str) {
        let _ = self.0.send(json!({"op": INTERRUPT, "session": session}));
    }

    /// Typed: opencode's API loses an agent switched in the TUI since its last message.
    fn send(&self, _session: &str, message: Message) -> Option<Message> {
        Some(message)
    }
}

/// Serves the plugin of a TUI whose `hello` came, reading the rest of its
/// connection until it closes.
pub fn serve(hello: Hello, lines: BufReader<UnixStream>, conversations: &Conversations) {
    if lines.get_ref().set_read_timeout(None).is_err() {
        return;
    }
    let no_chat = match (hello.supported, hello.protocol == PROTOCOL) {
        (false, _) => Some(NoChat::OpencodeOutdated),
        (true, false) => Some(NoChat::OpencodeWithoutPlugin),
        (true, true) => None,
    };
    if let Some(why) = no_chat {
        conversations.mark_no_chat(hello.pane, why);
        for _ in lines.lines().map_while(Result::ok) {}
        conversations.clear_no_chat(hello.pane);
        return;
    }
    let Ok(writer) = lines.get_ref().try_clone() else {
        return;
    };
    let (commands, to_send) = mpsc::channel();
    std::thread::spawn(move || write_commands(writer, to_send));
    let mut connection = Connection {
        hello,
        conversations,
        commands,
        attached: Attached::Home,
        shown: HOME.to_owned(),
        status: SessionStatus::default(),
        dialog_open: false,
    };
    for line in lines.lines() {
        let Ok(line) = line else {
            break;
        };
        if let Ok(message) = serde_json::from_str(&line) {
            connection.receive(message);
        }
    }
    connection.end();
}

/// Each command on its own line, until the plugin is gone or nobody holds the
/// connection any more.
fn write_commands(mut stream: UnixStream, commands: Receiver<Value>) {
    for command in commands {
        if writeln!(stream, "{command}").is_err() {
            break;
        }
    }
}

impl Connection<'_> {
    fn receive(&mut self, message: FromPlugin) {
        match message {
            FromPlugin::Attach { session: None } => {
                self.attached = Attached::Home;
                self.status.context = None;
                self.open(self.empty_session(HOME), false);
            }
            FromPlugin::Attach {
                session: Some(session),
            } => self.read_session(session, false),
            FromPlugin::History(history) => self.follow(&history),
            FromPlugin::Model {
                name,
                effort,
                window,
            } => {
                self.status.model = Some(name);
                self.status.effort = effort;
                self.status.compact_window = window;
                self.tell_status();
            }
            FromPlugin::Dialog { open } => {
                self.dialog_open = open;
                self.tell_dialog();
            }
            FromPlugin::Failed {
                wait: Some(wait), ..
            } => self.conversations.refuse_late(self.hello.pane, wait),
            FromPlugin::Failed { op, error, .. } if op == INTERRUPT => {
                let said = Agent::Opencode.did_not_stop(&error);
                self.tell(vec![Told::Feed(FeedEvent::CommandFailed { said })]);
            }
            FromPlugin::Failed { .. } => {}
            FromPlugin::Event { event }
                if event["type"] == REVERTED && event["data"]["sessionID"] == *self.shown =>
            {
                self.read_session(self.shown.clone(), true);
            }
            FromPlugin::Event { event } => match &mut self.attached {
                Attached::Reading { held, .. } => held.push(event),
                Attached::Following(translator) => {
                    let told = translator.event(&event);
                    self.tell(told);
                }
                Attached::Home => {}
            },
        }
    }

    fn read_session(&mut self, session: String, outdated: bool) {
        let command = json!({ "op": "history", "session": session });
        let _ = self.commands.send(command);
        self.attached = Attached::Reading {
            session,
            held: Vec::new(),
            outdated,
        };
    }

    /// The history of the session being attached, if the TUI read it: the pane's
    /// conversation from now on, the events that came meanwhile after it.
    fn follow(&mut self, history: &History) {
        let (held, outdated) = match &mut self.attached {
            Attached::Reading {
                session: reading,
                held,
                outdated,
            } if *reading == history.session => (std::mem::take(held), *outdated),
            _ => return,
        };
        let mut translator = Translator::new(&history.session);
        self.status.context = history.messages.as_deref().and_then(context_of);
        let opened = Opened {
            history: history
                .messages
                .as_ref()
                .map(|messages| translator.history(messages)),
            running: history.running,
            ..self.empty_session(&history.session)
        };
        self.open(opened, outdated);
        let told = held
            .iter()
            .flat_map(|event| translator.event(event))
            .collect();
        self.attached = Attached::Following(translator);
        self.tell(told);
    }

    fn empty_session(&self, session: &str) -> Opened {
        Opened {
            agent: Agent::Opencode,
            capabilities: Capabilities::OPENCODE,
            session_id: session.to_owned(),
            cwd: self.hello.cwd.clone(),
            history: Some(Vec::new()),
            running: false,
            link: Arc::new(PluginLink(self.commands.clone())),
        }
    }

    /// `outdated`: the chat shows the session already, to start over.
    fn open(&mut self, opened: Opened, outdated: bool) {
        self.shown.clone_from(&opened.session_id);
        if outdated {
            self.conversations.reopen_session(self.hello.pane, opened);
        } else {
            self.conversations.open_session(self.hello.pane, opened);
        }
        self.tell_status();
        self.tell_dialog();
    }

    fn tell_status(&self) {
        if self.status == SessionStatus::default() {
            return;
        }
        self.conversations
            .tell_status(self.hello.pane, &self.shown, self.status.clone());
    }

    fn tell_dialog(&self) {
        self.conversations
            .tell_dialog(self.hello.pane, &self.shown, self.dialog_open);
    }

    fn tell(&mut self, told: Vec<Told>) {
        let pane = self.hello.pane;
        for told in told {
            match told {
                Told::Feed(event) => self.conversations.apply(pane, &self.shown, &event),
                Told::Asks(asked) => {
                    self.conversations.ask(pane, &self.shown, asked);
                }
                Told::Context(tokens) => {
                    self.status.context = Some(tokens);
                    self.tell_status();
                }
                Told::Answered(id) => self
                    .conversations
                    .close_wait(pane, |asker| asker.opencode_id() == Some(id.as_str())),
                Told::TurnEnded(session) => self.conversations.close_wait(pane, |asker| {
                    asker.opencode_session() == Some(session.as_str())
                }),
            }
        }
    }

    /// The TUI is gone: `/exit`, a crash, a kill.
    fn end(self) {
        self.conversations.end_session(self.hello.pane, &self.shown);
    }
}
