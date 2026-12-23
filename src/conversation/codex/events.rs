//! A Codex thread's items in the feed's terms (specs/conversation-agents.md §4.2,
//! §4.3): its commands and file changes named as Claude Code's tools, its messages
//! and plans as text, its approvals as an [`Asked`].

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use crate::conversation::background::Spawned;
use crate::conversation::edit_size::diff_lines;
use crate::conversation::event::FeedEvent;
use crate::conversation::store::Asked;
use crate::conversation::wait::Asker;

const BASH: &str = "Bash";
const EDIT: &str = "Edit";
const FOR_SESSION: &str = "acceptForSession";
/// The model's thinking: the feed shows none, as for Claude Code.
const REASONING: &str = "reasoning";

/// The items of one thread. Its history and its live notifications overlap
/// around a bind: what was read once is not read again.
#[derive(Default)]
pub struct Translator {
    /// Each streaming message's or plan's text so far.
    texts: HashMap<String, String>,
    started: HashSet<String>,
    ended: HashSet<String>,
    /// The turns whose end the feed was told: a history read again after a
    /// reconnection would end a turn running since.
    turns_ended: HashSet<String>,
    /// The first file's call of each change, by item: its approval is about it.
    changes: HashMap<String, (String, String, Value)>,
}

impl Translator {
    /// The thread `thread/read` returned, its turns included.
    pub fn history(&mut self, thread: &Value) -> Vec<FeedEvent> {
        let turns = thread["turns"].as_array().into_iter().flatten();
        turns.flat_map(|turn| self.turn(turn)).collect()
    }

