//! *Set up with an agent* (specs/onboarding.md §4–§6), a page over the whole window: the
//! projects to read, the agents reading them, then what they propose, all of it to correct.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use lucide_icons::Icon;

use super::full_page::{page_title, FullPage, TITLE_GAP};
use super::picker::{Choice as Entry, PickOne, Trigger};
use super::preferences::{
    group_title, setting_divider, setting_row, settings_card, CARD_PAD_X, DESCRIPTION_SIZE,
    LABEL_SIZE,
};
use super::spinner::Spinner;
use super::{clickable, home_relative, paint_icon};
use crate::onboarding::agents::Reader;
use crate::onboarding::choice::{Candidate, Choice};
use crate::onboarding::histories::Account;
use crate::onboarding::proposal::{Field, ProjectProposal, Proposal, Ticked};
use crate::onboarding::runner::{Analysis, Progress};
use crate::pull_requests::model::age_label;
use crate::theme::{medium_family, Palette};

const ROW_HEIGHT: f32 = 56.0;
const LINE_GAP: f32 = 3.0;
const CONTROL_GAP: f32 = 12.0;
const GROUP_GAP: f32 = 28.0;
const CARD_GAP: f32 = 16.0;
const FIELD_GAP: f32 = 14.0;
const FIELD_MARGIN: egui::Margin = egui::Margin::symmetric(8, 6);
const MARK_SIZE: f32 = 16.0;
const CHECK_RADIUS: u8 = 4;
const STEP_SIZE: f32 = 13.0;
const STEP_HEIGHT: f32 = 30.0;
const STEP_RADIUS: u8 = 7;
const LEAVE_MODAL_WIDTH: f32 = 360.0;

const FOLDED_LABEL_WIDTH: f32 = 96.0;
const CARD_HEADER_HEIGHT: f32 = 24.0;
const CHEVRON_SIZE: f32 = 14.0;

const LAST_AGENT: &str = "Last agent used in each project";
const MIXED_AGENTS: &str = "Mixed";
const TRUST_NOTE: &str =
    "Analyzing a project trusts it: the agent named reads its files, and helm \
                          opens it once you apply.";
const CODEX_NOTE: &str = "Codex can also read files outside the project.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Projects,
    Analysis,
    Review,
}

impl Step {
    const ALL: [Self; 3] = [Self::Projects, Self::Analysis, Self::Review];

    fn label(self) -> &'static str {
        match self {
            Self::Projects => "Projects",
            Self::Analysis => "Analysis",
            Self::Review => "Review",
        }
    }
}

/// Where the page stands.
pub enum Stage<'a> {
    /// The histories are being read.
    Finding,
    Choosing {
        choice: &'a mut Choice,
        /// Those of an earlier round, kept.
        analyses: &'a [Analysis],
    },
    Reading {
        analyses: &'a [Analysis],
        readers: &'a [Reader],
    },
    Reviewing {
        proposal: &'a mut Proposal,
        choice: &'a Choice,
    },
}

