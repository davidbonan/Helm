//! App side of the hosts (specs/hosts.md §2, §9): which sessions can go to one, what the
//! menu of a pane does, and what the moves have to tell.

use super::chat_panes::is_working;
use super::render::project_root_label;
use super::*;
use crate::agent_watch::claude_session::TurnStatus;
use crate::agent_watch::probe;
use crate::conversation::background::BackgroundWork;
use crate::host::check::{few_of, repairs, Repair};
use crate::host::exchange::{worktree_at, SetAside, Side};
use crate::host::following::FollowNews;
use crate::host::forwards::Served;
use crate::host::install::kept_aside;
use crate::host::kept::KeptSession;
use crate::host::moving::{luggage, Luggage, Step};
use crate::host::post_create::PostCreate;
use crate::host::setup::login_shell::LoginShell;
use crate::host::setup::programs;
use crate::host::ssh::named_hosts;
use crate::host::switches::{Leave, Outcome, Position, Rest, WorktreeNews};
use crate::host::{user_terminal, Host, RemoteHost};
use crate::ui::first_move_modal::{first_move_modal, FirstMoveView};
use crate::ui::host_switch::{HostChoice, HostSwitch};
use crate::ui::hosts_preferences::{HostFields, HostView, HostsAction, HostsView};
use crate::ui::move_modal::{move_modal, MoveChoice, MoveView};

/// What quitting waits for its hosted sessions to stop and their last files to come.
const QUIT_PATIENCE: Duration = Duration::from_secs(8);
/// How often `~/.ssh/config` is read again while its hosts are offered.
const KNOWN_FOR: Duration = Duration::from_secs(5);
const UNNAMED: &str = "this host";
const THIS_MAC: &str = "this Mac";
/// Sent where a session goes on when its turn was interrupted to move it.
const GO_ON: &str = "Continue from where you left off.";

/// A session about to leave this Mac.
pub(super) struct Trip {
    pane: PaneUid,
    remote: RemoteHost,
    host: Host,
    /// The entry of the sidebar its tab is in.
    entry: PathBuf,
    /// The worktree it runs in.
    root: PathBuf,
    /// The project whose settings hold for it.
    project: PathBuf,
}

/// Where the user wants a session that began, until they said how.
pub(super) struct AskedMove {
    pane: PaneUid,
    to: Destination,
}

#[derive(Clone)]
enum Destination {
    ThisMac,
    Host(RemoteHost),
}

/// The first of a project to a host, until the user saw what goes along.
pub(super) struct FirstMove {
    trip: Trip,
    measured: crossbeam_channel::Receiver<Result<Luggage, String>>,
    luggage: Option<Luggage>,
    ticked: Vec<PathBuf>,
}

/// The sessions *Start sessions on* was considered for: each once, so that one the user
/// keeps here stays.
#[derive(Default)]
pub(super) struct Offers {
    sessions: HashSet<String>,
    /// The panes whose next session is one the user brought back.
    returning: HashSet<PaneUid>,
    /// Where the session of a pane goes once it is back here.
    onward: HashMap<PaneUid, RemoteHost>,
    /// The panes whose turn is to be interrupted once all is ready for it to go on elsewhere.
    interrupted: HashSet<PaneUid>,
}

impl Offers {
    fn is_first_seen(&mut self, uid: PaneUid, session: String) -> bool {
        self.sessions.insert(session) && !self.returning.remove(&uid)
    }
}

/// Preferences › Hosts, as the page shows it.
#[derive(Default)]
pub(super) struct HostsPage {
    cards: Vec<HostCard>,
    /// The hosts of `~/.ssh/config` no card has, as of then.
    known: Vec<String>,
    known_at: Option<Instant>,
    /// The user has it before their eyes.
    is_watched: bool,
}

#[derive(Default)]
struct HostCard {
    fields: HostFields,
    /// The last whole address it had: the projects' settings name it so.
    address: String,
    /// Its address is still being typed: no session can go there.
    is_new: bool,
    checked: Option<crossbeam_channel::Receiver<Vec<Repair>>>,
    repairs: Option<Vec<Repair>>,
}

impl HostsPage {
    pub(super) fn of(hosts: &[RemoteHost]) -> Self {
        Self {
            cards: hosts.iter().map(HostCard::of).collect(),
            ..Self::default()
        }
    }

