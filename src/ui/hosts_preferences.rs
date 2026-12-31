//! Preferences › Hosts (specs/hosts.md §10): whether each can run sessions, what to do when
//! it cannot, and the settings few need, folded.

use lucide_icons::Icon;

use crate::host::check::{Repair, Urgency};
use crate::theme::{self, Palette};
use crate::ui::paint_icon;
use crate::ui::picker::{Choice, PickOne, Trigger};
use crate::ui::preferences::{
    disclosure_row, field_row, inline_progress, inline_status, pill_button, setting_divider,
    settings_card, tall_field, toggle_switch, wrapped_row, Disclosure, CARD_GAP, CARD_PAD_X,
    DESCRIPTION_SIZE, LABEL_GAP, LABEL_SIZE, SEGMENT_SIZE,
};

const ABOUT: &str = "Run Claude Code sessions on another machine: a server, a VPS, another Mac. \
                     helm sets it up and copies your project, your Claude settings and your \
                     skills there.";
const HOW: &str = "To use one, open a Claude Code session: before your first message, choose the \
                   machine under the message field, or at the top right of its terminal.";
const NEW: (&str, &str) = (
    "New host",
    "Its SSH address, as you type it after ssh in a terminal",
);
const NAME: (&str, &str) = ("Name", "Shown in the menus and on the tabs");
const ADDRESS: (&str, &str) = ("SSH address", "As you type it after ssh in a terminal");
const ADDRESS_HINT: &str = "user@host";
const KEYS: (&str, &str) = (
    "Let its sessions use my SSH keys",
    "Only needed to git push over SSH from there. Anyone who administers that machine can use \
     them too, while helm is connected",
);
const EXTRA: (&str, &str) = (
    "Copy more files",
    "One path per line. The project, Claude's settings, your skills and your tools' files are \
     already copied",
);
const EXTRA_HINT: &str = "~/Documents/fixtures";
const REMOVE: (&str, &str) = ("Remove this host", "Nothing is deleted on it");
const ADVANCED: &str = "Advanced";
const ADD: &str = "Add a host";
const TYPED: &str = "Type an address…";
const KNOWN_FROM: &str = "~/.ssh/config";
const STATE_ICON_SIZE: f32 = 15.0;
const STATE_GAP: f32 = 8.0;

/// A host's fields, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostFields {
    pub name: String,
    pub address: String,
    pub lends_keys: bool,
    /// One path per line.
    pub extra_paths: String,
}

impl HostFields {
    fn is_customized(&self) -> bool {
        self.lends_keys || !self.extra_paths.trim().is_empty()
    }
}

pub struct HostView<'a> {
    pub label: String,
    pub fields: &'a mut HostFields,
    /// Its address is still being typed.
    pub is_new: bool,
    pub is_checking: bool,
    /// As of the last check: none left once it runs sessions as this Mac does.
    pub repairs: Option<&'a [Repair]>,
}

pub struct HostsView<'a> {
    pub hosts: Vec<HostView<'a>>,
    /// The hosts of `~/.ssh/config`, those already set left out.
    pub known: &'a [String],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostsAction {
    Changed,
    /// Its address: what was known of it no longer holds.
    Readdressed(usize),
    /// A new host is kept from its first check on.
    Check(usize),
    /// Runs a repair of a host in the user's terminal app.
    Fix {
        host: usize,
        repair: usize,
    },
    Remove(usize),
    /// By its address, empty for one to type.
    Add(String),
}

pub fn hosts_section(
    ui: &mut egui::Ui,
    palette: &Palette,
    view: HostsView<'_>,
) -> Option<HostsAction> {
    let mut action = None;
    ui.label(egui::RichText::new(ABOUT).color(palette.text_secondary));
    if !view.hosts.is_empty() {
        ui.label(egui::RichText::new(HOW).color(palette.text_secondary));
    }
    ui.add_space(CARD_GAP);
    let has_new = view.hosts.iter().any(|host| host.is_new);
    let has_none = view.hosts.is_empty();
    for (index, host) in view.hosts.into_iter().enumerate() {
        let card = if host.is_new {
            new_host_card
        } else {
            host_card
        };
        let done = ui.push_id(("host", index), |ui| card(ui, palette, (index, host)));
        action = done.inner.or(action);
        ui.add_space(CARD_GAP);
    }
    if has_new {
        return action;
    }
    if view.known.is_empty() {
        let is_added = pill_button(ui, palette, ADD, true, has_none);
        return action.or(is_added.then(|| HostsAction::Add(String::new())));
    }
    add_host(ui, palette, view.known).or(action)
}

