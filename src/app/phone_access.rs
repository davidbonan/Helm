//! App side of phone access (specs/remote.md §2, §4): the palette starts and stops
//! the server, the agent poll publishes the live panes to it.

use super::*;
use crate::remote::firewall::FirewallBlock;
use crate::remote::launch::{LaunchTarget, LaunchTargets, LaunchedPane, Launcher};
use crate::remote::qr::QrMatrix;
use crate::remote::registry::{ExposedPane, PhoneProject, Registry};
use crate::remote::relay::{RelayClient, RelayState};
use crate::remote::server::{PhoneServer, PhoneServices, StartError};
use crate::remote::uploads::UploadsFolder;
use crate::theme::Palette;
use crate::ui::phone_access_modal::{
    phone_access_modal, OfferedPairingView, PhoneAccessView, RelayView,
};

/// While the device count may move, the open modal repaints at this pace.
const MODAL_REFRESH: std::time::Duration = std::time::Duration::from_secs(1);

/// How often the open modal re-reads the firewall, so a fix in Settings clears its banner.
const FIREWALL_CHECK: std::time::Duration = std::time::Duration::from_secs(2);

/// How access gets started, by hand or by *Start at launch* (remote.md §3.4).
pub(super) struct PhoneStarter {
    /// A *Stop phone access* holds *Start at launch* off until the next *Open on phone*.
    held_off: bool,
    bind: fn(PhoneServices) -> Result<PhoneServer, StartError>,
    bind_on_recorded_network: fn(PhoneServices) -> std::io::Result<PhoneServer>,
    relay: fn(PhoneServices) -> std::io::Result<RelayClient>,
    firewall: fn() -> Option<FirewallBlock>,
}

impl Default for PhoneStarter {
    fn default() -> Self {
        Self {
            held_off: false,
            bind: PhoneServer::start,
            bind_on_recorded_network: PhoneServer::start_on_recorded_network,
            relay: RelayClient::start,
            firewall: crate::remote::firewall::helm_blocked,
        }
    }
}

impl PhoneStarter {
    #[cfg(test)]
    pub(super) fn seamed(
        bind: fn(PhoneServices) -> Result<PhoneServer, StartError>,
        bind_on_recorded_network: fn(PhoneServices) -> std::io::Result<PhoneServer>,
    ) -> Self {
        Self {
            bind,
            bind_on_recorded_network,
            relay: |services| RelayClient::start_at("ws://127.0.0.1:9", services),
            ..Self::default()
        }
    }
}

pub(super) struct PhoneAccess {
    server: PhoneServer,
    /// *Reach from anywhere* (relay.md §2): `None` while the preference is off.
    relay: Option<RelayClient>,
    /// The pairing code the modal shows; none until the modal opens.
    offered: Option<OfferedPairing>,
    registry: Registry,
    launches: crossbeam_channel::Receiver<LaunchedPane>,
    firewall: FirewallWatch,
}

/// The firewall reading the modal shows; each read is two subprocesses, kept off the UI thread.
#[derive(Default)]
struct FirewallWatch {
    block: Option<FirewallBlock>,
    pending: Option<crossbeam_channel::Receiver<Option<FirewallBlock>>>,
    last_check: Option<f64>,
}

impl FirewallWatch {
    fn poll(
        &mut self,
        ctx: &egui::Context,
        now: f64,
        read: fn() -> Option<FirewallBlock>,
    ) -> Option<FirewallBlock> {
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Err(crossbeam_channel::TryRecvError::Empty) => return self.block,
                landed => {
                    self.pending = None;
                    self.block = landed.ok().flatten();
                }
            }
        }
        if self
            .last_check
            .is_none_or(|at| now - at >= FIREWALL_CHECK.as_secs_f64())
        {
            self.last_check = Some(now);
            let (sender, receiver) = crossbeam_channel::bounded(1);
            let repaint = ctx.clone();
            let _ = std::thread::Builder::new()
                .name("phone-firewall".into())
                .spawn(move || {
                    let _ = sender.send(read());
                    repaint.request_repaint();
                });
            self.pending = Some(receiver);
        }
        self.block
    }
}

struct OfferedPairing {
    url: String,
    qr: Option<QrMatrix>,
}

impl PhoneAccess {
    pub(super) fn connected_devices(&self) -> Vec<String> {
        let mut names = self.server.connected_devices();
        if let Some(relay) = &self.relay {
            names.extend(relay.connected_devices());
        }
        names
    }

