//! What Claude waits on, answered from the Mac (conversation.md §5, §14): a question
//! at a time, a permission or a plan, in the composer's place.

use super::choice_row::{ChoiceMark, ChoiceRow};
use super::links::ChatLinks;
use super::surface::{raised_surface, Pill, PillLook, Stage, INSET};
use super::{ChatAnswer, ChatFeed};
use crate::conversation::agent::Agent;
use crate::conversation::entry::{permission_title, Subject, ToolCall};
use crate::conversation::wait::{
    collected_answers, Asked, Button, ButtonStyle, Offered, Reply, Wait, WaitKind,
};
use crate::terminal::links::LinkAction;
use crate::theme::{medium_family, Palette};
use crate::ui::markdown::{chat_markdown, ChatText, MdStyle, READING_TEXT_SIZE};
use crate::ui::tones::Tones;

/// Past this share of the chat's height, what is asked scrolls over its buttons.
const BODY_MAX_SHARE: f32 = 0.5;
const SMALL: f32 = 13.0;
const CODE: f32 = 12.5;
const TO_TERMINAL: &str = "Answer in terminal";
/// The buttons' distance from the surface's edges.
const BUTTONS_INSET: f32 = 10.0;

/// The answer being written to one request.
#[derive(Default)]
pub(super) struct SheetState {
    request: u64,
    replies: Vec<Reply>,
    /// The question shown, of those asked.
    shown: usize,
    /// The button whose note is being written.
    noting: Option<Offered>,
    note: String,
    /// The note's field takes the keyboard on the frame it opens.
    focus_note: bool,
    refused: Option<String>,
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

    pub(super) fn refuse(&mut self, reason: String) {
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
    /// The pane holds the keyboard: no widget outside the sheet has it.
    pub typing: bool,
}

pub(super) fn sheet(
    ui: &mut egui::Ui,
    palette: &Palette,
    feed: &ChatFeed,
    state: &mut SheetState,
    stage: &Stage,
) -> SheetOutput {
    let mut output = SheetOutput::default();
    let links = ChatLinks::new(&feed.cwd);
    let mut drawn = egui::Rect::NOTHING;
    let mut clicked = links.clicked_in(ui, |ui| {
        raised_surface(ui, palette, |ui| {
            let Some((wait, call)) = &feed.wait else {
                output.to_terminal =
                    terminal_dialog(ui, palette, feed.agent, state.refused.as_deref());
                drawn = ui.min_rect();
                return;
            };
            let request = Request {
                wait,
                call: call.as_ref(),
                links: &links,
                questions: wait.questions(),
            };
            state.follow(wait, request.questions.len());
            egui::ScrollArea::vertical()
                .id_salt(("chat_sheet", wait.request))
                .max_height(stage.chat_height * BODY_MAX_SHARE)
                // A panel just opened still offers its last height, not the room there is.
                .min_scrolled_height(stage.chat_height * BODY_MAX_SHARE)
                .show(ui, |ui| request.body(ui, palette, state));
            refusal(ui, palette, state.refused.as_deref());
            match request.buttons(ui, palette, state) {
                Some(Pressed::Terminal) => output.to_terminal = true,
                Some(Pressed::Offered(offered)) => {
                    output.answer = Some(request.answer(&offered, state));
                }
                None => {}
            }
            drawn = ui.min_rect();
        });
    });
    output.open = clicked.pop();
    output.typing = stage.focused && holds_keys(ui, drawn);
    output
}

/// No widget has the keyboard, or one drawn on the sheet does.
fn holds_keys(ui: &egui::Ui, sheet: egui::Rect) -> bool {
    let Some(focused) = ui.memory(|memory| memory.focused()) else {
        return true;
    };
    ui.ctx()
        .read_response(focused)
        .is_some_and(|field| sheet.contains_rect(field.rect))
}

/// What Claude asks, as the sheet shows it.
struct Request<'a> {
    wait: &'a Wait,
    call: Option<&'a ToolCall>,
    links: &'a ChatLinks<'a>,
    questions: Vec<Asked>,
}

/// A button of the sheet's row.
enum Pressed {
    Offered(Offered),
    Terminal,
}

