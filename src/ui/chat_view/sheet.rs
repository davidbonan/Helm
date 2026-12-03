//! What Claude waits on, answered from the Mac (conversation.md §5, §14): the
//! request's head, its questions or plan, and its buttons by style.

use super::links::ChatLinks;
use super::{column, ChatAnswer, ChatFeed};
use crate::conversation::entry::{shown_tool_name, Subject, ToolCall};
use crate::conversation::wait::{
    collected_answers, Asked, Button, ButtonStyle, Offered, Reply, Wait, WaitKind,
};
use crate::terminal::links::LinkAction;
use crate::theme::{Palette, RADIUS_BUTTON, RADIUS_CARD};
use crate::ui::markdown::chat_markdown;

const PLAN_MAX_H: f32 = 280.0;
/// Past this share of the chat's height, the questions scroll over their buttons.
const QUESTIONS_MAX_SHARE: f32 = 0.5;
const SMALL: f32 = 12.0;
/// A choice's description sits under its label, past the radio.
const CHOICE_INDENT: i8 = 18;
const INSET_MARGIN: egui::Margin = egui::Margin::symmetric(10, 8);

/// The answer being written to one request.
#[derive(Default)]
pub(super) struct SheetState {
    request: u64,
    replies: Vec<Reply>,
    /// The button whose note is being written.
    noting: Option<Offered>,
    note: String,
    /// The note's field takes the keyboard on the frame it opens.
    focus_note: bool,
    refused: Option<&'static str>,
}

impl SheetState {
    /// A new request starts a blank answer.
    fn follow(&mut self, wait: &Wait, questions: usize) {
        if self.request == wait.request {
            return;
        }
        *self = Self {
            request: wait.request,
            replies: vec![Reply::default(); questions],
            ..Self::default()
        };
    }

    pub(super) fn refuse(&mut self, reason: &'static str) {
        self.refused = Some(reason);
    }
}

/// What the user did on the sheet this frame.
#[derive(Default)]
pub(super) struct SheetOutput {
    pub answer: Option<ChatAnswer>,
    pub to_terminal: bool,
    /// A link clicked in the plan.
    pub open: Option<LinkAction>,
}

/// The sheet under the feed while Claude waits; nothing otherwise.
pub(super) fn sheet(
    ui: &mut egui::Ui,
    palette: &Palette,
    feed: &ChatFeed,
    state: &mut SheetState,
) -> SheetOutput {
    let mut output = SheetOutput::default();
    if feed.wait.is_none() && !feed.terminal_dialog {
        return output;
    }
    let questions_max_h = ui.available_height() * QUESTIONS_MAX_SHARE;
    let links = ChatLinks::new(&feed.cwd);
    egui::Panel::bottom(ui.id().with("chat_sheet"))
        .frame(egui::Frame::NONE)
        .resizable(false)
        .show_separator_line(false)
        .show_inside(ui, |ui| {
            column(ui, |ui| {
                ui.add_space(4.0);
                let mut clicked = links.clicked_in(ui, |ui| {
                    egui::Frame::new()
                        .fill(palette.bg_surface)
                        .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
                        .corner_radius(RADIUS_CARD)
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            match &feed.wait {
                                Some((wait, call)) => {
                                    let shown = Shown {
                                        wait,
                                        call: call.as_ref(),
                                        links: &links,
                                        questions_max_h,
                                    };
                                    output.answer = request(ui, palette, shown, state);
                                }
                                None => title(ui, palette, "Claude is waiting for you"),
                            }
                            output.to_terminal = footer(ui, palette, state.refused);
                        });
                });
                output.open = clicked.pop();
                ui.add_space(8.0);
            });
        });
    output
}

/// The request the sheet shows, its links, and how tall its questions may grow.
struct Shown<'a> {
    wait: &'a Wait,
    call: Option<&'a ToolCall>,
    links: &'a ChatLinks<'a>,
    questions_max_h: f32,
}

