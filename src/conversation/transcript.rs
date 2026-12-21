//! Claude Code's transcript of a session read back as the hook events it sent
//! (specs/conversation.md §4.3): the history of a resumed session helm kept no
//! journal of. Side threads, injected context and command echoes are skipped.

use std::path::Path;

use serde_json::Value;

use crate::conversation::edit_size::changed_lines;
use crate::conversation::event::{
    light_input, spawned, tagged, task_notification, without_paste_tags, FeedEvent,
};

const INTERRUPTED: &str = "[Request interrupted by user";
const INTERRUPTED_CALL: &str = "interrupted by user";
const COMMAND_NAME: (&str, &str) = ("<command-name>", "</command-name>");
const COMMAND_ARGS: (&str, &str) = ("<command-args>", "</command-args>");
const SYNTHETIC_MODEL: &str = "<synthetic>";

/// The transcript at `path`, its turn over; `None` when it cannot be read.
pub fn read(path: &Path) -> Option<Vec<FeedEvent>> {
    std::fs::read_to_string(path).ok().map(|text| events(&text))
}

/// What opened `turn` (`promptId`) in the transcript at `path`, as the hook it sends.
pub fn turn_prompt(path: &Path, turn: &str) -> Option<FeedEvent> {
    let transcript = std::fs::read_to_string(path).ok()?;
    transcript
        .lines()
        .filter(|line| line.contains(turn))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|entry| entry.get("promptId").and_then(Value::as_str) == Some(turn))
        .filter(|entry| !is_aside(entry))
        .flat_map(|entry| entry_events(&entry))
        .find(FeedEvent::is_prompt)
}

/// One event per message, call, result and compaction, in order; a `Stop` ends the
/// last turn. A line that does not parse is skipped.
pub fn events(transcript: &str) -> Vec<FeedEvent> {
    let mut events: Vec<FeedEvent> = transcript
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|entry| !is_aside(entry))
        .flat_map(|entry| entry_events(&entry))
        .collect();
    events.push(FeedEvent::Stop);
    events
}

/// A subagent's thread, context Claude Code injected, a compaction's summary.
fn is_aside(entry: &Value) -> bool {
    ["isSidechain", "isMeta", "isCompactSummary"]
        .iter()
        .any(|flag| entry.get(flag).and_then(Value::as_bool) == Some(true))
}

fn entry_events(entry: &Value) -> Vec<FeedEvent> {
    match entry.get("type").and_then(Value::as_str) {
        Some("user") => user_events(entry),
        Some("assistant") => assistant_events(entry),
        Some("system")
            if entry.get("subtype").and_then(Value::as_str) == Some("compact_boundary") =>
        {
            vec![FeedEvent::Compacted]
        }
        _ => Vec::new(),
    }
}