impl Request<'_> {
    fn body(&self, ui: &mut egui::Ui, palette: &Palette, state: &mut SheetState) {
        match self.wait.kind() {
            WaitKind::Permission => self.permission(ui, palette),
            WaitKind::Plan => {
                title(
                    ui,
                    palette,
                    &format!("{} has a plan", self.wait.agent().name()),
                );
                inset(ui, |ui| {
                    let plan = self.wait.plan().unwrap_or_default();
                    self.links.message(ui, palette, plan);
                });
                ui.add_space(4.0);
            }
            WaitKind::Questions => {
                let count = self.questions.len();
                let asked = self.questions.get(state.shown);
                let reply = state.replies.get_mut(state.shown);
                if let (Some(asked), Some(reply)) = (asked, reply) {
                    question_title(ui, palette, self.links, (asked, state.shown, count));
                    ui.push_id(state.shown, |ui| choices(ui, palette, asked, reply));
                }
            }
        }
    }

    /// What the call does, over its command or what it works on.
    fn permission(&self, ui: &mut egui::Ui, palette: &Palette) {
        let asked = match self.call {
            Some(call) => call.permission_title(),
            None => permission_title(&self.wait.tool_name),
        };
        title(ui, palette, &asked);
        let Some(call) = self.call else {
            return;
        };
        let command = call.detail.as_deref().or(match &call.subject {
            Some(Subject::Prose(text) | Subject::Code(text)) => Some(text),
            Some(Subject::File { .. }) | None => None,
        });
        if let Some(command) = command {
            inset(ui, |ui| sunk_command(ui, palette, command));
        }
    }

    fn buttons(
        &self,
        ui: &mut egui::Ui,
        palette: &Palette,
        state: &mut SheetState,
    ) -> Option<Pressed> {
        if let Some(offered) = state.noting.clone() {
            let sent = note_form(ui, palette, (self.wait.agent(), &offered), state);
            return sent.then_some(Pressed::Offered(offered));
        }
        let mut offered = self.wait.buttons();
        offered.sort_by_key(|offered| offered.style != ButtonStyle::Primary);
        let last = state.shown + 1 >= self.questions.len();
        let blank = state.replies.get(state.shown).is_some_and(Reply::is_blank);
        let mut pills: Vec<Pill> = offered
            .iter()
            .map(|offered| match offered.button {
                Button::Submit => Pill {
                    label: if last { &offered.label } else { "Next" },
                    look: PillLook::Primary,
                    enabled: !blank,
                },
                _ => Pill::new(&offered.label, look_of(offered)),
            })
            .collect();
        if state.shown > 0 {
            pills.push(Pill::new("Back", PillLook::Text));
        }
        match button_row(ui, palette, &pills)? {
            Clicked::Terminal => Some(Pressed::Terminal),
            Clicked::Pill(index) => match offered.into_iter().nth(index) {
                None => {
                    state.shown -= 1;
                    None
                }
                Some(offered) if offered.button == Button::Submit && !last => {
                    state.shown += 1;
                    None
                }
                Some(offered) if offered.note => {
                    state.noting = Some(offered);
                    state.note.clear();
                    state.focus_note = true;
                    None
                }
                Some(offered) => Some(Pressed::Offered(offered)),
            },
        }
    }

    fn answer(&self, pressed: &Offered, state: &SheetState) -> ChatAnswer {
        let submits = pressed.button == Button::Submit;
        ChatAnswer {
            request: self.wait.request,
            button: pressed.button,
            answers: submits.then(|| collected_answers(&self.questions, &state.replies)),
            message: pressed.note.then(|| state.note.trim().to_owned()),
        }
    }
}

fn look_of(offered: &Offered) -> PillLook {
    match offered.style {
        ButtonStyle::Primary => PillLook::Primary,
        ButtonStyle::Broader => PillLook::Neutral,
        ButtonStyle::Danger | ButtonStyle::Minor => PillLook::Text,
    }
}

/// A dialog no hook reports, which only the terminal answers; `true` when asked for.
fn terminal_dialog(
    ui: &mut egui::Ui,
    palette: &Palette,
    agent: Agent,
    refused: Option<&str>,
) -> bool {
    title(ui, palette, &format!("{} is waiting for you", agent.name()));
    refusal(ui, palette, refused);
    button_row(ui, palette, &[]).is_some()
}

fn inset<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(INSET as i8, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui)
        })
        .inner
}

fn title_style(ui: &egui::Ui, palette: &Palette) -> MdStyle {
    MdStyle {
        family: medium_family(ui.ctx()),
        text: palette.text_primary,
        line_spacing: 1.45,
        ..Tones::of(palette).prose(palette)
    }
}

fn title(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.add_space(14.0);
    inset(ui, |ui| {
        ui.label(
            egui::RichText::new(text)
                .family(medium_family(ui.ctx()))
                .size(READING_TEXT_SIZE)
                .color(palette.text_primary),
        );
    });
    ui.add_space(9.0);
}

/// The question, and which one it is of several.
fn question_title(
    ui: &mut egui::Ui,
    palette: &Palette,
    links: &ChatLinks<'_>,
    (asked, shown, count): (&Asked, usize, usize),
) {
    ui.add_space(14.0);
    inset(ui, |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if count > 1 {
                let position = egui::RichText::new(format!("{} of {count}", shown + 1))
                    .size(SMALL)
                    .color(Tones::of(palette).muted);
                ui.label(position);
                ui.add_space(12.0);
            }
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                let text = ChatText {
                    text: &asked.text,
                    linkify: None,
                    link_menu: &|link, url| links.context_menu(link, url),
                    resolve_image: &str::to_owned,
                    style: &title_style(ui, palette),
                };
                chat_markdown(ui, palette, text);
            });
        });
    });
    ui.add_space(8.0);
}

