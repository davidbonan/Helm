//! What a Codex thread's status line shows, as the daemon tells it
//! (specs/conversation-agents.md §4.2): the model it runs, when the thread is resumed
//! then each time its settings change, and the context it holds after each answer.

use serde_json::Value;

use crate::agent_watch::claude_status::SessionStatus;

pub(super) const SETTINGS_UPDATED: &str = "thread/settings/updated";
pub(super) const TOKEN_USAGE_UPDATED: &str = "thread/tokenUsage/updated";

/// `known` with the model the answer to `thread/resume` names; `None` when it names none.
pub(super) fn resumed_status(
    known: Option<&SessionStatus>,
    resumed: &Value,
) -> Option<SessionStatus> {
    running(known, &resumed["model"], &resumed["reasoningEffort"])
}

/// `known` with what a notification changes of it; `None` when it changes nothing.
pub(super) fn updated_status(
    known: Option<&SessionStatus>,
    method: &str,
    params: &Value,
) -> Option<SessionStatus> {
    match method {
        SETTINGS_UPDATED => {
            let settings = &params["threadSettings"];
            running(known, &settings["model"], &settings["effort"])
        }
        TOKEN_USAGE_UPDATED => {
            let usage = &params["tokenUsage"];
            Some(SessionStatus {
                context: Some(usage["last"]["totalTokens"].as_u64()?),
                compact_window: usage["modelContextWindow"].as_u64(),
                ..known.cloned().unwrap_or_default()
            })
        }
        _ => None,
    }
}

fn running(known: Option<&SessionStatus>, model: &Value, effort: &Value) -> Option<SessionStatus> {
    Some(SessionStatus {
        model: Some(model.as_str()?.to_owned()),
        effort: effort.as_str().map(str::to_owned),
        ..known.cloned().unwrap_or_default()
    })
}
