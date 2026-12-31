//! Where the session of a pane runs, the menu that moves it, and the name it carries once
//! it runs on a host (specs/hosts.md §2).

use lucide_icons::Icon;

use crate::host::moving::Step;
use crate::host::switches::Position;
use crate::theme::{Palette, RADIUS_PILL};
use crate::ui::chat_view::VIEW_SWITCH_W;
use crate::ui::file_viewer::size_label;
use crate::ui::picker::{Choice, PickOne};
use crate::ui::spinner::Spinner;
use crate::ui::terminal_view::{GRIP_RESERVE, GRIP_TOP, PANE_CONTROL_HEIGHT};
use crate::ui::{clickable, paint_icon};

pub const THIS_MAC: &str = "This Mac";
pub const THIS_MAC_ICON: Icon = Icon::Laptop;
pub const HOST_ICON: Icon = Icon::Server;
const MENU_TITLE: &str = "Run this session on";
const MANAGE_HOSTS: &str = "Manage hosts…";
const GIVE_UP: &str = "Cancel the move: the session stays where it is";
const CAN_MOVE: &str = "Choose the machine that runs this session, before your first message";
const LABEL_SIZE: f32 = 11.5;
const PAD: f32 = 9.0;
const MARK_W: f32 = 12.0;
const END_W: f32 = 11.0;
const MARK_GAP: f32 = 6.0;
/// Between it and *Chat | Terminal*.
const GAP: f32 = 6.0;

/// Where the session of a pane runs, and where it can go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostSwitch {
    /// The one that runs the session, or is on its way to or from it.
    pub host: Option<String>,
    pub position: Position,
    /// All those the user set.
    pub hosts: Vec<String>,
    /// Why the session stays where it is.
    pub refusal: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostChoice {
    ThisMac,
    /// Among [`HostSwitch::hosts`].
    Host(usize),
    ManageHosts,
    /// Of the move under way.
    GiveUp,
}

impl HostSwitch {
    /// The session is on its way: what the user sends it waits.
    pub fn is_moving(&self) -> bool {
        matches!(self.position, Position::Leaving(_) | Position::Returning)
    }

    /// The host, once it runs the session.
    pub fn runs_on(&self) -> Option<&str> {
        let is_there = matches!(self.position, Position::There { .. } | Position::Returning);
        self.host.as_deref().filter(|_| is_there)
    }

    /// It stays in sight, hovered or not: it has something to tell, or the session can
    /// still move.
    pub fn is_told(&self) -> bool {
        self.is_moving() || self.is_out_of_reach() || self.refusal.is_none()
    }

    fn explanation(&self) -> String {
        if self.is_moving() {
            return GIVE_UP.to_owned();
        }
        if self.is_out_of_reach() {
            let host = self.host.as_deref().unwrap_or_default();
            return format!("The session goes on there; {host} is tried again by itself");
        }
        self.refusal.clone().unwrap_or_else(|| CAN_MOVE.to_owned())
    }

    fn is_out_of_reach(&self) -> bool {
        matches!(
            self.position,
            Position::There {
                is_out_of_reach: true
            }
        )
    }

    fn label(&self) -> String {
        let host = self.host.as_deref().unwrap_or(THIS_MAC);
        let step = match self.position {
            Position::Here => return "On this Mac".to_owned(),
            Position::There { .. } if self.is_out_of_reach() => {
                return format!("{host} is out of reach");
            }
            Position::There { .. } => return format!("On {host}"),
            Position::Returning => return "Starting on this Mac…".to_owned(),
            Position::Leaving(step) => step,
        };
        match step {
            Step::Connecting => format!("Reaching {host}…"),
            Step::SendingSettings => "Copying Claude's settings…".to_owned(),
            Step::SendingProject => "Copying the project…".to_owned(),
            Step::SendingFiles { sent, bytes } => {
                format!("Copying {} of {}…", size_label(sent), size_label(bytes))
            }
            Step::Installing => format!("Installing the project on {host}…"),
            Step::Starting => format!("Starting on {host}…"),
        }
    }

    /// What a click on it does, as an icon.
    fn end(&self) -> Option<Icon> {
        if self.is_moving() {
            return Some(Icon::X);
        }
        self.refusal.is_none().then_some(Icon::ChevronDown)
    }
}