/// A question's options, then a free answer, which replaces a single pick.
fn choices(ui: &mut egui::Ui, palette: &Palette, asked: &Asked, reply: &mut Reply) {
    for (index, option) in asked.options.iter().enumerate() {
        let row = ChoiceRow {
            mark: if asked.multi_select {
                ChoiceMark::Checkbox
            } else {
                ChoiceMark::Radio
            },
            label: &option.label,
            description: &option.description,
            picked: reply.picked.contains(&option.label),
        };
        if row.show(ui, palette, index).clicked() {
            pick(asked, reply, &option.label);
        }
    }
    let typed = egui::TextEdit::singleline(&mut reply.free)
        .hint_text("Or type your own answer")
        .font(egui::FontId::proportional(READING_TEXT_SIZE - 0.5))
        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
            left: ChoiceRow::LABEL_INSET as i8,
            right: INSET as i8,
            top: 8,
            bottom: 4,
        }))
        .desired_width(f32::INFINITY);
    let typed = ui.add(typed);
    if typed.changed() && !asked.multi_select && !reply.free.trim().is_empty() {
        reply.picked.clear();
    }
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

fn sunk_command(ui: &mut egui::Ui, palette: &Palette, command: &str) {
    let tones = Tones::of(palette);
    egui::Frame::new()
        .fill(tones.sunk)
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(13, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(command)
                    .monospace()
                    .size(CODE)
                    .color(tones.body),
            );
        });
}

/// Why the store refused the last answer.
fn refusal(ui: &mut egui::Ui, palette: &Palette, refused: Option<&str>) {
    let Some(reason) = refused else {
        return;
    };
    ui.add_space(8.0);
    inset(ui, |ui| {
        ui.label(
            egui::RichText::new(reason)
                .size(SMALL)
                .color(palette.git_deleted),
        );
    });
}

/// What was clicked in the row: a pill by its index, or *Answer in terminal*.
enum Clicked {
    Pill(usize),
    Terminal,
}

/// *Answer in terminal* on the left, `pills` on the right, the first one outermost;
/// on lines of their own when they do not fit one.
fn button_row(ui: &mut egui::Ui, palette: &Palette, pills: &[Pill<'_>]) -> Option<Clicked> {
    let terminal = Pill::new(TO_TERMINAL, PillLook::Muted);
    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
    let room = ui.available_width() - 2.0 * BUTTONS_INSET;
    let asked: f32 = pills
        .iter()
        .chain([&terminal])
        .map(|pill| pill.width(ui) + ui.spacing().item_spacing.x)
        .sum();
    let margin = egui::Margin::same(BUTTONS_INSET as i8);
    let row = egui::Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(room);
        if asked > room {
            let pill = ui
                .horizontal_wrapped(|ui| clicked_pill(ui, palette, pills))
                .inner;
            return pill.or(terminal.show(ui, palette).then_some(Clicked::Terminal));
        }
        ui.horizontal(|ui| {
            let to_terminal = terminal.show(ui, palette);
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            let pill = ui.with_layout(layout, |ui| clicked_pill(ui, palette, pills));
            pill.inner.or(to_terminal.then_some(Clicked::Terminal))
        })
        .inner
    });
    row.inner
}

fn clicked_pill(ui: &mut egui::Ui, palette: &Palette, pills: &[Pill<'_>]) -> Option<Clicked> {
    let mut clicked = None;
    for (index, pill) in pills.iter().enumerate() {
        if pill.show(ui, palette) {
            clicked = Some(Clicked::Pill(index));
        }
    }
    clicked
}

/// The note a button asks for; `true` when it is sent.
fn note_form(
    ui: &mut egui::Ui,
    palette: &Palette,
    (agent, offered): (Agent, &Offered),
    state: &mut SheetState,
) -> bool {
    let tones = Tones::of(palette);
    let hint = match offered.button {
        Button::Change => "What should change in the plan?".to_owned(),
        _ => format!("Tell {} what to do instead", agent.name()),
    };
    ui.add_space(10.0);
    inset(ui, |ui| {
        let field = egui::TextEdit::multiline(&mut state.note)
            .hint_text(hint)
            .font(egui::FontId::proportional(READING_TEXT_SIZE - 0.5))
            .frame(
                egui::Frame::new()
                    .fill(tones.sunk)
                    .corner_radius(9)
                    .inner_margin(egui::Margin::symmetric(13, 10)),
            )
            .desired_rows(2)
            .desired_width(f32::INFINITY);
        let field = ui.add(field);
        if std::mem::take(&mut state.focus_note) {
            field.request_focus();
        }
    });
    ui.spacing_mut().item_spacing.x = 6.0;
    let margin = egui::Margin::same(BUTTONS_INSET as i8);
    let sent = egui::Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 32.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let sent = Pill::new("Send", PillLook::Primary).show(ui, palette);
                if Pill::new("Cancel", PillLook::Text).show(ui, palette) {
                    state.noting = None;
                }
                sent
            },
        )
        .inner
    });
    sent.inner
}
