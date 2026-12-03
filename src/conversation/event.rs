//! Claude Code's hook inputs as a conversation reads them (specs/conversation.md
//! §1): the documented common fields, and per hook only what the feed and the
//! waits use — a tool's output or a file's content never travels further.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Inputs of a tool call that only feed its effect, never its row.
const HEAVY_INPUTS: [&str; 5] = ["content", "old_string", "new_string", "edits", "new_source"];

/// One hook, with the session it ran in.
#[derive(Debug, Clone, PartialEq)]
pub struct HookInput {
    pub session_id: String,
    pub cwd: PathBuf,
    /// `<config>/projects/<project>/<session>.jsonl`: names the config dir.
    pub transcript_path: PathBuf,
    pub event: HookEvent,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HookEvent {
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
    ToolStart {
        tool_use_id: String,
        tool_name: String,
        tool_input: Value,
    },
    ToolDone {
        tool_use_id: String,
        /// An `AskUserQuestion`'s answers, by question text.
        answers: Option<Map<String, Value>>,
    },
    ToolFailed {
        tool_use_id: String,
        interrupted: bool,
    },
    /// Claude waits on a permission, a question or a plan approval (§5).
    PermissionRequest {
        tool_name: String,
        tool_input: Value,
        suggestions: Vec<Value>,
    },
    Notification {
        notification_type: String,
    },
    Stop,
    Compacted,
    /// The prompt Claude Code suggests for the next turn, forwarded by helm's mod.
    Suggestion {
        text: String,
    },
}

impl HookEvent {
    /// What the journal keeps: a wait and a notification only matter live.
    pub fn is_journaled(&self) -> bool {
        !matches!(
            self,
            HookEvent::PermissionRequest { .. } | HookEvent::Notification { .. }
        )
    }
}

/// `None` for a hook the conversation does not read, or a malformed input.
pub fn parse(input: &Value) -> Option<HookInput> {
    let text = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_owned);
    let event = match text("hook_event_name")?.as_str() {
        "SessionStart" => HookEvent::SessionStart {
            source: text("source").unwrap_or_default(),
        },
        "SessionEnd" => HookEvent::SessionEnd {
            reason: text("reason").unwrap_or_default(),
        },
        "UserPromptSubmit" => HookEvent::UserPrompt {
            prompt: text("prompt")?,
            images: Vec::new(),
        },
        "MessageDisplay" => HookEvent::Message {
            message_id: text("message_id")?,
            index: input.get("index").and_then(Value::as_u64).unwrap_or(0),
            delta: text("delta")?,
        },
        "PreToolUse" => HookEvent::ToolStart {
            tool_use_id: text("tool_use_id")?,
            tool_name: text("tool_name")?,
            tool_input: light_input(input.get("tool_input")),
        },
        "PostToolUse" => HookEvent::ToolDone {
            tool_use_id: text("tool_use_id")?,
            answers: input
                .pointer("/tool_response/answers")
                .and_then(Value::as_object)
                .cloned(),
        },
        "PostToolUseFailure" => HookEvent::ToolFailed {
            tool_use_id: text("tool_use_id")?,
            interrupted: input
                .get("is_interrupt")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        },
        "PermissionRequest" => HookEvent::PermissionRequest {
            tool_name: text("tool_name")?,
            tool_input: input.get("tool_input").cloned().unwrap_or(Value::Null),
            suggestions: input
                .get("permission_suggestions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        },
        "Notification" => HookEvent::Notification {
            notification_type: text("notification_type")?,
        },
        "Stop" => HookEvent::Stop,
        "PostCompact" => HookEvent::Compacted,
        crate::claude_mod::SUGGESTION_EVENT => HookEvent::Suggestion {
            text: text("text")?,
        },
        _ => return None,
    };
    Some(HookInput {
        session_id: text("session_id")?,
        cwd: PathBuf::from(text("cwd").unwrap_or_default()),
        transcript_path: PathBuf::from(text("transcript_path").unwrap_or_default()),
        event,
    })
}

pub(crate) fn light_input(input: Option<&Value>) -> Value {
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
            HookEvent::SessionStart {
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
        let HookEvent::ToolStart { tool_input, .. } = parse(&input).unwrap().event else {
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
            HookEvent::ToolDone {
                tool_use_id: "t1".to_owned(),
                answers: None
            }
        );
        let HookEvent::ToolDone { answers, .. } = parse(&asked).unwrap().event else {
            panic!("a tool result");
        };
        assert_eq!(answers.unwrap()["Which color?"], "Blue");
    }

    #[test]
    fn an_unread_hook_or_a_missing_field_is_none() {
        assert_eq!(parse(&common("PreCompact")), None);
        assert_eq!(parse(&common("UserPromptSubmit")), None, "no prompt");
        assert_eq!(
            parse(&json!({"hook_event_name": "Stop"})),
            None,
            "no session"
        );
    }
}
