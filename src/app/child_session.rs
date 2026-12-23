//! `helm spawn` and `helm send`: a child session in a new tab of its parent's
//! worktree, and its further prompts (specs/cli.md §11).

use super::*;
use crate::child_session::report::{is_at_rest, prompts_taken};
use crate::child_session::{self, ChildRef, FollowUp, Spawn};
use crate::conversation::command::{Aim, ChatCommand};
use crate::conversation::message::Message;
use crate::ipc::Response;

impl HelmApp {
    /// Behind what is on screen, like a background PR agent: the parent keeps working.
    pub(super) fn spawn_child_session(&mut self, spawn: Spawn, ctx: &egui::Context) -> Response {
        let Some(PaneLocation { index, .. }) = self.locate_pane(spawn.pane) else {
            return refusal(format!("pane {} is not a live helm pane", spawn.pane));
        };
        let Some(worktree) = self.workspace.repo(index).map(|repo| repo.path.clone()) else {
            return refusal("the parent's worktree left the workspace");
        };
        let agent = &spawn.agent;
        let prompt = agent.prompt(&spawn.task);
        let terminal = open_agent_terminal(ctx, &worktree, &agent.command(), &prompt);
        let child = match &terminal {
            TerminalState::Live(pane) => pane.uid().get(),
            TerminalState::Failed(why) => return refusal(format!("no terminal: {why}")),
        };
        if self
            .append_agent_tab(index, child_session::TAB_NAME, terminal)
            .is_none()
        {
            return refusal("no tab could be added to the parent's worktree");
        }
        let now = ctx.input(|i| i.time);
        self.toasts.success(
            format!("{} child session started", agent.preset().name()),
            now,
        );
        if agent.reports_itself() {
            return Response::Accepted;
        }
        self.children.add(ChildRef {
            pane: spawn.pane,
            child,
        });
        Response::ChildStarted { child }
    }

    /// A child takes one prompt at a time: its report answers the last one.
    pub(super) fn send_to_child(&mut self, FollowUp { child, message }: FollowUp) -> Response {
        let ChildRef { child: uid, .. } = child;
        let pane = self
            .locate_pane(uid)
            .and_then(|PaneLocation { key, pane, .. }| {
                match self.caches.panes.get(&key)?.get(&pane)? {
                    TerminalState::Live(pane) => Some(pane),
                    TerminalState::Failed(_) => None,
                }
            });
        let (Some(expected), Some(pane)) = (self.children.prompts_of(child), pane) else {
            return refusal(child.not_found());
        };
        if child_session::is_tui_command(&message) {
            return refusal("a message to a child cannot be a command of its terminal (/, !)");
        }
        let shows_dialog = self
            .conversations
            .read(uid, |conversation| conversation.dialog_open);
        if shows_dialog == Some(true) {
            return refusal(format!(
                "a dialog is open in child {uid}'s terminal: have the user close it"
            ));
        }
        let session = self.conversations.read(uid, |conversation| {
            let feed = &conversation.feed;
            let is_at_rest = is_at_rest(feed, expected);
            let is_reachable = !conversation.ended && !conversation.reconnecting;
            (is_at_rest && is_reachable)
                .then(|| (conversation.session_id.clone(), prompts_taken(feed)))
        });
        let Some((session, taken)) = session.flatten() else {
            return refusal(format!(
                "child {uid} is still working, or gone: `helm wait {uid}` first"
            ));
        };
        let command = ChatCommand::Send(Message::from(message));
        let Ok(input) = self
            .conversations
            .command(uid, Aim::Session(&session), command)
        else {
            return refusal(format!("child {uid} moved to another session"));
        };
        self.children.expect_prompts(uid, taken + 1);
        self.chat_panes.type_input(pane, &self.conversations, input);
        Response::Accepted
    }
}

fn refusal(message: impl Into<String>) -> Response {
    Response::Error {
        message: message.into(),
    }
}