impl Stage<'_> {
    fn step(&self) -> Step {
        match self {
            Stage::Finding | Stage::Choosing { .. } => Step::Projects,
            Stage::Reading { .. } => Step::Analysis,
            Stage::Reviewing { .. } => Step::Review,
        }
    }

    /// Leaving would lose what agents found, or are finding.
    fn has_analyses(&self) -> bool {
        match self {
            Stage::Finding => false,
            Stage::Choosing { analyses, .. } => !analyses.is_empty(),
            Stage::Reading { .. } | Stage::Reviewing { .. } => true,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct OnboardingAction {
    /// Leave the page; what it holds is dropped.
    pub leave: bool,
    /// Go back to a step already done, losing nothing.
    pub go_back_to: Option<Step>,
    pub add_folder: bool,
    pub analyze: bool,
    /// Read a project again, with the reader at this index.
    pub retry: Option<(PathBuf, usize)>,
    pub review: bool,
    pub apply: bool,
}

/// `asks_to_leave`: the question standing over analyses not applied.
pub fn onboarding_page(
    ui: &mut egui::Ui,
    palette: &Palette,
    mut stage: Stage<'_>,
    asks_to_leave: &mut bool,
) -> OnboardingAction {
    let mut action = OnboardingAction::default();
    let mut page = FullPage::over(ui, palette);
    let current = stage.step();
    let mut leaves = page.nav(ui, palette, |nav| {
        for step in Step::ALL {
            if step_row(nav, palette, step, current) {
                action.go_back_to = Some(step);
            }
        }
    });
    leaves |= super::view_escape_pressed(ui);
    page.footer(ui, palette, |ui| {
        footer(ui, palette, &stage, &mut action);
    });
    // Each step scrolls on its own.
    ui.push_id(current as usize, |ui| {
        page.content(ui, |ui| match &mut stage {
            Stage::Finding => finding(ui, palette),
            Stage::Choosing { choice, .. } => action.add_folder |= choosing(ui, palette, choice),
            Stage::Reading { analyses, readers } => {
                action.retry = reading(ui, palette, analyses, readers);
            }
            Stage::Reviewing { proposal, .. } => reviewing(ui, palette, proposal),
        });
    });

    if leaves && stage.has_analyses() {
        *asks_to_leave = true;
    } else {
        action.leave = leaves;
    }
    if *asks_to_leave {
        match leave_question(ui, palette) {
            Some(true) => action.leave = true,
            Some(false) => *asks_to_leave = false,
            None => {}
        }
    }
    action
}

/// `true` when a step already done was clicked.
fn step_row(ui: &mut egui::Ui, palette: &Palette, step: Step, current: Step) -> bool {
    let is_done = step < current;
    let size = egui::vec2(ui.available_width(), STEP_HEIGHT);
    let (rect, response, is_hovered) = clickable(ui, size, is_done);
    if is_hovered {
        ui.painter()
            .rect_filled(rect, STEP_RADIUS, palette.bg_surface_hover);
    }
    let color = match step == current {
        true => palette.accent,
        false => palette.text_secondary,
    };
    let number = step as usize + 1;
    let mark = egui::pos2(rect.left() + 20.0, rect.center().y);
    if is_done {
        paint_icon(ui.painter(), mark, STEP_SIZE + 2.0, Icon::Check, color);
    } else {
        ui.painter().text(
            mark,
            egui::Align2::CENTER_CENTER,
            number,
            egui::FontId::proportional(STEP_SIZE),
            color,
        );
    }
    ui.painter().text(
        egui::pos2(rect.left() + 36.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        step.label(),
        egui::FontId::proportional(STEP_SIZE),
        color,
    );
    let name = format!("Step {number}: {}", step.label());
    let role = match is_done {
        true => egui::WidgetType::Button,
        false => egui::WidgetType::Label,
    };
    response.widget_info(|| egui::WidgetInfo::selected(role, true, step == current, &name));
    response.clicked()
}

/// The buttons that move the page on, from the right.
fn footer(ui: &mut egui::Ui, palette: &Palette, stage: &Stage<'_>, action: &mut OnboardingAction) {
    match stage {
        Stage::Finding => {}
        Stage::Choosing { choice, analyses } => {
            let is_any_ticked = choice.ticked().next().is_some();
            let label = match choice.left_to_read(analyses) {
                0 if is_any_ticked => "Continue".to_owned(),
                0 => "Analyze".to_owned(),
                count => format!("Analyze {}", counted_projects(count)),
            };
            action.analyze = primary_button(ui, palette, &label, is_any_ticked);
            if has_new_projects(choice) {
                ui.add_space(CONTROL_GAP);
                action.add_folder = ui.button(ADD_FOLDER).clicked();
            }
        }
        Stage::Reading { analyses, .. } => {
            let left = analyses
                .iter()
                .filter(|analysis| !analysis.progress.is_settled())
                .count();
            action.review = primary_button(ui, palette, "Review", left == 0);
            if left > 0 {
                ui.add_space(CONTROL_GAP);
                muted(ui, palette, &format!("{left} left"));
            }
        }
        Stage::Reviewing { proposal, choice } => {
            let opened = proposal
                .accepted_projects()
                .filter(|project| !choice.is_known(&project.root))
                .count();
            let label = match opened {
                0 => "Apply".to_owned(),
                count => format!("Apply and open {}", counted_projects(count)),
            };
            action.apply = primary_button(ui, palette, &label, proposal.is_valid());
            if let Some(project) = proposal.with_wrong_port() {
                ui.add_space(CONTROL_GAP);
                let name = project_name(&project.root);
                wrong(ui, palette, &format!("The port of {name} is not valid"));
            }
        }
    }
}

fn counted_projects(count: usize) -> String {
    match count {
        1 => "1 project".to_owned(),
        count => format!("{count} projects"),
    }
}

fn has_new_projects(choice: &Choice) -> bool {
    choice.candidates.iter().any(|it| !it.is_known)
}

fn wrong(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(DESCRIPTION_SIZE)
            .color(palette.git_deleted),
    );
}

/// Also pressed by the `Cmd+Enter` it shows.
fn primary_button(ui: &mut egui::Ui, palette: &Palette, label: &str, is_enabled: bool) -> bool {
    let text = egui::RichText::new(label).color(egui::Color32::WHITE);
    let shortcut = egui::RichText::new("⌘↵").color(egui::Color32::from_white_alpha(190));
    let button = egui::Button::new(text)
        .shortcut_text(shortcut)
        .fill(palette.primary_button_fill());
    let response = ui.add_enabled(is_enabled, button);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, is_enabled, label));
    let is_free = ui.memory(|memory| memory.top_modal_layer().is_none());
    let is_pressed =
        is_free && ui.input(|input| input.modifiers.command && input.key_pressed(egui::Key::Enter));
    response.clicked() || (is_enabled && is_pressed)
}

