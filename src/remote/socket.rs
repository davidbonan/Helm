//! One connected phone (specs/remote.md §6): a single thread alternates between
//! reading its messages (short read timeout) and pushing what changed — the agent
//! list and the watched screen or followed conversation, at most every [`FRAME`]. Pings both ways tell a
//! lost phone from an idle one.

use std::collections::{HashMap, HashSet};
use std::io;
use std::time::{Duration, Instant};

use crate::conversation::agent::Agent;
use crate::conversation::command::{Aim, ChatCommand, PaneInput};
use crate::conversation::commands::answers_in_terminal;
use crate::conversation::message::Message;
use crate::conversation::resume::asks_for_the_picker;
use crate::conversation::typist::ChatTypist;
use crate::remote::chat::ChatFollow;
use crate::remote::files::{listing, open_asked, FileAsked};
use crate::remote::launch::Launcher;
use crate::remote::link::{PhoneLink, Received};
use crate::remote::links::tapped;
use crate::remote::protocol::{AgentRow, FromPhone, PageTheme, ProjectRow, Targets, ToPhone};
use crate::remote::registry::{ExposedPane, Registry};
use crate::remote::server::PhoneServices;
use crate::remote::transfer::{Downloads, Outgoing, Uploads};
use crate::remote::uploads::{hand_to_agent, UploadsFolder};
use crate::terminal::emu::wheel_bytes;
use crate::terminal::links::{link_on_screen, rows_around};
use crate::terminal::pane::{PaneHandle, PaneUid};
use crate::terminal::screen::{history, screen};
use crate::terminal::sizing::GridSize;

pub const READ_TIMEOUT: Duration = Duration::from_millis(100);

const FRAME: Duration = Duration::from_millis(100);

/// While the phone drives the pane (swipe, keys), its frames follow at display pace:
/// a swipe answered at [`FRAME`] reads as a slideshow.
const DRIVEN_FRAME: Duration = Duration::from_millis(16);

/// How long after the phone's last input the frames keep that pace.
const DRIVEN_FOR: Duration = Duration::from_millis(600);

const PING_EVERY: Duration = Duration::from_secs(3);

/// A phone answering no ping for this long is gone: its pane gets its size back.
const SILENT_FOR: Duration = Duration::from_secs(10);

/// Scrollback lines a single `history` request may ask for.
const MAX_HISTORY_PAGE: usize = 500;

/// Wheel lines a single `scroll` may send.
const MAX_SCROLL_LINES: i32 = 100;

/// While a file is on its way to the phone, the loop barely waits for messages.
const SENDING_WAIT: Duration = Duration::from_millis(1);

pub struct PhoneSocket<L: PhoneLink> {
    link: L,
    registry: Registry,
    launcher: Launcher,
    uploads_folder: UploadsFolder,
    downloads: Downloads,
    uploads: Uploads,
    /// Panes this phone launched: watchable before their agent shows (§7.2).
    launched: HashSet<u64>,
    watched: Option<u64>,
    /// The watched pane's Claude session ran at the last push: its start is told once.
    is_session_live: bool,
    /// The pane whose conversation the phone follows instead of a watched screen.
    chat: Option<ChatFollow>,
    /// The watched or followed pane, as the agent watcher counts it seen.
    seen: Option<PaneUid>,
    /// The phone's screen in cells: the watched pane takes it while the phone drives.
    phone_size: GridSize,
    sent_theme: Option<PageTheme>,
    sent_agents: Option<Vec<AgentRow>>,
    sent_targets: Option<Targets>,
    sent_projects: Option<Vec<ProjectRow>>,
    sent_screen: Option<ToPhone>,
    last_push: Option<Instant>,
    driven_until: Option<Instant>,
    /// Each pane's chat input, typed in order.
    typists: HashMap<u64, ChatTypist>,
    pinged: Instant,
    heard: Instant,
}

impl<L: PhoneLink> PhoneSocket<L> {
    pub fn new(link: L, services: &PhoneServices) -> Self {
        Self {
            link,
            registry: services.registry.clone(),
            launcher: services.launcher.clone(),
            uploads_folder: services.uploads.clone(),
            downloads: Downloads::default(),
            uploads: Uploads::default(),
            launched: HashSet::new(),
            watched: None,
            is_session_live: false,
            chat: None,
            seen: None,
            phone_size: GridSize { rows: 0, cols: 0 },
            sent_theme: None,
            sent_agents: None,
            sent_targets: None,
            sent_projects: None,
            sent_screen: None,
            last_push: None,
            driven_until: None,
            typists: HashMap::new(),
            pinged: Instant::now(),
            heard: Instant::now(),
        }
    }

