//! Under the surface, what Claude Code's status line shows (conversation.md §15): the
//! agent's logo, the account, the model, the account's usage limits, and how full the
//! context is.

use std::time::SystemTime;

use super::model_button::{model_button, with_effort};
use super::surface::{text_button, INSET};
use super::tones::Tones;
use crate::agent_watch::claude_status::SessionStatus;
use crate::conversation::agent::Agent;
use crate::theme::{blend, medium_family, Palette};
use crate::ui::agent_mark::AgentMark;

const TEXT: f32 = 12.5;
pub(super) const HEIGHT: f32 = 26.0;
const GAP: f32 = 8.0;
const MARK: f32 = 14.0;
/// The model's button already pads its label.
const BUTTON_GAP: f32 = 2.0;
const METER: egui::Vec2 = egui::vec2(56.0, 4.0);
const COMPACT: (&str, &str) = ("Compact", "Summarize the conversation to free context");
const COMPACT_COMMAND: &str = "/compact";
/// A line narrower than this keeps of the context its share alone.
const NARROW: f32 = 400.0;
/// A line narrower than this leaves the usage limits a line of their own, under it.
const ROOM_FOR_LIMITS: f32 = 560.0;
/// Less than this and the model gives its place to the hint.
const MODEL_ROOM: f32 = 70.0;

/// What the composer's line shows of the session.
#[derive(Clone, Copy)]
pub(super) struct StatusLine<'a> {
    pub agent: Agent,
    pub status: &'a SessionStatus,
    /// The model opens the menu that switches it; otherwise it only shows.
    pub model_picker: bool,
}

/// The composer's: the command clicked, from the model's menu or *Compact*, offered
/// once the context is nearly full.
pub(super) fn composer_line(
    ui: &mut egui::Ui,
    palette: &Palette,
    shown: StatusLine,
    hint: Option<(&str, egui::Color32)>,
) -> Option<String> {
    let status = shown.status;
    let limits_fit = has_room_for_limits(ui);
    let command = line(ui, |ui| {
        let compact = status.is_context_high() && text_button(ui, palette, COMPACT, TEXT);
        context(ui, palette, status);
        if limits_fit {
            usage_limits(ui, palette, status);
        }
        let switch = ui
            .with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                AgentMark::new(shown.agent, MARK).show(ui, palette);
                account_name(ui, palette, status);
                model_and_hint(ui, palette, shown, hint)
            })
            .inner;
        switch.or_else(|| compact.then(|| COMPACT_COMMAND.to_owned()))
    });
    limits_line(ui, palette, status);
    command
}

/// While the agent waits: no command reaches it, none is offered.
pub(super) fn waiting_line(ui: &mut egui::Ui, palette: &Palette, shown: StatusLine) {
    let limits_fit = has_room_for_limits(ui);
    line(ui, |ui| {
        context(ui, palette, shown.status);
        if limits_fit {
            usage_limits(ui, palette, shown.status);
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            AgentMark::new(shown.agent, MARK).show(ui, palette);
            account_name(ui, palette, shown.status);
        });
    });
    limits_line(ui, palette, shown.status);
}

/// The usage limits under a line too narrow to hold them.
fn limits_line(ui: &mut egui::Ui, palette: &Palette, status: &SessionStatus) {
    if status.limits.is_empty() || has_room_for_limits(ui) {
        return;
    }
    line(ui, |ui| usage_limits(ui, palette, status));
}

fn has_room_for_limits(ui: &egui::Ui) -> bool {
    line_width(ui) >= ROOM_FOR_LIMITS
}

fn line_width(ui: &egui::Ui) -> f32 {
    ui.available_width() - 2.0 * INSET
}

/// `body` goes right to left.
fn line<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(5.0);
    let size = egui::vec2(line_width(ui), HEIGHT);
    let line = ui.horizontal(|ui| {
        ui.add_space(INSET);
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.set_min_size(size);
            ui.spacing_mut().item_spacing.x = GAP;
            body(ui)
        })
        .inner
    });
    line.inner
}

fn model_and_hint(
    ui: &mut egui::Ui,
    palette: &Palette,
    shown: StatusLine,
    hint: Option<(&str, egui::Color32)>,
) -> Option<String> {
    let hint = hint.map(|(label, color)| text(label).color(color));
    let taken = hint.clone().map_or(0.0, |hint| {
        let galley = egui::WidgetText::from(hint).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        );
        galley.size().x + GAP
    });
    let room = ui.available_width() - taken;
    let command = (room >= MODEL_ROOM)
        .then(|| model(ui, palette, shown, room))
        .flatten();
    if let Some(hint) = hint {
        ui.add(egui::Label::new(hint).selectable(false).truncate());
    }
    command
}

fn model(ui: &mut egui::Ui, palette: &Palette, shown: StatusLine, room: f32) -> Option<String> {
    if shown.model_picker {
        ui.add_space(BUTTON_GAP - GAP);
        return model_button(ui, palette, shown.status, room);
    }
    let label = with_effort(shown.status.model.as_deref()?, shown.status);
    let label = text(&label).color(Tones::of(palette).muted);
    ui.scope(|ui| {
        ui.set_max_width(room);
        ui.add(egui::Label::new(label).selectable(false).truncate());
    });
    None
}

/// Right to left: the share, the meter, the tokens.
fn context(ui: &mut egui::Ui, palette: &Palette, status: &SessionStatus) {
    let tones = Tones::of(palette);
    let Some(tokens) = status.context_label() else {
        return;
    };
    let narrow = ui.max_rect().width() < NARROW;
    if let Some(percent) = status.context_percent() {
        let color = if status.is_context_high() {
            palette.git_modified
        } else {
            tones.muted
        };
        let share = ui.label(text(&format!("{percent}%")).color(color));
        if narrow {
            share.on_hover_text(tokens);
            return;
        }
        let (meter, _) = ui.allocate_exact_size(METER, egui::Sense::hover());
        let radius = METER.y / 2.0;
        let filled = METER.x * percent.min(100) as f32 / 100.0;
        ui.painter().rect_filled(meter, radius, tones.neutral);
        ui.painter()
            .rect_filled(meter.with_max_x(meter.left() + filled), radius, color);
    }
    ui.label(text(&tokens).color(tones.muted));
}

/// Right to left: the 5 h window ends up first.
fn usage_limits(ui: &mut egui::Ui, palette: &Palette, status: &SessionStatus) {
    for limit in status.limits.iter().rev() {
        let color = if limit.is_high() {
            palette.git_modified
        } else {
            Tones::of(palette).muted
        };
        let label = egui::Label::new(text(&limit.label()).color(color)).selectable(false);
        let shown = ui.add(label);
        if let Some(reset) = limit.reset_label(SystemTime::now()) {
            shown.on_hover_text(format!("Usage limit, {reset}"));
        }
    }
}

fn account_name(ui: &mut egui::Ui, palette: &Palette, status: &SessionStatus) {
    let Some(account) = &status.account else {
        return;
    };
    let name = text(account).family(medium_family(ui.ctx())).color(blend(
        palette.text_primary,
        palette.git_conflict,
        0.82,
    ));
    ui.add(egui::Label::new(name).truncate());
}

fn text(text: &str) -> egui::RichText {
    egui::RichText::new(text).size(TEXT)
}