    pub(super) fn view(&mut self) -> HostsView<'_> {
        if self.known_at.is_none_or(|at| at.elapsed() > KNOWN_FOR) {
            self.known = self.other_known_hosts();
            self.known_at = Some(Instant::now());
        }
        let hosts = self.cards.iter_mut().map(|card| {
            card.hear_check();
            HostView {
                label: card.label(),
                fields: &mut card.fields,
                is_new: card.is_new,
                is_checking: card.checked.is_some(),
                repairs: card.repairs.as_deref(),
            }
        });
        HostsView {
            hosts: hosts.collect(),
            known: &self.known,
        }
    }

    fn other_known_hosts(&self) -> Vec<String> {
        let home = std::env::var_os("HOME").unwrap_or_default();
        let config = std::fs::read_to_string(Path::new(&home).join(".ssh/config"));
        let mut known = named_hosts(&config.unwrap_or_default());
        let is_set = |name: &String| self.cards.iter().any(|card| card.remote().address == *name);
        known.retain(|name| !is_set(name));
        known
    }

    fn hosts(&self) -> Vec<RemoteHost> {
        let kept = self.cards.iter().filter(|card| !card.is_new);
        let hosts = kept.map(HostCard::remote);
        hosts.filter(RemoteHost::is_set).collect()
    }
}

impl HostCard {
    fn of(remote: &RemoteHost) -> Self {
        let extra_paths = remote.extra_paths.iter();
        let extra_paths: Vec<_> = extra_paths.map(|path| path.to_string_lossy()).collect();
        Self {
            fields: HostFields {
                name: remote.name.clone(),
                address: remote.address.clone(),
                lends_keys: remote.lends_keys,
                extra_paths: extra_paths.join("\n"),
            },
            address: remote.address.clone(),
            ..Self::default()
        }
    }

    fn remote(&self) -> RemoteHost {
        let extra_paths = self.fields.extra_paths.lines().map(str::trim);
        RemoteHost {
            name: self.fields.name.trim().to_owned(),
            address: self.fields.address.trim().to_owned(),
            lends_keys: self.fields.lends_keys,
            extra_paths: extra_paths
                .filter(|path| !path.is_empty())
                .map(expanded)
                .collect(),
        }
    }

    fn label(&self) -> String {
        match self.remote().label() {
            "" => UNNAMED.to_owned(),
            label => label.to_owned(),
        }
    }

    fn awaits_check(&self) -> bool {
        let is_ready = self.repairs.as_ref().is_some_and(Vec::is_empty);
        !self.is_new && !is_ready && self.checked.is_none()
    }

    fn hear_check(&mut self) {
        let Some(checked) = &self.checked else {
            return;
        };
        match checked.try_recv() {
            Err(crossbeam_channel::TryRecvError::Empty) => {}
            told => {
                self.repairs = told.ok();
                self.checked = None;
            }
        }
    }
}

/// `~/x` in the home folder.
fn expanded(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => Path::new(&home).join(rest),
        _ => PathBuf::from(path),
    }
}

impl HelmApp {
    /// The panes with a session that can move, or did.
    pub(super) fn host_switches(&self) -> HashMap<PaneUid, HostSwitch> {
        let turned = self.switches.turned();
        if self.prefs.hosts.is_empty() && turned.is_empty() {
            return HashMap::new();
        }
        let panes = self.agent_readings.panes.keys().copied();
        let uids: HashSet<PaneUid> = panes.chain(turned).collect();
        let switch = |uid| Some((uid, self.host_switch(uid)?));
        uids.into_iter().filter_map(switch).collect()
    }

    /// `None` for a pane without an agent.
    pub(super) fn host_switch(&self, uid: PaneUid) -> Option<HostSwitch> {
        let position = self.switches.position(uid);
        let read = self.agent_readings.panes.get(&uid);
        let agent = read.and_then(|read| read.agent);
        if position == Position::Here && (agent.is_none() || self.prefs.hosts.is_empty()) {
            return None;
        }
        let hosts = self.prefs.hosts.iter();
        Some(HostSwitch {
            host: self.switches.host(uid).map(|host| host.name.clone()),
            position,
            hosts: hosts.map(|host| host.label().to_owned()).collect(),
            refusal: self.why_it_stays(uid, agent.unwrap_or("claude")),
            has_begun: self.has_begun(uid),
            is_in_turn: !self.switches.has_gone(uid) && self.is_in_turn(uid),
        })
    }

    fn why_it_stays(&self, uid: PaneUid, agent: &str) -> Option<String> {
        if agent != "claude" {
            return Some("Only Claude Code sessions can run on another machine for now".to_owned());
        }
        let has_ended = self
            .conversations
            .read(uid.get(), |conversation| conversation.ended);
        match has_ended {
            Some(false) => None,
            Some(true) => Some("Claude Code has exited".to_owned()),
            None => Some("Claude Code is still starting".to_owned()),
        }
    }

