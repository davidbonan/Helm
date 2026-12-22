//! Under the surface, what Claude Code's status line shows (conversation.md §15): the
//! account, the model, and how full the context is.

use super::model_button::{model_button, with_effort};
use super::surface::{text_button, INSET};
use super::tones::Tones;
use crate::agent_watch::claude_status::SessionStatus;
use crate::theme::{blend, medium_family, Palette};

const TEXT: f32 = 12.5;
pub(super) const HEIGHT: f32 = 26.0;
const GAP: f32 = 8.0;
const METER: egui::Vec2 = egui::vec2(56.0, 4.0);
const COMPACT: (&str, &str) = ("Compact", "Summarize the conversation to free context");
const COMPACT_COMMAND: &str = "/compact";
/// A line narrower than this keeps of the context its share alone.
const NARROW: f32 = 400.0;
/// Less than this and the model gives its place to the hint.
const MODEL_ROOM: f32 = 70.0;

/// What the composer's line shows of the session.
#[derive(Clone, Copy)]
pub(super) struct StatusLine<'a> {
    pub status: &'a SessionStatus,
    /// The model opens the menu that switches it; otherwise it only shows.
    pub model_picker: bool,
}

/// The composer's: the command clicked, from the model's menu or *Compact*, offered
/// once the context is nearly full. A session that told nothing yet (`None`) gets
/// the hint alone.
pub(super) fn composer_line(
    ui: &mut egui::Ui,
    palette: &Palette,
    shown: Option<StatusLine>,
    hint: Option<(&str, egui::Color32)>,
) -> Option<String> {
    let Some(shown) = shown else {
        line(ui, |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                hint_label(ui, hint);
            });
        });
        return None;
    };
    let status = shown.status;
    line(ui, |ui| {
        let compact = status.is_context_high() && text_button(ui, palette, COMPACT, TEXT);
        context(ui, palette, status);
        let switch = ui
            .with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                account_name(ui, palette, status);
                model_and_hint(ui, palette, shown, hint)
            })
            .inner;
        switch.or_else(|| compact.then(|| COMPACT_COMMAND.to_owned()))
    })
}

/// While the agent waits: no command reaches it, none is offered.
pub(super) fn waiting_line(ui: &mut egui::Ui, palette: &Palette, status: Option<&SessionStatus>) {
    let Some(status) = status else {
        return;
    };
    line(ui, |ui| {
        context(ui, palette, status);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            account_name(ui, palette, status);
        });
    });
}

/// `body` goes right to left.
fn line<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(5.0);
    let size = egui::vec2(ui.available_width() - 2.0 * INSET, HEIGHT);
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

fn hint_label(ui: &mut egui::Ui, hint: Option<(&str, egui::Color32)>) {
    if let Some((label, color)) = hint {
        ui.add(
            egui::Label::new(text(label).color(color))
                .selectable(false)
                .truncate(),
        );
    }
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
