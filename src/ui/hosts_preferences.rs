//! Preferences › Hosts (specs/hosts.md §10): how helm reaches each, what it lacks to run
//! sessions, and what they need there besides what helm finds by itself.

use lucide_icons::Icon;

use crate::host::check::Repair;
use crate::theme::Palette;
use crate::ui::picker::{Choice, PickOne, Trigger};
use crate::ui::preferences::{
    field_row, inline_progress, inline_status, pill_button, setting_divider, setting_row,
    settings_card, toggle_switch, wrapped_row, CARD_GAP,
};

const ABOUT: &str = "Claude Code sessions can run on any machine you reach over SSH: a server, \
                     a VPS, another Mac. Everything they need goes there by itself.";
const NAME: (&str, &str) = ("Name", "What the menu of a pane and its sessions say");
const ADDRESS: (&str, &str) = (
    "SSH address",
    "As you type it after ssh; your key opens it without a password",
);
const ADDRESS_HINT: &str = "user@host, or a host of ~/.ssh/config";
const EXTRA: (&str, &str) = (
    "Also copy",
    "Files and folders its sessions need, one per line; Claude's settings, your skills and your \
     tools' files go by themselves",
);
const EXTRA_HINT: &str = "~/Documents/fixtures";
const KEYS: &str = "Lend my SSH keys";
const KEYS_ABOUT: &str = "git over SSH works there, as long as helm is connected; so it does for \
                          whoever is root on it";
const ADD: &str = "Add a host";
const ANOTHER: &str = "Another address…";

/// A host's fields, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostFields {
    pub name: String,
    pub address: String,
    pub lends_keys: bool,
    /// One path per line.
    pub extra_paths: String,
}

pub struct HostView<'a> {
    pub label: String,
    pub fields: &'a mut HostFields,
    pub is_checking: bool,
    /// As of the last *Check*: none left once it runs sessions as this Mac does.
    pub repairs: Option<&'a [Repair]>,
}

pub struct HostsView<'a> {
    pub hosts: Vec<HostView<'a>>,
    /// The hosts of `~/.ssh/config`, those already set left out.
    pub known: &'a [String],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostsAction {
    Changed(usize),
    Check(usize),
    /// Types a repair of a host in a new terminal tab.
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
    ui.add_space(CARD_GAP);
    for (index, host) in view.hosts.into_iter().enumerate() {
        let done = ui.push_id(("host", index), |ui| host_card(ui, palette, (index, host)));
        action = done.inner.or(action);
        ui.add_space(CARD_GAP);
    }
    add_host(ui, palette, view.known).or(action)
}

fn host_card(
    ui: &mut egui::Ui,
    palette: &Palette,
    (index, host): (usize, HostView<'_>),
) -> Option<HostsAction> {
    let mut action = None;
    let fields = host.fields;
    settings_card(ui, palette, |ui| {
        let mut changed = field_row(ui, palette, NAME, (&mut fields.name, &host.label));
        setting_divider(ui, palette);
        changed |= field_row(ui, palette, ADDRESS, (&mut fields.address, ADDRESS_HINT));
        setting_divider(ui, palette);
        setting_row(ui, palette, KEYS, Some(KEYS_ABOUT), |ui| {
            changed |= toggle_switch(ui, palette, &mut fields.lends_keys);
        });
        setting_divider(ui, palette);
        changed |= field_row(ui, palette, EXTRA, (&mut fields.extra_paths, EXTRA_HINT));
        if changed {
            action = Some(HostsAction::Changed(index));
        }
        setting_divider(ui, palette);
        let has_address = !fields.address.trim().is_empty();
        let (told, ink) = match host.repairs {
            Some([]) => ("Ready", palette.git_added),
            Some(_) => ("To do", palette.git_deleted),
            None => ("", palette.text_muted),
        };
        let about = Some("It answers, and has what sessions need");
        setting_row(ui, palette, "Readiness", about, |ui| {
            if host.is_checking {
                return inline_progress(ui, palette, "Checking…");
            }
            if pill_button(ui, palette, "Check", has_address, true) {
                action = Some(HostsAction::Check(index));
            }
            inline_status(ui, told, ink);
        });
        for (repair, missing) in host.repairs.unwrap_or_default().iter().enumerate() {
            setting_divider(ui, palette);
            if repair_row(ui, palette, missing) {
                let host = index;
                action = Some(HostsAction::Fix { host, repair });
            }
        }
        setting_divider(ui, palette);
        let title = format!("Remove {}", host.label);
        let about = Some("What it holds stays there");
        setting_row(ui, palette, &title, about, |ui| {
            if pill_button(ui, palette, "Remove", true, false) {
                action = Some(HostsAction::Remove(index));
            }
        });
    });
    action
}

/// `true` when *Fix…* is clicked.
fn repair_row(ui: &mut egui::Ui, palette: &Palette, repair: &Repair) -> bool {
    let told = sentence(&repair.told);
    let Some(command) = &repair.command else {
        setting_row(ui, palette, &told, None, |_| {});
        return false;
    };
    wrapped_row(ui, palette, (&told, command), |ui| {
        pill_button(ui, palette, "Fix…", true, false)
    })
}

fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}

fn add_host(ui: &mut egui::Ui, palette: &Palette, known: &[String]) -> Option<HostsAction> {
    let trigger = Trigger::new(ADD).icon(Some(Icon::Plus)).show(ui, palette);
    let choices: Vec<Choice> = known
        .iter()
        .map(String::as_str)
        .chain([ANOTHER])
        .map(Choice::new)
        .collect();
    let picked = PickOne::new(&choices, None).show(&trigger, palette)?;
    Some(HostsAction::Add(
        known.get(picked).cloned().unwrap_or_default(),
    ))
}