    /// What the session of the pane is at.
    fn rest_of(&self, uid: PaneUid) -> Rest {
        let reading = self.agent_readings.panes.get(&uid);
        let is_running = reading.is_some_and(|read| read.turn == Some(TurnStatus::Running));
        match self.rest_told_by_chat(uid) {
            Rest::Idle(_) if is_running => Rest::Busy,
            told => told,
        }
    }

    fn rest_told_by_chat(&self, uid: PaneUid) -> Rest {
        let reading = self.agent_readings.panes.get(&uid);
        let told = self.conversations.read(uid.get(), |conversation| {
            if conversation.is_untouched() {
                return Rest::Untouched;
            }
            if is_working(conversation, reading) {
                return Rest::Answering;
            }
            let is_asked = conversation.wait().is_some() || !conversation.feed.queued().is_empty();
            if is_asked || conversation.ended {
                return Rest::Busy;
            }
            Rest::Idle(conversation.session_id.clone())
        });
        told.unwrap_or(Rest::Busy)
    }

    /// What is read of the agent still says so for a while after its turn.
    fn is_in_turn(&self, uid: PaneUid) -> bool {
        matches!(self.rest_told_by_chat(uid), Rest::Answering | Rest::Busy)
    }

    /// What the user chose in the menu of pane `uid`.
    pub(super) fn choose_host(&mut self, uid: PaneUid, choice: HostChoice, ctx: &egui::Context) {
        match choice {
            HostChoice::GiveUp => self.give_move_up(uid),
            HostChoice::ThisMac => self.ask_move(uid, Destination::ThisMac, ctx),
            HostChoice::Host(index) => {
                if let Some(remote) = self.prefs.hosts.get(index).cloned() {
                    self.ask_move(uid, Destination::Host(remote), ctx);
                }
            }
            HostChoice::ManageHosts => self.show_hosts_page(),
        }
        ctx.request_repaint();
    }

    /// At once when the session loses nothing by it.
    fn ask_move(&mut self, uid: PaneUid, to: Destination, ctx: &egui::Context) {
        let position = self.switches.position(uid);
        let is_there = matches!((position, &to), (Position::Here, Destination::ThisMac));
        if is_there || self.modal.is_some() {
            return;
        }
        let is_lost = position
            == Position::There {
                is_out_of_reach: true,
            };
        let is_at_stake = is_lost || self.is_in_turn(uid) || !self.background_of(uid).is_empty();
        if self.has_begun(uid) && is_at_stake {
            self.modal = Some(Modal::Move(AskedMove { pane: uid, to }));
            return;
        }
        self.go_to(uid, to, ctx);
    }

    fn background_of(&self, uid: PaneUid) -> BackgroundWork {
        let background = self.conversations.read(uid.get(), |conversation| {
            conversation.feed.background_work()
        });
        background.unwrap_or_default()
    }

    pub(super) fn render_move(
        &mut self,
        ui: &mut egui::Ui,
        palette: &theme::Palette,
        ctx: &egui::Context,
    ) {
        let Some(Modal::Move(AskedMove { pane, to })) = &self.modal else {
            return;
        };
        let (uid, to) = (*pane, to.clone());
        let is_lost = self.switches.position(uid)
            == Position::There {
                is_out_of_reach: true,
            };
        let host = self.switches.host(uid).map(|host| host.name.clone());
        let host = host.unwrap_or_default();
        let background = self.background_of(uid);
        let view = if is_lost {
            MoveView::GoesOnWithout { host: &host }
        } else {
            MoveView::Moves {
                to: match &to {
                    Destination::ThisMac => THIS_MAC,
                    Destination::Host(remote) => remote.label(),
                },
                is_answering: self.is_in_turn(uid),
                background: &background,
            }
        };
        let Some(choice) = move_modal(ui, palette, &view) else {
            return;
        };
        self.modal = None;
        match choice {
            MoveChoice::Cancel => return,
            _ if is_lost => return self.go_on_here(uid, ctx),
            MoveChoice::Now => {
                self.offers.interrupted.insert(uid);
            }
            MoveChoice::AtRest => {}
        }
        self.go_to(uid, to, ctx);
    }

    /// Without its host, from what came back of it.
    fn go_on_here(&mut self, uid: PaneUid, ctx: &egui::Context) {
        let session = self
            .conversations
            .read(uid.get(), |conversation| conversation.session_id.clone());
        let Some(session) = session else {
            return;
        };
        let refused = live_pane(&mut self.caches, uid)
            .and_then(|pane| self.switches.go_on_here(pane, &session));
        if let Some(outcome) = refused {
            self.hear_outcome(uid, outcome, ctx);
        }
    }