fn heading(ui: &mut egui::Ui, palette: &Palette, title: &str, purpose: &str) {
    page_title(ui, palette, title);
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(purpose)
            .size(LABEL_SIZE)
            .color(palette.text_secondary),
    );
    ui.add_space(TITLE_GAP);
}

fn muted(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(DESCRIPTION_SIZE)
            .color(palette.text_muted),
    );
}

const ADD_FOLDER: &str = "Add folder…";
const CHOOSING_TITLE: &str = "Set up with an agent";
const CHOOSING_PURPOSE: &str = "An agent reads how each project runs and proposes its setup. You \
                                review everything before it applies.";

fn finding(ui: &mut egui::Ui, palette: &Palette) {
    heading(ui, palette, CHOOSING_TITLE, CHOOSING_PURPOSE);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(MARK_SIZE), egui::Sense::hover());
        Spinner::new().color(palette.accent).paint_at(ui, rect);
        muted(
            ui,
            palette,
            "Looking for the projects you use with your agents…",
        );
    });
}

/// `true` when a folder is to be added.
fn choosing(ui: &mut egui::Ui, palette: &Palette, choice: &mut Choice) -> bool {
    heading(ui, palette, CHOOSING_TITLE, CHOOSING_PURPOSE);
    settings_card(ui, palette, |ui| {
        let detail = "It only reads: nothing is written or run in your projects";
        setting_row(ui, palette, "Analyze with", Some(detail), |ui| {
            reader_of_all(ui, palette, choice);
        });
    });
    ui.add_space(GROUP_GAP);

    let is_codex_chosen = choice
        .ticked()
        .any(|(_, reader)| reader.account == Account::Codex);
    let mut adds_folder = false;
    let mut picked = None;
    let Choice {
        readers,
        candidates,
        shows_all,
        ..
    } = choice;
    let (known, new): (Vec<_>, Vec<_>) = candidates.iter_mut().partition(|it| it.is_known);
    group_title(ui, palette, "Projects");
    if new.is_empty() {
        muted(ui, palette, "No new project in the history of your agents.");
        ui.add_space(CONTROL_GAP);
        adds_folder = ui.button(ADD_FOLDER).clicked();
    } else {
        let (shown, hidden): (Vec<_>, Vec<_>) = new
            .into_iter()
            .partition(|it| *shows_all || it.is_shown_first);
        settings_card(ui, palette, |ui| {
            picked = candidate_rows(ui, palette, shown, readers);
            if !hidden.is_empty() {
                setting_divider(ui, palette);
                *shows_all = show_more_row(ui, palette, hidden.len());
            }
        });
    }
    if !known.is_empty() {
        ui.add_space(GROUP_GAP);
        group_title(ui, palette, "Already in helm");
        settings_card(ui, palette, |ui| {
            picked = candidate_rows(ui, palette, known, readers).or(picked.take());
        });
    }
    if let Some((root, reader)) = picked {
        choice.read_with(&root, reader);
    }
    ui.add_space(CARD_GAP);
    muted(ui, palette, TRUST_NOTE);
    if is_codex_chosen {
        muted(ui, palette, CODEX_NOTE);
    }
    adds_folder
}

