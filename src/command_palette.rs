//! Command palette (`Cmd+P`, keybindings.md §1): a curated list of commands, some
//! of which open a screen of their own in the same window — the breadcrumb is the
//! trail of screens entered. Holds the navigation state (ranking: [`crate::fuzzy`]);
//! what a command does and which ones apply belong to the app.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    SwitchTo,
    RunningServers,
    RunServer,
    RelaunchServer,
    StopServer,
    StashChanges,
    Stashes,
    Pull,
    Push,
    ForcePush,
    Fetch,
    CheckoutBranch,
    CreateWorktree,
    DeleteWorktree,
    OpenInEditor,
    RevealInFinder,
    CopyPath,
    PullRequests,
    Agents,
    LaunchWorkflow,
    ContinueWorkflow,
    NextWorkflowStep,
    StopWorkflow,
    OpenOnPhone,
    StopPhoneAccess,
    ToggleChat,
    MoveSession,
    ToggleTheme,
    SetUpWithAgent,
    SendFeedback,
    WhatsNew,
}

impl Command {
    /// Listing order on the `Commands` screen.
    pub const ALL: [Self; 31] = [
        Self::SwitchTo,
        Self::RunningServers,
        Self::RunServer,
        Self::RelaunchServer,
        Self::StopServer,
        Self::StashChanges,
        Self::Stashes,
        Self::Pull,
        Self::Push,
        Self::ForcePush,
        Self::Fetch,
        Self::CheckoutBranch,
        Self::CreateWorktree,
        Self::DeleteWorktree,
        Self::OpenInEditor,
        Self::RevealInFinder,
        Self::CopyPath,
        Self::PullRequests,
        Self::Agents,
        Self::LaunchWorkflow,
        Self::ContinueWorkflow,
        Self::NextWorkflowStep,
        Self::StopWorkflow,
        Self::OpenOnPhone,
        Self::StopPhoneAccess,
        Self::ToggleChat,
        Self::MoveSession,
        Self::ToggleTheme,
        Self::SetUpWithAgent,
        Self::SendFeedback,
        Self::WhatsNew,
    ];