    /// Runs until the phone leaves, the connection fails or `stopped` turns true.
    pub fn run(mut self, stopped: impl Fn() -> bool) {
        let _ = self.serve(stopped);
        self.unwatch();
        self.link.close();
    }

    fn serve(&mut self, stopped: impl Fn() -> bool) -> io::Result<()> {
        while !stopped() {
            let frame = self.frame();
            let wait = match self.downloads.is_sending() {
                true => SENDING_WAIT,
                false => frame.min(READ_TIMEOUT),
            };
            match self.link.receive(wait)? {
                Received::Text(text) => {
                    self.heard = Instant::now();
                    self.answer_text(&text)?;
                }
                Received::Binary(bytes) => {
                    self.heard = Instant::now();
                    self.receive_chunk(&bytes)?;
                }
                Received::Alive => self.heard = Instant::now(),
                Received::Nothing => {}
            }
            self.send_downloads()?;
            if self.heard.elapsed() >= SILENT_FOR {
                return Ok(());
            }
            self.ping_when_due()?;
            if self.last_push.is_none_or(|at| at.elapsed() >= frame) {
                self.last_push = Some(Instant::now());
                self.push_changes()?;
            }
        }
        Ok(())
    }

    fn answer_text(&mut self, text: &str) -> io::Result<()> {
        match serde_json::from_str::<FromPhone>(text) {
            Ok(message) => self.answer(message),
            Err(_) => Ok(()),
        }
    }

    /// The transport's ping is answered by the browser itself (the LAN's WebSocket),
    /// the `ping` message is what the page hears.
    fn ping_when_due(&mut self) -> io::Result<()> {
        if self.pinged.elapsed() < PING_EVERY {
            return Ok(());
        }
        self.pinged = Instant::now();
        self.link.keep_alive()?;
        self.push(&ToPhone::Ping)
    }

    fn receive_chunk(&mut self, frame: &[u8]) -> io::Result<()> {
        match self.uploads.receive(frame) {
            Ok(()) => Ok(()),
            Err((req, status)) => self.push(&ToPhone::Error { req, status }),
        }
    }

    /// What the window lets go of the files on their way to the phone.
    fn send_downloads(&mut self) -> io::Result<()> {
        while let Some(outgoing) = self.downloads.next_to_send() {
            match outgoing {
                Outgoing::Chunk(frame) => self.link.send_binary(frame)?,
                Outgoing::End { req } => self.push(&ToPhone::FileEnd { req })?,
                Outgoing::Failed { req } => self.push(&ToPhone::Error { req, status: 500 })?,
            }
        }
        Ok(())
    }

