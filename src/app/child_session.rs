//! `helm spawn`: a child Claude session in a new tab of its parent's worktree
//! (specs/cli.md §11).

use super::*;
use crate::child_session::{self, Spawn};
use crate::ipc::Response;

impl HelmApp {
    /// Behind what is on screen, like a background PR agent: the parent keeps working.
    pub(super) fn spawn_child_session(&mut self, spawn: Spawn, ctx: &egui::Context) -> Response {
        let Some(PaneLocation { index, .. }) = self.locate_pane(spawn.pane) else {
            return Response::Error {
                message: format!("pane {} is not a live helm pane", spawn.pane),
            };
        };
        let Some(worktree) = self.workspace.repo(index).map(|repo| repo.path.clone()) else {
            return Response::Error {
                message: "the parent's worktree left the workspace".to_owned(),
            };
        };
        let command = child_session::command(spawn.config_dir.as_deref());
        let prompt = child_session::prompt(&spawn.parent, &spawn.task);
        let pane = open_agent_terminal(ctx, &worktree, &command, &prompt);
        if self
            .append_agent_tab(index, child_session::TAB_NAME, pane)
            .is_none()
        {
            return Response::Error {
                message: "no tab could be added to the parent's worktree".to_owned(),
            };
        }
        let now = ctx.input(|i| i.time);
        self.toasts
            .success(format!("Child session started for “{}”", spawn.parent), now);
        Response::Accepted
    }
}
