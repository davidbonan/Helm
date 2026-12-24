//! A child's report: the last message of its turn, read in its chat.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::children::Children;
use super::ChildRef;
use crate::conversation::entry::Entry;
use crate::conversation::feed::{Feed, TurnEnd};
use crate::conversation::store::{Conversation, Conversations};

const CHECK: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub end: TurnEnd,
    /// `None` when the turn ended without a message.
    pub text: Option<String>,
}

/// Why no report will come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoReport {
    /// Its tab was closed, or it is not the caller's child.
    Unknown,
    /// Its agent left before the end of its turn.
    Exited,
    /// Its agent never took the prompt: a screen before its chat waits for the user.
    NotStarted,
    /// Its turn no longer runs, and its agent never said how it ended.
    Unsettled,
    /// Nobody waits for it any more.
    CallerGone,
}

/// How long a child may stay silent before the wait gives up.
pub struct Patience {
    /// Until its agent takes the prompt.
    pub start: Duration,
    /// Until its agent, gone, is back — a plugin loaded again reconnects — or says how
    /// a turn that no longer runs ended.
    pub settle: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(60),
            settle: Duration::from_secs(10),
        }
    }
}

/// How many prompts the feed holds: those in the terminal only count as one, the task.
pub fn prompts_taken(feed: &Feed) -> usize {
    let is_taken = |entry: &&Entry| is_prompt(entry) || matches!(entry, Entry::EarlierInTerminal);
    feed.entries().iter().filter(is_taken).count()
}

/// The child answered the prompts it was given: it may take another.
pub fn is_at_rest(feed: &Feed, prompts: usize) -> bool {
    prompts_taken(feed) >= prompts && !is_working(feed) && turn_end(feed).is_some()
}

/// In a turn, or between two: the agent goes on once its subagents are over.
fn is_working(feed: &Feed) -> bool {
    let waits_on_subagent =
        feed.turn_end() == Some(&TurnEnd::Completed) && feed.has_running_subagent();
    feed.is_working() || waits_on_subagent
}

fn is_prompt(entry: &Entry) -> bool {
    matches!(entry, Entry::User { .. })
}

enum Progress {
    Working,
    /// Its turn is over, as its agent said.
    Reported(Report),
    Quiet(Quiet),
}

/// Nothing runs, for now or for good.
#[derive(Clone, Copy, PartialEq)]
enum Quiet {
    /// The prompt is not in the chat yet.
    Untaken,
    /// The prompt is, no turn: opencode's may be read before its turn begins.
    Unsettled,
    Exited,
}

fn progress(conversation: &Conversation, prompts: usize) -> Progress {
    let feed = &conversation.feed;
    let is_taken = prompts_taken(feed) >= prompts;
    let comes_back = conversation.reconnecting && !conversation.ended;
    if comes_back || (is_taken && is_working(feed)) {
        return Progress::Working;
    }
    match turn_end(feed) {
        Some(end) if is_taken => Progress::Reported(report_of(feed, end)),
        _ if conversation.ended => Progress::Quiet(Quiet::Exited),
        _ if is_taken => Progress::Quiet(Quiet::Unsettled),
        _ => Progress::Quiet(Quiet::Untaken),
    }
}

/// How the last prompt's turn ended, as the agent told it: a prompt it refused opened
/// none.
fn turn_end(feed: &Feed) -> Option<TurnEnd> {
    let refusal = || {
        answers(feed).find_map(|entry| match entry {
            Entry::CommandFailed(said) => Some(TurnEnd::Failed(said.clone())),
            _ => None,
        })
    };
    feed.turn_end().cloned().or_else(refusal)
}

/// What came after the last prompt, the latest first.
fn answers(feed: &Feed) -> impl Iterator<Item = &Entry> {
    let entries = feed.entries().iter().rev();
    entries.take_while(|entry| !is_prompt(entry))
}

fn report_of(feed: &Feed, end: TurnEnd) -> Report {
    let text = answers(feed).find_map(|entry| match entry {
        Entry::Assistant(text) if !text.trim().is_empty() => Some(text.clone()),
        _ => None,
    });
    Report { end, text }
}