    fn answer(&mut self, message: FromPhone) -> io::Result<()> {
        match message {
            FromPhone::Watch { id, rows, cols } => {
                if let Some(pane) = self.readable(id) {
                    if self.watched != Some(id) {
                        self.unwatch();
                        self.see(pane.uid);
                    }
                    self.watched = Some(id);
                    self.is_session_live = self.has_live_session(id);
                    self.sent_screen = None;
                    self.last_push = None;
                    self.resize_watched(GridSize { rows, cols });
                    return self.push(&ToPhone::pane(&pane));
                }
            }
            FromPhone::Resize { id, rows, cols } => {
                if self.watched == Some(id) {
                    self.resize_watched(GridSize { rows, cols });
                }
            }
            FromPhone::Unwatch => self.unwatch(),
            FromPhone::Launch {
                entry,
                agent,
                rows,
                cols,
            } => {
                let size = GridSize { rows, cols };
                let reply = match self.launcher.launch(&self.registry, entry, agent, size) {
                    Ok(id) => {
                        self.launched.insert(id);
                        ToPhone::Launched { id }
                    }
                    Err(message) => ToPhone::LaunchFailed { message },
                };
                return self.push(&reply);
            }
            FromPhone::SetProjectHidden { project, hidden } => {
                self.registry.set_project_hidden(project, hidden);
                self.last_push = None;
            }
            FromPhone::Close { id } => {
                if let Some(pane) = self.readable(id) {
                    if self.watched == Some(id) || self.followed(id).is_some() {
                        self.unwatch();
                    }
                    self.registry.request_close(pane.uid);
                    self.last_push = None;
                }
            }
            FromPhone::Send { id, text }
                if self.runs(id, |agent| asks_for_the_picker(agent, &text)) =>
            {
                let sessions = self
                    .writable_followed(id)
                    .and_then(|chat| chat.past_sessions());
                return self.push_some(sessions);
            }
            FromPhone::Send { id, text } => {
                let shows_terminal = self.runs(id, |agent| answers_in_terminal(agent, &text));
                self.command(id, ChatCommand::Send(Message::from(text)));
                if shows_terminal {
                    return self.push(&ToPhone::ShowTerminal { id });
                }
            }
            FromPhone::Key { id, key } => {
                self.type_into(id, |pane| pane.feed(&key.bytes()));
            }
            FromPhone::Stop { id } => self.command(id, ChatCommand::Stop),
            FromPhone::WithdrawQueued { id } => self.command(id, ChatCommand::WithdrawQueued),
            FromPhone::Scroll {
                id,
                lines,
                line,
                col,
            } => {
                self.type_into(id, |pane| {
                    let lines = lines.clamp(-MAX_SCROLL_LINES, MAX_SCROLL_LINES);
                    let wheel = wheel_bytes(&pane.grid().lock(), lines, line, col);
                    wheel.map_or(Ok(()), |bytes| pane.feed(&bytes))
                });
            }
            FromPhone::History { id, before, count } => {
                if self.watched != Some(id) {
                    return Ok(());
                }
                let Some(pane) = self.registry.pane(id) else {
                    return Ok(());
                };
                let page = history(
                    &pane.handle.grid().lock(),
                    &self.registry.palette(),
                    before,
                    count.min(MAX_HISTORY_PAGE),
                );
                return self.push(&ToPhone::history(id, &page));
            }
            FromPhone::OpenLink { id, line, col } => {
                if let Some(link) = self.link_under(id, line, col) {
                    return self.push(&link);
                }
            }
            FromPhone::Chat { id } => {
                if let Some(pane) = self.readable(id) {
                    self.unwatch();
                    self.see(pane.uid);
                    self.chat = Some(ChatFollow::new(
                        self.registry.clone(),
                        pane.uid,
                        pane.worktree.clone(),
                    ));
                    self.last_push = None;
                    return self.push(&ToPhone::pane(&pane));
                }
            }
            FromPhone::ChatHistory { id, before, count } => {
                let page = self
                    .followed(id)
                    .and_then(|chat| chat.history(before, count));
                return self.push_some(page);
            }
            FromPhone::Answer {
                id,
                request,
                button,
                answers,
                message,
            } => {
                let failed = self.writable_followed(id).and_then(|chat| {
                    chat.answer(request, button, answers.as_ref(), message.as_deref())
                });
                return self.push_some(failed);
            }
            FromPhone::OpenChatLink { id, link } => {
                let link = self.followed(id).and_then(|chat| chat.open_link(link));
                return self.push_some(link);
            }
            FromPhone::ChatThumb { id, link } => {
                let thumb = self.followed(id).and_then(|chat| chat.thumb(link));
                return self.push_some(thumb);
            }
            FromPhone::Pong => {}
            FromPhone::Files { req, pane, path } => {
                let reply = match listing(&self.registry, pane, &path) {
                    Some(listing) => ToPhone::Files { req, listing },
                    None => ToPhone::Error { req, status: 404 },
                };
                return self.push(&reply);
            }
            FromPhone::File {
                req,
                pane,
                path,
                grant,
            } => return self.start_download(req, pane, path, grant),
            FromPhone::FileAck { req, received } => self.downloads.ack(req, received),
            FromPhone::Cancel { req } => {
                self.downloads.cancel(req);
                self.uploads.cancel(req);
            }
            FromPhone::Upload {
                req,
                pane,
                name,
                size,
            } => {
                if let Err(status) = self.uploads.start(req, pane, name, size) {
                    return self.push(&ToPhone::Error { req, status });
                }
            }
            FromPhone::UploadEnd { req } => return self.finish_upload(req),
        }
        Ok(())
    }

    fn start_download(
        &mut self,
        req: u32,
        pane: u64,
        path: Option<String>,
        grant: Option<String>,
    ) -> io::Result<()> {
        let asked = match (&grant, &path) {
            (Some(grant), _) => FileAsked::Grant(grant),
            (None, path) => FileAsked::Path(path.as_deref().unwrap_or_default()),
        };
        let Some(opened) = open_asked(&self.registry, pane, asked) else {
            return self.push(&ToPhone::Error { req, status: 404 });
        };
        let head = ToPhone::FileHead {
            req,
            content_type: opened.content_type,
            size: opened.len,
        };
        match self.downloads.start(req, opened) {
            Ok(()) => self.push(&head),
            Err(status) => self.push(&ToPhone::Error { req, status }),
        }
    }

