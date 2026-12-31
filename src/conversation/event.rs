//! What a conversation reads (specs/conversation.md §1): Claude Code's hook inputs
//! — the documented common fields, and per hook only what the feed and the waits
//! use; a tool's output or a file's content never travels further. Codex and
//! opencode report in the same terms (specs/conversation-agents.md §4.2, §5.2).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::agent_watch::usage_limit::UsageLimit;
use crate::conversation::background::{
    RunningTask, ScheduledPrompt, Spawned, StillRunning, TaskNotice,
};
use crate::conversation::edit_size::changed_lines;
use crate::conversation::entry::LineCount;

/// Inputs of a tool call that only feed its effect, never its row.
const HEAVY_INPUTS: [&str; 5] = ["content", "old_string", "new_string", "edits", "new_source"];

const TASK_NOTIFICATION: &str = "<task-notification>";
const TASK_ID: (&str, &str) = ("<task-id>", "</task-id>");
const TASK_STATUS: (&str, &str) = ("<status>", "</status>");
const TASK_SUMMARY: (&str, &str) = ("<summary>", "</summary>");
const TASK_EVENT: (&str, &str) = ("<event>", "</event>");
/// Its closing tag carries the id again: `</pasted_content id="29c6">`.
const PASTE_START: (&str, &str) = ("<pasted_content id=\"", "\">");
const PASTE_END: (&str, &str) = ("</pasted_content id=\"", "\">");
/// The results of an `Agent` call whose subagent, or teammate, runs on in the background.
const LAUNCHED: [&str; 2] = ["async_launched", "teammate_spawned"];
/// The only `background_tasks` status seen: a task that ended is not listed.
const RUNNING: &str = "running";

/// One hook, with the session it ran in.
#[derive(Debug, Clone, PartialEq)]
pub struct HookInput {
    pub session_id: String,
    pub cwd: PathBuf,
    /// `<config>/projects/<project>/<session>.jsonl`: names the config dir.
    pub transcript_path: PathBuf,
    /// `prompt_id`: the turn the hook came in. A prompt typed while a turn runs
    /// carries that turn's: Claude Code queues it.
    pub turn: Option<String>,
    /// The id of the session's model, the default one resolved: on a `SessionStart`.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub event: FeedEvent,
    /// On a `Stop`: the background work that outlives the turn.
    pub still_running: Option<StillRunning>,
}

impl HookInput {
    /// The Claude config dir the session runs with (`CLAUDE_CONFIG_DIR`).
    pub fn config_dir(&self) -> Option<PathBuf> {
        Some(
            self.transcript_path
                .parent()?
                .parent()?
                .parent()?
                .to_path_buf(),
        )
    }
}

