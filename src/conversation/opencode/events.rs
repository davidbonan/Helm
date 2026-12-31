//! opencode's events and history in the feed's terms (specs/conversation-agents.md
//! §5.2, §5.3): its tools named as Claude Code's, what it waits on as a [`Asked`].

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use crate::conversation::background::{Spawned, TaskNotice};
use crate::conversation::event::{tagged, FeedEvent};
use crate::conversation::store::Asked;
use crate::conversation::wait::Asker;

/// What the parent session receives when a subagent's child session ends.
const BACKGROUND_RESULT: (&str, &str) = ("<background-result", ">");
const PERMISSION_REJECTED: &str = "permission.rejected";
const QUESTION_FORM: &str = "question";
const RUNNING: &str = "running";
const COMPLETED: &str = "completed";
/// opencode's tool that runs commands, and how the user's own (`!`) show too.
const SHELL: &str = "shell";

/// What one opencode event tells.
#[derive(Debug, PartialEq)]
pub enum Told {
    Feed(FeedEvent),
    /// A permission or a question form waits on the user.
    Asks(Asked),
    /// The permission or form of this id was answered.
    Answered(String),
    /// The tokens the session's context holds, as of its last answer.
    Context(u64),
    /// The turn of this session, the pane's or a subagent's, is over: what it still
    /// waited on goes, opencode saying nothing of it.
    TurnEnded(String),
}

/// The events of one attached session, its subagents' child sessions included.
/// Its history and its live events overlap around the attach: what was read once
/// is not read again.
pub struct Translator {
    root: String,
    /// opencode's name of each call, given before its input.
    names: HashMap<String, String>,
    /// Each call as the feed names it: a permission is about one.
    calls: HashMap<String, (String, Value)>,
    /// The next piece of each message streaming in.
    pieces: HashMap<String, u64>,
    /// Messages, texts, calls and waits read already.
    read: HashSet<String>,
}

impl Translator {
    pub fn new(root: &str) -> Self {
        Self {
            root: root.to_owned(),
            names: HashMap::new(),
            calls: HashMap::new(),
            pieces: HashMap::new(),
            read: HashSet::new(),
        }
    }

    /// The session's messages (`message.list`, oldest first) as events.
    pub fn history(&mut self, messages: &[Value]) -> Vec<FeedEvent> {
        messages
            .iter()
            .flat_map(|message| self.message(message))
            .collect()
    }

    /// An event the plugin forwarded.
    pub fn event(&mut self, event: &Value) -> Vec<Told> {
        let text = |pointer: &str| event.pointer(pointer).and_then(Value::as_str);
        let data = &event["data"];
        let kind = text("/type").unwrap_or_default();
        let session = text("/data/sessionID").or(text("/data/form/sessionID"));
        let own = session == Some(self.root.as_str());
        let feed = |events: Vec<FeedEvent>| events.into_iter().map(Told::Feed).collect();
        match (kind, own) {
            ("permission.asked", _) => self.permission(data).map(Told::Asks).into_iter().collect(),
            ("form.created", _) => self
                .form(&data["form"])
                .map(Told::Asks)
                .into_iter()
                .collect(),
            ("permission.replied", _) => answered(text("/data/requestID")),
            ("form.replied" | "form.cancelled", _) => answered(text("/data/id")),
            ("session.tool.input.started", _) => {
                if let (Some(id), Some(name)) = (text("/data/id"), text("/data/name")) {
                    self.names.insert(id.to_owned(), name.to_owned());
                }
                Vec::new()
            }
            ("session.created", false) => feed(
                session
                    .filter(|_| data.get("parentID").is_some())
                    .map(|child| FeedEvent::SubagentStart {
                        agent_id: child.to_owned(),
                    })
                    .into_iter()
                    .collect(),
            ),
            ("session.tool.called", false) => feed(self.subagent_call(session, data)),
            ("session.tool.success", _) => feed(self.tool_done(data).into_iter().collect()),
            ("session.tool.failed", _) => feed(tool_failed(data).into_iter().collect()),
            ("session.execution.started", true) => feed(vec![FeedEvent::TurnStarted]),
            (
                "session.execution.succeeded"
                | "session.execution.interrupted"
                | "session.execution.failed",
                _,
            ) => {
                let ended = session.map(|session| Told::TurnEnded(session.to_owned()));
                let outcome = match (own, kind) {
                    (true, "session.execution.succeeded") => Some(FeedEvent::Stop),
                    (true, "session.execution.failed") => Some(turn_failed(data)),
                    (true, _) => Some(FeedEvent::TurnInterrupted),
                    (false, _) => None,
                };
                ended.into_iter().chain(outcome.map(Told::Feed)).collect()
            }
            (_, false) => Vec::new(),
            ("session.inbox.enqueued", true) => feed(self.inbox(data)),
            ("session.text.delta", true) => feed(self.delta(data).into_iter().collect()),
            ("session.text.ended", true) => feed(self.text_ended(data).into_iter().collect()),
            ("session.tool.called", true) => feed(self.tool_called(data).into_iter().collect()),
            ("session.step.ended", true) => context(data).map(Told::Context).into_iter().collect(),
            ("session.shell.started", true) => {
                let shell = &data["shell"];
                feed(
                    self.shell_started(&shell["id"], shell)
                        .into_iter()
                        .collect(),
                )
            }
            ("session.shell.ended", true) => {
                let shell = &data["shell"];
                feed(shell_ended(&shell["id"], shell).into_iter().collect())
            }
            ("session.compaction.started", true) => feed(vec![FeedEvent::Compacting]),
            ("session.compaction.ended", true) => feed(vec![FeedEvent::Compacted]),
            _ => Vec::new(),
        }
    }