    /// Persisted key of the command's usage: stable across renames and reorders.
    pub fn id(self) -> &'static str {
        match self {
            Self::SwitchTo => "switch-to",
            Self::RunningServers => "running-servers",
            Self::RunServer => "run-server",
            Self::RelaunchServer => "relaunch-server",
            Self::StopServer => "stop-server",
            Self::StashChanges => "stash-changes",
            Self::Stashes => "stashes",
            Self::Pull => "pull",
            Self::Push => "push",
            Self::ForcePush => "force-push",
            Self::Fetch => "fetch",
            Self::CheckoutBranch => "checkout-branch",
            Self::CreateWorktree => "create-worktree",
            Self::DeleteWorktree => "delete-worktree",
            Self::OpenInEditor => "open-in-editor",
            Self::RevealInFinder => "reveal-in-finder",
            Self::CopyPath => "copy-path",
            Self::PullRequests => "pull-requests",
            Self::Agents => "agents",
            Self::LaunchWorkflow => "launch-workflow",
            Self::ContinueWorkflow => "continue-workflow",
            Self::NextWorkflowStep => "next-workflow-step",
            Self::StopWorkflow => "stop-workflow",
            Self::OpenOnPhone => "open-on-phone",
            Self::StopPhoneAccess => "stop-phone-access",
            Self::ToggleChat => "toggle-chat",
            Self::MoveSession => "move-session",
            Self::ToggleTheme => "toggle-theme",
            Self::SetUpWithAgent => "set-up-with-agent",
            Self::SendFeedback => "send-feedback",
            Self::WhatsNew => "whats-new",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SwitchTo => Screen::SwitchTo.title(),
            Self::RunningServers => Screen::RunningServers.title(),
            Self::RunServer => "Run server",
            Self::RelaunchServer => "Relaunch server",
            Self::StopServer => "Stop server",
            Self::StashChanges => "Stash changes",
            Self::Stashes => Screen::Stashes.title(),
            Self::Pull => "Pull",
            Self::Push => "Push",
            Self::ForcePush => "Force push…",
            Self::Fetch => "Fetch",
            Self::CheckoutBranch => Screen::Branches.title(),
            Self::CreateWorktree => "Create worktree…",
            Self::DeleteWorktree => "Delete worktree from disk",
            Self::OpenInEditor => Screen::Editors.title(),
            Self::RevealInFinder => "Reveal in Finder",
            Self::CopyPath => "Copy path",
            Self::PullRequests => Screen::PullRequests.title(),
            Self::Agents => Screen::Agents.title(),
            Self::LaunchWorkflow => Screen::Workflows.title(),
            Self::ContinueWorkflow => "Continue workflow",
            Self::NextWorkflowStep => "Next workflow step",
            Self::StopWorkflow => "Stop workflow",
            Self::OpenOnPhone => "Open on phone",
            Self::StopPhoneAccess => "Stop phone access",
            Self::ToggleChat => "Toggle Chat / Terminal",
            Self::MoveSession => Screen::Hosts.title(),
            Self::ToggleTheme => "Toggle light / dark theme",
            Self::SetUpWithAgent => "Set up with an agent",
            Self::SendFeedback => "Send feedback…",
            Self::WhatsNew => "What\u{2019}s new",
        }
    }

    pub fn opened_screen(self) -> Option<Screen> {
        match self {
            Self::SwitchTo => Some(Screen::SwitchTo),
            Self::RunningServers => Some(Screen::RunningServers),
            Self::Stashes => Some(Screen::Stashes),
            Self::CheckoutBranch => Some(Screen::Branches),
            Self::OpenInEditor => Some(Screen::Editors),
            Self::PullRequests => Some(Screen::PullRequests),
            Self::Agents => Some(Screen::Agents),
            Self::LaunchWorkflow => Some(Screen::Workflows),
            Self::MoveSession => Some(Screen::Hosts),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Commands,
    SwitchTo,
    RunningServers,
    Stashes,
    Branches,
    Editors,
    PullRequests,
    Agents,
    Workflows,
    Hosts,
}

impl Screen {
    pub fn title(self) -> &'static str {
        match self {
            Self::Commands => "Commands",
            Self::SwitchTo => "Switch to",
            Self::RunningServers => "Running servers",
            Self::Stashes => "Stashes",
            Self::Branches => "Checkout branch",
            Self::Editors => "Open in editor",
            Self::PullRequests => "Pull requests",
            Self::Agents => "Agents",
            Self::Workflows => "Launch workflow",
            Self::Hosts => "Move session to",
        }
    }

    pub fn query_hint(self) -> &'static str {
        match self {
            Self::Commands => "Type a command…",
            Self::SwitchTo => "Filter by project, branch or folder…",
            Self::RunningServers => "Filter by project, branch, port or command…",
            Self::Stashes => "Filter stashes…",
            Self::Branches => "Filter branches…",
            Self::Editors => "Filter editors…",
            Self::PullRequests => "Filter by title, number, author or branch…",
            Self::Agents => "Filter by agent, project or tab…",
            Self::Workflows => "Filter workflows…",
            Self::Hosts => "Filter hosts…",
        }
    }

    pub fn empty_text(self) -> &'static str {
        match self {
            Self::Commands => "No command available here.",
            Self::SwitchTo => "No project is open.",
            Self::RunningServers => "No server is running.",
            Self::Stashes => "No stash in this repository.",
            Self::Branches => "No other branch to check out.",
            Self::Editors => "No editor available.",
            Self::PullRequests => "No open pull request.",
            Self::Agents => "No agent is running.",
            Self::Workflows => "No workflow ready — add one in Preferences › Workflows.",
            Self::Hosts => "This session cannot move.",
        }
    }
}

#[derive(Debug, Default)]
pub struct CommandPalette {
    /// Screens entered past `Commands`, innermost last.
    entered: Vec<Entered>,
    pub query: String,
    selected: usize,
}