    fn clients(&self) -> usize {
        self.server.clients() + self.relay.as_ref().map_or(0, RelayClient::clients)
    }

    /// A fresh code when none is shown yet, or the shown one was used, expired or
    /// left behind by a change of address; none while unreachable. With the relay
    /// on, the code is the relay's: it works on any network (relay.md §2).
    fn refresh_offered_pairing(&mut self) {
        let shown = self.offered.as_ref().map(|offered| offered.url.as_str());
        if shown.is_some() && self.live_pairing_url().as_deref() == shown {
            return;
        }
        let url = match &self.relay {
            Some(relay) if relay.state() == RelayState::Connected => Some(relay.offer_pairing()),
            Some(_) => None,
            None => self.server.offer_pairing(),
        };
        self.offered = url.map(|url| OfferedPairing {
            qr: QrMatrix::encode(&url),
            url,
        });
    }

    fn live_pairing_url(&self) -> Option<String> {
        match &self.relay {
            Some(relay) if relay.state() == RelayState::Connected => relay.pairing_url(),
            Some(_) => None,
            None => self.server.pairing_url(),
        }
    }

    /// A phone can reach the Mac: the LAN server is bound, or the relay is on.
    pub(super) fn is_bound(&self) -> bool {
        self.server.origin().is_some() || self.relay.is_some()
    }

    /// Starts or stops the relay as the preference says.
    fn follow_relay_preference(
        &mut self,
        relay_on: bool,
        start: fn(PhoneServices) -> std::io::Result<RelayClient>,
    ) {
        if relay_on == self.relay.is_some() {
            return;
        }
        self.offered = None;
        self.relay = match relay_on {
            true => start(self.server.services().clone()).ok(),
            false => None,
        };
    }

    fn relay_view(&self) -> Option<RelayView> {
        let relay = self.relay.as_ref()?;
        Some(match relay.state() {
            RelayState::Connected => RelayView::Connected,
            RelayState::Connecting => RelayView::Connecting,
            RelayState::Refused => RelayView::Refused {
                room_id: relay.room_id().to_owned(),
            },
        })
    }
}

impl HelmApp {
    pub(super) fn is_phone_access_on(&self) -> bool {
        self.phone.is_some()
    }

    /// *Open on phone*: binds access where the Mac is now when it is off or
    /// waiting for a recorded network, then shows the pairing modal with a fresh
    /// code. Lifts a hold-off of *Start at launch*.
    pub(super) fn open_on_phone(&mut self, ctx: &egui::Context, now: f64) {
        self.phone_starter.held_off = false;
        if !self.phone.as_ref().is_some_and(PhoneAccess::is_bound) {
            if let Err(message) = self.start_phone_access(ctx) {
                self.toasts.error(message, now);
                return;
            }
        }
        if let Some(phone) = &mut self.phone {
            phone.offered = None;
        }
        self.modal = Some(Modal::PhoneAccess);
    }

    /// Binds the server on the LAN — off any LAN with the relay on, the server
    /// waits for a recorded network and the relay carries access; the error says
    /// why it could not start.
    fn start_phone_access(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let bind = self.phone_starter.bind;
        let started = match self.start_phone_server(ctx, bind) {
            Err(StartError::NoLocalNetwork) if self.phone_relay => {
                let wait = self.phone_starter.bind_on_recorded_network;
                self.start_phone_server(ctx, wait).map_err(StartError::Bind)
            }
            started => started,
        };
        started.map_err(|err| match err {
            StartError::NoLocalNetwork => "Phone access needs a local network (Wi-Fi)".to_owned(),
            StartError::Bind(err) => format!("Phone access failed — {err}"),
        })
    }

    fn start_phone_server<E>(
        &mut self,
        ctx: &egui::Context,
        start: fn(PhoneServices) -> Result<PhoneServer, E>,
    ) -> Result<(), E> {
        let registry = Registry::default();
        registry.attach_conversations(self.conversations.clone());
        let (launcher, launches) = Launcher::channel(repaint_pacer(ctx));
        let services = PhoneServices {
            registry: registry.clone(),
            launcher,
            devices: self.phone_devices.clone(),
            uploads: UploadsFolder::in_cache(),
            alert: std::sync::Arc::new(|alert| {
                crate::notify::post(&alert.title(), &alert.body());
            }),
        };
        self.adopt_phone_server(start(services)?, registry, launches);
        Ok(())
    }

