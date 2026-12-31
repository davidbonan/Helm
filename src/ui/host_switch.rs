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
use crate::ui::tones::Tones;
use crate::ui::{clickable, paint_icon};

pub const THIS_MAC: &str = "This Mac";
pub const THIS_MAC_ICON: Icon = Icon::Laptop;
pub const HOST_ICON: Icon = Icon::Server;
const MENU_TITLE: &str = "Run this session on";
const MANAGE_HOSTS: &str = "Manage hosts…";
const GIVE_UP: &str = "Cancel the move: the session stays where it is";
const CAN_MOVE: &str = "Choose the machine that runs this session";
/// Over a terminal.
const PILL_TEXT: f32 = 11.5;
/// Under a chat's composer.
const LINE_TEXT: f32 = 12.5;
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
    /// The user wrote to it already.
    pub has_begun: bool,
    /// It is in a turn where it is: what the user sends still goes to it.
    pub is_in_turn: bool,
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
    pub fn is_moving(&self) -> bool {
        matches!(self.position, Position::Leaving(_) | Position::Returning(_))
    }

    /// The session is on its way: what the user sends it waits.
    pub fn holds_messages(&self) -> bool {
        self.is_moving() && !self.is_in_turn
    }

    /// The host, once it runs the session.
    pub fn runs_on(&self) -> Option<&str> {
        let is_there = matches!(
            self.position,
            Position::There { .. } | Position::Returning(_)
        );
        self.host.as_deref().filter(|_| is_there)
    }

    /// It stays in sight, hovered or not: it has something to tell, or the session starts.
    pub fn is_told(&self) -> bool {
        let is_new = self.refusal.is_none() && !self.has_begun;
        self.is_moving() || self.is_out_of_reach() || is_new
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
            Position::Returning(step) => {
                let told = match step {
                    Step::AwaitingTurn => "Comes back when this turn ends",
                    Step::Starting => "Starting on this Mac…",
                    _ => "Copying its work here…",
                };
                return told.to_owned();
            }
            Position::Leaving(step) => step,
        };
        match step {
            Step::AwaitingTurn => format!("Moves to {host} when this turn ends"),
            Step::Connecting => format!("Reaching {host}…"),
            Step::SendingSettings => "Copying Claude's settings…".to_owned(),
            Step::SendingProject => "Copying the project…".to_owned(),
            Step::SendingFiles { sent, bytes } => {
                format!("Copying {} of {}…", size_label(sent), size_label(bytes))
            }
            Step::Installing => format!("Installing the project on {host}…"),
            Step::BringingWork | Step::Starting => format!("Starting on {host}…"),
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

/// At the top right of a terminal, before *Chat | Terminal*: while the pane is hovered, and
/// whenever it has something to tell.
pub fn host_switch(
    ui: &mut egui::Ui,
    palette: &Palette,
    pane: egui::Rect,
    switch: &HostSwitch,
) -> Option<HostChoice> {
    let contents = Contents::laid_out(ui, switch, PILL_TEXT);
    let size = egui::vec2(contents.width(), PANE_CONTROL_HEIGHT);
    let right = pane.right() - GRIP_RESERVE - VIEW_SWITCH_W - GAP;
    let corner = egui::pos2(right - size.x, pane.top() + GRIP_TOP);
    let rect = egui::Rect::from_min_size(corner, size);
    // Its open menu must outlive a change of what the pane shows.
    let id = ui.id().with("host_switch");
    let mut overlay = ui.new_child(egui::UiBuilder::new().max_rect(rect).id(id));
    let (rect, response, is_hovered) = clickable(&mut overlay, size, switch.end().is_some());
    let is_open = is_menu_open(&response);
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
    contents.paint(ui, palette, (rect, palette.text_secondary));
    chosen(&response, palette, switch)
}

/// Under a chat's composer, at all times; within `room`, its icon alone when the name of
/// the machine does not fit.
pub(super) fn machine_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    switch: &HostSwitch,
    room: f32,
) -> Option<HostChoice> {
    let mut contents = Contents::laid_out(ui, switch, LINE_TEXT);
    if contents.width() > room {
        contents.label = None;
    }
    let size = egui::vec2(contents.width(), PANE_CONTROL_HEIGHT);
    let id = ui.id().with("machine");
    let line = ui.scope_builder(egui::UiBuilder::new().id(id), |ui| {
        let (rect, response, is_hovered) = clickable(ui, size, switch.end().is_some());
        let tones = Tones::of(palette);
        let is_lit = is_hovered || is_menu_open(&response);
        if is_lit {
            ui.painter()
                .rect_filled(rect, rect.height() / 2.0, tones.tint);
        }
        let ink = if is_lit {
            palette.text_primary
        } else {
            tones.muted
        };
        contents.paint(ui, palette, (rect, ink));
        chosen(&response, palette, switch)
    });
    line.inner
}