    fn message(&mut self, message: &Value) -> Vec<FeedEvent> {
        let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or_default();
        let id = text("id");
        match text("type") {
            "user" => self.prompt(id, text("text")).into_iter().collect(),
            "synthetic" => self
                .background_result(id, text("text"))
                .into_iter()
                .collect(),
            "assistant" => self.assistant(id, message),
            "shell" => {
                let started = self.shell_started(&message["shellID"], message);
                let ended = shell_ended(&message["shellID"], message);
                started.into_iter().chain(ended).collect()
            }
            "compaction" if text("status") == COMPLETED => vec![FeedEvent::Compacted],
            "idle" if text("outcome") == "interrupted" => vec![FeedEvent::TurnInterrupted],
            "idle" if text("outcome") == "failed" => vec![turn_failed(message)],
            "idle" => vec![FeedEvent::Stop],
            _ => Vec::new(),
        }
    }

    /// A message's texts and calls, in their order.
    fn assistant(&mut self, id: &str, message: &Value) -> Vec<FeedEvent> {
        let parts = message.get("content").and_then(Value::as_array);
        let mut ordinal = 0;
        let mut events = Vec::new();
        for part in parts.into_iter().flatten() {
            let field = |key: &str| part.get(key).and_then(Value::as_str);
            match field("type") {
                Some("text") => {
                    let key = text_key(id, ordinal);
                    ordinal += 1;
                    events.extend(self.whole_text(key, field("text").unwrap_or_default()));
                }
                Some("tool") => {
                    let (Some(call), Some(name)) = (field("id"), field("name")) else {
                        continue;
                    };
                    let state = &part["state"];
                    events.extend(self.start(call, name, &state["input"]));
                    events.extend(self.outcome(call, state));
                }
                _ => {}
            }
        }
        events
    }

    /// A finished call's outcome, as its history tells it.
    fn outcome(&mut self, call: &str, state: &Value) -> Option<FeedEvent> {
        let details = json!({ "id": call, "error": state["error"], "metadata": state["metadata"] });
        match state.get("status").and_then(Value::as_str)? {
            "completed" => self.tool_done(&details),
            "error" => tool_failed(&details),
            _ => None,
        }
    }

    fn inbox(&mut self, data: &Value) -> Vec<FeedEvent> {
        let id = data["inboxID"].as_str().unwrap_or_default();
        let text = data
            .pointer("/item/payload/text")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let event = match data.pointer("/item/type").and_then(Value::as_str) {
            Some("user") => self.prompt(id, text),
            Some("synthetic") => self.background_result(id, text),
            _ => None,
        };
        event.into_iter().collect()
    }