    /// `registry` and `launches` are the ones the server was started with.
    pub(super) fn adopt_phone_server(
        &mut self,
        server: PhoneServer,
        registry: Registry,
        launches: crossbeam_channel::Receiver<LaunchedPane>,
    ) {
        let mut phone = PhoneAccess {
            offered: None,
            server,
            relay: None,
            registry,
            launches,
            firewall: FirewallWatch::default(),
        };
        phone.follow_relay_preference(self.phone_relay, self.phone_starter.relay);
        self.phone = Some(phone);
        self.publish_phone_panes();
    }

    /// The *Reach from anywhere* toggle flipped: the relay follows at once while
    /// access is on.
    pub(super) fn phone_relay_changed(&mut self) {
        let (relay_on, start) = (self.phone_relay, self.phone_starter.relay);
        if let Some(phone) = &mut self.phone {
            phone.follow_relay_preference(relay_on, start);
        }
    }

    /// The user's *Stop*: *Start at launch* holds off until the next *Open on phone*.
    pub(super) fn stop_phone_access(&mut self) {
        self.phone_starter.held_off = true;
        self.end_phone_access();
    }

    fn end_phone_access(&mut self) {
        self.phone = None;
        if matches!(self.modal, Some(Modal::PhoneAccess)) {
            self.modal = None;
        }
    }

    /// At the agent poll: republish the live panes, or — access off — start it as
    /// *Start at launch* asks.
    pub(super) fn sync_phone_access(&mut self, ctx: &egui::Context) {
        if self.phone.is_none() {
            self.start_phone_access_at_launch(ctx);
        }
        self.publish_phone_panes();
    }

    /// *Start at launch* (remote.md §3.4): silent — no modal, no toast. The server
    /// binds by itself whenever the Mac is on a recorded network; the relay, on
    /// any network (relay.md §9).
    fn start_phone_access_at_launch(&mut self, ctx: &egui::Context) {
        let recorded_any = self.phone_devices.read(|book| !book.networks.is_empty());
        let reachable_somewhere = recorded_any || self.phone_relay;
        if !self.phone_access_at_launch || self.phone_starter.held_off || !reachable_somewhere {
            return;
        }
        let bind = self.phone_starter.bind_on_recorded_network;
        let _ = self.start_phone_server(ctx, bind);
    }

    fn publish_phone_panes(&self) {
        let Some(phone) = &self.phone else {
            return;
        };
        let mut panes = Vec::new();
        for (key, tab_panes) in &self.caches.panes {
            let Some(index) = self.caches.keys.iter().position(|k| k == &key.0) else {
                continue;
            };
            let Some(repo) = self.workspace.repo(index) else {
                continue;
            };
            for (pane_id, state) in tab_panes {
                let TerminalState::Live(pane) = state else {
                    continue;
                };
                panes.push(ExposedPane {
                    uid: pane.uid(),
                    project: self.workspace.project_name(index).unwrap_or_default(),
                    branch: self.caches.branch_labels.get(&key.0).cloned(),
                    tab: self
                        .workspace
                        .pane_label(key.1, *pane_id)
                        .unwrap_or_else(|| "Terminal".to_owned()),
                    line_stats: self.caches.dirty.get(&key.0).copied().unwrap_or_default(),
                    worktree: repo.path.clone(),
                    handle: pane.handle(),
                });
            }
        }
        phone.registry.publish(
            panes,
            self.agent_watcher.as_ref().map(AgentWatcher::link),
            self.theme_preset,
        );
        phone.registry.publish_targets(self.launch_targets());
        phone.registry.publish_projects(self.phone_projects());
    }

    /// Every entry, bare roots aside (remote.md §7.2); the registry leaves out
    /// those of a hidden project.
    fn launch_targets(&self) -> LaunchTargets {
        let entries = (0..self.workspace.len())
            .filter_map(|index| {
                let repo = self.workspace.repo(index).filter(|repo| !repo.bare)?;
                let branch = self
                    .caches
                    .keys
                    .get(index)
                    .and_then(|key| self.caches.branch_labels.get(key))
                    .cloned();
                Some(LaunchTarget::new(
                    repo.path.clone(),
                    self.workspace.project_name(index)?,
                    branch,
                    self.workspace.parent_root(index).is_some(),
                ))
            })
            .collect();
        let agents = self
            .agents
            .iter()
            .filter(|agent| agent.is_offered_on_phone())
            .cloned()
            .collect();
        LaunchTargets { entries, agents }
    }