    fn show_hosts_page(&mut self) {
        if self.page != Page::Preferences {
            self.toggle_preferences_page();
        }
        self.preferences_section = PreferencesSection::Hosts;
    }

    /// Whenever the user comes to the page, or back to it from their terminal: the hosts not
    /// known to be ready are checked.
    pub(super) fn watch_hosts_page(&mut self, ctx: &egui::Context) {
        let is_open =
            self.page == Page::Preferences && self.preferences_section == PreferencesSection::Hosts;
        let is_watched = is_open && ctx.input(|i| i.focused);
        let has_come = is_watched && !self.hosts_page.is_watched;
        self.hosts_page.is_watched = is_watched;
        if !has_come {
            return;
        }
        for index in 0..self.hosts_page.cards.len() {
            if self.hosts_page.cards[index].awaits_check() {
                self.check_host(index, ctx);
            }
        }
    }

    /// Of the host called `name`, in the preferences.
    pub(super) fn show_what_it_lacks(&mut self, name: &str, ctx: &egui::Context) {
        self.show_hosts_page();
        let mut cards = self.hosts_page.cards.iter();
        if let Some(index) = cards.position(|card| card.label() == name) {
            self.check_host(index, ctx);
        }
    }

    /// From a host to another, a session comes by this Mac.
    fn go_to(&mut self, uid: PaneUid, to: Destination, ctx: &egui::Context) {
        match (self.switches.position(uid), to) {
            (Position::Here, Destination::Host(remote)) => self.leave_this_mac(uid, remote, ctx),
            (Position::There { .. }, to) => {
                self.come_back(uid, ctx);
                let is_returning = matches!(self.switches.position(uid), Position::Returning(_));
                if let (true, Destination::Host(remote)) = (is_returning, to) {
                    self.offers.onward.insert(uid, remote);
                }
            }
            _ => {}
        }
    }

    fn come_back(&mut self, uid: PaneUid, ctx: &egui::Context) {
        // Another session is to take its place here.
        if let Some(session) = self.untouched_session(uid) {
            self.offers.sessions.insert(session);
            self.offers.returning.insert(uid);
        }
        let repaint = ctx.clone();
        let wake = move || repaint.request_repaint();
        if let Some(outcome) = self.switches.come_back(uid, wake) {
            self.hear_outcome(uid, outcome, ctx);
        }
    }

    fn give_move_up(&mut self, uid: PaneUid) {
        self.switches.give_up(uid);
        self.offers.returning.remove(&uid);
        self.offers.onward.remove(&uid);
        self.offers.interrupted.remove(&uid);
        self.chat_panes.give_back_held(uid);
    }

    /// The session of the pane, nothing sent to it yet.
    fn untouched_session(&self, uid: PaneUid) -> Option<String> {
        let session = self.conversations.read(uid.get(), |conversation| {
            let session = conversation.session_id.clone();
            conversation.is_untouched().then_some(session)
        });
        session.flatten()
    }

    fn leave_this_mac(&mut self, pane: PaneUid, remote: RemoteHost, ctx: &egui::Context) {
        let Some(host) = Host::of(&remote) else {
            return;
        };
        let places = self.locate_pane(pane.get()).and_then(|location| {
            let entry = self.workspace.repo(location.index)?.path.clone();
            Some((entry, self.project_root_for_index(location.index)?))
        });
        let (Some((entry, project)), Some(cwd)) = (places, self.agent_cwd(pane)) else {
            let why = "Claude Code is not at the front of its terminal";
            return self.tell_it_stays(&host.name, why, ctx);
        };
        let root = match worktree_at(&cwd, &host.home) {
            Ok(root) => root,
            Err(why) => return self.tell_it_stays(&host.name, &why.to_string(), ctx),
        };
        let settings = self.prefs.project_settings(&project);
        let large = settings.and_then(|settings| settings.large_on_hosts.get(&remote.address));
        let large = large.cloned();
        let trip = Trip {
            pane,
            remote,
            host,
            entry,
            root,
            project,
        };
        match large {
            Some(large) => self.start(trip, large, ctx),
            None => self.ask_first_move(trip, ctx),
        }
    }

    pub(super) fn agent_cwd(&mut self, uid: PaneUid) -> Option<PathBuf> {
        let pane = live_pane(&mut self.caches, uid)?;
        let (pid, _) = probe::foreground_agent_pid(pane.foreground_pgid()?)?;
        crate::terminal::cwd::live_cwd(u32::try_from(pid).ok()?)
    }