/// Blocks until the child ends the turn of its last prompt.
pub fn await_report(
    child: ChildRef,
    (children, conversations): (&Children, &Conversations),
    patience: &Patience,
    caller_gone: impl Fn() -> bool,
) -> Result<Report, NoReport> {
    let mut quiet_since: Option<(Quiet, Instant)> = None;
    loop {
        let prompts = children.prompts_of(child).ok_or(NoReport::Unknown)?;
        let progress = conversations
            .read(child.child, |conversation| progress(conversation, prompts))
            .unwrap_or(Progress::Quiet(Quiet::Untaken));
        let quiet = match progress {
            Progress::Reported(report) => return Ok(report),
            Progress::Working => None,
            Progress::Quiet(quiet) => Some(quiet),
        };
        quiet_since = quiet.map(|quiet| match quiet_since {
            Some((before, since)) if before == quiet => (quiet, since),
            _ => (quiet, Instant::now()),
        });
        match quiet_since {
            Some((Quiet::Untaken, since)) if since.elapsed() >= patience.start => {
                return Err(NoReport::NotStarted)
            }
            Some((Quiet::Exited, since)) if since.elapsed() >= patience.settle => {
                return Err(NoReport::Exited)
            }
            Some((Quiet::Unsettled, since)) if since.elapsed() >= patience.settle => {
                return Err(NoReport::Unsettled)
            }
            _ => {}
        }
        if caller_gone() {
            return Err(NoReport::CallerGone);
        }
        std::thread::sleep(CHECK);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{mpsc, Arc};

    use super::*;
    use crate::conversation::agent::Agent;
    use crate::conversation::capabilities::Capabilities;
    use crate::conversation::event::FeedEvent;
    use crate::conversation::link::fake::FakeLink;
    use crate::conversation::store::Opened;

    const CHILD: ChildRef = ChildRef { pane: 1, child: 2 };
    const SESSION: &str = "s-1";
    const AT_ONCE: Patience = Patience {
        start: Duration::ZERO,
        settle: Duration::ZERO,
    };

    struct Fixture {
        children: Children,
        conversations: Conversations,
    }

    impl Fixture {
        /// A child whose agent opened its session with `history` in it.
        fn with_history(history: Option<Vec<FeedEvent>>) -> Self {
            let fixture = Self::not_started();
            let (link, _) = mpsc::channel();
            fixture.conversations.open_session(
                CHILD.child,
                Opened {
                    agent: Agent::Codex,
                    capabilities: Capabilities::CODEX,
                    session_id: SESSION.to_owned(),
                    cwd: "/repo".into(),
                    history,
                    running: false,
                    link: Arc::new(FakeLink(link)),
                },
            );
            fixture
        }

        fn after(events: Vec<FeedEvent>) -> Self {
            Self::with_history(Some(events))
        }

        fn not_started() -> Self {
            let children = Children::default();
            children.add(CHILD);
            Self {
                children,
                conversations: Conversations::new(None, "/Users/me".into()),
            }
        }

        fn tell(&self, event: &FeedEvent) {
            self.conversations.apply(CHILD.child, SESSION, event);
        }

        /// What a wait returns at its first look; `CallerGone` when it would go on.
        fn wait(&self) -> Result<Report, NoReport> {
            self.wait_as(CHILD)
        }

        fn wait_as(&self, child: ChildRef) -> Result<Report, NoReport> {
            await_report(
                child,
                (&self.children, &self.conversations),
                &AT_ONCE,
                || true,
            )
        }
    }

    fn prompt(text: &str) -> FeedEvent {
        FeedEvent::UserPrompt {
            prompt: text.to_owned(),
            images: Vec::new(),
        }
    }

    fn says(id: &str, text: &str) -> FeedEvent {
        FeedEvent::Text {
            message_id: id.to_owned(),
            text: text.to_owned(),
        }
    }

    fn report(end: TurnEnd, text: Option<&str>) -> Result<Report, NoReport> {
        let text = text.map(str::to_owned);
        Ok(Report { end, text })
    }

    #[test]
    fn a_report_is_the_last_message_once_the_turn_is_over() {
        let child = Fixture::after(Vec::new());
        for event in [prompt("task"), says("a", "Looking."), says("b", "Done.")] {
            child.tell(&event);
        }
        assert_eq!(child.wait(), Err(NoReport::CallerGone), "it still works");

        child.tell(&FeedEvent::Stop);

        assert_eq!(child.wait(), report(TurnEnd::Completed, Some("Done.")));
    }

    #[test]
    fn a_turn_cut_short_says_how() {
        let failed = FeedEvent::TurnFailed {
            error: "usage limit".to_owned(),
        };
        for (event, end) in [
            (FeedEvent::TurnInterrupted, TurnEnd::Interrupted),
            (failed, TurnEnd::Failed("usage limit".to_owned())),
        ] {
            let child = Fixture::after(vec![prompt("task"), event]);
            assert_eq!(child.wait(), report(end, None));
        }
    }

    #[test]
    fn the_report_before_a_further_prompt_is_not_its_answer() {
        let first = vec![prompt("task"), says("a", "First."), FeedEvent::Stop];
        let child = Fixture::after(first);
        child.children.expect_prompts(CHILD.child, 2);
        assert_eq!(child.wait(), Err(NoReport::NotStarted));

        for event in [prompt("go on"), says("b", "Second."), FeedEvent::Stop] {
            child.tell(&event);
        }

        assert_eq!(child.wait(), report(TurnEnd::Completed, Some("Second.")));
    }

    #[test]
    fn a_prompt_the_agent_refused_is_a_failure_with_why() {
        let first = vec![prompt("task"), says("a", "First."), FeedEvent::Stop];
        let child = Fixture::after(first);
        child.children.expect_prompts(CHILD.child, 2);

        child.tell(&FeedEvent::MessageRefused {
            text: "go on".to_owned(),
            images: Vec::new(),
        });
        child.tell(&FeedEvent::CommandFailed {
            said: "draining".to_owned(),
        });

        let refused = TurnEnd::Failed("draining".to_owned());
        assert_eq!(child.wait(), report(refused, None));
    }

    #[test]
    fn an_unread_history_counts_as_the_task_taken() {
        let child = Fixture::with_history(None);
        child.tell(&says("a", "Done."));
        child.tell(&FeedEvent::Stop);

        assert_eq!(child.wait(), report(TurnEnd::Completed, Some("Done.")));
    }

    #[test]
    fn a_child_that_never_took_its_task_is_told_apart_from_one_that_left() {
        assert_eq!(Fixture::not_started().wait(), Err(NoReport::NotStarted));
        assert_eq!(
            Fixture::after(Vec::new()).wait(),
            Err(NoReport::NotStarted),
            "a session open on its home screen"
        );

        let left = Fixture::after(Vec::new());
        left.tell(&prompt("task"));
        left.conversations.end_session(CHILD.child, SESSION);
        assert_eq!(left.wait(), Err(NoReport::Exited));
    }

    #[test]
    fn a_task_read_before_its_turn_begins_is_no_report() {
        let child = Fixture::after(vec![prompt("task")]);
        assert_eq!(child.wait(), Err(NoReport::Unsettled));

        child.tell(&FeedEvent::TurnStarted);

        assert_eq!(child.wait(), Err(NoReport::CallerGone), "it works");
    }

    #[test]
    fn an_agent_that_leaves_while_its_daemon_is_down_is_gone() {
        let child = Fixture::after(Vec::new());
        child.tell(&prompt("task"));
        child.conversations.mark_reconnecting(CHILD.child, SESSION);
        assert_eq!(child.wait(), Err(NoReport::CallerGone), "it may come back");

        child.conversations.end_session(CHILD.child, SESSION);

        assert_eq!(child.wait(), Err(NoReport::Exited));
    }

    #[test]
    fn a_turn_that_ends_on_a_running_subagent_is_no_report() {
        use crate::conversation::background::{Spawned, TaskNotice};
        let child = Fixture::after(vec![prompt("task")]);
        let launched = Spawned {
            background_task: Some("sub-1".to_owned()),
            agent_id: Some("sub-1".to_owned()),
            agent_calls: None,
        };
        for event in [
            FeedEvent::tool_start("c-1".to_owned(), "Agent", None),
            FeedEvent::ToolDone {
                tool_use_id: "c-1".to_owned(),
                answers: None,
                spawned: launched,
            },
            says("a", "I wait for my subagent."),
            FeedEvent::Stop,
        ] {
            child.tell(&event);
        }
        assert_eq!(child.wait(), Err(NoReport::CallerGone));

        for event in [
            FeedEvent::TaskNotice(TaskNotice {
                task_id: "sub-1".to_owned(),
                grouped_with: Vec::new(),
                status: "completed".to_owned(),
                summary: String::new(),
            }),
            says("b", "Done."),
            FeedEvent::Stop,
        ] {
            child.tell(&event);
        }

        assert_eq!(child.wait(), report(TurnEnd::Completed, Some("Done.")));
    }

    #[test]
    fn an_agent_that_leaves_after_its_turn_still_reported() {
        let done = vec![prompt("task"), says("a", "Done."), FeedEvent::Stop];
        let child = Fixture::after(done);

        child.conversations.end_session(CHILD.child, SESSION);

        assert_eq!(child.wait(), report(TurnEnd::Completed, Some("Done.")));
    }

    #[test]
    fn only_its_parent_reaches_a_child_whose_tab_is_open() {
        let done = vec![prompt("task"), says("a", "Done."), FeedEvent::Stop];
        let child = Fixture::after(done);
        let stranger = ChildRef { pane: 9, ..CHILD };
        assert_eq!(child.wait_as(stranger), Err(NoReport::Unknown));

        child.children.retain(&Default::default());

        assert_eq!(child.wait(), Err(NoReport::Unknown));
    }
}