/// An event of a session, in Claude Code's terms: its tools' names and inputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FeedEvent {
    SessionStart {
        source: String,
    },
    SessionEnd {
        #[serde(default)]
        reason: String,
    },
    UserPrompt {
        prompt: String,
        /// The images helm pasted into the pane for this prompt, which its
        /// `[Image #n]` tags stand for, in order.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<PathBuf>,
    },
    /// A piece of Claude's text: `delta`s of one message joined in `index` order.
    Message {
        message_id: String,
        index: u64,
        delta: String,
    },
    /// A message's whole text, in place of its pieces.
    Text {
        message_id: String,
        text: String,
    },
    /// The options of a question the agent asked in its message, answered by the next one.
    Choices {
        options: Vec<String>,
    },
    ToolStart {
        tool_use_id: String,
        tool_name: String,
        tool_input: Value,
        /// Counted before `tool_input` drops the texts an edit swaps.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<LineCount>,
    },
    /// A call a subagent made: counted on its `Agent` row, never a row of its own.
    SubagentCall {
        agent_id: String,
        tool_use_id: String,
        tool_name: String,
        tool_input: Value,
    },
    SubagentStart {
        agent_id: String,
    },
    /// A teammate finished its turn: it stays, at rest, until another message.
    TeammateIdle {
        agent_id: String,
    },
    ToolDone {
        tool_use_id: String,
        /// An `AskUserQuestion`'s answers, by question text.
        answers: Option<Map<String, Value>>,
        #[serde(default, skip_serializing_if = "Spawned::is_nothing")]
        spawned: Spawned,
    },
    /// A background task ended: Claude Code submits it as a prompt, the user typed nothing.
    TaskNotice(TaskNotice),
    /// A line a `Monitor` watched for: submitted like a notification, the monitor runs on.
    MonitorEvent {
        event: String,
    },
    ToolFailed {
        tool_use_id: String,
        interrupted: bool,
    },
    /// The user denied the call.
    ToolDeclined {
        tool_use_id: String,
    },
    /// The user stopped the turn: what still ran was interrupted.
    TurnInterrupted,
    /// The agent gave the turn up: a usage limit, its model out of reach.
    TurnFailed {
        error: String,
    },
    /// Claude waits on a permission, a question or a plan approval (§5).
    PermissionRequest {
        /// The subagent that asks; none for the main thread.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent_id: Option<String>,
        tool_name: String,
        tool_input: Value,
        suggestions: Vec<Value>,
    },
    Notification {
        notification_type: String,
    },
    Stop,
    /// The agent began its turn, as its connection says: opencode's, whose prompt may
    /// be read before.
    TurnStarted,
    /// Claude Code summarizes the conversation: `/compact`, or its context ran full.
    Compacting,
    Compacted,
    /// The prompt Claude Code suggests for the next turn, forwarded by helm's mod.
    Suggestion {
        text: String,
    },
    /// The account's limits, forwarded by helm's mod.
    UsageLimits {
        limits: Vec<UsageLimit>,
    },
    /// A command helm typed in Claude Code's shell mode (`!`): no hook reports it.
    ShellCommand {
        command: String,
    },
    /// What came before is only in the terminal.
    EarlierInTerminal,
    /// The agent refused what the chat asked of it: a Stop, a message.
    CommandFailed {
        said: String,
    },
    /// A message the agent did not take: the chat keeps it, to send again.
    MessageRefused {
        text: String,
        images: Vec<PathBuf>,
    },
}

impl FeedEvent {
    /// A call of `tool_name` starts: what an edit changes counted before the texts
    /// it swaps leave its input.
    pub fn tool_start(tool_use_id: String, tool_name: &str, tool_input: Option<&Value>) -> Self {
        FeedEvent::ToolStart {
            tool_use_id,
            tool_name: tool_name.to_owned(),
            tool_input: light_input(tool_input),
            lines: changed_lines(tool_name, tool_input),
        }
    }

    /// A `UserPromptSubmit`: what the user typed, or what Claude Code submits itself.
    pub fn is_prompt(&self) -> bool {
        matches!(
            self,
            FeedEvent::UserPrompt { .. }
                | FeedEvent::TaskNotice(_)
                | FeedEvent::MonitorEvent { .. }
        )
    }

    /// What the journal keeps: a wait, a notification and a compaction under way only matter live.
    pub fn is_journaled(&self) -> bool {
        !matches!(
            self,
            FeedEvent::PermissionRequest { .. }
                | FeedEvent::Notification { .. }
                | FeedEvent::Compacting
        )
    }
}