    /// A file wholly received goes to the agent, as the LAN's `POST /upload` (§7.5).
    fn finish_upload(&mut self, req: u32) -> io::Result<()> {
        let upload = match self.uploads.finish(req) {
            None => return Ok(()),
            Some(Err(status)) => return self.push(&ToPhone::Error { req, status }),
            Some(Ok(upload)) => upload,
        };
        let len = upload.body.len() as u64;
        let handed = hand_to_agent(
            &self.registry,
            &self.uploads_folder,
            upload.pane,
            &upload.name,
            &mut upload.body.as_slice(),
            len,
        );
        let reply = match handed {
            Ok(name) => ToPhone::Uploaded { req, name },
            Err(refused) => ToPhone::Error {
                req,
                status: refused.code(),
            },
        };
        self.push(&reply)
    }

    /// A listed agent's pane, one this phone launched before its agent shows, or one
    /// whose Claude exited: read only then.
    fn readable(&self, id: u64) -> Option<ExposedPane> {
        let listed = self
            .registry
            .agents()
            .into_iter()
            .find(|agent| agent.pane.uid.get() == id)
            .map(|agent| agent.pane);
        let launched = || {
            self.launched
                .contains(&id)
                .then(|| self.registry.pane(id))
                .flatten()
        };
        listed
            .or_else(launched)
            .or_else(|| self.registry.conversation_pane(id))
    }

    fn followed(&mut self, id: u64) -> Option<&mut ChatFollow> {
        self.chat.as_mut().filter(|chat| chat.id() == id)
    }

    /// The followed conversation's agent is one `matches` tells.
    fn runs(&mut self, id: u64, matches: impl FnOnce(Agent) -> bool) -> bool {
        self.followed(id)
            .and_then(|chat| chat.agent())
            .is_some_and(matches)
    }

    /// The followed conversation, while the phone may type into its pane.
    fn writable_followed(&mut self, id: u64) -> Option<&mut ChatFollow> {
        if !self.registry.is_writable(id) {
            return None;
        }
        self.followed(id)
    }

    /// The path under that cell of an agent's pane, the Mac's Cmd+click way; a file
    /// outside its worktree is granted (§7.6).
    fn link_under(&self, id: u64, line: i32, col: usize) -> Option<ToPhone> {
        let worktree = self.registry.agent_worktree(id)?;
        let pane = self.registry.pane(id)?;
        let (rows, row) = rows_around(&pane.handle.grid().lock(), line)?;
        let cwd = pane.handle.live_cwd().unwrap_or_else(|| worktree.clone());
        let action = link_on_screen(&rows, row, col, &cwd)?.action;
        let link = tapped(action, &worktree)?;
        ToPhone::link(id, link, |file| self.registry.grant(pane.uid, file))
    }

    /// The chat's `command` to the pane's session, only while an agent runs there;
    /// without the store, a message is still typed.
    fn command(&mut self, id: u64, command: ChatCommand) {
        let Some(pane) = self.typed_pane(id) else {
            return;
        };
        let conversations = self.registry.conversations();
        let shown = self.followed(id).and_then(|chat| chat.session_id());
        let aim = shown.as_deref().map_or(Aim::Terminal, Aim::Session);
        let input = match (&conversations, command) {
            (Some(conversations), command) => conversations.command(id, aim, command),
            (None, ChatCommand::Send(message)) => Ok(PaneInput::Message(message)),
            (None, _) => Ok(PaneInput::Nothing),
        };
        let Ok(input) = input else {
            return;
        };
        let typist = self.typists.entry(id).or_insert_with(|| {
            ChatTypist::spawn(pane, move |path| {
                if let Some(conversations) = &conversations {
                    conversations.record_pasted_image(id, path.to_owned());
                }
            })
        });
        let _ = typist.type_input(input);
    }

    fn type_into(&mut self, id: u64, write: impl FnOnce(&PaneHandle) -> anyhow::Result<()>) {
        if let Some(pane) = self.typed_pane(id) {
            let _ = write(&pane);
        }
    }

    /// Input goes only to a listed pane with an agent in its foreground. Typing takes
    /// the size back from the Mac, which may have claimed it since the phone did.
    fn typed_pane(&mut self, id: u64) -> Option<PaneHandle> {
        if !self.registry.is_writable(id) {
            return None;
        }
        self.driven_until = Some(Instant::now() + DRIVEN_FOR);
        let pane = self.registry.pane(id)?;
        if self.watched == Some(id) {
            let _ = pane.handle.claim_phone(self.phone_size);
        }
        Some(pane.handle)
    }