/// A screen entered past `Commands`, with the filter and row its parent was left on.
#[derive(Debug)]
struct Entered {
    screen: Screen,
    parent_query: String,
    parent_selected: usize,
}

impl CommandPalette {
    pub fn screen(&self) -> Screen {
        self.entered
            .last()
            .map_or(Screen::Commands, |entered| entered.screen)
    }

    pub fn trail(&self) -> impl Iterator<Item = Screen> + '_ {
        std::iter::once(Screen::Commands).chain(self.entered.iter().map(|entered| entered.screen))
    }

    pub fn enter(&mut self, screen: Screen) {
        self.entered.push(Entered {
            screen,
            parent_query: std::mem::take(&mut self.query),
            parent_selected: std::mem::take(&mut self.selected),
        });
    }

    /// Leaves the current screen for its parent, back on the row it was left from;
    /// `false` at `Commands`, where going back closes.
    pub fn back(&mut self) -> bool {
        let Some(left) = self.entered.pop() else {
            return false;
        };
        self.resume(left);
        true
    }

    /// Returns to the `depth`-th screen of the trail (`0` = `Commands`).
    pub fn back_to(&mut self, depth: usize) {
        let left = self.entered.drain(depth..).next();
        if let Some(left) = left {
            self.resume(left);
        }
    }

    fn resume(&mut self, left: Entered) {
        self.query = left.parent_query;
        self.selected = left.parent_selected;
    }

    /// The highlighted position among `len` visible rows, clamped as the list shrinks.
    pub fn selected(&self, len: usize) -> Option<usize> {
        (len > 0).then(|| self.selected.min(len - 1))
    }

    pub fn select(&mut self, position: usize) {
        self.selected = position;
    }

    pub fn select_next(&mut self, len: usize) {
        if let Some(current) = self.selected(len) {
            self.selected = (current + 1).min(len - 1);
        }
    }

    pub fn select_previous(&mut self, len: usize) {
        if let Some(current) = self.selected(len) {
            self.selected = current.saturating_sub(1);
        }
    }
}

const RECENT_LIMIT: usize = 5;
const USAGE_HALF_LIFE_SECS: f64 = 7.0 * 24.0 * 3600.0;

/// How often and how lately each command ran, keyed by `Command::id`: an unknown
/// id (a command since removed) is kept but never listed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CommandUsage(BTreeMap<String, CommandUse>);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct CommandUse {
    /// Every run counts 1, halving each `USAGE_HALF_LIFE_SECS`; valued as of `at`.
    score: f64,
    /// Unix seconds of the last run.
    at: i64,
}

impl CommandUse {
    fn score_at(self, now: i64) -> f64 {
        let elapsed = now.saturating_sub(self.at).max(0) as f64;
        self.score * 0.5f64.powf(elapsed / USAGE_HALF_LIFE_SECS)
    }
}

impl CommandUsage {
    pub fn record(&mut self, command: Command, now: i64) {
        let past = self
            .0
            .get(command.id())
            .map_or(0.0, |used| used.score_at(now));
        let used = CommandUse {
            score: past + 1.0,
            at: now,
        };
        self.0.insert(command.id().to_owned(), used);
    }