fn request(
    ui: &mut egui::Ui,
    palette: &Palette,
    shown: Shown<'_>,
    state: &mut SheetState,
) -> Option<ChatAnswer> {
    let Shown {
        wait,
        call,
        links,
        questions_max_h,
    } = shown;
    let questions = wait.questions();
    state.follow(wait, questions.len());
    match wait.kind() {
        WaitKind::Permission => permission_head(ui, palette, wait, call),
        WaitKind::Questions => {
            title(ui, palette, "Claude has a question");
            egui::ScrollArea::vertical()
                .id_salt("chat_sheet_questions")
                .max_height(questions_max_h)
                // A panel just opened still offers its last height, not the room there is.
                .min_scrolled_height(questions_max_h)
                .show(ui, |ui| {
                    for (index, (asked, reply)) in
                        questions.iter().zip(&mut state.replies).enumerate()
                    {
                        question(ui, palette, asked, reply, (index, questions.len()));
                    }
                });
        }
        WaitKind::Plan => {
            title(ui, palette, "Claude has a plan");
            egui::ScrollArea::vertical()
                .id_salt("chat_sheet_plan")
                .max_height(PLAN_MAX_H)
                .show(ui, |ui| {
                    links.message(ui, palette, wait.plan().unwrap_or_default())
                });
        }
    }
    ui.add_space(10.0);
    let pressed = match state.noting.clone() {
        Some(offered) => note_form(ui, palette, &offered, state),
        None => buttons(ui, palette, &wait.buttons(), state),
    }?;
    let answers =
        (pressed.button == Button::Submit).then(|| collected_answers(&questions, &state.replies));
    let message = pressed.note.then(|| state.note.trim().to_owned());
    Some(ChatAnswer {
        request: wait.request,
        button: pressed.button,
        answers,
        message,
    })
}

fn title(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    let medium = crate::theme::medium_family(ui.ctx());
    ui.label(
        egui::RichText::new(text)
            .family(medium)
            .size(15.0)
            .color(palette.text_primary),
    );
    ui.add_space(6.0);
}

/// *Allow `<tool>`?* over the call's subject and command.
fn permission_head(ui: &mut egui::Ui, palette: &Palette, wait: &Wait, call: Option<&ToolCall>) {
    let name = shown_tool_name(call.map_or(&wait.tool_name, |call| &call.name));
    title(ui, palette, &format!("Allow {name}?"));
    let Some(call) = call else {
        return;
    };
    egui::Frame::new()
        .fill(palette.bg_canvas)
        .corner_radius(RADIUS_BUTTON)
        .inner_margin(INSET_MARGIN)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(subject) = &call.subject {
                let text = match subject {
                    Subject::Prose(text) | Subject::Code(text) => text,
                    Subject::File { shown, .. } => shown,
                };
                ui.label(egui::RichText::new(text).color(palette.text_secondary));
            }
            if let Some(detail) = &call.detail {
                ui.label(
                    egui::RichText::new(detail)
                        .monospace()
                        .size(SMALL)
                        .color(palette.text_primary),
                );
            }
        });
}

/// One question: its options as radios (checkboxes for a multiSelect) and a free
/// answer, which replaces a single pick.
fn question(
    ui: &mut egui::Ui,
    palette: &Palette,
    asked: &Asked,
    reply: &mut Reply,
    (index, count): (usize, usize),
) {
    let position = if count > 1 {
        format!("{} · {} of {count}", asked.header, index + 1)
    } else {
        asked.header.clone()
    };
    ui.label(
        egui::RichText::new(position.to_uppercase())
            .size(11.0)
            .strong()
            .color(palette.text_muted),
    );
    chat_markdown(ui, palette, &asked.text);
    if asked.multi_select {
        ui.label(
            egui::RichText::new("Select all that apply")
                .size(SMALL)
                .color(palette.text_muted),
        );
    }
    for option in &asked.options {
        let picked = reply.picked.contains(&option.label);
        let clicked = if asked.multi_select {
            let mut ticked = picked;
            ui.checkbox(&mut ticked, &option.label).clicked()
        } else {
            ui.radio(picked, &option.label).clicked()
        };
        if !option.description.is_empty() {
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: CHOICE_INDENT,
                    ..egui::Margin::ZERO
                })
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&option.description)
                                .size(SMALL)
                                .color(palette.text_muted),
                        )
                        .wrap(),
                    );
                });
        }
        if clicked {
            pick(asked, reply, &option.label);
        }
    }
    let hint = if asked.multi_select {
        "Something else…"
    } else {
        "Or your own answer…"
    };
    ui.add_space(4.0);
    let typed = ui.add(typed_field(
        egui::TextEdit::singleline(&mut reply.free).hint_text(hint),
        palette,
    ));
    if typed.changed() && !asked.multi_select && !reply.free.trim().is_empty() {
        reply.picked.clear();
    }
    ui.add_space(10.0);
}