fn reader_of_all(ui: &mut egui::Ui, palette: &Palette, choice: &mut Choice) {
    let names = choice.readers.iter().map(|reader| reader.name.as_str());
    let options: Vec<&str> = std::iter::once(LAST_AGENT).chain(names).collect();
    let common = choice.reader_of_all.map_or(0, |reader| reader + 1);
    let selected = (!choice.is_mixed).then_some(common);
    let label = selected.map_or(MIXED_AGENTS, |index| options[index]);
    let response = Trigger::new(label).show(ui, palette);
    let entries: Vec<Entry> = options.iter().map(|option| Entry::new(option)).collect();
    if let Some(picked) = PickOne::new(&entries, selected).show(&response, palette) {
        choice.read_all_with(picked.checked_sub(1));
    }
}

/// The reader picked, when it changed.
fn pick_reader(
    ui: &mut egui::Ui,
    palette: &Palette,
    readers: &[Reader],
    current: usize,
) -> Option<usize> {
    let name = readers.get(current).map_or("", |reader| &reader.name);
    let response = Trigger::new(name).compact().show(ui, palette);
    let entries: Vec<Entry> = readers.iter().map(|it| Entry::new(&it.name)).collect();
    PickOne::new(&entries, Some(current)).show(&response, palette)
}

/// The project given another reader, and which.
fn candidate_rows(
    ui: &mut egui::Ui,
    palette: &Palette,
    candidates: Vec<&mut Candidate>,
    readers: &[Reader],
) -> Option<(PathBuf, usize)> {
    let mut picked = None;
    for (index, candidate) in candidates.into_iter().enumerate() {
        if index > 0 {
            setting_divider(ui, palette);
        }
        if let Some(reader) = candidate_row(ui, palette, candidate, readers) {
            picked = Some((candidate.project.root.clone(), reader));
        }
    }
    picked
}

fn candidate_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    candidate: &mut Candidate,
    readers: &[Reader],
) -> Option<usize> {
    let name = project_name(&candidate.project.root);
    let detail = candidate_detail(candidate);
    let mut picked = None;
    let row = Row::ticking(ui, &mut candidate.is_ticked, |ui| {
        picked = pick_reader(ui, palette, readers, candidate.reader);
    });
    row.lead(ui, |ui| {
        check_box(ui, palette, &mut candidate.is_ticked, &name);
    });
    row.lines(ui, palette, &name, &detail, None);
    picked
}

fn candidate_detail(candidate: &Candidate) -> String {
    let project = &candidate.project;
    let path = home_relative(&project.root);
    if project.sessions == 0 {
        return path;
    }
    let age = SystemTime::now()
        .duration_since(project.last_used)
        .map_or(0, |age| age.as_secs());
    let age = age_label(i64::try_from(age).unwrap_or(i64::MAX));
    let sessions = match project.sessions {
        1 => "1 session".to_owned(),
        count => format!("{count} sessions"),
    };
    format!("{age} · {sessions} · {path}")
}

