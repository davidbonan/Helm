//! One phone following one pane's conversation (specs/conversation.md §7): the
//! session the agent watcher resolved, its transcript read whole then tailed, the
//! screen read for the menu Claude waits on, and the menu answered in a closed
//! loop. Never claims the phone's size: the Mac keeps its own.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Dimensions;

use crate::agent_watch::claude_session::{SessionPaths, CLAUDE_AGENT};
use crate::conversation::commands::{slash_commands, SlashCommand};
use crate::conversation::prompt::{
    next_step, prompt, Keystroke, OptionStyle, Prompt, PromptKind, Step,
};
use crate::conversation::render::{is_image, Renderer, Scope};
use crate::conversation::screen::{read_screen, Menu, ScreenState};
use crate::conversation::tail::Tail;
use crate::conversation::tier::{Tier, Unavailable};
use crate::conversation::transcript::Transcript;
use crate::remote::links::Tapped;
use crate::remote::protocol::{QuickKey, ToPhone, WireEntry, WirePrompt};
use crate::remote::registry::{ExposedPane, Registry};
use crate::terminal::pane::{PaneHandle, PaneUid};
use crate::terminal::screen::screen_text;

/// Transcript and screen read at most this often: `chat_prompt` stays ≤ 10/s.
const REFRESH: Duration = Duration::from_millis(100);
/// Entries sent when the phone starts following.
const FIRST_ENTRIES: usize = 40;
const MAX_HISTORY_PAGE: usize = 100;
/// How long a closed-loop step waits for the cursor to reach the next option.
const STEP_TIMEOUT: Duration = Duration::from_secs(1);
const STEP_POLL: Duration = Duration::from_millis(20);

const MENU_CHANGED: &str = "the menu changed";
const CURSOR_STUCK: &str = "the cursor did not move";
const NOT_OFFERED: &str = "this answer is not offered";
const PANE_GONE: &str = "the pane is gone";

pub struct ChatFollow {
    id: u64,
    uid: PaneUid,
    worktree: PathBuf,
    home: PathBuf,
    /// Holds the pane's tier: a lowered one outlives this follow.
    registry: Registry,
    session: Option<FollowedSession>,
    sent_meta: Option<ToPhone>,
    sent_prompt: Option<ToPhone>,
    refreshed: Option<Instant>,
}

/// What one session reads and what the phone holds of it.
struct FollowedSession {
    paths: SessionPaths,
    tail: Tail,
    transcript: Transcript,
    renderer: Renderer,
    commands: Vec<SlashCommand>,
    /// The phone holds the entries from this index on: the first ones sent, then
    /// the pages of history above them.
    first_held: usize,
    /// The first `chat_entries` went out.
    started: bool,
}

impl FollowedSession {
    fn new(id: u64, paths: SessionPaths, worktree: &Path, home: &Path) -> Self {
        let scope = Scope {
            pane: id,
            worktree: worktree.to_path_buf(),
            cwd: paths.cwd.clone(),
            home: home.to_path_buf(),
        };
        Self {
            tail: Tail::new(paths.transcript.clone()),
            transcript: Transcript::new(paths.cwd.clone(), home.to_path_buf()),
            renderer: Renderer::new(scope),
            commands: slash_commands(&paths.cwd, &paths.config),
            paths,
            first_held: 0,
            started: false,
        }
    }

    /// The new complete lines read; the indices of the entries they added or changed.
    fn read_new_lines(&mut self) -> ReadLines {
        let new = self.tail.read_new_lines();
        let mut changed = BTreeSet::new();
        for line in &new.lines {
            changed.extend(self.transcript.ingest(line));
        }
        ReadLines {
            restarted: new.restarted,
            changed,
        }
    }

    fn entries_message(&mut self, id: u64, indices: impl IntoIterator<Item = usize>) -> ToPhone {
        let entries = indices
            .into_iter()
            .map(|index| {
                let entry = &self.transcript.entries()[index];
                WireEntry::of(index, self.renderer.entry(entry))
            })
            .collect();
        ToPhone::ChatEntries {
            id,
            total: self.transcript.entries().len(),
            entries,
        }
    }

    /// The last entries on the first read, then the new ones and those the phone
    /// holds that changed.
    fn unsent_entries(&mut self, changed: &BTreeSet<usize>) -> Option<Vec<usize>> {
        let total = self.transcript.entries().len();
        if !self.started {
            self.started = true;
            self.first_held = total.saturating_sub(FIRST_ENTRIES);
            return Some((self.first_held..total).collect());
        }
        let unsent: Vec<usize> = changed.range(self.first_held..).copied().collect();
        (!unsent.is_empty()).then_some(unsent)
    }
}

struct ReadLines {
    restarted: bool,
    changed: BTreeSet<usize>,
}

/// What a closed loop answers.
enum Answer {
    Option(usize),
    Decline,
}