    fn frame(&self) -> Duration {
        match self.driven_until {
            Some(until) if Instant::now() < until => DRIVEN_FRAME,
            _ => FRAME,
        }
    }

    fn resize_watched(&mut self, size: GridSize) {
        self.phone_size = size;
        if let Some(pane) = self.watched.and_then(|id| self.registry.pane(id)) {
            let _ = pane.handle.claim_phone(size);
        }
    }

    fn see(&mut self, uid: PaneUid) {
        self.registry.phone_sees(uid);
        self.seen = Some(uid);
    }

    fn stop_seeing(&mut self) {
        if let Some(uid) = self.seen.take() {
            self.registry.phone_leaves(uid);
        }
    }

    /// The phone stops driving the watched pane — the Mac gets its size back — or
    /// stops following a conversation.
    fn unwatch(&mut self) {
        self.chat = None;
        self.stop_seeing();
        if let Some(pane) = self.watched.take().and_then(|id| self.registry.pane(id)) {
            let _ = pane.handle.release_phone();
        }
    }

    fn push_changes(&mut self) -> io::Result<()> {
        let theme = self.registry.page_theme();
        if self.sent_theme.as_ref() != Some(&theme) {
            self.push(&ToPhone::Theme(theme.clone()))?;
            self.sent_theme = Some(theme);
        }
        let agents: Vec<AgentRow> = self.registry.agents().iter().map(AgentRow::of).collect();
        if self.sent_agents.as_ref() != Some(&agents) {
            self.push(&ToPhone::Agents {
                agents: agents.clone(),
            })?;
            self.sent_agents = Some(agents);
        }
        let targets = Targets::of(&self.registry.targets());
        if self.sent_targets.as_ref() != Some(&targets) {
            self.push(&ToPhone::Targets(targets.clone()))?;
            self.sent_targets = Some(targets);
        }
        let projects: Vec<ProjectRow> = self
            .registry
            .projects()
            .iter()
            .map(ProjectRow::of)
            .collect();
        if self.sent_projects.as_ref() != Some(&projects) {
            self.push(&ToPhone::Projects {
                projects: projects.clone(),
            })?;
            self.sent_projects = Some(projects);
        }
        self.push_chat()?;
        self.push_session_start()?;
        self.push_screen()
    }

    /// A Claude run met while its terminal is watched: the phone may open its chat.
    fn push_session_start(&mut self) -> io::Result<()> {
        let Some(id) = self.watched else {
            return Ok(());
        };
        let was_live = self.is_session_live;
        self.is_session_live = self.has_live_session(id);
        if was_live || !self.is_session_live {
            return Ok(());
        }
        self.push(&ToPhone::SessionStarted { id })
    }

    fn has_live_session(&self, id: u64) -> bool {
        self.registry
            .conversations()
            .and_then(|conversations| conversations.read(id, |conversation| !conversation.ended))
            .unwrap_or(false)
    }

    fn push_chat(&mut self) -> io::Result<()> {
        let Some(chat) = self.chat.as_mut() else {
            return Ok(());
        };
        let id = chat.id();
        if self.registry.pane(id).is_none() {
            self.unwatch();
            return self.push(&ToPhone::Ended { id });
        }
        for message in chat.refresh() {
            self.push(&message)?;
        }
        Ok(())
    }

    fn push_screen(&mut self) -> io::Result<()> {
        let Some(id) = self.watched else {
            return Ok(());
        };
        let Some(pane) = self.registry.pane(id) else {
            self.stop_seeing();
            self.watched = None;
            self.sent_screen = None;
            return self.push(&ToPhone::Ended { id });
        };
        let palette = self.registry.palette();
        let grid = screen(&pane.handle.grid().lock(), &palette);
        let frame = ToPhone::screen(id, &grid, &palette, self.registry.is_writable(id));
        if self.sent_screen.as_ref() != Some(&frame) {
            self.push(&frame)?;
            self.sent_screen = Some(frame);
        }
        Ok(())
    }

    fn push_some(&mut self, message: Option<ToPhone>) -> io::Result<()> {
        message.map_or(Ok(()), |message| self.push(&message))
    }

    fn push(&mut self, message: &ToPhone) -> io::Result<()> {
        let json = serde_json::to_string(message).expect("wire messages serialize");
        self.link.send_text(json)
    }
}