fn project_name(root: &Path) -> String {
    root.file_name().map_or_else(
        || root.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// `true` once clicked.
fn show_more_row(ui: &mut egui::Ui, palette: &Palette, hidden: usize) -> bool {
    let size = egui::vec2(ui.available_width(), 40.0);
    let (rect, response, is_hovered) = clickable(ui, size, true);
    let label = format!("Show {hidden} more");
    let color = match is_hovered {
        true => palette.text_primary,
        false => palette.text_secondary,
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        &label,
        egui::FontId::proportional(DESCRIPTION_SIZE),
        color,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    response.clicked()
}

fn check_box(
    ui: &mut egui::Ui,
    palette: &Palette,
    is_ticked: &mut bool,
    label: &str,
) -> egui::Response {
    let response = ui
        .scope(|ui| {
            let (fill, border) = match *is_ticked {
                true => (palette.primary_button_fill(), palette.primary_button_fill()),
                false => (egui::Color32::TRANSPARENT, palette.text_muted),
            };
            let widgets = &mut ui.visuals_mut().widgets;
            for visuals in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                visuals.bg_fill = fill;
                visuals.bg_stroke = egui::Stroke::new(1.0_f32, border);
                visuals.fg_stroke = egui::Stroke::new(1.5_f32, egui::Color32::WHITE);
                visuals.corner_radius = CHECK_RADIUS.into();
            }
            ui.add(egui::Checkbox::without_text(is_ticked))
        })
        .inner;
    let is_ticked = *is_ticked;
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, is_ticked, label)
    });
    response
}

/// A card's row: a mark, two lines cut to the room left, and controls on the right.
struct Row {
    lead: egui::Rect,
    text: egui::Rect,
}

impl Row {
    fn new(ui: &mut egui::Ui, controls: impl FnOnce(&mut egui::Ui)) -> Self {
        let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        Self::within(ui, rect, controls)
    }

    /// A click anywhere but on the controls ticks or unticks.
    fn ticking(
        ui: &mut egui::Ui,
        is_ticked: &mut bool,
        controls: impl FnOnce(&mut egui::Ui),
    ) -> Self {
        let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
        // The keyboard stops on the box, not on the row too.
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::CLICK);
        *is_ticked ^= response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
        Self::within(ui, rect, controls)
    }

    fn within(ui: &mut egui::Ui, rect: egui::Rect, controls: impl FnOnce(&mut egui::Ui)) -> Self {
        let inner = rect.shrink2(egui::vec2(CARD_PAD_X, 0.0));
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        controls(&mut right);
        let text_right = right.min_rect().left().min(inner.right()) - CONTROL_GAP;
        let text_left = inner.left() + MARK_SIZE + CONTROL_GAP;
        Self {
            lead: inner.with_max_x(inner.left() + MARK_SIZE),
            text: egui::Rect::from_x_y_ranges(text_left..=text_right, inner.y_range()),
        }
    }

    fn lead(&self, ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
        let mut lead = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(self.lead)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        contents(&mut lead);
    }

    fn lines(
        &self,
        ui: &mut egui::Ui,
        palette: &Palette,
        title: &str,
        detail: &str,
        hover: Option<&str>,
    ) {
        let height = LABEL_SIZE * 1.3 + LINE_GAP + DESCRIPTION_SIZE * 1.3;
        let lines =
            egui::Rect::from_center_size(self.text.center(), egui::vec2(self.text.width(), height));
        let mut text = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(lines)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        text.spacing_mut().item_spacing.y = LINE_GAP;
        let title = egui::RichText::new(title)
            .size(LABEL_SIZE)
            .family(medium_family(ui.ctx()))
            .color(palette.text_primary);
        text.add(egui::Label::new(title).truncate().selectable(false));
        let detail = egui::RichText::new(detail)
            .size(DESCRIPTION_SIZE)
            .color(palette.text_muted);
        let detail = text.add(egui::Label::new(detail).truncate().selectable(false));
        if let Some(hover) = hover {
            detail.on_hover_text(hover);
        }
    }
}