fn new_host_card(
    ui: &mut egui::Ui,
    palette: &Palette,
    (index, host): (usize, HostView<'_>),
) -> Option<HostsAction> {
    let mut action = None;
    let address = &mut host.fields.address;
    let focused_id = ui.id().with("focused");
    let mut is_focused = ui.data(|data| data.get_temp::<bool>(focused_id)) == Some(true);
    settings_card(ui, palette, |ui| {
        let margin = egui::Margin::symmetric(CARD_PAD_X as i8, 16);
        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = LABEL_GAP;
            let title = ui.label(strong(ui, NEW.0).color(palette.text_primary));
            ui.label(small(NEW.1).color(palette.text_muted));
            ui.add_space(LABEL_GAP);
            let row = egui::vec2(ui.available_width(), SEGMENT_SIZE.y);
            let from_right = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(row, from_right, |ui| {
                let has_address = !address.trim().is_empty();
                if pill_button(ui, palette, "Cancel", true, false) {
                    action = Some(HostsAction::Remove(index));
                }
                let is_connected = pill_button(ui, palette, "Connect", has_address, has_address);
                let hint = egui::RichText::new(ADDRESS_HINT).color(palette.text_muted);
                let field = tall_field(address).hint_text(hint);
                let field = ui.add_sized(ui.available_size(), field);
                let field = field.labelled_by(title.id);
                if !std::mem::replace(&mut is_focused, true) {
                    field.request_focus();
                }
                let is_entered =
                    field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if has_address && (is_connected || is_entered) {
                    action = Some(HostsAction::Check(index));
                }
            });
        });
    });
    // The next new one is another card at the same place.
    is_focused &= action.is_none();
    ui.data_mut(|data| data.insert_temp(focused_id, is_focused));
    action
}

fn host_card(
    ui: &mut egui::Ui,
    palette: &Palette,
    (index, host): (usize, HostView<'_>),
) -> Option<HostsAction> {
    let mut action = None;
    settings_card(ui, palette, |ui| {
        let reached = format!("ssh {}", host.fields.address.trim());
        let is_checked = wrapped_row(ui, palette, (&host.label, &reached), |ui| {
            state_and_check(ui, palette, &host)
        });
        if is_checked {
            action = Some(HostsAction::Check(index));
        }
        for (repair, missing) in host.repairs.unwrap_or_default().iter().enumerate() {
            setting_divider(ui, palette);
            if repair_row(ui, palette, missing) {
                let host = index;
                action = Some(HostsAction::Fix { host, repair });
            }
        }
        setting_divider(ui, palette);
        action = advanced(ui, palette, (index, host.fields)).or(action.take());
    });
    action
}

/// `true` when its check is asked.
fn state_and_check(ui: &mut egui::Ui, palette: &Palette, host: &HostView<'_>) -> bool {
    if host.is_checking {
        inline_progress(ui, palette, "Checking…");
        return false;
    }
    let has_address = !host.fields.address.trim().is_empty();
    let is_checked = match host.repairs {
        None => pill_button(ui, palette, "Check", has_address, has_address),
        Some(_) => pill_button(ui, palette, "Check again", has_address, false),
    };
    let (icon, told, ink) = state(palette, host.repairs);
    inline_status(ui, &told, ink);
    state_icon(ui, icon, ink);
    is_checked
}

fn state(palette: &Palette, repairs: Option<&[Repair]>) -> (Icon, String, egui::Color32) {
    let Some(repairs) = repairs else {
        let told = "Not checked yet".to_owned();
        return (Icon::CircleDashed, told, palette.text_muted);
    };
    let is_required = |repair: &&Repair| repair.urgency == Urgency::Required;
    match repairs.iter().map(|repair| repair.urgency).max() {
        None | Some(Urgency::Recommended) => {
            (Icon::CircleCheck, "Ready".to_owned(), palette.git_added)
        }
        Some(Urgency::Required) => {
            let told = match repairs.iter().filter(is_required).count() {
                1 => "1 thing to install or fix".to_owned(),
                steps => format!("{steps} things to install or fix"),
            };
            (Icon::CircleAlert, told, palette.git_modified)
        }
        Some(Urgency::NoAccess) => {
            let told = "Can't connect".to_owned();
            (Icon::CircleX, told, palette.git_deleted)
        }
    }
}

fn state_icon(ui: &mut egui::Ui, icon: Icon, ink: egui::Color32) {
    let size = egui::Vec2::splat(STATE_ICON_SIZE);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    paint_icon(ui.painter(), rect.center(), STATE_ICON_SIZE, icon, ink);
}

/// `true` when it is to run in the terminal.
fn repair_row(ui: &mut egui::Ui, palette: &Palette, repair: &Repair) -> bool {
    let margin = egui::Margin::symmetric(CARD_PAD_X as i8, 14);
    let row = egui::Frame::new().inner_margin(margin).show(ui, |ui| {
        let sides = egui::Sides::new().shrink_left().spacing(CARD_PAD_X);
        let (_, is_run) = sides.show(
            ui,
            |ui| repair_texts(ui, palette, repair),
            |ui| {
                repair.command.is_some() && pill_button(ui, palette, "Fix in Terminal", true, false)
            },
        );
        is_run
    });
    row.inner
}

fn repair_texts(ui: &mut egui::Ui, palette: &Palette, repair: &Repair) {
    let (icon, ink) = match repair.urgency {
        Urgency::Recommended => (Icon::Info, palette.text_secondary),
        Urgency::Required => (Icon::CircleAlert, palette.git_modified),
        Urgency::NoAccess => (Icon::CircleX, palette.git_deleted),
    };
    let told = match repair.urgency {
        Urgency::Recommended => format!("Optional: {}", repair.told),
        _ => sentence(&repair.told),
    };
    ui.spacing_mut().item_spacing.x = STATE_GAP;
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
        state_icon(ui, icon, ink);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = LABEL_GAP;
            ui.label(strong(ui, &told).color(palette.text_primary));
            ui.label(small(repair.advice).color(palette.text_muted));
            if let Some(command) = &repair.command {
                let command = small(command).monospace().color(palette.text_secondary);
                ui.add(egui::Label::new(command).truncate());
            }
        });
    });
}