    fn prompt(&mut self, id: &str, text: &str) -> Option<FeedEvent> {
        self.read
            .insert(id.to_owned())
            .then(|| FeedEvent::UserPrompt {
                prompt: text.to_owned(),
                images: Vec::new(),
            })
    }

    /// `<background-result kind="subagent" sessionID=… state=… description=…>`:
    /// the end of a subagent left running in the background.
    fn background_result(&mut self, id: &str, text: &str) -> Option<FeedEvent> {
        let head = tagged(text, BACKGROUND_RESULT)?;
        let attribute = |name: &str| tagged(head, (&format!("{name}=\""), "\"")).map(str::to_owned);
        if !self.read.insert(id.to_owned()) {
            return None;
        }
        Some(FeedEvent::TaskNotice(TaskNotice {
            task_id: attribute("sessionID")?,
            grouped_with: Vec::new(),
            status: attribute("state").unwrap_or_default(),
            summary: attribute("description").unwrap_or_default(),
        }))
    }

    fn delta(&mut self, data: &Value) -> Option<FeedEvent> {
        let key = live_text_key(data)?;
        if self.read.contains(&key) {
            return None;
        }
        let index = self.pieces.entry(key.clone()).or_default();
        let event = FeedEvent::Message {
            message_id: key,
            index: *index,
            delta: data["delta"].as_str()?.to_owned(),
        };
        *index += 1;
        Some(event)
    }

    fn text_ended(&mut self, data: &Value) -> Option<FeedEvent> {
        self.whole_text(live_text_key(data)?, data["text"].as_str()?)
    }

    fn whole_text(&mut self, key: String, text: &str) -> Option<FeedEvent> {
        if text.trim().is_empty() || !self.read.insert(key.clone()) {
            return None;
        }
        Some(FeedEvent::Text {
            message_id: key,
            text: text.to_owned(),
        })
    }

    fn tool_called(&mut self, data: &Value) -> Option<FeedEvent> {
        let call = data["id"].as_str()?;
        let name = self.names.get(call)?.clone();
        self.start(call, &name, &data["input"])
    }

    fn start(&mut self, call: &str, name: &str, input: &Value) -> Option<FeedEvent> {
        if !self.read.insert(call.to_owned()) {
            return None;
        }
        let (tool_name, tool_input) = claude_tool(name, input);
        let event = FeedEvent::tool_start(call.to_owned(), &tool_name, Some(&tool_input));
        self.calls.insert(call.to_owned(), (tool_name, tool_input));
        Some(event)
    }

    /// A command the user ran themselves (`!`), named `id`.
    fn shell_started(&mut self, id: &Value, shell: &Value) -> Option<FeedEvent> {
        self.start(id.as_str()?, SHELL, shell)
    }

    /// A call of a subagent's child session: counted on its row.
    fn subagent_call(&self, session: Option<&str>, data: &Value) -> Vec<FeedEvent> {
        let (Some(child), Some(call)) = (session, data["id"].as_str()) else {
            return Vec::new();
        };
        let Some(name) = self.names.get(call) else {
            return Vec::new();
        };
        let (tool_name, tool_input) = claude_tool(name, &data["input"]);
        vec![FeedEvent::SubagentCall {
            agent_id: child.to_owned(),
            tool_use_id: call.to_owned(),
            tool_name,
            tool_input,
        }]
    }

    fn tool_done(&self, data: &Value) -> Option<FeedEvent> {
        let call = data["id"].as_str()?;
        let metadata = &data["metadata"];
        let (tool_name, tool_input) = self.calls.get(call).cloned().unzip();
        let answers = match tool_name.as_deref() {
            Some("AskUserQuestion") => answers(tool_input.as_ref()?, &metadata["answers"]),
            _ => None,
        };
        let child = metadata["sessionID"].as_str().map(str::to_owned);
        let running = metadata["status"].as_str() == Some(RUNNING);
        Some(FeedEvent::ToolDone {
            tool_use_id: call.to_owned(),
            answers,
            spawned: Spawned {
                background_task: child.clone().filter(|_| running),
                agent_id: child,
                agent_calls: None,
            },
        })
    }

    /// The form's questions; a form sent again on the attach is asked once.
    fn form(&mut self, data: &Value) -> Option<Asked> {
        let asked = form(data)?;
        self.read
            .insert(data["id"].as_str()?.to_owned())
            .then_some(asked)
    }