    /// A notification about the thread.
    pub fn notification(&mut self, method: &str, params: &Value) -> Vec<FeedEvent> {
        let item = &params["item"];
        match method {
            "item/started" => self.item_started(item),
            "item/completed" => self.item_completed(item),
            "item/agentMessage/delta" | "item/plan/delta" => self.delta(params),
            "turn/completed" => self.turn_end(&params["turn"]).into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// A turn's items, each ended where live notifications end it: a command an
    /// interrupt left running ends after its turn.
    fn turn(&mut self, turn: &Value) -> Vec<FeedEvent> {
        let mut events = Vec::new();
        let mut late = Vec::new();
        for item in turn["items"].as_array().into_iter().flatten() {
            events.extend(self.item_started(item));
            if !is_finished(item) {
                continue;
            }
            if ends_after(item, turn) {
                late.push(item);
                continue;
            }
            events.extend(self.item_completed(item));
        }
        events.extend(self.turn_end(turn));
        for item in late {
            events.extend(self.item_completed(item));
        }
        events
    }

    fn item_started(&mut self, item: &Value) -> Vec<FeedEvent> {
        let Some(id) = item["id"].as_str() else {
            return Vec::new();
        };
        if !self.started.insert(id.to_owned()) {
            return Vec::new();
        }
        match item["type"].as_str().unwrap_or_default() {
            "userMessage" => vec![FeedEvent::UserPrompt {
                prompt: user_text(item),
                images: Vec::new(),
            }],
            "agentMessage" | "plan" | REASONING => Vec::new(),
            "commandExecution" => vec![FeedEvent::tool_start(
                id.to_owned(),
                BASH,
                Some(&json!({ "command": command(item) })),
            )],
            "fileChange" => {
                let events: Vec<FeedEvent> = changes(item)
                    .map(|(call, change)| FeedEvent::ToolStart {
                        tool_use_id: call,
                        tool_name: file_tool(change).to_owned(),
                        tool_input: json!({ "file_path": change["path"] }),
                        lines: change["diff"].as_str().map(diff_lines),
                    })
                    .collect();
                if let Some(FeedEvent::ToolStart {
                    tool_use_id,
                    tool_name,
                    tool_input,
                    ..
                }) = events.first()
                {
                    let call = (tool_use_id.clone(), tool_name.clone(), tool_input.clone());
                    self.changes.insert(id.to_owned(), call);
                }
                events
            }
            other => vec![FeedEvent::tool_start(id.to_owned(), other, None)],
        }
    }

    fn item_completed(&mut self, item: &Value) -> Vec<FeedEvent> {
        let Some(id) = item["id"].as_str() else {
            return Vec::new();
        };
        let mut events = self.item_started(item);
        if !self.ended.insert(id.to_owned()) {
            return events;
        }
        let ended = |call: String| call_end(call, item);
        match item["type"].as_str().unwrap_or_default() {
            "userMessage" | REASONING => {}
            "agentMessage" | "plan" => {
                self.texts.remove(id);
                events.extend(text(id, item["text"].as_str().unwrap_or_default()));
                events.extend(choices(item));
            }
            "fileChange" => events.extend(changes(item).map(|(call, _)| ended(call))),
            _ => events.push(ended(id.to_owned())),
        }
        events
    }

    /// What the daemon's request `id` waits on, when it is an approval: on its
    /// item's call, the first file of a change.
    pub fn approval(&self, id: &Value, method: &str, params: &Value) -> Option<Asked> {
        let item = params["itemId"].as_str()?;
        let (call, tool_name, tool_input) = match method {
            "item/commandExecution/requestApproval" => {
                let input = json!({
                    "command": command(params),
                    "description": params["reason"],
                });
                (item.to_owned(), BASH.to_owned(), input)
            }
            "item/fileChange/requestApproval" => self
                .changes
                .get(item)
                .cloned()
                .unwrap_or_else(|| (item.to_owned(), EDIT.to_owned(), json!({}))),
            _ => return None,
        };
        let decisions = params["availableDecisions"].as_array();
        let for_session = decisions
            .is_none_or(|decisions| decisions.iter().any(|decision| decision == FOR_SESSION));
        Some(Asked {
            tool_name,
            tool_input,
            asker: Asker::Codex {
                rpc_id: id.clone(),
                for_session,
            },
            tool_use_id: Some(call),
        })
    }

    /// A finished turn ends the feed's, once; one still running does not.
    fn turn_end(&mut self, turn: &Value) -> Option<FeedEvent> {
        let end = match turn["status"].as_str()? {
            "interrupted" => FeedEvent::TurnInterrupted,
            "completed" => FeedEvent::Stop,
            "failed" => FeedEvent::TurnFailed {
                error: turn["error"]["message"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            },
            _ => return None,
        };
        let id = turn["id"].as_str().unwrap_or_default();
        (id.is_empty() || self.turns_ended.insert(id.to_owned())).then_some(end)
    }

    fn delta(&mut self, params: &Value) -> Vec<FeedEvent> {
        let (Some(id), Some(delta)) = (params["itemId"].as_str(), params["delta"].as_str()) else {
            return Vec::new();
        };
        if self.ended.contains(id) {
            return Vec::new();
        }
        let so_far = self.texts.entry(id.to_owned()).or_default();
        so_far.push_str(delta);
        text(id, so_far).into_iter().collect()
    }
}

fn text(id: &str, text: &str) -> Option<FeedEvent> {
    (!text.is_empty()).then(|| FeedEvent::Text {
        message_id: id.to_owned(),
        text: text.to_owned(),
    })
}

/// A plan-mode question's options: answered by the next message, not a request.
fn choices(item: &Value) -> impl Iterator<Item = FeedEvent> + '_ {
    let questions = item["questions"].as_array().into_iter().flatten();
    questions.filter_map(|question| {
        let options = question["options"].as_array()?;
        let options: Vec<String> = options
            .iter()
            .filter_map(|option| option.as_str().or(option["label"].as_str()))
            .map(str::to_owned)
            .collect();
        (!options.is_empty()).then_some(FeedEvent::Choices { options })
    })
}

/// `item` ended after `turn`, which counts in seconds.
fn ends_after(item: &Value, turn: &Value) -> bool {
    let (Some(ended), Some(turn_ended)) =
        (item["completedAtMs"].as_u64(), turn["completedAt"].as_u64())
    else {
        return false;
    };
    ended >= (turn_ended + 1) * 1000
}

fn is_finished(item: &Value) -> bool {
    match item["status"].as_str() {
        Some(status) => status != "inProgress",
        None => !item["completedAtMs"].is_null(),
    }
}

/// How a call ended, by its item's status and exit code.
fn call_end(tool_use_id: String, item: &Value) -> FeedEvent {
    let failed = item["exitCode"].as_i64().is_some_and(|code| code != 0);
    match item["status"].as_str() {
        Some("declined") => FeedEvent::ToolDeclined { tool_use_id },
        Some("failed") => FeedEvent::ToolFailed {
            tool_use_id,
            interrupted: false,
        },
        _ if failed => FeedEvent::ToolFailed {
            tool_use_id,
            interrupted: false,
        },
        _ => FeedEvent::ToolDone {
            tool_use_id,
            answers: None,
            spawned: Spawned::default(),
        },
    }
}

fn user_text(item: &Value) -> String {
    let parts = item["content"].as_array().into_iter().flatten();
    let texts: Vec<&str> = parts.filter_map(|part| part["text"].as_str()).collect();
    texts.join("\n")
}

/// What the command runs, without the login shell Codex wraps it in.
fn command(item: &Value) -> String {
    let actions = item["commandActions"].as_array().into_iter().flatten();
    let commands: Vec<&str> = actions
        .filter_map(|action| action["command"].as_str())
        .collect();
    if commands.is_empty() {
        return item["command"].as_str().unwrap_or_default().to_owned();
    }
    commands.join(" && ")
}

/// Each file a change touches, as a call of its own: `<item>:<n>`.
fn changes(item: &Value) -> impl Iterator<Item = (String, &Value)> {
    let id = item["id"].as_str().unwrap_or_default();
    let changes = item["changes"].as_array().into_iter().flatten();
    changes
        .enumerate()
        .map(move |(n, change)| (format!("{id}:{n}"), change))
}

fn file_tool(change: &Value) -> &'static str {
    match change["kind"]["type"].as_str() {
        Some("add") => "Write",
        _ => "Edit",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::agent::Agent;
    use crate::conversation::capabilities::Capabilities;
    use crate::conversation::entry::Entry;
    use crate::conversation::link::fake::FakeLink;
    use crate::conversation::store::{Conversations, Opened};

    const PANE: u64 = 4;
    const THREAD: &str = "01a298ac-c973-77f2-80e8-79d5e8ab7bde";
    /// Index in `turns.jsonl` where the second turn starts: live from there on.
    const SECOND_TURN: usize = 35;

    fn thread() -> Value {
        serde_json::from_str(include_str!(
            "../../../tests/fixtures/conversation/codex/thread.json"
        ))
        .unwrap()
    }

    fn notifications() -> Vec<Value> {
        include_str!("../../../tests/fixtures/conversation/codex/turns.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn opened(history: Vec<FeedEvent>) -> Conversations {
        let conversations = Conversations::new(None, "/Users/me".into());
        conversations.open_session(
            PANE,
            Opened {
                agent: Agent::Codex,
                capabilities: Capabilities::CODEX,
                session_id: THREAD.to_owned(),
                cwd: "/repo".into(),
                history: Some(history),
                running: false,
                link: std::sync::Arc::new(FakeLink(std::sync::mpsc::channel().0)),
            },
        );
        conversations
    }

    fn replay(conversations: &Conversations, translator: &mut Translator, messages: &[Value]) {
        for message in messages {
            let method = message["method"].as_str().unwrap();
            for event in translator.notification(method, &message["params"]) {
                conversations.apply(PANE, THREAD, &event);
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
                        Entry::Assistant(text) => format!("assistant {}", first_line(text)),
                        Entry::Tool(call) => format!(
                            "{} {} {:?} {:?}",
                            call.name,
                            call.subject.as_ref().map(|s| s.text()).unwrap_or_default(),
                            call.lines.map(|l| (l.added, l.removed)),
                            call.status
                        ),
                        other => format!("{other:?}"),
                    })
                    .collect()
            })
            .unwrap()
    }

    fn first_line(text: &str) -> &str {
        text.lines().next().unwrap_or_default()
    }

    #[test]
    fn a_thread_s_history_builds_its_feed() {
        let shown = summary(&opened(Translator::default().history(&thread())));

        assert_eq!(
            shown[..6],
            [
                "user First write one short sentence. Then create hello.txt containing 'hi' with a shell command; the sandbox is read-only so request escalated permissions for it. Then run ls and write a one-line summary.",
                "assistant I’ll create the file with the requested elevated shell command, then list the directory.",
                "Bash printf 'hi' > hello.txt None Done",
                "Bash ls None Done",
                "assistant Created `hello.txt` containing `hi`. `ls` shows `README.md`, `bye.txt`, and `hello.txt`.",
                "user Say one sentence, then create two.txt containing '2' with an escalated shell command, then say one more sentence.",
            ]
        );
        assert!(
            shown.contains(&"Bash sleep 30 None Interrupted".to_owned()),
            "{shown:#?}"
        );
        assert!(
            shown.contains(&"assistant # Add a Bash greeting script".to_owned()),
            "the plan, as text"
        );
        let asked = shown
            .iter()
            .position(|line| line == "assistant Which language should the greeting script use?")
            .unwrap();
        assert_eq!(
            shown[asked + 1],
            r#"Choices(["Python", "Bash"])"#,
            "its options, as chips"
        );
        assert_eq!(shown.last().unwrap(), "assistant The escalated command was rejected, so I couldn’t create `greet.sh`. No file was written.");
    }

    #[test]
    fn live_notifications_build_the_feed_the_history_gives() {
        let history = Translator::default().history(&thread());
        let from_history = opened(history.clone());
        let second_user = summary(&from_history)
            .iter()
            .position(|line| line.starts_with("user Say one sentence"))
            .unwrap();
        let first_turn: Vec<FeedEvent> = history
            .iter()
            .take_while(|event| !matches!(event, FeedEvent::Stop))
            .chain([&FeedEvent::Stop])
            .cloned()
            .collect();
        let live = opened(first_turn.clone());

        replay(
            &live,
            &mut Translator::default(),
            &notifications()[SECOND_TURN..],
        );

        assert_eq!(
            summary(&live)[second_user..],
            summary(&from_history)[second_user..]
        );
    }

    #[test]
    fn notifications_the_history_holds_already_show_once() {
        let mut translator = Translator::default();
        let conversations = opened(translator.history(&thread()));

        replay(&conversations, &mut translator, &notifications());

        assert_eq!(
            summary(&conversations),
            summary(&opened(Translator::default().history(&thread())))
        );
    }

    #[test]
    fn a_history_read_again_mid_turn_leaves_the_running_call_open() {
        let mut translator = Translator::default();
        let conversations = opened(translator.history(&thread()));
        let running = json!({"method": "item/started", "params": {"threadId": THREAD,
            "item": {"type": "commandExecution", "id": "c-live", "command": "sleep 9",
                     "status": "inProgress"}}});
        replay(&conversations, &mut translator, &[running]);

        for event in translator.history(&thread()) {
            conversations.apply(PANE, THREAD, &event);
        }

        assert_eq!(
            summary(&conversations).last().unwrap(),
            "Bash sleep 9 None Pending"
        );
    }

    #[test]
    fn a_command_approval_waits_on_its_call_with_codex_s_decisions() {
        let request = &notifications()[1];

        let asked = Translator::default().approval(
            &request["id"],
            request["method"].as_str().unwrap(),
            &request["params"],
        );

        assert_eq!(
            asked,
            Some(Asked {
                tool_name: "Bash".to_owned(),
                tool_input: json!({"command": "printf 'hi' > hello.txt",
                                   "description": "May I write hello.txt containing hi in the workspace?"}),
                asker: Asker::Codex {
                    rpc_id: json!(0),
                    for_session: false,
                },
                tool_use_id: Some("exec-b1be409d-0450-4edb-b3e6-9b1740913d1a".to_owned()),
            })
        );
    }

    #[test]
    fn a_file_change_approval_waits_on_its_first_file() {
        let mut translator = Translator::default();
        let change = json!({"type": "fileChange", "id": "exec-2", "status": "inProgress",
            "changes": [{"path": "/repo/a.rs", "kind": {"type": "add"}, "diff": "+x\n"},
                        {"path": "/repo/b.rs", "kind": {"type": "update"}, "diff": "-y\n"}]});
        translator.notification("item/started", &json!({ "item": change }));

        let asked = translator
            .approval(
                &json!(3),
                "item/fileChange/requestApproval",
                &json!({"itemId": "exec-2", "reason": null}),
            )
            .unwrap();

        assert_eq!(
            (
                asked.tool_name.as_str(),
                &asked.tool_input,
                asked.tool_use_id.as_deref()
            ),
            (
                "Write",
                &json!({"file_path": "/repo/a.rs"}),
                Some("exec-2:0")
            )
        );
        assert!(matches!(
            asked.asker,
            Asker::Codex {
                for_session: true,
                ..
            }
        ));
    }

    #[test]
    fn a_file_change_reads_as_an_edit_of_its_file_with_its_line_counts() {
        let change = json!({"type": "fileChange", "id": "exec-1", "status": "completed",
            "changes": [{"path": "/repo/README.md", "kind": {"type": "update", "move_path": null},
                         "diff": "@@ -2 +2,2 @@\n patched\n+patched2\n"}]});
        let conversations = opened(Vec::new());

        replay(
            &conversations,
            &mut Translator::default(),
            &[json!({"method": "item/completed", "params": {"item": change}})],
        );

        assert_eq!(
            summary(&conversations),
            ["Edit README.md Some((1, 0)) Done"]
        );
    }
}