/// `None` for a hook the conversation does not read, or a malformed input.
pub fn parse(input: &Value) -> Option<HookInput> {
    let text = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_owned);
    let event = match text("hook_event_name")?.as_str() {
        "SessionStart" => FeedEvent::SessionStart {
            source: text("source").unwrap_or_default(),
        },
        "SessionEnd" => FeedEvent::SessionEnd {
            reason: text("reason").unwrap_or_default(),
        },
        "UserPromptSubmit" => {
            let prompt = text("prompt")?;
            task_notification(&prompt).unwrap_or(FeedEvent::UserPrompt {
                prompt,
                images: Vec::new(),
            })
        }
        "MessageDisplay" => FeedEvent::Message {
            message_id: text("message_id")?,
            index: input.get("index").and_then(Value::as_u64).unwrap_or(0),
            delta: text("delta")?,
        },
        "PreToolUse" => {
            let tool_use_id = text("tool_use_id")?;
            let tool_name = text("tool_name")?;
            let tool_input = light_input(input.get("tool_input"));
            match text("agent_id") {
                Some(agent_id) => FeedEvent::SubagentCall {
                    agent_id,
                    tool_use_id,
                    tool_name,
                    tool_input,
                },
                None => FeedEvent::tool_start(tool_use_id, &tool_name, input.get("tool_input")),
            }
        }
        "SubagentStart" => FeedEvent::SubagentStart {
            agent_id: text("agent_id")?,
        },
        "TeammateIdle" => FeedEvent::TeammateIdle {
            agent_id: text("agent_id")?,
        },
        "PostToolUse" => FeedEvent::ToolDone {
            tool_use_id: text("tool_use_id")?,
            answers: input
                .pointer("/tool_response/answers")
                .and_then(Value::as_object)
                .cloned(),
            spawned: spawned(input.get("tool_response")),
        },
        "PostToolUseFailure" => FeedEvent::ToolFailed {
            tool_use_id: text("tool_use_id")?,
            interrupted: input
                .get("is_interrupt")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        },
        "PermissionRequest" => FeedEvent::PermissionRequest {
            agent_id: text("agent_id"),
            tool_name: text("tool_name")?,
            tool_input: input.get("tool_input").cloned().unwrap_or(Value::Null),
            suggestions: input
                .get("permission_suggestions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        },
        "Notification" => FeedEvent::Notification {
            notification_type: text("notification_type")?,
        },
        "Stop" => FeedEvent::Stop,
        "PreCompact" => FeedEvent::Compacting,
        "PostCompact" => FeedEvent::Compacted,
        crate::claude_plugin::SUGGESTION_EVENT => FeedEvent::Suggestion {
            text: text("text")?,
        },
        crate::claude_plugin::LIMITS_EVENT => FeedEvent::UsageLimits {
            limits: input
                .get("limits")?
                .as_array()?
                .iter()
                .filter_map(UsageLimit::parse)
                .collect(),
        },
        _ => return None,
    };
    Some(HookInput {
        session_id: text("session_id")?,
        cwd: PathBuf::from(text("cwd").unwrap_or_default()),
        transcript_path: PathBuf::from(text("transcript_path").unwrap_or_default()),
        turn: text("prompt_id"),
        model: text("model"),
        effort: input
            .pointer("/effort/level")
            .and_then(Value::as_str)
            .map(str::to_owned),
        still_running: matches!(event, FeedEvent::Stop)
            .then(|| still_running(input))
            .flatten(),
        event,
    })
}

/// From a hook's `tool_response`, or a transcript's `toolUseResult`.
pub(crate) fn spawned(result: Option<&Value>) -> Spawned {
    let text = |key: &str| result?.get(key).and_then(Value::as_str).map(str::to_owned);
    let agent_id = text("agentId");
    let launched = text("status").is_some_and(|status| LAUNCHED.contains(&status.as_str()));
    Spawned {
        background_task: text("backgroundTaskId").or_else(|| agent_id.clone().filter(|_| launched)),
        agent_calls: result
            .and_then(|result| result.get("totalToolUseCount"))
            .and_then(Value::as_u64),
        agent_id,
    }
}

/// `text` when it is a prompt Claude Code submits for a background task: its end,
/// or an event of a monitor, which carries no status.
pub(crate) fn task_notification(text: &str) -> Option<FeedEvent> {
    let block = text.trim().strip_prefix(TASK_NOTIFICATION)?;
    let mut task_ids = task_ids(block);
    let task_id = task_ids.next()?;
    let field = |tags| unescaped(tagged(block, tags).unwrap_or_default());
    let Some(status) = tagged(block, TASK_STATUS) else {
        return Some(FeedEvent::MonitorEvent {
            event: field(TASK_EVENT),
        });
    };
    Some(FeedEvent::TaskNotice(TaskNotice {
        task_id,
        grouped_with: task_ids.collect(),
        status: status.to_owned(),
        summary: field(TASK_SUMMARY),
    }))
}

/// The tasks a notification names, ahead of its status: several when an earlier
/// process left them unfinished.
fn task_ids(block: &str) -> impl Iterator<Item = String> + '_ {
    let head = block.split(TASK_STATUS.0).next().unwrap_or_default();
    head.split(TASK_ID.0)
        .skip(1)
        .filter_map(|rest| rest.split(TASK_ID.1).next())
        .map(|id| id.trim().to_owned())
}

/// What sits between two of Claude Code's own tags.
pub(crate) fn tagged<'a>(text: &'a str, (open, close): (&str, &str)) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let end = start + text[start..].find(close)?;
    Some(text[start..end].trim())
}