impl ChatFollow {
    pub fn new(registry: Registry, pane: &ExposedPane) -> Self {
        Self {
            id: pane.uid.get(),
            uid: pane.uid,
            worktree: pane.worktree.clone(),
            home: std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default(),
            registry,
            session: None,
            sent_meta: None,
            sent_prompt: None,
            refreshed: None,
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// What changed since the last refresh, at most every [`REFRESH`]: the session
    /// followed, its new entries, the tier and the menu Claude waits on.
    pub fn refresh(&mut self, pane: &ExposedPane) -> Vec<ToPhone> {
        if self.refreshed.is_some_and(|at| at.elapsed() < REFRESH) {
            return Vec::new();
        }
        self.refreshed = Some(Instant::now());
        let mut messages = Vec::new();
        messages.extend(self.follow_session());
        messages.extend(self.read_entries());
        messages.extend(self.changed_meta());
        messages.extend(self.changed_prompt(&pane.handle));
        messages
    }

    /// A page of `count` entries before index `before`.
    pub fn history(&mut self, before: usize, count: usize) -> Option<ToPhone> {
        let session = self.session.as_mut()?;
        let end = before.min(session.transcript.entries().len());
        let start = end.saturating_sub(count.min(MAX_HISTORY_PAGE));
        session.first_held = session.first_held.min(start);
        Some(session.entries_message(self.id, start..end))
    }

    /// Answers the menu `menu` names with its option `option`; a stopped loop
    /// lowers the tier and says why.
    pub fn choose(&mut self, pane: &ExposedPane, menu: &str, option: usize) -> Option<ToPhone> {
        self.answer(pane, menu, Answer::Option(option))
    }

    pub fn decline(&mut self, pane: &ExposedPane, menu: &str) -> Option<ToPhone> {
        self.answer(pane, menu, Answer::Decline)
    }

    /// The file a chat link outside the worktree names, opened by a grant minted now.
    pub fn open_link(&self, link: usize) -> Option<ToPhone> {
        let tapped = self.session.as_ref()?.renderer.outside_link(link)?.clone();
        ToPhone::link(self.id, tapped, |file| self.registry.grant(self.uid, file))
    }

    /// The grant a thumbnail outside the worktree loads its image by.
    pub fn thumb(&self, link: usize) -> Option<ToPhone> {
        let tapped = self.session.as_ref()?.renderer.outside_link(link)?;
        let Tapped::Elsewhere(file) = &tapped.target else {
            return None;
        };
        if !is_image(file) {
            return None;
        }
        Some(ToPhone::ChatThumb {
            id: self.id,
            link,
            grant: self.registry.grant(self.uid, file.clone()),
        })
    }

    /// Follows the pane's session as resolved now; a new one starts the feed over.
    fn follow_session(&mut self) -> Option<ToPhone> {
        let paths = match self.resolve_session() {
            Ok(paths) => paths,
            Err(reason) => {
                self.registry.follow_chat_session(self.uid, Err(reason));
                return None;
            }
        };
        self.registry
            .follow_chat_session(self.uid, Ok(&session_id(&paths.transcript)));
        if self
            .session
            .as_ref()
            .is_some_and(|followed| followed.paths.transcript == paths.transcript)
        {
            return None;
        }
        let replaced = self.session.is_some();
        self.session = Some(FollowedSession::new(
            self.id,
            paths,
            &self.worktree,
            &self.home,
        ));
        replaced.then_some(ToPhone::ChatReset { id: self.id })
    }

    fn resolve_session(&self) -> Result<SessionPaths, Unavailable> {
        let agent = self
            .registry
            .agents()
            .into_iter()
            .find(|agent| agent.pane.uid == self.uid)
            .and_then(|agent| agent.reading.agent);
        if agent != Some(CLAUDE_AGENT) {
            return Err(Unavailable::NotClaude);
        }
        let paths = self
            .registry
            .session(self.uid)
            .ok_or(Unavailable::NoSession)?;
        if !paths.transcript.is_file() {
            return Err(Unavailable::NoTranscript);
        }
        Ok(paths)
    }

    /// The transcript's new lines as `chat_entries`; a shrunk file starts over.
    fn read_entries(&mut self) -> Vec<ToPhone> {
        let Some(session) = self.session.as_mut() else {
            return Vec::new();
        };
        let mut messages = Vec::new();
        let mut read = session.read_new_lines();
        if read.restarted {
            let paths = session.paths.clone();
            *session = FollowedSession::new(self.id, paths, &self.worktree, &self.home);
            messages.push(ToPhone::ChatReset { id: self.id });
            read = session.read_new_lines();
        }
        if session.transcript.is_unrecognized() {
            self.registry
                .lower_chat_tier(self.uid, Tier::TerminalOnly(Unavailable::UnknownFormat));
        }
        if let Some(indices) = session.unsent_entries(&read.changed) {
            messages.push(session.entries_message(self.id, indices));
        }
        messages
    }

    fn changed_meta(&mut self) -> Option<ToPhone> {
        let commands = self
            .session
            .as_ref()
            .map_or(&[][..], |session| &session.commands);
        let meta = ToPhone::chat_meta(self.id, self.registry.chat_tier(self.uid), commands);
        if self.sent_meta.as_ref() == Some(&meta) {
            return None;
        }
        self.sent_meta = Some(meta.clone());
        Some(meta)
    }

    fn changed_prompt(&mut self, handle: &PaneHandle) -> Option<ToPhone> {
        let session = self.session.as_mut()?;
        let screen = screen_state(handle, &self.home);
        let tier = self.registry.chat_tier(self.uid);
        let sheet = screen.menu.as_ref().map(|menu| {
            let shown = prompt(&session.transcript, menu, tier);
            let head = session
                .renderer
                .prompt_head(&shown, menu, session.transcript.entries());
            WirePrompt::of(&shown, head)
        });
        let message = ToPhone::ChatPrompt {
            id: self.id,
            activity: screen.activity,
            working: screen.working,
            prompt: sheet,
        };
        if self.sent_prompt.as_ref() == Some(&message) {
            return None;
        }
        self.sent_prompt = Some(message.clone());
        Some(message)
    }

    fn answer(&mut self, pane: &ExposedPane, menu: &str, answer: Answer) -> Option<ToPhone> {
        let reason = self
            .answer_in_closed_loop(&pane.handle, menu, answer)
            .err()?;
        self.registry
            .lower_chat_tier(self.uid, Tier::MenusInTerminal);
        Some(ToPhone::ChooseFailed {
            id: self.id,
            reason,
        })
    }

    /// The closed loop of §5: the menu still shown, the answer one it offers, each
    /// cursor move seen on screen before the next key.
    fn answer_in_closed_loop(
        &self,
        handle: &PaneHandle,
        key: &str,
        answer: Answer,
    ) -> Result<(), &'static str> {
        let screen = screen_state(handle, &self.home);
        let menu = screen.showing(key).ok_or(MENU_CHANGED)?;
        let offered = self.offered_prompt(menu).ok_or(NOT_OFFERED)?;
        let target = match answer {
            Answer::Option(index) => offered
                .options
                .iter()
                .any(|option| option.index == index)
                .then_some(index),
            Answer::Decline if offered.decline.is_some() => {
                return type_keys(handle, &QuickKey::Escape.bytes());
            }
            Answer::Decline => offered
                .options
                .iter()
                .find(|option| option.style == OptionStyle::Danger)
                .map(|option| option.index),
        };
        let target = target.ok_or(NOT_OFFERED)?;
        let mut menu = menu.clone();
        loop {
            match next_step(&menu, target).ok_or(NOT_OFFERED)? {
                Step::Select(keystroke) => return type_keys(handle, &keystroke_bytes(keystroke)),
                Step::Move { keystroke, cursor } => {
                    type_keys(handle, &keystroke_bytes(keystroke))?;
                    menu = self.wait_for_cursor(handle, key, cursor)?;
                }
            }
        }
    }

    /// The prompt for `menu` when helm answers it: buttons, not *Answer in terminal*.
    fn offered_prompt(&self, menu: &Menu) -> Option<Prompt> {
        let transcript = &self.session.as_ref()?.transcript;
        let shown = prompt(transcript, menu, self.registry.chat_tier(self.uid));
        (shown.kind != PromptKind::InTerminal).then_some(shown)
    }

    /// The menu once its cursor sits on `cursor`, re-reading the grid.
    fn wait_for_cursor(
        &self,
        handle: &PaneHandle,
        key: &str,
        cursor: usize,
    ) -> Result<Menu, &'static str> {
        let deadline = Instant::now() + STEP_TIMEOUT;
        loop {
            let screen = screen_state(handle, &self.home);
            match screen.showing(key) {
                Some(menu) if menu.cursor == cursor => return Ok(menu.clone()),
                Some(_) if Instant::now() >= deadline => return Err(CURSOR_STUCK),
                None if Instant::now() >= deadline => return Err(MENU_CHANGED),
                _ => std::thread::sleep(STEP_POLL),
            }
        }
    }
}

/// The transcript's file name is its session id.
fn session_id(transcript: &Path) -> String {
    transcript
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The pane's screen read as text, the grid lock held only while copying it.
fn screen_state(handle: &PaneHandle, home: &Path) -> ScreenState {
    let (rows, cols) = {
        let term = handle.grid().lock();
        (screen_text(&term), term.columns())
    };
    read_screen(&rows, cols, home)
}

fn keystroke_bytes(keystroke: Keystroke) -> Vec<u8> {
    match keystroke {
        Keystroke::Up => QuickKey::Up.bytes(),
        Keystroke::Down => QuickKey::Down.bytes(),
        Keystroke::Enter => QuickKey::Enter.bytes(),
        Keystroke::Space => b" ".to_vec(),
    }
}

fn type_keys(handle: &PaneHandle, bytes: &[u8]) -> Result<(), &'static str> {
    handle.feed(bytes).map_err(|_| PANE_GONE)
}
