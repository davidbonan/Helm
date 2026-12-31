//! What helm knows of the panes whose session runs on the host, as each one's
//! `helm host attach` tells it (specs/hosts.md §8).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::following::{Following, SessionFiles};
use super::wire::HostedAgent;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "news", rename_all = "snake_case")]
pub enum HostNews {
    Reached,
    OutOfReach,
    Agent {
        agent: HostedAgent,
    },
    /// The session is over: the pane is its shell's again.
    Ended {
        /// When it did not end well.
        why: Option<String>,
    },
}

/// Shared by the control socket, the agent watcher and the UI.
#[derive(Clone, Default)]
pub struct HostedPanes(Arc<Mutex<HashMap<u64, HostedPane>>>);

#[derive(Clone, Default)]
pub struct HostedPane {
    pub agent: Option<HostedAgent>,
    pub is_out_of_reach: bool,
    pub has_ended: bool,
    pub why_it_ended: Option<String>,
    /// The user wrote to it.
    pub has_begun: bool,
    following: Option<Following>,
}

impl HostedPane {
    /// Claude Code's own id of the session, once it told it.
    pub fn session_id(&self) -> Option<&str> {
        let session = self.agent.as_ref()?.session.as_ref()?;
        session.get("sessionId")?.as_str()
    }
}

impl HostedPanes {
    pub fn hear(&self, pane: u64, news: HostNews) {
        let mut panes = self.panes();
        let hosted = panes.entry(pane).or_default();
        match news {
            HostNews::Reached => hosted.is_out_of_reach = false,
            HostNews::OutOfReach => hosted.is_out_of_reach = true,
            HostNews::Agent { agent } => hosted.agent = Some(agent),
            HostNews::Ended { why } => {
                hosted.agent = None;
                hosted.has_ended = true;
                hosted.why_it_ended = why;
            }
        }
    }

    /// Told by the one of this Mac and the one of the host that is not, or no longer, the
    /// session of `pane`: they are the same one, twice.
    pub fn is_double(&self, pane: u64, comes_from_host: bool) -> bool {
        self.panes().contains_key(&pane) != comes_from_host
    }

    /// The hooks of `pane`'s session pace `following` from now on.
    pub fn follow(&self, pane: u64, following: Following) {
        self.panes().entry(pane).or_default().following = Some(following);
    }

    /// Before a turn, returns once the agent sees this Mac's files as they are.
    pub fn pace(&self, pane: u64, hook: &Value) {
        let event = hook.get("hook_event_name").and_then(Value::as_str);
        if let Some(hosted) = self.panes().get_mut(&pane) {
            hosted.has_begun |= event == Some("UserPromptSubmit");
        }
        let Some(hosted) = self.get(pane) else {
            return;
        };
        let Some(following) = hosted.following else {
            return;
        };
        let session = hook.get("session_id").and_then(Value::as_str);
        let files = session
            .zip(hosted.agent)
            .map(|(session, agent)| SessionFiles {
                config: agent.config,
                session: session.to_owned(),
            });
        match event {
            Some("UserPromptSubmit") => following.turn_started(),
            Some("PostToolUse" | "PostToolUseFailure") => following.changed(),
            Some("Stop" | "StopFailure" | "SessionEnd") => following.turn_ended(files),
            _ => {}
        }
    }

    /// The session of `pane` began before it came there, or before this helm did.
    pub fn go_on(&self, pane: u64) {
        self.panes().entry(pane).or_default().has_begun = true;
    }

    pub fn get(&self, pane: u64) -> Option<HostedPane> {
        self.panes().get(&pane).cloned()
    }

    pub fn forget(&self, pane: u64) {
        self.panes().remove(&pane);
    }

    fn panes(&self) -> MutexGuard<'_, HashMap<u64, HostedPane>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