/// `text` without each span from an `open` to the next `close`, both included.
pub(crate) fn without_spans(text: &str, (open, close): (&str, &str)) -> String {
    let mut rest = text;
    let mut kept = String::new();
    while let Some(start) = rest.find(open) {
        let Some(len) = rest[start..].find(close) else {
            break;
        };
        kept.push_str(&rest[..start]);
        rest = &rest[start + len + close.len()..];
    }
    kept.push_str(rest);
    kept
}

/// A prompt without the tags Claude Code wraps each paste in.
pub(crate) fn without_paste_tags(prompt: &str) -> String {
    without_spans(&without_spans(prompt, PASTE_START), PASTE_END)
}

/// Claude Code escapes a notification's texts as XML.
fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

fn still_running(input: &Value) -> Option<StillRunning> {
    let text = |item: &Value, key: &str| {
        item.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let listed = |key: &str| input.get(key).and_then(Value::as_array);
    let tasks = listed("background_tasks")?
        .iter()
        .filter(|task| text(task, "status") == RUNNING)
        .map(|task| RunningTask {
            id: text(task, "id"),
            kind: text(task, "type"),
            description: text(task, "description"),
        })
        .collect();
    let scheduled = listed("session_crons")
        .into_iter()
        .flatten()
        .map(|cron| ScheduledPrompt {
            schedule: text(cron, "schedule"),
            prompt: text(cron, "prompt"),
        })
        .collect();
    Some(StillRunning { tasks, scheduled })
}

fn light_input(input: Option<&Value>) -> Value {
    let Some(Value::Object(fields)) = input else {
        return input.cloned().unwrap_or(Value::Null);
    };
    let kept = fields
        .iter()
        .filter(|(key, _)| !HEAVY_INPUTS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    Value::Object(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn common(event: &str) -> Value {
        json!({
            "hook_event_name": event,
            "session_id": "s-1",
            "cwd": "/repo",
            "transcript_path": "/Users/me/.claude-perso/projects/-repo/s-1.jsonl",
        })
    }

    fn with(event: &str, fields: Value) -> Value {
        let mut input = common(event);
        input
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        input
    }

    #[test]
    fn the_common_fields_name_the_session_and_its_config_dir() {
        let input = parse(&with("SessionStart", json!({"source": "resume"}))).unwrap();
        assert_eq!(input.session_id, "s-1");
        assert_eq!(input.cwd, PathBuf::from("/repo"));
        assert_eq!(
            input.config_dir(),
            Some(PathBuf::from("/Users/me/.claude-perso"))
        );
        assert_eq!(
            input.event,
            FeedEvent::SessionStart {
                source: "resume".to_owned()
            }
        );
    }

    #[test]
    fn a_write_keeps_its_path_not_its_content() {
        let input = with(
            "PreToolUse",
            json!({"tool_name": "Write", "tool_use_id": "t1",
                   "tool_input": {"file_path": "/repo/a.rs", "content": "fn main() {}"}}),
        );
        let FeedEvent::ToolStart { tool_input, .. } = parse(&input).unwrap().event else {
            panic!("a tool start");
        };
        assert_eq!(tool_input, json!({"file_path": "/repo/a.rs"}));
    }

    #[test]
    fn a_tool_result_keeps_only_the_answers_it_carries() {
        let read = with(
            "PostToolUse",
            json!({"tool_name": "Read", "tool_use_id": "t1",
                   "tool_response": {"file": {"content": "secret"}}}),
        );
        let asked = with(
            "PostToolUse",
            json!({"tool_name": "AskUserQuestion", "tool_use_id": "t2",
                   "tool_response": {"answers": {"Which color?": "Blue"}}}),
        );
        assert_eq!(
            parse(&read).unwrap().event,
            FeedEvent::ToolDone {
                tool_use_id: "t1".to_owned(),
                answers: None,
                spawned: Spawned::default(),
            }
        );
        let FeedEvent::ToolDone { answers, .. } = parse(&asked).unwrap().event else {
            panic!("a tool result");
        };
        assert_eq!(answers.unwrap()["Which color?"], "Blue");
    }

    #[test]
    fn an_unread_hook_or_a_missing_field_is_none() {
        assert_eq!(parse(&common("PreToolUse")), None, "no tool");
        assert_eq!(parse(&common("UserPromptSubmit")), None, "no prompt");
        assert_eq!(
            parse(&json!({"hook_event_name": "Stop"})),
            None,
            "no session"
        );
    }
}