    /// What the permission is about; one sent again on the attach is asked once.
    fn permission(&mut self, data: &Value) -> Option<Asked> {
        if !self.read.insert(data["id"].as_str()?.to_owned()) {
            return None;
        }
        let text = |key: &str| data[key].as_str().map(str::to_owned);
        let strings = |key: &str| -> Vec<String> {
            data[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        let action = text("action")?;
        let call = data.pointer("/source/id").and_then(Value::as_str);
        let resources = strings("resources");
        let (tool_name, tool_input) = call
            .and_then(|call| self.calls.get(call).cloned())
            .unwrap_or_else(|| permission_tool(&action, &resources));
        Some(Asked {
            tool_name,
            tool_input,
            asker: Asker::OpencodePermission {
                session: text("sessionID")?,
                id: text("id")?,
                action,
                save: strings("save"),
            },
            tool_use_id: call.map(str::to_owned),
        })
    }
}

fn answered(id: Option<&str>) -> Vec<Told> {
    id.map(|id| Told::Answered(id.to_owned()))
        .into_iter()
        .collect()
}

/// A question form as Claude Code's `AskUserQuestion` asks it; each option keeps
/// the value its answer is sent as.
fn form(form: &Value) -> Option<Asked> {
    if form.pointer("/metadata/kind").and_then(Value::as_str) != Some(QUESTION_FORM) {
        return None;
    }
    let fields = form["fields"].as_array()?;
    let keys = fields
        .iter()
        .map(|field| field["key"].as_str().map(str::to_owned))
        .collect::<Option<Vec<String>>>()?;
    let questions: Vec<Value> = fields
        .iter()
        .map(|field| {
            json!({
                "question": field["description"],
                "header": field["title"],
                "multiSelect": field["type"] == "multiselect",
                "options": field["options"],
            })
        })
        .collect();
    Some(Asked {
        tool_name: "AskUserQuestion".to_owned(),
        tool_input: json!({ "questions": questions }),
        asker: Asker::OpencodeForm {
            session: form["sessionID"].as_str()?.to_owned(),
            id: form["id"].as_str()?.to_owned(),
            keys,
        },
        tool_use_id: form
            .pointer("/metadata/tool/id")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

/// The end of a command the user ran themselves; `None` while it runs.
fn shell_ended(id: &Value, shell: &Value) -> Option<FeedEvent> {
    let tool_use_id = id.as_str()?.to_owned();
    if shell["status"] == RUNNING {
        return None;
    }
    if shell["exit"] == 0 {
        return Some(FeedEvent::ToolDone {
            tool_use_id,
            answers: None,
            spawned: Spawned::default(),
        });
    }
    Some(FeedEvent::ToolFailed {
        tool_use_id,
        interrupted: false,
    })
}

/// The context a session read so far holds: that of its last answer.
pub fn context_of(messages: &[Value]) -> Option<u64> {
    messages.iter().rev().find_map(context)
}

/// What the model was sent and answered in one step, as opencode counts it.
fn context(step: &Value) -> Option<u64> {
    let tokens = step.get("tokens")?;
    let count = |pointer: &str| tokens.pointer(pointer).and_then(Value::as_u64);
    let parts = ["/output", "/reasoning", "/cache/read", "/cache/write"];
    let rest: u64 = parts.into_iter().filter_map(count).sum();
    Some(count("/input")? + rest)
}

fn turn_failed(told: &Value) -> FeedEvent {
    let error = told["error"]["message"].as_str().unwrap_or_default();
    FeedEvent::TurnFailed {
        error: error.to_owned(),
    }
}

fn tool_failed(data: &Value) -> Option<FeedEvent> {
    let tool_use_id = data["id"].as_str()?.to_owned();
    if data.pointer("/error/type").and_then(Value::as_str) == Some(PERMISSION_REJECTED) {
        return Some(FeedEvent::ToolDeclined { tool_use_id });
    }
    Some(FeedEvent::ToolFailed {
        tool_use_id,
        interrupted: data.pointer("/metadata/interrupted") == Some(&Value::Bool(true)),
    })
}

/// A question tool's answers, by question text, a multiSelect's labels joined:
/// what Claude Code's `AskUserQuestion` result holds.
fn answers(input: &Value, answered: &Value) -> Option<Map<String, Value>> {
    let questions = input["questions"].as_array()?;
    let answered = answered.as_array()?;
    let joined = questions
        .iter()
        .zip(answered)
        .filter_map(|(question, labels)| {
            let labels: Vec<&str> = labels
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .collect();
            Some((
                question["question"].as_str()?.to_owned(),
                Value::from(labels.join(", ")),
            ))
        });
    Some(joined.collect())
}

/// opencode's tool as Claude Code's, its input renamed to match: the feed's verbs,
/// subjects and line counts read Claude Code's.
fn claude_tool(name: &str, input: &Value) -> (String, Value) {
    let renamed = |pairs: &[(&str, &str)]| {
        let fields = pairs.iter().filter_map(|(claude, opencode)| {
            let value = input.get(*opencode)?;
            Some(((*claude).to_owned(), value.clone()))
        });
        Value::Object(fields.collect())
    };
    let (tool, input) = match name {
        SHELL => (
            "Bash",
            renamed(&[("command", "command"), ("description", "description")]),
        ),
        "edit" => (
            "Edit",
            renamed(&[
                ("file_path", "path"),
                ("old_string", "oldString"),
                ("new_string", "newString"),
                ("replace_all", "replaceAll"),
            ]),
        ),
        "write" => (
            "Write",
            renamed(&[("file_path", "path"), ("content", "content")]),
        ),
        "read" => ("Read", renamed(&[("file_path", "path")])),
        "grep" => ("Grep", renamed(&[("pattern", "pattern")])),
        "glob" => ("Glob", renamed(&[("pattern", "pattern")])),
        "webfetch" => ("WebFetch", renamed(&[("url", "url")])),
        "websearch" => ("WebSearch", renamed(&[("query", "query")])),
        "subagent" => ("Agent", renamed(&[("description", "description")])),
        "question" => ("AskUserQuestion", json!({ "questions": questions(input) })),
        _ => (name, input.clone()),
    };
    (tool.to_owned(), input)
}

/// The question tool's questions as `AskUserQuestion`'s: `multiple` is `multiSelect`.
fn questions(input: &Value) -> Vec<Value> {
    input["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|question| {
            json!({
                "question": question["question"],
                "header": question["header"],
                "multiSelect": question["multiple"].as_bool().unwrap_or(false),
                "options": question["options"],
            })
        })
        .collect()
}

/// A permission about a call helm did not see start: its action and resources.
fn permission_tool(action: &str, resources: &[String]) -> (String, Value) {
    let first = resources.first().cloned().unwrap_or_default();
    match action {
        SHELL => (
            "Bash".to_owned(),
            json!({ "command": resources.join("; ") }),
        ),
        "edit" => ("Edit".to_owned(), json!({ "file_path": first })),
        _ => (action.to_owned(), json!({ "resources": resources })),
    }
}

/// A message's text by its message and ordinal: texts and reasonings count apart.
fn text_key(message: &str, ordinal: u64) -> String {
    format!("{message}:{ordinal}")
}

fn live_text_key(data: &Value) -> Option<String> {
    Some(text_key(
        data["assistantMessageID"].as_str()?,
        data["ordinal"].as_u64()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::agent::Agent;
    use crate::conversation::capabilities::Capabilities;
    use crate::conversation::entry::{Entry, ToolStatus};
    use crate::conversation::link::fake::FakeLink;
    use crate::conversation::store::{Conversations, Opened};

    const PANE: u64 = 9;
    const SESSION: &str = "ses_d675a45afffeEVpbd5krt3SPna";

    fn lines(fixture: &str) -> Vec<Value> {
        fixture
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn turns() -> Vec<Value> {
        lines(include_str!(
            "../../../tests/fixtures/conversation/opencode/turns.jsonl"
        ))
    }

    fn opened(
        session: &str,
        history: Vec<FeedEvent>,
    ) -> (Conversations, std::sync::mpsc::Receiver<Value>) {
        let conversations = Conversations::new(None, "/Users/me".into());
        let (link, sent) = std::sync::mpsc::channel();
        conversations.open_session(
            PANE,
            Opened {
                agent: Agent::Opencode,
                capabilities: Capabilities::OPENCODE,
                session_id: session.to_owned(),
                cwd: "/repo".into(),
                history: Some(history),
                running: false,
                link: std::sync::Arc::new(FakeLink(link)),
            },
        );
        (conversations, sent)
    }

    fn replay(conversations: &Conversations, translator: &mut Translator, events: &[Value]) {
        for event in events {
            for told in translator.event(event) {
                match told {
                    Told::Feed(event) => conversations.apply(PANE, &translator.root, &event),
                    Told::Asks(asked) => {
                        conversations.ask(PANE, &translator.root, asked);
                    }
                    Told::TurnEnded(session) => conversations.close_wait(PANE, |asker| {
                        asker.opencode_session() == Some(session.as_str())
                    }),
                    Told::Context(_) => {}
                    Told::Answered(id) => conversations
                        .close_wait(PANE, |asker| asker.opencode_id() == Some(id.as_str())),
                }
            }
        }
    }

    fn summary(conversations: &Conversations) -> Vec<String> {
        conversations
            .read(PANE, |conversation| {
                conversation
                    .feed
                    .entries()
                    .iter()
                    .map(|entry| match entry {
                        Entry::User { text, .. } => format!("user {text}"),
                        Entry::Assistant(text) => format!("assistant {}", text.trim()),
                        Entry::Tool(call) => format!(
                            "{} {} {:?}",
                            call.name,
                            call.subject.as_ref().map(|s| s.text()).unwrap_or_default(),
                            call.status
                        ),
                        Entry::Questions { questions, status } => format!(
                            "questions {:?} {status:?}",
                            questions
                                .iter()
                                .map(|q| q.answer.clone())
                                .collect::<Vec<_>>()
                        ),
                        Entry::Background(end) => format!("background {}", end.status),
                        other => format!("{other:?}"),
                    })
                    .collect()
            })
            .unwrap()
    }

    fn history() -> Vec<Value> {
        serde_json::from_str(include_str!(
            "../../../tests/fixtures/conversation/opencode/history.json"
        ))
        .unwrap()
    }

    fn live(events: &[Value]) -> Conversations {
        let (conversations, _) = opened(SESSION, Vec::new());
        replay(&conversations, &mut Translator::new(SESSION), events);
        conversations
    }

    fn wait(conversations: &Conversations) -> Option<crate::conversation::wait::Wait> {
        conversations.read(PANE, |c| c.wait().cloned()).unwrap()
    }

    /// Indices in `turns.jsonl`.
    const EDIT_ASKED: usize = 9;
    const FORM_CREATED: usize = 60;

    /// A prompt, `!echo hi`, a prompt, a `/compact`, the second prompt taken back.
    fn session_events() -> Vec<Value> {
        lines(include_str!(
            "../../../tests/fixtures/conversation/opencode/session_events.jsonl"
        ))
    }

    #[test]
    fn the_user_s_own_command_and_a_compaction_show() {
        let shown = summary(&live(&session_events()));

        assert_eq!(
            shown,
            [
                "user Reply with the word one.",
                "Bash echo hi Done",
                "user Reply with the word two.",
                "Compacted",
            ]
        );
    }

    #[test]
    fn a_history_holds_the_user_s_commands_and_compactions() {
        let messages = [
            json!({"type": "shell", "id": "m1", "shellID": "sh_1", "command": "false",
                   "status": "exited", "exit": 1}),
            json!({"type": "compaction", "id": "m2", "status": "completed"}),
            json!({"type": "compaction", "id": "m3", "status": "failed"}),
        ];

        let (conversations, _) = opened(SESSION, Translator::new(SESSION).history(&messages));

        assert_eq!(summary(&conversations), ["Bash false Error", "Compacted"]);
    }

    #[test]
    fn a_step_tells_the_context_it_leaves() {
        let step = session_events()
            .into_iter()
            .find(|event| event["type"] == "session.step.ended")
            .unwrap();

        let told = Translator::new(SESSION).event(&step);

        assert_eq!(told, [Told::Context(8734 + 1 + 11 + 4920)]);
    }

    #[test]
    fn a_recorded_session_builds_its_feed() {
        let shown = summary(&live(&turns()));

        assert_eq!(
            shown[..6],
            [
                "user Create hello.txt containing 'hi', then run ls. Say one short sentence before each tool call.",
                "assistant I'll create the file first.",
                "Write hello.txt Done",
                "assistant Now I'll list the directory contents.",
                "Bash ls Done",
                "assistant Created `hello.txt` with \"hi\" and ran `ls`, which shows `README.md`, `hello.txt`, and `opencode.jsonc`.",
            ]
        );
        let rows: Vec<&String> = shown
            .iter()
            .filter(|line| !line.starts_with("assistant") && !line.starts_with("user"))
            .collect();
        assert_eq!(
            rows,
            [
                "Write hello.txt Done",
                "Bash ls Done",
                "Bash cat hello.txt Done",
                "Bash echo one Declined",
                "questions [Some(\"Neither, I like teal\"), Some(\"Cat, Fish\")] Done",
                "Bash sleep 30; echo done Interrupted",
                "Bash sleep 25; echo done Interrupted",
            ]
        );
    }

    #[test]
    fn its_history_builds_the_feed_the_live_run_built() {
        let (from_history, _) = opened(SESSION, Translator::new(SESSION).history(&history()));

        assert_eq!(summary(&from_history), summary(&live(&turns())));
    }

    #[test]
    fn live_events_the_history_holds_already_show_once() {
        let mut translator = Translator::new(SESSION);
        let (conversations, _) = opened(SESSION, translator.history(&history()));

        replay(&conversations, &mut translator, &turns());

        assert_eq!(summary(&conversations), summary(&live(&turns())));
    }

    #[test]
    fn a_permission_waits_on_its_call_until_the_terminal_answers() {
        let events = turns();
        let asked = live(&events[..=EDIT_ASKED]);
        let wait = wait(&asked).expect("a wait");
        assert_eq!(wait.tool_name, "Write");
        assert_eq!(
            wait.tool_use_id.as_deref(),
            Some("call-93928b1b-ec7f-416f-bf46-bb9203b80e55")
        );
        assert_eq!(
            wait.asker,
            Asker::OpencodePermission {
                session: SESSION.to_owned(),
                id: "per_298a5ca7e001zjHBdWJ57C28rw".to_owned(),
                action: "edit".to_owned(),
                save: vec!["*".to_owned()],
            }
        );

        let replied = live(&events[..=EDIT_ASKED + 1]);

        assert_eq!(wait_of(&replied), None);
    }

    fn wait_of(conversations: &Conversations) -> Option<u64> {
        wait(conversations).map(|wait| wait.request)
    }

    #[test]
    fn a_question_form_asks_its_fields_by_key() {
        let asked = live(&turns()[..=FORM_CREATED]);
        let wait = wait(&asked).expect("a wait");
        let Asker::OpencodeForm { keys, .. } = &wait.asker else {
            panic!("a form, not {:?}", wait.asker);
        };
        assert_eq!(keys, &["q0", "q1"]);
        let questions = wait.questions();
        assert_eq!(questions[0].text, "Which color do you prefer?");
        assert_eq!(questions[0].header, "Color");
        assert!(questions[1].multi_select);
        assert_eq!(questions[1].options.len(), 3);
    }

    #[test]
    fn a_subagent_counts_its_child_session_s_calls_and_ends_in_the_background() {
        let parent = "ses_d67571134ffedJlYcsjdIk5qWf";
        let (conversations, _) = opened(parent, Vec::new());
        let events = lines(include_str!(
            "../../../tests/fixtures/conversation/opencode/subagent.jsonl"
        ));

        replay(&conversations, &mut Translator::new(parent), &events);

        let (agent, ended) = conversations
            .read(PANE, |c| {
                let entries = c.feed.entries();
                let agent = entries.iter().find_map(|entry| match entry {
                    Entry::Tool(call) if call.name == "Agent" => Some(call.clone()),
                    _ => None,
                });
                let ended = entries
                    .iter()
                    .any(|entry| matches!(entry, Entry::Background(end) if end.outcome() == ToolStatus::Done));
                (agent.unwrap(), ended)
            })
            .unwrap();
        assert!(
            agent.subagent.as_ref().unwrap().calls > 0,
            "its child's calls counted"
        );
        assert!(!agent.runs_in_background());
        assert!(ended);
    }
}