/// The project to read again, and by whom.
fn reading(
    ui: &mut egui::Ui,
    palette: &Palette,
    analyses: &[Analysis],
    readers: &[Reader],
) -> Option<(PathBuf, usize)> {
    heading(
        ui,
        palette,
        "Reading your projects",
        "Each agent looks for how its project starts.",
    );
    let mut retry = None;
    settings_card(ui, palette, |ui| {
        for (index, analysis) in analyses.iter().enumerate() {
            if index > 0 {
                setting_divider(ui, palette);
            }
            if let Some(reader) = analysis_row(ui, palette, analysis, readers) {
                retry = Some((analysis.root.clone(), reader));
            }
        }
    });
    retry
}

/// The reader to try again with.
fn analysis_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    analysis: &Analysis,
    readers: &[Reader],
) -> Option<usize> {
    let name = project_name(&analysis.root);
    let mut retry = None;
    let row = Row::new(ui, |ui| {
        if !matches!(analysis.progress, Progress::Failed(_)) {
            return;
        }
        let current = readers.iter().position(|it| *it == analysis.reader);
        let current = current.unwrap_or_default();
        let again = ui.button("Retry");
        again.widget_info(|| {
            let label = format!("Retry {name}");
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label)
        });
        if again.clicked() {
            retry = Some(current);
        }
        ui.add_space(4.0);
        if let Some(picked) = pick_reader(ui, palette, readers, current) {
            retry = Some(picked);
        }
    });
    row.lead(ui, |ui| progress_mark(ui, palette, &analysis.progress));
    let reader = &analysis.reader.name;
    match &analysis.progress {
        Progress::Waiting => row.lines(ui, palette, &name, "Waiting", None),
        Progress::Reading => {
            row.lines(ui, palette, &name, &format!("{reader} is reading…"), None);
        }
        Progress::Done(setup) => {
            let found = setup.run_command.as_deref().unwrap_or("Nothing to run");
            row.lines(ui, palette, &name, found, None);
        }
        Progress::Failed(reason) => {
            row.lines(ui, palette, &name, reason, Some(reason));
        }
    }
    retry
}

fn progress_mark(ui: &mut egui::Ui, palette: &Palette, progress: &Progress) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(MARK_SIZE), egui::Sense::hover());
    let (icon, color) = match progress {
        Progress::Reading => {
            Spinner::new().color(palette.accent).paint_at(ui, rect);
            return;
        }
        Progress::Waiting => (Icon::Clock, palette.text_muted),
        Progress::Done(_) => (Icon::Check, palette.git_added),
        Progress::Failed(_) => (Icon::TriangleAlert, palette.git_deleted),
    };
    paint_icon(ui.painter(), rect.center(), MARK_SIZE, icon, color);
}

fn reviewing(ui: &mut egui::Ui, palette: &Palette, proposal: &mut Proposal) {
    heading(
        ui,
        palette,
        "Review the setup",
        "Correct anything, untick what you don't want. Nothing runs when you apply. The new \
         worktree command then runs in each worktree you create.",
    );
    if !(proposal.added_agents.is_empty() && proposal.removed_agents.is_empty()) {
        group_title(ui, palette, "Agents");
        settings_card(ui, palette, |ui| agents_rows(ui, palette, proposal));
        ui.add_space(GROUP_GAP);
    }
    group_title(ui, palette, "Projects");
    for (index, project) in proposal.projects.iter_mut().enumerate() {
        if index > 0 {
            ui.add_space(CARD_GAP);
        }
        settings_card(ui, palette, |ui| {
            egui::Frame::new()
                .inner_margin(CARD_PAD_X)
                .show(ui, |ui| project_card(ui, palette, project));
        });
    }
}