fn is_menu_open(response: &egui::Response) -> bool {
    egui::Popup::is_id_open(&response.ctx, egui::Popup::default_response_id(response))
}

/// Says what the control is for, and what the user does with it.
fn chosen(response: &egui::Response, palette: &Palette, switch: &HostSwitch) -> Option<HostChoice> {
    let label = switch.label();
    let is_enabled = switch.end().is_some();
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, is_enabled, &label));
    if !is_menu_open(response) {
        let told = format!("{label}\n{}", switch.explanation());
        response.clone().on_hover_text(told);
    }
    if switch.is_moving() {
        return response.clicked().then_some(HostChoice::GiveUp);
    }
    if switch.refusal.is_some() {
        return None;
    }
    menu(response, palette, switch)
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

/// The control's icon, its label and what a click on it does.
struct Contents<'a> {
    switch: &'a HostSwitch,
    /// `None` when its icon stands alone.
    label: Option<std::sync::Arc<egui::Galley>>,
}

impl<'a> Contents<'a> {
    fn laid_out(ui: &egui::Ui, switch: &'a HostSwitch, size: f32) -> Self {
        let font = egui::FontId::proportional(size);
        let ink = egui::Color32::PLACEHOLDER;
        let label = ui.painter().layout_no_wrap(switch.label(), font, ink);
        Self {
            switch,
            label: Some(label),
        }
    }

    fn width(&self) -> f32 {
        let label = self.label.as_ref();
        let label = label.map_or(0.0, |label| MARK_GAP + label.size().x);
        let end = self.switch.end().map_or(0.0, |_| MARK_GAP + END_W);
        (2.0 * PAD + MARK_W + label + end).ceil()
    }

    fn paint(&self, ui: &egui::Ui, palette: &Palette, (rect, ink): (egui::Rect, egui::Color32)) {
        let mark = egui::pos2(rect.left() + PAD + MARK_W / 2.0, rect.center().y);
        if self.switch.is_moving() {
            let mark = egui::Rect::from_center_size(mark, egui::Vec2::splat(MARK_W));
            Spinner::new().color(palette.accent).paint_at(ui, mark);
        } else {
            let (icon, ink) = match self.switch.position {
                _ if self.switch.is_out_of_reach() => (Icon::CloudOff, palette.git_deleted),
                Position::Here => (THIS_MAC_ICON, ink),
                _ => (HOST_ICON, palette.accent),
            };
            paint_icon(ui.painter(), mark, MARK_W, icon, ink);
        }
        if let Some(label) = &self.label {
            let left = rect.left() + PAD + MARK_W + MARK_GAP;
            let top = rect.center().y - label.size().y / 2.0;
            ui.painter()
                .galley(egui::pos2(left, top), label.clone(), ink);
        }
        if let Some(end) = self.switch.end() {
            let at = egui::pos2(rect.right() - PAD - END_W / 2.0, rect.center().y);
            paint_icon(ui.painter(), at, END_W, end, palette.text_muted);
        }
    }
}

/// The room it takes at the right of a pane's title.
pub fn width(ui: &egui::Ui, switch: &HostSwitch) -> f32 {
    Contents::laid_out(ui, switch, PILL_TEXT).width() + GAP
}

/// That of [`machine_button`] with the machine's name.
pub(super) fn line_width(ui: &egui::Ui, switch: &HostSwitch) -> f32 {
    Contents::laid_out(ui, switch, LINE_TEXT).width()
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