    fn start(&mut self, trip: Trip, large: Vec<PathBuf>, ctx: &egui::Context) {
        let settings = self.prefs.project_settings(&trip.project);
        let script = settings.and_then(|settings| settings.post_create_script());
        let leave = Leave {
            post_create: script.map(|script| PostCreate {
                script: script.to_owned(),
                project: trip.project.clone(),
            }),
            host: trip.host,
            entry: trip.entry,
            root: trip.root,
            large,
            extra_paths: trip.remote.extra_paths,
        };
        let repaint = ctx.clone();
        if let Some(pane) = live_pane(&mut self.caches, trip.pane) {
            self.switches
                .leave(pane, leave, move || repaint.request_repaint());
        }
    }

    fn ask_first_move(&mut self, trip: Trip, ctx: &egui::Context) {
        if self.modal.is_some() {
            return;
        }
        let (sender, measured) = crossbeam_channel::bounded(1);
        let (host, root, repaint) = (trip.host.clone(), trip.root.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = sender.send(luggage(&host, &root).map_err(|why| why.to_string()));
            repaint.request_repaint();
        });
        self.modal = Some(Modal::FirstMove(FirstMove {
            trip,
            measured,
            luggage: None,
            ticked: Vec::new(),
        }));
    }

    pub(super) fn render_first_move(
        &mut self,
        ui: &mut egui::Ui,
        palette: &theme::Palette,
        ctx: &egui::Context,
    ) {
        let Some(Modal::FirstMove(first)) = &mut self.modal else {
            return;
        };
        if let Ok(measured) = first.measured.try_recv() {
            match measured {
                Ok(luggage) => first.luggage = Some(luggage),
                Err(why) => {
                    let host = first.trip.host.name.clone();
                    self.modal = None;
                    return self.tell_host_failed(host, &why, ctx);
                }
            }
        }
        let settings = self.prefs.project_settings(&first.trip.project);
        let script = settings.and_then(|settings| settings.post_create_script());
        let view = FirstMoveView {
            host: &first.trip.host.name,
            project: &project_root_label(&first.trip.project),
            luggage: first.luggage.as_ref(),
            has_post_create: script.is_some(),
        };
        let action = first_move_modal(ui, palette, &view, &mut first.ticked);
        if action.dismiss {
            self.modal = None;
        } else if action.go {
            self.go_for_the_first_time(ctx);
        }
    }

    fn go_for_the_first_time(&mut self, ctx: &egui::Context) {
        let Some(Modal::FirstMove(FirstMove { trip, ticked, .. })) = self.modal.take() else {
            return;
        };
        let (project, address) = (trip.project.clone(), trip.remote.address.clone());
        let large = ticked.clone();
        self.persist(move |mut prefs| {
            prefs.set_large_on_host(&project, address, large);
            prefs
        });
        self.start(trip, ticked, ctx);
    }

    /// Brings every move forward, the window hidden or not.
    pub(super) fn settle_switches(&mut self, ctx: &egui::Context) {
        for uid in self.switches.turned() {
            let rest = self.rest_of(uid);
            self.interrupt_if_ready(uid, &rest);
            self.switches.hear(uid, rest);
            let settled =
                live_pane(&mut self.caches, uid).and_then(|pane| self.switches.settle(pane));
            if let Some(outcome) = settled {
                self.hear_outcome(uid, outcome, ctx);
            }
        }
        let now = ctx.input(|i| i.time);
        for news in self.switches.news() {
            self.tell_worktree_news(news, now);
        }
        if let Some(pace) = self.switches.pace() {
            ctx.request_repaint_after(pace);
        }
    }

    /// The turn the user would not wait for ends once all but the session is where it goes.
    fn interrupt_if_ready(&mut self, uid: PaneUid, rest: &Rest) {
        let position = self.switches.position(uid);
        let is_ready = matches!(
            position,
            Position::Leaving(Step::AwaitingTurn) | Position::Returning(Step::AwaitingTurn)
        );
        if !is_ready || !self.offers.interrupted.remove(&uid) {
            return;
        }
        if let (Rest::Answering | Rest::Busy, Some(pane)) = (rest, live_pane(&mut self.caches, uid))
        {
            self.chat_panes.interrupt(pane, &self.conversations, GO_ON);
        }
    }

    fn has_begun(&self, uid: PaneUid) -> bool {
        let is_untouched = self
            .conversations
            .read(uid.get(), |conversation| conversation.is_untouched());
        is_untouched == Some(false)
    }

    pub(super) fn hear_outcome(&mut self, uid: PaneUid, outcome: Outcome, ctx: &egui::Context) {
        match outcome {
            Outcome::Settled { is_ready } => {
                let onward = self.offers.onward.remove(&uid);
                if !is_ready {
                    self.chat_panes.give_back_held(uid);
                }
                self.chat_panes.forget_terminal(uid);
                if let (None, Some(pane)) = (&onward, live_pane(&mut self.caches, uid)) {
                    self.chat_panes.type_held(pane, &self.conversations);
                }
                if !is_ready {
                    self.chat_panes.show_terminal(uid);
                }
                self.watch_new_pane(ctx);
                if let Some(remote) = onward.filter(|_| is_ready) {
                    self.leave_this_mac(uid, remote, ctx);
                }
            }
            Outcome::Stayed { host, why } => {
                self.give_move_up(uid);
                self.tell_host_failed(host, &why, ctx);
            }
            Outcome::Spoken { host, side } => {
                self.give_move_up(uid);
                let why = match side {
                    Side::ThisMac => "a message was sent to it here",
                    Side::Host => "a message was sent to it there",
                };
                self.tell_it_stays(&host, why, ctx);
            }
            Outcome::Ended => {}
        }
    }

    fn tell_it_stays(&mut self, host: &str, why: &str, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.toasts.error(told_to_stay(host, why), now);
    }

    fn tell_host_failed(&mut self, name: String, why: &str, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let message = told_to_stay(&name, why);
        self.toasts
            .error_with_action(message, ToastAction::CheckHost { name }, now);
    }

    fn tell_worktree_news(&mut self, news: WorktreeNews, now: f64) {
        let WorktreeNews { host, root, news } = news;
        let name = &host.name;
        let project = project_root_label(&root);
        match news {
            FollowNews::SetAside(set_aside) => {
                self.toasts
                    .info(told_aside((&set_aside, &project), name), now);
            }
            FollowNews::SetupBrought(files) => {
                let message = format!("{} changed on {name}, copied here", listed(&files));
                self.toasts.success(message, now);
            }
            FollowNews::SetupKeptAside(files) => {
                let in_home = |file: &PathBuf| match file.strip_prefix(&host.home) {
                    Ok(relative) => relative.to_owned(),
                    Err(_) => file.clone(),
                };
                let files: Vec<_> = files.iter().map(in_home).collect();
                let (files, folder) = (listed(&files), in_home(&kept_aside(&host.folder)));
                let message = format!(
                    "{name} had its own {files}: this Mac's took their place, kept there in {}",
                    folder.display()
                );
                self.toasts.info(message, now);
            }
            FollowNews::NotReady(said) => {
                let said = said.map(|said| format!(": {said}")).unwrap_or_default();
                let message = format!("{project}'s post-create script failed on {name}{said}");
                self.toasts.error(message, now);
            }
            FollowNews::LargeFiles(files) => {
                let message = format!("{} made on {name}, over 500 MB", listed(&files));
                let action = ToastAction::BringFiles { host, root, files };
                self.toasts.info_with_action(message, action, now);
            }
            FollowNews::Paused(Some(why)) => {
                let message = format!("{project} no longer follows {name}: {why}");
                self.toasts.error(message, now);
            }
            FollowNews::Paused(None) => {
                let message = format!("{project} follows {name} again");
                self.toasts.success(message, now);
            }
            FollowNews::Brought(Ok(files)) => {
                let message = format!("{} copied from {name}", listed(&files));
                self.toasts.success(message, now);
            }
            FollowNews::LeftBehind(Ok(aside)) => {
                let kept = aside.branch.unwrap_or(aside.reference);
                let message = format!(
                    "What the session did on {name} without this Mac is kept apart, in {kept}"
                );
                self.toasts.info(message, now);
            }
            FollowNews::LeftBehind(Err(why)) => {
                let message = format!("{project}: what {name} did alone stays there: {why}");
                self.toasts.error(message, now);
            }
            FollowNews::Brought(Err(why)) => {
                let message = format!("{project}: files not copied from {name}: {why}");
                self.toasts.error(message, now);
            }
        }
    }

    /// At the agent poll: the new sessions of a project set to run on a host go at once, but
    /// for those behind a sheet that awaits the user: their turn comes after it.
    pub(super) fn start_on_hosts(&mut self, ctx: &egui::Context) {
        if self.prefs.hosts.is_empty() {
            return;
        }
        let uids: Vec<PaneUid> = self.agent_readings.panes.keys().copied().collect();
        for uid in uids {
            if self.modal.is_some() {
                return;
            }
            if let Some(remote) = self.host_for_a_new_session(uid) {
                self.leave_this_mac(uid, remote, ctx);
            }
        }
    }

    /// Of the pane `uid`, asked once per session.
    fn host_for_a_new_session(&mut self, uid: PaneUid) -> Option<RemoteHost> {
        let session = self.untouched_session(uid)?;
        let is_new = self.offers.is_first_seen(uid, session);
        if !is_new || self.switches.position(uid) != Position::Here {
            return None;
        }
        self.host_to_start_on(uid)
    }

    fn host_to_start_on(&self, uid: PaneUid) -> Option<RemoteHost> {
        let project = self.project_root_for_index(self.locate_pane(uid.get())?.index)?;
        let address = self.prefs.project_settings(&project)?.starts_on.as_ref()?;
        let mut hosts = self.prefs.hosts.iter();
        hosts.find(|host| host.address == *address).cloned()
    }

    pub(super) fn apply_hosts_action(&mut self, action: HostsAction, ctx: &egui::Context) {
        match action {
            HostsAction::Changed => self.keep_hosts(),
            HostsAction::Readdressed(index) => {
                if let Some(card) = self.hosts_page.cards.get_mut(index) {
                    (card.repairs, card.checked) = (None, None);
                }
                self.keep_hosts();
                self.follow_address(index);
            }
            HostsAction::Check(index) => {
                if let Some(card) = self.hosts_page.cards.get_mut(index) {
                    card.is_new = false;
                }
                self.keep_hosts();
                self.check_host(index, ctx);
            }
            HostsAction::Fix { host, repair } => self.fix_host((host, repair), ctx),
            HostsAction::Remove(index) => {
                if index < self.hosts_page.cards.len() {
                    self.hosts_page.cards.remove(index);
                }
                self.keep_hosts();
            }
            HostsAction::Add(address) => {
                let is_new = address.is_empty();
                self.hosts_page.cards.push(HostCard {
                    is_new,
                    fields: HostFields {
                        address,
                        ..HostFields::default()
                    },
                    ..HostCard::default()
                });
                if !is_new {
                    self.keep_hosts();
                    self.check_host(self.hosts_page.cards.len() - 1, ctx);
                }
            }
        }
    }

    /// What the projects say of a host goes along when its address changes, but for the
    /// steps of the typing that name no host, or another one.
    fn follow_address(&mut self, index: usize) {
        let mut others = self.hosts_page.cards.iter().enumerate();
        let Some(card) = self.hosts_page.cards.get(index) else {
            return;
        };
        let address = card.remote().address;
        let is_taken = others.any(|(at, other)| at != index && other.address == address);
        if address.is_empty() || is_taken {
            return;
        }
        let card = &mut self.hosts_page.cards[index];
        let before = std::mem::replace(&mut card.address, address.clone());
        self.persist(move |mut prefs| {
            prefs.readdress_host(&before, &address);
            prefs
        });
    }

    fn keep_hosts(&mut self) {
        self.hosts_page.known_at = None;
        for card in &mut self.hosts_page.cards {
            if card.address.is_empty() && !card.is_new {
                card.address = card.remote().address;
            }
        }
        let hosts = self.hosts_page.hosts();
        self.persist(move |prefs| Prefs { hosts, ..prefs });
    }

    fn check_host(&mut self, index: usize, ctx: &egui::Context) {
        let Some(card) = self.hosts_page.cards.get_mut(index) else {
            return;
        };
        let Some(host) = Host::of(&card.remote()) else {
            return;
        };
        let (sender, checked) = crossbeam_channel::bounded(1);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(repairs(
                &host,
                &programs(&host.home),
                &LoginShell::read(&host.home),
            ));
            repaint.request_repaint();
        });
        card.checked = Some(checked);
    }

    fn fix_host(&mut self, (host, repair): (usize, usize), ctx: &egui::Context) {
        let Some(card) = self.hosts_page.cards.get(host) else {
            return;
        };
        let repair = card
            .repairs
            .as_ref()
            .and_then(|repairs| repairs.get(repair));
        let Some(command) = repair.and_then(|repair| repair.command.as_ref()) else {
            return;
        };
        if let Err(why) = user_terminal::run(&card.label(), command) {
            let message = format!("Your terminal app did not open: {why}");
            self.toasts.error(message, ctx.input(|i| i.time));
        }
    }

    /// At the agent poll: the running server of a worktree is on the `localhost` of the
    /// hosts whose sessions work in it.
    pub(super) fn lend_servers(&mut self, ctx: &egui::Context) {
        let worktrees = self.switches.worktrees();
        let served = worktrees.filter_map(|(host, root)| {
            let (host, port) = (host.clone(), self.running_server_port(root)?);
            Some(Served { host, port })
        });
        let served = served.collect();
        for Served { host, port } in self.forwards.keep(served) {
            let name = host.name;
            let message =
                format!("{name} uses port {port} itself: its sessions do not reach your server");
            self.toasts.error(message, ctx.input(|i| i.time));
        }
    }

    fn running_server_port(&self, root: &Path) -> Option<u16> {
        let key = RepoKey::of(root);
        let is_running = matches!(
            self.caches.run_panes.get(&key),
            Some(TerminalState::Live(_))
        );
        let url = self.server_url_of(&key).filter(|_| is_running)?;
        crate::browser::url::port_of(&url)
    }

    /// The names of the hosts that run a session the user wrote to.
    pub(super) fn hosts_at_work(&self) -> Vec<String> {
        let begun = self.switches.turned().into_iter().filter(|uid| {
            let position = self.switches.position(*uid);
            matches!(position, Position::There { .. }) && self.has_begun(*uid)
        });
        let hosts = begun.filter_map(|uid| Some(self.switches.host(uid)?.name.clone()));
        hosts.collect::<BTreeSet<_>>().into_iter().collect()
    }

    /// The sessions at work go on without helm, unless the user had them stop.
    pub(super) fn leave_hosts(&mut self) {
        self.forwards.keep(HashSet::new());
        match self.quitting {
            Some(QuitChoice::StopThem) => self.switches.finish(QUIT_PATIENCE),
            _ => self.switches.part(QUIT_PATIENCE),
        }
    }

    /// At launch: the sessions the last helm left at work on a host have a tab again, their
    /// chat as it was.
    pub(super) fn find_hosted_sessions(&mut self, ctx: &egui::Context) {
        for session in self.switches.left_there() {
            self.find_hosted_session(session, ctx);
        }
    }

    fn find_hosted_session(&mut self, mut session: KeptSession, ctx: &egui::Context) {
        if let Ok(program) = std::env::current_exe() {
            session.host.program = program;
        }
        let entry = self
            .workspace
            .repos()
            .position(|repo| repo.path == session.entry);
        let Some(index) = entry.or(self.workspace.active()) else {
            return;
        };
        let pane = match open_hosted_terminal(ctx, &session) {
            Ok(pane) => pane,
            Err(why) => return self.tell_host_failed(session.host.name, &why.to_string(), ctx),
        };
        let uid = pane.uid();
        if let Some(started) = session.hook() {
            self.conversations.find_again(uid.get(), &started);
        }
        self.append_tab_of(index, TerminalState::Live(Box::new(pane)));
        let repaint = ctx.clone();
        let wake = move || repaint.request_repaint();
        self.switches.find_again(uid, session, wake);
    }
}