/// A field typed into on the sheet: the card's fill is the theme's field fill,
/// so the field takes the canvas to stand out.
fn typed_field<'t>(field: egui::TextEdit<'t>, palette: &Palette) -> egui::TextEdit<'t> {
    field
        .margin(INSET_MARGIN)
        .background_color(palette.bg_canvas)
        .desired_width(f32::INFINITY)
}

fn pick(asked: &Asked, reply: &mut Reply, label: &str) {
    if !asked.multi_select {
        reply.picked = vec![label.to_owned()];
        reply.free.clear();
        return;
    }
    match reply.picked.iter().position(|picked| picked == label) {
        Some(at) => {
            reply.picked.remove(at);
        }
        None => reply.picked.push(label.to_owned()),
    }
}

/// The request's buttons; a button asking for a note opens its form instead.
fn buttons(
    ui: &mut egui::Ui,
    palette: &Palette,
    offered: &[Offered],
    state: &mut SheetState,
) -> Option<Offered> {
    let mut pressed = None;
    ui.horizontal_wrapped(|ui| {
        for button in offered {
            if styled_button(ui, palette, &button.label, button.style).clicked() {
                pressed = Some(button.clone());
            }
        }
    });
    let pressed = pressed?;
    if pressed.note {
        state.noting = Some(pressed);
        state.note.clear();
        state.focus_note = true;
        return None;
    }
    Some(pressed)
}

fn note_form(
    ui: &mut egui::Ui,
    palette: &Palette,
    offered: &Offered,
    state: &mut SheetState,
) -> Option<Offered> {
    let hint = match offered.button {
        Button::Change => "What should change in the plan?",
        _ => "Tell Claude what to do instead",
    };
    let field = ui.add(typed_field(
        egui::TextEdit::multiline(&mut state.note)
            .hint_text(hint)
            .desired_rows(3),
        palette,
    ));
    if std::mem::take(&mut state.focus_note) {
        field.request_focus();
    }
    let mut sent = false;
    ui.horizontal(|ui| {
        sent = styled_button(ui, palette, "Send", ButtonStyle::Primary).clicked();
        if styled_button(ui, palette, "Cancel", ButtonStyle::Minor).clicked() {
            state.noting = None;
        }
    });
    sent.then(|| offered.clone())
}

fn styled_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &str,
    style: ButtonStyle,
) -> egui::Response {
    let (fill, stroke, color) = match style {
        ButtonStyle::Primary => (
            palette.accent,
            egui::Color32::TRANSPARENT,
            egui::Color32::WHITE,
        ),
        ButtonStyle::Broader => (egui::Color32::TRANSPARENT, palette.accent, palette.accent),
        ButtonStyle::Danger => (
            egui::Color32::TRANSPARENT,
            palette.git_deleted,
            palette.git_deleted,
        ),
        ButtonStyle::Minor => (
            egui::Color32::TRANSPARENT,
            egui::Color32::TRANSPARENT,
            palette.text_secondary,
        ),
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(color))
            .fill(fill)
            .stroke(egui::Stroke::new(1.0_f32, stroke))
            .corner_radius(RADIUS_BUTTON)
            .min_size(egui::vec2(0.0, 28.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A refusal, and *Answer in terminal ›*: `true` when clicked.
fn footer(ui: &mut egui::Ui, palette: &Palette, refused: Option<&str>) -> bool {
    ui.add_space(6.0);
    if let Some(reason) = refused {
        ui.label(
            egui::RichText::new(reason)
                .size(SMALL)
                .color(palette.git_deleted),
        );
    }
    ui.add(
        egui::Label::new(
            egui::RichText::new("Answer in terminal ›")
                .size(SMALL)
                .color(palette.accent),
        )
        .sense(egui::Sense::click()),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}