    /// Every project, hidden ones included: the phone lists them all, like the eye (remote.md §7.4).
    fn phone_projects(&self) -> Vec<PhoneProject> {
        let repos: Vec<&Repo> = self.workspace.repos().collect();
        (0..repos.len())
            .filter(|&index| self.workspace.parent_root(index).is_none())
            .map(|root| {
                let entries = (0..repos.len())
                    .filter(|&i| {
                        i == root || self.workspace.parent_root(i) == Some(&repos[root].path)
                    })
                    .map(|i| repos[i].path.clone())
                    .collect();
                PhoneProject {
                    root: repos[root].path.clone(),
                    name: repos[root].name.clone(),
                    hidden: self.workspace.is_user_hidden(root),
                    entries,
                }
            })
            .collect()
    }

    /// What the phone hid or showed meanwhile; a project that left the workspace is skipped.
    pub(super) fn apply_phone_visibility_requests(&mut self) {
        let Some(phone) = &self.phone else {
            return;
        };
        for request in phone.registry.take_visibility_requests() {
            if let Some(root) = self.workspace.project_root_index(&request.root) {
                self.set_project_hidden(root, request.hidden);
            }
        }
    }

    /// What the phone closed meanwhile: each pane leaves its tab, its PTY dropped.
    pub(super) fn close_panes_closed_on_phone(&mut self) {
        let Some(phone) = &self.phone else {
            return;
        };
        let closed = phone.registry.take_close_requests();
        if closed.is_empty() {
            return;
        }
        for uid in closed {
            self.close_pane_of(uid);
        }
        self.caches.sync(&self.workspace);
    }

    fn close_pane_of(&mut self, uid: PaneUid) {
        let Some(PaneLocation { index, key, pane }) = self.locate_pane(uid.get()) else {
            return;
        };
        let tab_id = key.1;
        if let Some(panes) = self.caches.panes.get_mut(&key) {
            panes.remove(&pane);
        }
        self.workspace.close_pane(index, tab_id, pane);
    }

    /// Panes the phone launched become tabs of their entry, not activated; one
    /// whose entry left the workspace meanwhile is dropped.
    pub(super) fn adopt_launched_panes(&mut self) {
        let Some(phone) = &self.phone else {
            return;
        };
        let launched: Vec<LaunchedPane> = phone.launches.try_iter().collect();
        for LaunchedPane { entry, pane } in launched {
            let index = (0..self.workspace.len())
                .find(|&i| self.workspace.repo(i).is_some_and(|r| r.path == entry));
            let slot = index.and_then(|index| {
                let key = self.caches.keys.get(index)?.clone();
                Some((key, self.workspace.append_tab(index)?))
            });
            match slot {
                Some((key, (tab_id, pane_id))) => {
                    self.caches
                        .panes
                        .entry((key, tab_id))
                        .or_default()
                        .insert(pane_id, TerminalState::Live(Box::new(pane)));
                }
                None => {
                    if let Some(phone) = &self.phone {
                        phone.registry.forget(pane.uid());
                    }
                }
            }
        }
    }

    pub(super) fn render_phone_access_modal(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        ctx: &egui::Context,
    ) {
        let Some(phone) = &mut self.phone else {
            self.modal = None;
            return;
        };
        ctx.request_repaint_after(MODAL_REFRESH);
        phone.refresh_offered_pairing();
        let now = ctx.input(|i| i.time);
        let firewall = phone.firewall.poll(ctx, now, self.phone_starter.firewall);
        let view = PhoneAccessView {
            pairing: phone.offered.as_ref().map(|offered| OfferedPairingView {
                url: &offered.url,
                qr: offered.qr.as_ref(),
            }),
            clients: phone.clients(),
            firewall: firewall.filter(|_| phone.relay.is_none()),
            relay: phone.relay_view(),
        };
        let action = phone_access_modal(ui, palette, &view);
        if let Some(offered) = phone.offered.as_ref().filter(|_| action.copy_url) {
            ctx.copy_text(offered.url.clone());
            self.toasts.success("Link copied", now);
        }
        if action.open_firewall_settings {
            crate::remote::firewall::open_settings();
        }
        if action.stop {
            self.stop_phone_access();
        } else if action.dismiss {
            self.modal = None;
        }
    }
}
