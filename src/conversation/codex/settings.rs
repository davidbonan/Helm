//! The model a Codex thread runs, as the daemon tells it (specs/conversation-agents.md
//! §4.3): when the thread is resumed, then each time its settings change.

use serde_json::Value;

use crate::agent_watch::claude_status::SessionStatus;

pub(super) const SETTINGS_UPDATED: &str = "thread/settings/updated";

/// The answer to `thread/resume`; `None` when it names no model.
pub(super) fn resumed_status(resumed: &Value) -> Option<SessionStatus> {
    running(&resumed["model"], &resumed["reasoningEffort"])
}

/// A [`SETTINGS_UPDATED`] notification; `None` for another one.
pub(super) fn updated_status(method: &str, params: &Value) -> Option<SessionStatus> {
    let settings = &params["threadSettings"];
    (method == SETTINGS_UPDATED)
        .then(|| running(&settings["model"], &settings["effort"]))
        .flatten()
}

fn running(model: &Value, effort: &Value) -> Option<SessionStatus> {
    Some(SessionStatus {
        model: Some(model.as_str()?.to_owned()),
        effort: effort.as_str().map(str::to_owned),
        ..SessionStatus::default()
    })
}