    /// The `available` commands heading the list: the last one run and the most
    /// used of the others, most recently run first.
    pub fn recent(&self, available: &[Command], now: i64) -> Vec<Command> {
        let mut used: Vec<(Command, CommandUse)> = available
            .iter()
            .filter_map(|&command| self.0.get(command.id()).map(|&used| (command, used)))
            .collect();
        used.sort_by_key(|(_, used)| std::cmp::Reverse(used.at));
        let mut others = used.split_off(used.len().min(1));
        others.sort_by(|(_, a), (_, b)| b.score_at(now).total_cmp(&a.score_at(now)));
        others.truncate(RECENT_LIMIT - 1);
        used.extend(others);
        used.sort_by_key(|(_, used)| std::cmp::Reverse(used.at));
        used.into_iter().map(|(command, _)| command).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_walks_the_trail_then_reports_the_root() {
        let mut palette = CommandPalette::default();
        palette.enter(Screen::RunningServers);
        palette.query.push_str("api");

        assert!(palette.back());
        assert_eq!(palette.screen(), Screen::Commands);
        assert!(palette.query.is_empty(), "the child's filter stays behind");
        assert!(!palette.back(), "at the root, back means close");
    }

    #[test]
    fn back_resumes_the_parent_on_the_row_and_filter_it_was_left_from() {
        let mut palette = CommandPalette::default();
        palette.query.push_str("st");
        palette.select(2);
        palette.enter(Screen::Stashes);
        assert_eq!(
            palette.selected(5),
            Some(0),
            "a screen opens on its first row"
        );
        palette.select(1);

        palette.back();

        assert_eq!(palette.query, "st");
        assert_eq!(palette.selected(5), Some(2));
    }

    #[test]
    fn a_breadcrumb_jump_resumes_that_screen_where_it_was_left() {
        let mut palette = CommandPalette::default();
        palette.select(3);
        palette.enter(Screen::SwitchTo);
        palette.select(1);
        palette.enter(Screen::Branches);

        palette.back_to(0);

        assert_eq!(palette.screen(), Screen::Commands);
        assert_eq!(palette.selected(5), Some(3));
    }

    const DAY: i64 = 24 * 3600;

    fn usage(runs: &[(Command, i64)]) -> CommandUsage {
        let mut usage = CommandUsage::default();
        for &(command, day) in runs {
            usage.record(command, day * DAY);
        }
        usage
    }

    #[test]
    fn command_ids_are_distinct() {
        let ids: std::collections::BTreeSet<&str> = Command::ALL.map(Command::id).into();
        assert_eq!(ids.len(), Command::ALL.len());
    }

    #[test]
    fn the_last_run_command_leads_even_over_a_more_used_one() {
        let usage = usage(&[
            (Command::Pull, 1),
            (Command::Pull, 1),
            (Command::Pull, 1),
            (Command::Fetch, 2),
        ]);
        assert_eq!(
            usage.recent(&Command::ALL, 2 * DAY),
            vec![Command::Fetch, Command::Pull]
        );
    }

    #[test]
    fn a_frequent_command_keeps_its_slot_over_a_later_one_off() {
        let usage = usage(&[
            (Command::Push, 1),
            (Command::Push, 1),
            (Command::Pull, 2),
            (Command::Fetch, 3),
            (Command::CopyPath, 4),
            (Command::ToggleTheme, 5),
            (Command::WhatsNew, 6),
        ]);
        let recent = usage.recent(&Command::ALL, 6 * DAY);
        assert_eq!(
            recent,
            vec![
                Command::WhatsNew,
                Command::ToggleTheme,
                Command::CopyPath,
                Command::Fetch,
                Command::Push,
            ],
            "Pull, run once, drops out before the twice-run Push"
        );
    }

    #[test]
    fn a_command_unused_for_weeks_fades_behind_recent_one_offs() {
        let usage = usage(&[
            (Command::Push, 0),
            (Command::Push, 0),
            (Command::Push, 0),
            (Command::Pull, 30),
            (Command::Fetch, 30),
            (Command::CopyPath, 30),
            (Command::ToggleTheme, 30),
            (Command::WhatsNew, 30),
        ]);
        assert!(!usage
            .recent(&Command::ALL, 30 * DAY)
            .contains(&Command::Push));
    }

    #[test]
    fn an_unavailable_command_is_never_recent() {
        let usage = usage(&[(Command::Pull, 1), (Command::Fetch, 2)]);
        assert_eq!(usage.recent(&[Command::Pull], 2 * DAY), vec![Command::Pull]);
    }

    #[test]
    fn selection_clamps_to_a_shrinking_list() {
        let mut palette = CommandPalette::default();
        palette.select(4);
        assert_eq!(palette.selected(2), Some(1));
        assert_eq!(palette.selected(0), None);
    }
}
