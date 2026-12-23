//! Under the surface, what Claude Code's status line shows (conversation.md §15): the
//! agent's logo, the account, the model, how full the context is, and a usage limit
//! once nearly used up.

use std::time::SystemTime;

use super::model_button::{model_button, with_effort};
use super::surface::INSET;
use super::usage_button::UsageButton;
use crate::agent_watch::claude_status::SessionStatus;
use crate::conversation::agent::Agent;
use crate::theme::{blend, medium_family, Palette};
use crate::ui::agent_mark::AgentMark;
use crate::ui::tones::Tones;

const TEXT: f32 = 12.5;
pub(super) const HEIGHT: f32 = 26.0;
const GAP: f32 = 8.0;
const MARK: f32 = 14.0;
/// The model's button already pads its label.
const BUTTON_GAP: f32 = 2.0;
/// A line narrower than this shows one limit at most: the model keeps its place.
const NARROW: f32 = 400.0;
/// A line narrower than this leaves a limit's reset to the usage details.
const ROOM_FOR_RESET: f32 = 560.0;
/// Less than this and the model gives its place to the hint.
const MODEL_ROOM: f32 = 60.0;

/// What the composer's line shows of the session.
#[derive(Clone, Copy)]
pub(super) struct StatusLine<'a> {
    pub agent: Agent,
    pub status: &'a SessionStatus,
    /// The model opens the menu that switches it; otherwise it only shows.
    pub model_picker: bool,
}

/// The composer's: the command clicked in the model's menu.
pub(super) fn composer_line(
    ui: &mut egui::Ui,
    palette: &Palette,
    shown: StatusLine,
    hint: Option<(&str, egui::Color32)>,
) -> Option<String> {
    let status = shown.status;
    line(ui, |ui| {
        UsageButton { status }.show(ui, palette);
        high_limits(ui, palette, status);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            AgentMark::new(shown.agent, MARK).show(ui, palette);
            account_name(ui, palette, status);
            model_and_hint(ui, palette, shown, hint)
        })
        .inner
    })
}

/// While the agent waits: no command reaches it, none is offered.
pub(super) fn waiting_line(ui: &mut egui::Ui, palette: &Palette, shown: StatusLine) {
    let status = shown.status;
    line(ui, |ui| {
        UsageButton { status }.show(ui, palette);
        high_limits(ui, palette, status);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            AgentMark::new(shown.agent, MARK).show(ui, palette);
            account_name(ui, palette, status);
        });
    });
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

/// Right to left: the windows nearly used up, the 5 h one first; when a lone one resets,
/// where the line has room.
fn high_limits(ui: &mut egui::Ui, palette: &Palette, status: &SessionStatus) {
    let width = ui.max_rect().width();
    let mut high: Vec<_> = status
        .limits
        .iter()
        .filter(|limit| limit.is_high())
        .collect();
    if width < NARROW {
        high = high
            .into_iter()
            .max_by_key(|limit| limit.percent)
            .into_iter()
            .collect();
    }
    if let [limit] = high[..] {
        let reset = limit.reset_label(SystemTime::now());
        if let Some(reset) = reset.filter(|_| width >= ROOM_FOR_RESET) {
            let reset = text(&reset).color(Tones::of(palette).muted);
            ui.add(egui::Label::new(reset).selectable(false));
        }
    }
    for limit in high.iter().rev() {
        let label = text(&limit.label()).color(palette.git_modified);
        ui.add(egui::Label::new(label).selectable(false));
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