fn strong(ui: &egui::Ui, text: &str) -> egui::RichText {
    let medium = theme::medium_family(ui.ctx());
    egui::RichText::new(text).size(LABEL_SIZE).family(medium)
}

fn small(text: &str) -> egui::RichText {
    egui::RichText::new(text).size(DESCRIPTION_SIZE)
}

fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}

/// What works as it is for most: folded, saying whether anything was changed.
fn advanced(
    ui: &mut egui::Ui,
    palette: &Palette,
    (index, fields): (usize, &mut HostFields),
) -> Option<HostsAction> {
    let open_id = ui.id().with("advanced");
    let mut open = ui.data(|data| data.get_temp::<bool>(open_id)) == Some(true);
    let header = Disclosure {
        title: ADVANCED,
        detail: match fields.is_customized() {
            true => "Customized",
            false => "Recommended defaults",
        },
        detail_font: egui::FontId::proportional(DESCRIPTION_SIZE),
        open,
    };
    open ^= disclosure_row(ui, palette, &header).clicked();
    let action = match open {
        true => advanced_rows(ui, palette, (index, fields)),
        false => None,
    };
    // The next host takes the place of one removed.
    open &= !matches!(action, Some(HostsAction::Remove(_)));
    ui.data_mut(|data| data.insert_temp(open_id, open));
    action
}

fn advanced_rows(
    ui: &mut egui::Ui,
    palette: &Palette,
    (index, fields): (usize, &mut HostFields),
) -> Option<HostsAction> {
    setting_divider(ui, palette);
    let mut changed = field_row(ui, palette, NAME, (&mut fields.name, "Optional"));
    setting_divider(ui, palette);
    let is_readdressed = field_row(ui, palette, ADDRESS, (&mut fields.address, ADDRESS_HINT));
    setting_divider(ui, palette);
    changed |= wrapped_row(ui, palette, KEYS, |ui| {
        toggle_switch(ui, palette, &mut fields.lends_keys)
    });
    setting_divider(ui, palette);
    changed |= field_row(ui, palette, EXTRA, (&mut fields.extra_paths, EXTRA_HINT));
    setting_divider(ui, palette);
    let is_removed = wrapped_row(ui, palette, REMOVE, |ui| {
        pill_button(ui, palette, "Remove", true, false)
    });
    if is_removed {
        return Some(HostsAction::Remove(index));
    }
    if is_readdressed {
        return Some(HostsAction::Readdressed(index));
    }
    changed.then_some(HostsAction::Changed)
}

fn add_host(ui: &mut egui::Ui, palette: &Palette, known: &[String]) -> Option<HostsAction> {
    let trigger = Trigger::new(ADD).icon(Some(Icon::Plus)).show(ui, palette);
    let known_choices = known
        .iter()
        .map(|host| Choice::new(host).detail(KNOWN_FROM).icon(Icon::Server));
    let choices: Vec<Choice> = std::iter::once(Choice::new(TYPED).icon(Icon::Pencil))
        .chain(known_choices)
        .collect();
    let picked = PickOne::new(&choices, None).show(&trigger, palette)?;
    let address = picked.checked_sub(1).and_then(|host| known.get(host));
    Some(HostsAction::Add(address.cloned().unwrap_or_default()))
}