/// At the pane's top right, before *Chat | Terminal*: while the pane is hovered, and
/// whenever it has something to tell.
pub fn host_switch(
    ui: &mut egui::Ui,
    palette: &Palette,
    pane: egui::Rect,
    switch: &HostSwitch,
) -> Option<HostChoice> {
    let label = switch.label();
    let size = egui::vec2(label_width(ui, switch, &label), PANE_CONTROL_HEIGHT);
    let right = pane.right() - GRIP_RESERVE - VIEW_SWITCH_W - GAP;
    let corner = egui::pos2(right - size.x, pane.top() + GRIP_TOP);
    let rect = egui::Rect::from_min_size(corner, size);
    // Its open menu must outlive a change of what the pane shows.
    let id = ui.id().with("host_switch");
    let mut overlay = ui.new_child(egui::UiBuilder::new().max_rect(rect).id(id));
    let is_enabled = switch.end().is_some();
    let (rect, response, is_hovered) = clickable(&mut overlay, size, is_enabled);
    let is_open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    if !(switch.is_told() || is_open || ui.rect_contains_pointer(pane)) {
        return None;
    }
    let fill = if is_hovered || is_open {
        palette.bg_surface_hover
    } else {
        palette.bg_canvas
    };
    let border = egui::Stroke::new(1.0_f32, palette.border_subtle);
    let radius = egui::CornerRadius::same(RADIUS_PILL);
    ui.painter()
        .rect(rect, radius, fill, border, egui::StrokeKind::Inside);
    paint_contents(ui, palette, rect, (switch, &label));
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, is_enabled, &label));
    if !is_open {
        response.clone().on_hover_text(switch.explanation());
    }
    if switch.is_moving() {
        return response.clicked().then_some(HostChoice::GiveUp);
    }
    if switch.refusal.is_some() {
        return None;
    }
    menu(&response, palette, switch)
}

fn menu(trigger: &egui::Response, palette: &Palette, switch: &HostSwitch) -> Option<HostChoice> {
    let hosts = switch.hosts.iter();
    let named = hosts.map(|host| Choice::new(host).icon(HOST_ICON));
    let choices: Vec<Choice> = std::iter::once(Choice::new(THIS_MAC).icon(THIS_MAC_ICON))
        .chain(named)
        .chain([Choice::new(MANAGE_HOSTS).icon(Icon::Settings)])
        .collect();
    let current = match &switch.host {
        None => Some(0),
        Some(host) => switch
            .hosts
            .iter()
            .position(|of| of == host)
            .map(|at| at + 1),
    };
    let picked = PickOne::new(&choices, current)
        .title(MENU_TITLE)
        .show(trigger, palette)?;
    // `Enter`, after what the user types next, would press it again.
    trigger.surrender_focus();
    Some(match picked.checked_sub(1) {
        None => HostChoice::ThisMac,
        Some(host) if host < switch.hosts.len() => HostChoice::Host(host),
        Some(_) => HostChoice::ManageHosts,
    })
}

fn paint_contents(
    ui: &egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    (switch, label): (&HostSwitch, &str),
) {
    let mark = egui::pos2(rect.left() + PAD + MARK_W / 2.0, rect.center().y);
    if switch.is_moving() {
        let mark = egui::Rect::from_center_size(mark, egui::Vec2::splat(MARK_W));
        Spinner::new().color(palette.accent).paint_at(ui, mark);
    } else {
        let (icon, ink) = match switch.position {
            _ if switch.is_out_of_reach() => (Icon::CloudOff, palette.git_deleted),
            Position::Here => (THIS_MAC_ICON, palette.text_secondary),
            _ => (HOST_ICON, palette.accent),
        };
        paint_icon(ui.painter(), mark, MARK_W, icon, ink);
    }
    ui.painter().text(
        egui::pos2(rect.left() + PAD + MARK_W + MARK_GAP, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(LABEL_SIZE),
        palette.text_secondary,
    );
    if let Some(end) = switch.end() {
        let at = egui::pos2(rect.right() - PAD - END_W / 2.0, rect.center().y);
        paint_icon(ui.painter(), at, END_W, end, palette.text_muted);
    }
}

/// The room it takes at the right of a pane's title.
pub fn width(ui: &egui::Ui, switch: &HostSwitch) -> f32 {
    label_width(ui, switch, &switch.label()) + GAP
}

fn label_width(ui: &egui::Ui, switch: &HostSwitch, label: &str) -> f32 {
    let end = if switch.end().is_some() {
        MARK_GAP + END_W
    } else {
        0.0
    };
    let font = egui::FontId::proportional(LABEL_SIZE);
    let ink = egui::Color32::PLACEHOLDER;
    let label = ui.painter().layout_no_wrap(label.to_owned(), font, ink);
    (2.0 * PAD + MARK_W + MARK_GAP + label.size().x + end).ceil()
}

/// `text`, behind the name of the host its session runs on: a cut title keeps it.
pub fn marked(
    palette: &Palette,
    host: Option<&str>,
    (text, format): (&str, egui::text::TextFormat),
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    if let Some(host) = host {
        let accented = egui::text::TextFormat::simple(format.font_id.clone(), palette.accent);
        job.append(&format!("{host}  "), 0.0, accented);
    }
    job.append(text, 0.0, format);
    job
}
