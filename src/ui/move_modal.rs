//! Asked before a session that began changes machine, when its turn or what it runs in the
//! background is at stake (specs/hosts.md §9.2, §9.3).

use crate::conversation::background::BackgroundWork;
use crate::theme::Palette;

const MODAL_WIDTH: f32 = 420.0;
/// Named one by one; the rest is counted.
const TASKS_NAMED: usize = 5;

/// What is at stake.
pub enum MoveView<'a> {
    Moves {
        /// *M1*, *this Mac*.
        to: &'a str,
        /// The session answers the user.
        is_answering: bool,
        background: &'a BackgroundWork,
    },
    /// Its host out of reach, it can go on here.
    GoesOnWithout { host: &'a str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveChoice {
    /// Once its turn ends, at once without one.
    AtRest,
    /// Its turn interrupted, then taken up again there.
    Now,
    Cancel,
}

pub fn move_modal(ui: &mut egui::Ui, palette: &Palette, view: &MoveView<'_>) -> Option<MoveChoice> {
    let mut choice = None;
    let modal = egui::Modal::new(egui::Id::new("move_modal"))
        .frame(crate::ui::modal_frame(ui.style()))
        .show(ui.ctx(), |ui| {
            crate::ui::modal_controls_style(ui);
            ui.set_width(MODAL_WIDTH);
            ui.label(egui::RichText::new(view.title()).strong());
            for told in view.told() {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(told).color(palette.text_secondary));
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    choice = Some(MoveChoice::Cancel);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(view.default_label()).clicked() {
                        choice = Some(MoveChoice::AtRest);
                    }
                    if view.is_answering() && ui.button("Now").clicked() {
                        choice = Some(MoveChoice::Now);
                    }
                });
            });
            if crate::ui::modal_confirm_pressed(ui) {
                choice = Some(MoveChoice::AtRest);
            }
        });
    choice.or(modal.should_close().then_some(MoveChoice::Cancel))
}

impl MoveView<'_> {
    fn is_answering(&self) -> bool {
        matches!(
            self,
            Self::Moves {
                is_answering: true,
                ..
            }
        )
    }

    fn title(&self) -> String {
        match self {
            Self::Moves { to, .. } => format!("Move this session to {to}?"),
            Self::GoesOnWithout { .. } => "Continue on this Mac?".to_owned(),
        }
    }

    fn default_label(&self) -> &'static str {
        match self {
            Self::GoesOnWithout { .. } => "Continue here",
            Self::Moves { .. } if self.is_answering() => "When this turn ends",
            Self::Moves { .. } => "Move",
        }
    }

    fn told(&self) -> Vec<String> {
        match self {
            Self::GoesOnWithout { host } => vec![
                format!(
                    "{host} is out of reach. Claude goes on here from the last turn that ended, \
                     with the files that came back."
                ),
                format!(
                    "What the session did on {host} since then is kept aside once {host} \
                     answers, never mixed with your files."
                ),
            ],
            Self::Moves {
                to,
                is_answering,
                background,
            } => {
                let turn = is_answering.then(|| {
                    format!(
                        "Claude is working. Move when this turn ends, or now: the turn is \
                         interrupted, then taken up again on {to}."
                    )
                });
                let told: Vec<_> = turn
                    .into_iter()
                    .chain(told_background(background))
                    .collect();
                if told.is_empty() {
                    return vec![
                        "Claude is done with its turn: nothing stops with the move.".to_owned()
                    ];
                }
                told
            }
        }
    }
}

fn told_background(background: &BackgroundWork) -> Option<String> {
    let tasks = background.tasks.iter();
    let tasks = tasks.map(|task| format!("• {}: {}", task.label, task.description));
    let scheduled = background.scheduled.iter();
    let scheduled = scheduled.map(|scheduled| format!("• Scheduled: {}", scheduled.prompt));
    let mut lines: Vec<_> = tasks.chain(scheduled).collect();
    if lines.is_empty() {
        return None;
    }
    let more = lines.len().saturating_sub(TASKS_NAMED);
    lines.truncate(TASKS_NAMED);
    if more > 0 {
        lines.push(format!("• {more} more"));
    }
    Some(format!("These stop with the move:\n{}", lines.join("\n")))
}
