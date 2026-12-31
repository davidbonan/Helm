//! App side of the hosts (specs/hosts.md §2, §9): which sessions can go to one, what the
//! menu of a pane does, and what the moves have to tell.

use super::render::project_root_label;
use super::*;
use crate::agent_watch::probe;
use crate::host::check::{few_of, repairs, Repair};
use crate::host::exchange::{worktree_at, SetAside, Side};
use crate::host::following::FollowNews;
use crate::host::forwards::Served;
use crate::host::install::kept_aside;
use crate::host::moving::{luggage, Luggage};
use crate::host::post_create::PostCreate;
use crate::host::setup::login_shell::LoginShell;
use crate::host::setup::programs;
use crate::host::ssh::named_hosts;
use crate::host::switches::{Leave, Outcome, Position, WorktreeNews};
use crate::host::{user_terminal, Host, RemoteHost};
use crate::ui::first_move_modal::{first_move_modal, FirstMoveView};
use crate::ui::host_switch::{HostChoice, HostSwitch};
use crate::ui::hosts_preferences::{HostFields, HostView, HostsAction, HostsView};

/// How often a session on its way is looked at.
const MOVE_PACE: Duration = Duration::from_millis(50);
/// What quitting waits for its hosted sessions to stop and their last files to come.
const QUIT_PATIENCE: Duration = Duration::from_secs(8);
/// How often `~/.ssh/config` is read again while its hosts are offered.
const KNOWN_FOR: Duration = Duration::from_secs(5);
const UNNAMED: &str = "this host";
const ALREADY_BEGUN: &str = "This session has begun, so it stays on its machine. Open a new one, \
                             then choose before your first message";

/// A session about to leave this Mac.
pub(super) struct Trip {
    pane: PaneUid,
    remote: RemoteHost,
    host: Host,
    /// The worktree it runs in.
    root: PathBuf,
    /// The project whose settings hold for it.
    project: PathBuf,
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
        })
    }

    fn why_it_stays(&self, uid: PaneUid, agent: &str) -> Option<String> {
        if agent != "claude" {
            return Some("Only Claude Code sessions can run on another machine for now".to_owned());
        }
        let is_untouched = self
            .conversations
            .read(uid.get(), |conversation| conversation.is_untouched());
        match is_untouched {
            Some(true) => None,
            Some(false) => Some(ALREADY_BEGUN.to_owned()),
            None => Some("Claude Code is still starting".to_owned()),
        }
    }

    /// What the user chose in the menu of pane `uid`.
    pub(super) fn choose_host(&mut self, uid: PaneUid, choice: HostChoice, ctx: &egui::Context) {
        match choice {
            HostChoice::GiveUp => self.give_move_up(uid),
            HostChoice::ThisMac => self.come_back(uid, ctx),
            HostChoice::Host(index) => {
                if let Some(remote) = self.prefs.hosts.get(index).cloned() {
                    self.go_to(uid, remote, ctx);
                }
            }
            HostChoice::ManageHosts => self.show_hosts_page(),
        }
        ctx.request_repaint();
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
    fn go_to(&mut self, uid: PaneUid, remote: RemoteHost, ctx: &egui::Context) {
        match self.switches.position(uid) {
            Position::Here => self.leave_this_mac(uid, remote, ctx),
            Position::There { .. } => {
                self.come_back(uid, ctx);
                if self.switches.position(uid) == Position::Returning {
                    self.offers.onward.insert(uid, remote);
                }
            }
            Position::Leaving(_) | Position::Returning => {}
        }
    }

    fn come_back(&mut self, uid: PaneUid, ctx: &egui::Context) {
        if let Some(session) = self.untouched_session(uid) {
            self.offers.sessions.insert(session);
        }
        self.offers.returning.insert(uid);
        let refused =
            live_pane(&mut self.caches, uid).and_then(|pane| self.switches.come_back(pane));
        if let Some(outcome) = refused {
            self.hear_outcome(uid, outcome, ctx);
        }
    }

    fn give_move_up(&mut self, uid: PaneUid) {
        self.switches.give_up(uid);
        self.offers.returning.remove(&uid);
        self.offers.onward.remove(&uid);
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
        let project = self
            .locate_pane(pane.get())
            .and_then(|PaneLocation { index, .. }| self.project_root_for_index(index));
        let (Some(project), Some(cwd)) = (project, self.agent_cwd(pane)) else {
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
            let position = self.switches.position(uid);
            let is_leaving = matches!(position, Position::Leaving(_));
            if is_leaving && self.has_begun(uid) {
                let host = self.switches.host(uid).map(|host| host.name.clone());
                self.give_move_up(uid);
                let why = "its first message was sent here";
                self.tell_it_stays(&host.unwrap_or_default(), why, ctx);
                continue;
            }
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
        if self.switches.is_moving() {
            ctx.request_repaint_after(MOVE_PACE);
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
                if let Some(pane) = live_pane(&mut self.caches, uid) {
                    self.chat_panes.terminal_replaced(pane, &self.conversations);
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
            Outcome::Begun { host } => {
                self.give_move_up(uid);
                self.tell_it_stays(&host, "its first message was sent there", ctx);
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

    /// The hosted sessions end with helm, as those of this Mac do.
    pub(super) fn leave_hosts(&mut self) {
        self.forwards.keep(HashSet::new());
        self.switches.finish(QUIT_PATIENCE);
    }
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