fn agents_rows(ui: &mut egui::Ui, palette: &Palette, proposal: &mut Proposal) {
    let mut is_first = true;
    let mut divide = |ui: &mut egui::Ui| {
        if !std::mem::take(&mut is_first) {
            setting_divider(ui, palette);
        }
    };
    for Ticked { is_ticked, item } in &mut proposal.added_agents {
        divide(ui);
        let row = Row::ticking(ui, is_ticked, |ui| {
            let name = egui::TextEdit::singleline(&mut item.name)
                .margin(FIELD_MARGIN)
                .desired_width(160.0);
            ui.add(name);
        });
        row.lead(ui, |ui| {
            check_box(ui, palette, is_ticked, &format!("Add {}", item.name));
        });
        let detail = item.command.clone();
        row.lines(ui, palette, "Add an agent", &detail, Some(&detail));
    }
    for Ticked { is_ticked, item } in &mut proposal.removed_agents {
        divide(ui);
        let row = Row::ticking(ui, is_ticked, |_| {});
        let title = format!("Remove {item}");
        row.lead(ui, |ui| {
            check_box(ui, palette, is_ticked, &title);
        });
        row.lines(ui, palette, &title, "Not installed on this Mac", None);
    }
}

fn project_card(ui: &mut egui::Ui, palette: &Palette, project: &mut ProjectProposal) {
    ui.set_width(ui.available_width());
    card_header(ui, palette, project);
    let is_ticked = project.is_ticked;
    // A port to correct never hides.
    let is_unfolded = project.is_unfolded || !project.has_valid_port();
    ui.add_enabled_ui(is_ticked, |ui| match is_unfolded {
        true => project_fields(ui, palette, project),
        false => folded_setup(ui, palette, project),
    });
}

/// The project's tick and name; a click on the rest folds or unfolds its fields.
fn card_header(ui: &mut egui::Ui, palette: &Palette, project: &mut ProjectProposal) {
    let name = project_name(&project.root);
    let size = egui::vec2(ui.available_width(), CARD_HEADER_HEIGHT);
    let (rect, response, is_hovered) = clickable(ui, size, true);
    let (icon, verb) = match project.is_unfolded {
        true => (Icon::ChevronDown, "Fold"),
        false => (Icon::ChevronRight, "Edit"),
    };
    let label = format!("{verb} {name}");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    project.is_unfolded ^= response.clicked();
    let color = match is_hovered {
        true => palette.text_primary,
        false => palette.text_muted,
    };
    let chevron = egui::pos2(rect.right() - CHEVRON_SIZE / 2.0, rect.center().y);
    paint_icon(ui.painter(), chevron, CHEVRON_SIZE, icon, color);

    let room = rect.with_max_x(rect.right() - CHEVRON_SIZE - CONTROL_GAP);
    let mut header = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(room)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    check_box(&mut header, palette, &mut project.is_ticked, &name);
    header.add_space(4.0);
    let title = egui::RichText::new(&name)
        .size(LABEL_SIZE)
        .family(medium_family(ui.ctx()))
        .color(palette.text_primary);
    header.add(egui::Label::new(title).selectable(false));
    let path = egui::RichText::new(home_relative(&project.root))
        .size(DESCRIPTION_SIZE)
        .color(palette.text_muted);
    header.add(egui::Label::new(path).truncate().selectable(false));
}

/// What applying writes, each command whole: it is accepted on what shows.
fn folded_setup(ui: &mut egui::Ui, palette: &Palette, project: &ProjectProposal) {
    let values = [
        ("Run", &project.run_command),
        ("Port", &project.base_port),
        ("New worktree", &project.post_create),
    ];
    for (label, field) in values {
        let accepted = field.as_ref().and_then(Field::accepted);
        let is_run = label == "Run";
        let Some(text) = accepted.or(is_run.then_some("No run command")) else {
            continue;
        };
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            let size = egui::vec2(FOLDED_LABEL_WIDTH, DESCRIPTION_SIZE * 1.3);
            let layout = egui::Layout::left_to_right(egui::Align::Min);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                ui.set_min_width(FOLDED_LABEL_WIDTH);
                muted(ui, palette, label);
            });
            let text = egui::RichText::new(text)
                .monospace()
                .size(DESCRIPTION_SIZE)
                .color(palette.text_secondary);
            ui.add(egui::Label::new(text).wrap());
        });
    }
}