fn user_events(entry: &Value) -> Vec<FeedEvent> {
    let blocks = match entry.pointer("/message/content") {
        Some(Value::String(text)) => return said(text).into_iter().collect(),
        Some(Value::Array(blocks)) => blocks,
        _ => return Vec::new(),
    };
    let mut events: Vec<FeedEvent> = blocks
        .iter()
        .filter(|block| kind(block) == Some("tool_result"))
        .filter_map(|block| tool_result(block, entry))
        .collect();
    let texts: Vec<&str> = blocks
        .iter()
        .filter(|block| kind(block) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect();
    if texts.iter().any(|text| text.starts_with(INTERRUPTED)) {
        events.push(FeedEvent::Stop);
    } else if !texts.is_empty() {
        events.extend(said(&texts.join("\n")));
    }
    events
}

/// A user line's text: a task notification, else what the user typed.
fn said(text: &str) -> Option<FeedEvent> {
    task_notification(text).or_else(|| typed(text).map(prompt))
}

/// What the user typed: a slash command as typed, its pastes unwrapped, nothing
/// for text Claude Code wrapped in its own tags.
fn typed(text: &str) -> Option<String> {
    let text = without_paste_tags(text);
    let text = text.trim();
    if let Some(name) = tagged(text, COMMAND_NAME) {
        let args = tagged(text, COMMAND_ARGS).unwrap_or_default();
        return Some(format!("{name} {args}").trim_end().to_owned());
    }
    (!text.is_empty() && !text.starts_with('<')).then(|| text.to_owned())
}

fn prompt(text: String) -> FeedEvent {
    FeedEvent::UserPrompt {
        prompt: text,
        images: Vec::new(),
    }
}

fn tool_result(block: &Value, entry: &Value) -> Option<FeedEvent> {
    let tool_use_id = block.get("tool_use_id")?.as_str()?.to_owned();
    if block.get("is_error").and_then(Value::as_bool) != Some(true) {
        return Some(FeedEvent::ToolDone {
            tool_use_id,
            answers: entry
                .pointer("/toolUseResult/answers")
                .and_then(Value::as_object)
                .cloned(),
            spawned: spawned(entry.get("toolUseResult")),
        });
    }
    Some(FeedEvent::ToolFailed {
        tool_use_id,
        interrupted: block
            .get("content")
            .is_some_and(|content| content.to_string().contains(INTERRUPTED_CALL)),
    })
}

/// Each line holds one block of an answer: its text, or a call.
fn assistant_events(entry: &Value) -> Vec<FeedEvent> {
    if entry.pointer("/message/model").and_then(Value::as_str) == Some(SYNTHETIC_MODEL) {
        return Vec::new();
    }
    let Some(blocks) = entry.pointer("/message/content").and_then(Value::as_array) else {
        return Vec::new();
    };
    let line = entry
        .get("uuid")
        .and_then(Value::as_str)
        .unwrap_or_default();
    blocks
        .iter()
        .enumerate()
        .filter_map(|(n, block)| match kind(block)? {
            "text" => {
                let text = block.get("text")?.as_str()?.trim();
                (!text.is_empty()).then(|| FeedEvent::Message {
                    message_id: format!("{line}/{n}"),
                    index: 0,
                    delta: text.to_owned(),
                })
            }
            "tool_use" => {
                let tool_name = block.get("name")?.as_str()?;
                Some(FeedEvent::ToolStart {
                    tool_use_id: block.get("id")?.as_str()?.to_owned(),
                    tool_name: tool_name.to_owned(),
                    tool_input: light_input(block.get("input")),
                    lines: changed_lines(tool_name, block.get("input")),
                })
            }
            _ => None,
        })
        .collect()
}

fn kind(block: &Value) -> Option<&str> {
    block.get("type").and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::background::{Spawned, TaskNotice};
    use serde_json::json;

    fn transcript(entries: &[Value]) -> String {
        entries.iter().map(|entry| format!("{entry}\n")).collect()
    }

    fn user(content: Value) -> Value {
        json!({"type": "user", "uuid": "u", "message": {"role": "user", "content": content}})
    }

    fn assistant(uuid: &str, content: Value) -> Value {
        json!({"type": "assistant", "uuid": uuid,
               "message": {"model": "claude-opus-5-5", "content": content}})
    }

    #[test]
    fn a_turn_s_prompt_is_the_line_typed_under_its_id() {
        let of_turn = |mut entry: Value, turn: &str| {
            entry["promptId"] = turn.into();
            entry
        };
        let injected = json!({"type": "user", "isMeta": true, "message": {"content": "context"}});
        let path = tempfile::NamedTempFile::new().unwrap();
        let lines = [
            of_turn(user(json!("Earlier")), "p1"),
            of_turn(injected, "p2"),
            of_turn(user(json!("What do you think of p1?")), "p2"),
            of_turn(user(json!("Typed later in the turn")), "p2"),
        ];
        std::fs::write(path.path(), transcript(&lines)).unwrap();

        let found = turn_prompt(path.path(), "p2");

        assert_eq!(found, Some(prompt("What do you think of p1?".to_owned())));
        assert_eq!(turn_prompt(path.path(), "p3"), None);
    }

    #[test]
    fn a_turn_reads_as_its_prompt_text_call_and_result() {
        let text = transcript(&[
            user(json!("Fix the pager")),
            assistant("a1", json!([{"type": "thinking", "thinking": "hm"}])),
            assistant("a2", json!([{"type": "text", "text": "Reading it."}])),
            assistant(
                "a3",
                json!([{"type": "tool_use", "id": "t1", "name": "Write",
                        "input": {"file_path": "/r/a.rs", "content": "fn main() {}"}}]),
            ),
            user(json!([{"type": "tool_result", "tool_use_id": "t1", "content": "ok"}])),
        ]);

        assert_eq!(
            events(&text),
            [
                prompt("Fix the pager".to_owned()),
                FeedEvent::Message {
                    message_id: "a2/0".to_owned(),
                    index: 0,
                    delta: "Reading it.".to_owned(),
                },
                FeedEvent::ToolStart {
                    tool_use_id: "t1".to_owned(),
                    tool_name: "Write".to_owned(),
                    tool_input: json!({"file_path": "/r/a.rs"}),
                    lines: None,
                },
                FeedEvent::ToolDone {
                    tool_use_id: "t1".to_owned(),
                    answers: None,
                    spawned: Spawned::default(),
                },
                FeedEvent::Stop,
            ]
        );
    }

    #[test]
    fn a_result_names_what_its_call_spawned_and_a_task_notification_reads_as_one() {
        let mut result =
            user(json!([{"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]));
        result["toolUseResult"] =
            json!({"status": "completed", "agentId": "a1", "totalToolUseCount": 6});
        let text = transcript(&[
            result,
            user(json!(
                "<task-notification>\n<task-id>b1</task-id>\n<status>completed</status>\n<summary>Background command \"Run\" completed (exit code 0)</summary>\n</task-notification>"
            )),
        ]);

        assert_eq!(
            events(&text),
            [
                FeedEvent::ToolDone {
                    tool_use_id: "t1".to_owned(),
                    answers: None,
                    spawned: Spawned {
                        background_task: None,
                        agent_id: Some("a1".to_owned()),
                        agent_calls: Some(6),
                    },
                },
                FeedEvent::TaskNotice(TaskNotice {
                    task_id: "b1".to_owned(),
                    status: "completed".to_owned(),
                    summary: "Background command \"Run\" completed (exit code 0)".to_owned(),
                }),
                FeedEvent::Stop,
            ]
        );
    }

    #[test]
    fn what_the_user_did_not_type_is_skipped_and_a_command_reads_as_typed() {
        let mut meta = user(json!("Base directory for this skill"));
        meta["isMeta"] = json!(true);
        let mut side = assistant("s", json!([{"type": "text", "text": "sub agent"}]));
        side["isSidechain"] = json!(true);
        let text = transcript(&[
            meta,
            side,
            user(json!(
                "<local-command-stdout>Compacted</local-command-stdout>"
            )),
            user(json!(
                "<command-name>/model</command-name>\n<command-args>sonnet</command-args>"
            )),
            json!({"type": "system", "subtype": "compact_boundary"}),
        ]);

        assert_eq!(
            events(&text),
            [
                prompt("/model sonnet".to_owned()),
                FeedEvent::Compacted,
                FeedEvent::Stop
            ]
        );
    }

    #[test]
    fn a_prompt_that_opens_on_a_paste_is_kept_unwrapped() {
        let text = transcript(&[user(json!(
            "<pasted_content id=\"35ff\">\nThe pager hangs\n</pasted_content id=\"35ff\">\nWhy?"
        ))]);

        assert_eq!(
            events(&text),
            [
                prompt("The pager hangs\n\nWhy?".to_owned()),
                FeedEvent::Stop
            ]
        );
    }

    #[test]
    fn an_interrupted_call_fails_as_interrupted_and_ends_the_turn() {
        let text = transcript(&[user(json!([
            {"type": "tool_result", "tool_use_id": "t1", "is_error": true,
             "content": [{"type": "text", "text": "[Request interrupted by user for tool use]"}]},
            {"type": "text", "text": "[Request interrupted by user for tool use]"},
        ]))]);

        assert_eq!(
            events(&text),
            [
                FeedEvent::ToolFailed {
                    tool_use_id: "t1".to_owned(),
                    interrupted: true,
                },
                FeedEvent::Stop,
                FeedEvent::Stop,
            ]
        );
    }
}