fn open_hosted_terminal(ctx: &egui::Context, session: &KeptSession) -> anyhow::Result<Pane> {
    let typed = TypedCommand {
        cwd: &session.cwd,
        line: &session.command_line(),
        prompt: None,
    };
    let size = GridSize {
        rows: INITIAL_ROWS,
        cols: INITIAL_COLS,
    };
    Pane::typing_with(&typed, (&session.variables()?, size), repaint_pacer(ctx))
}

fn told_to_stay(host: &str, why: &str) -> String {
    format!("{host} — the session stays where it is: {why}")
}

fn listed(files: &[PathBuf]) -> String {
    let names: Vec<_> = files
        .iter()
        .map(|file| file.display().to_string())
        .collect();
    few_of(&names)
}

fn told_aside((set_aside, project): (&SetAside, &str), host: &str) -> String {
    let SetAside {
        of,
        left_out,
        aside,
    } = set_aside;
    let kept = aside.branch.as_ref().unwrap_or(&aside.reference);
    if *of == Side::Host {
        return format!(
            "{host} had work of its own in {project}: this Mac's took its place, kept there in {kept}"
        );
    }
    if left_out.commits {
        return format!("Both sides committed: {host}'s commits stay, yours are on {kept}");
    }
    let files: Vec<_> = left_out.files.iter().map(PathBuf::from).collect();
    let files = listed(&files);
    format!("{files} changed on both sides: {host}'s version stays, yours is in {kept}")
}

fn live_pane(caches: &mut RepoCaches, uid: PaneUid) -> Option<&mut Pane> {
    let panes = caches.panes.values_mut().flat_map(HashMap::values_mut);
    let mut live = panes.filter_map(|state| match state {
        TerminalState::Live(pane) => Some(&mut **pane),
        TerminalState::Failed(_) => None,
    });
    live.find(|pane| pane.uid() == uid)
}