fn project_fields(ui: &mut egui::Ui, palette: &Palette, project: &mut ProjectProposal) {
    let name = project_name(&project.root);
    let has_wrong_port = !project.has_valid_port();
    for (label, hint, field) in [
        (
            "Run command",
            "No command found: type one, or leave it empty",
            &mut project.run_command,
        ),
        (PORT_LABEL, "", &mut project.base_port),
        ("Run in each new worktree", "", &mut project.post_create),
    ] {
        let Some(field) = field else { continue };
        ui.add_space(FIELD_GAP);
        let text = FieldText {
            name: &name,
            label,
            hint,
        };
        proposed_field(ui, palette, &text, field);
        if has_wrong_port && label == PORT_LABEL {
            ui.add_space(4.0);
            wrong(ui, palette, "A port goes from 1 to 65535");
        }
    }
    if let Some(note) = &project.answer.note {
        ui.add_space(FIELD_GAP);
        ui.label(
            egui::RichText::new(note)
                .size(DESCRIPTION_SIZE)
                .color(palette.text_secondary),
        );
    }
    if !project.answer.evidence.is_empty() {
        ui.add_space(8.0);
        muted(ui, palette, &project.answer.evidence.join("\n"));
    }
}

const PORT_LABEL: &str = "Base port";

struct FieldText<'a> {
    /// The project's.
    name: &'a str,
    label: &'a str,
    hint: &'a str,
}

/// The value wraps rather than scrolls: a command is accepted on what shows.
fn proposed_field(ui: &mut egui::Ui, palette: &Palette, text: &FieldText<'_>, field: &mut Field) {
    let accessible = format!("{} of {}", text.label, text.name);
    muted(ui, palette, text.label);
    if field.replaces() {
        ui.add_space(4.0);
        let current = format!("Now: {}", field.current);
        ui.label(
            egui::RichText::new(current)
                .monospace()
                .size(DESCRIPTION_SIZE)
                .color(palette.text_secondary),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let label = format!("Replace {accessible}");
            check_box(ui, palette, &mut field.is_ticked, &label);
            let text = egui::RichText::new("Replace with")
                .size(DESCRIPTION_SIZE)
                .color(palette.text_primary);
            let text = egui::Label::new(text).sense(egui::Sense::CLICK);
            field.is_ticked ^= ui.add(text).clicked();
        });
    }
    ui.add_space(4.0);
    let hint = egui::RichText::new(text.hint).color(palette.text_muted);
    let edit = egui::TextEdit::multiline(&mut field.proposed)
        .desired_rows(1)
        .margin(FIELD_MARGIN)
        .return_key(None)
        .desired_width(f32::INFINITY)
        .font(egui::TextStyle::Monospace)
        .hint_text(hint);
    let response = ui.add(edit);
    // Correcting a proposal is wanting it.
    field.is_ticked |= response.changed();
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(accessible);
    });
}

/// `Some(true)` leaves, `Some(false)` stays.
fn leave_question(ui: &mut egui::Ui, palette: &Palette) -> Option<bool> {
    let mut answer = None;
    let modal = egui::Modal::new(egui::Id::new("leave_onboarding"))
        .frame(super::modal_frame(ui.style()))
        .show(ui.ctx(), |ui| {
            super::modal_controls_style(ui);
            ui.set_width(LEAVE_MODAL_WIDTH);
            ui.label(egui::RichText::new("Leave without applying?").strong());
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("What the agents found is lost and those still reading stop. Nothing is written.")
                    .color(palette.text_secondary),
            );
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui.button("Stay").clicked() {
                    answer = Some(false);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(super::danger_button(palette, "Leave")).clicked() {
                        answer = Some(true);
                    }
                });
            });
        });
    answer.or(modal.should_close().then_some(false))
}
