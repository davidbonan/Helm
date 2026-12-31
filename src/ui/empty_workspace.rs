//! The empty workspace (overview.md §3): helm's own floor plan, each zone named with its
//! shortcut where it will stand. The main pane holds the only actions: setting helm up with
//! an agent (onboarding.md §3), when one is installed, and opening a folder.

use super::island;
use crate::keybindings::{Action, Keymap};
use crate::theme::{medium_family, Palette};

/// Share of the plan the terminals take, and in them the main pane.
const MAIN_SHARE: f32 = 0.67;
/// Smaller, the zones could not hold their names: the main pane takes the whole plan.
const PLAN_MIN: egui::Vec2 = egui::vec2(600.0, 400.0);

const ZONE_PAD: egui::Vec2 = egui::vec2(22.0, 20.0);
const ZONE_GAP: f32 = 8.0;
const SECTION_GAP: f32 = 6.0;
const ZONE_NAME_SIZE: f32 = 22.0;
const ZONE_KEY_SIZE: f32 = 17.0;
const SECTION_NAME_SIZE: f32 = 15.0;
const NOTE_SIZE: f32 = 14.0;
const NOTE_LINE_HEIGHT: f32 = 21.0;
/// The sidebar's own margin already insets its zone.
const SIDEBAR_ZONE_PAD: egui::Vec2 = egui::vec2(
    ZONE_PAD.x - super::SIDEBAR_PAD_X as f32,
    ZONE_PAD.y + island::BORDER,
);

const OPEN_LABEL: &str = "Open a folder";
const OPEN_TITLE: &str = "Open\na folder";
const SET_UP_LABEL: &str = "Set up with an agent";
const SET_UP_TITLE: &str = "Set up\nwith an agent";
const SET_UP_HINT: &str = "Finds the projects you use with your agents. You review everything \
                           before it applies.";
const DROP_HINT: &str = "or drop one anywhere in the window";
const DROP_READY: &str = "Drop to open";
const INK: egui::Color32 = egui::Color32::WHITE;
const OPEN_PAD: egui::Vec2 = egui::vec2(30.0, 30.0);
const OPEN_TITLE_SIZE: f32 = 68.0;
const OPEN_TITLE_TRACKING: f32 = -0.035;
const OPEN_KEY_SIZE: f32 = 26.0;
const OPEN_HINT_SIZE: f32 = 16.0;
const OPEN_HINT_GAP: f32 = 14.0;

const GIT_SECTIONS: [(&str, &str); 3] = [
    ("Unstaged", "What changed since the last commit."),
    (
        "Staged",
        "What goes in the next one, by file, hunk or line.",
    ),
    ("Commit", "Your message, then done."),
];

struct FloorPlan {
    open: egui::Rect,
    split_right: egui::Rect,
    split_down: egui::Rect,
    git: egui::Rect,
    run: egui::Rect,
}

impl FloorPlan {
    fn within(area: egui::Rect) -> Option<Self> {
        if area.width() < PLAN_MIN.x || area.height() < PLAN_MIN.y {
            return None;
        }
        let (terminals, side) = columns(area);
        let (upper, split_down) = stacked(terminals);
        let (open, split_right) = columns(upper);
        let (git, run) = stacked(side);
        Some(Self {
            open,
            split_right,
            split_down,
            git,
            run,
        })
    }
}

fn columns(area: egui::Rect) -> (egui::Rect, egui::Rect) {
    let x = (area.left() + area.width() * MAIN_SHARE).round();
    (
        area.with_max_x(x - island::HALF_GAP),
        area.with_min_x(x + island::HALF_GAP),
    )
}

fn stacked(area: egui::Rect) -> (egui::Rect, egui::Rect) {
    let y = (area.top() + area.height() * MAIN_SHARE).round();
    (
        area.with_max_y(y - island::HALF_GAP),
        area.with_min_y(y + island::HALF_GAP),
    )
}

/// The plan over the workspace's ground. Returns `true` when a folder is to be opened.
/// `sets_up`: `None` when no agent could, `true` once asked for.
pub fn floor_plan(
    ui: &mut egui::Ui,
    palette: &Palette,
    keymap: &Keymap,
    sets_up: Option<&mut bool>,
) -> bool {
    let area = ui.available_rect_before_wrap();
    let Some(plan) = FloorPlan::within(area) else {
        return main_pane(ui, palette, keymap, area, sets_up);
    };
    let is_opening = main_pane(ui, palette, keymap, plan.open, sets_up);
    zone_island(ui, palette, plan.split_right, |ui| {
        zone_name(ui, palette, keymap, "Split right", Action::SplitRight);
    });
    zone_island(ui, palette, plan.split_down, |ui| {
        zone_name(ui, palette, keymap, "Split down", Action::SplitDown);
    });
    git_island(ui, palette, keymap, plan.git);
    zone_island(ui, palette, plan.run, |ui| {
        zone_name(ui, palette, keymap, "Run", Action::Run);
        note(
            ui,
            palette,
            "Your dev server and its logs, one per worktree.",
        );
    });
    is_opening
}

/// The left sidebar's zone, on the window's ground.
pub(super) fn projects_zone(ui: &mut egui::Ui, palette: &Palette, keymap: &Keymap) {
    let zone = ui.available_rect_before_wrap().shrink2(SIDEBAR_ZONE_PAD);
    padded(ui, zone, ZONE_GAP, |ui| {
        zone_name(
            ui,
            palette,
            keymap,
            "Projects",
            Action::ToggleWorkspaceSidebar,
        );
        note(ui, palette, "Your repositories, each with its worktrees.");
    });
}

fn main_pane(
    ui: &mut egui::Ui,
    palette: &Palette,
    keymap: &Keymap,
    pane: egui::Rect,
    sets_up: Option<&mut bool>,
) -> bool {
    let shortcut = keymap
        .shortcut_for(Action::OpenFolder)
        .map(|shortcut| shortcut.display());
    let is_folder_over = ui.input(|i| !i.raw.hovered_files.is_empty());
    let hint = if is_folder_over {
        DROP_READY
    } else {
        DROP_HINT
    };
    let open = Offer {
        label: OPEN_LABEL,
        title: OPEN_TITLE,
        hint,
        shortcut,
        is_lit: is_folder_over,
    };
    let Some(sets_up) = sets_up else {
        return offer_pane(ui, palette, pane, &open);
    };
    let (upper, lower) = stacked(pane);
    let set_up = Offer {
        label: SET_UP_LABEL,
        title: SET_UP_TITLE,
        hint: SET_UP_HINT,
        shortcut: None,
        is_lit: false,
    };
    *sets_up |= offer_pane(ui, palette, upper, &set_up);
    quiet_offer(ui, palette, keymap, lower, &open)
}

struct Offer {
    label: &'static str,
    title: &'static str,
    hint: &'static str,
    shortcut: Option<String>,
    /// Lit without the pointer: a folder is held over the window.
    is_lit: bool,
}

fn offer_response(ui: &mut egui::Ui, pane: egui::Rect, offer: &Offer) -> egui::Response {
    let response = ui
        .interact(pane, ui.id().with(offer.label), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let label = labelled(offer.label, offer.shortcut.as_deref());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    response
}

/// Opening a folder, beside a pane that already holds the accent.
fn quiet_offer(
    ui: &mut egui::Ui,
    palette: &Palette,
    keymap: &Keymap,
    pane: egui::Rect,
    offer: &Offer,
) -> bool {
    let response = offer_response(ui, pane, offer);
    zone_island(ui, palette, pane, |ui| {
        painted_zone_name(ui, palette, keymap, offer.label, Action::OpenFolder);
        note(ui, palette, offer.hint);
    });
    if offer.is_lit || response.hovered() || response.has_focus() {
        ui.painter().rect_stroke(
            pane,
            island::RADIUS,
            egui::Stroke::new(2.0_f32, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    response.clicked()
}

fn offer_pane(ui: &mut egui::Ui, palette: &Palette, pane: egui::Rect, offer: &Offer) -> bool {
    let response = offer_response(ui, pane, offer);
    let fill = if offer.is_lit || response.hovered() {
        palette.primary_button_hover()
    } else {
        palette.primary_button_fill()
    };
    let painter = ui.painter().with_clip_rect(pane.intersect(ui.clip_rect()));
    painter.rect_filled(pane, island::RADIUS, fill);
    if response.has_focus() {
        painter.rect_stroke(
            pane.shrink(3.0),
            island::RADIUS - 3.0,
            egui::Stroke::new(2.0_f32, INK),
            egui::StrokeKind::Inside,
        );
    }

    let inside = pane.shrink2(OPEN_PAD);
    if let Some(shortcut) = &offer.shortcut {
        painter.text(
            inside.right_top(),
            egui::Align2::RIGHT_TOP,
            shortcut,
            egui::FontId::proportional(OPEN_KEY_SIZE),
            INK,
        );
    }
    let hint = painter.layout(
        offer.hint.to_owned(),
        egui::FontId::proportional(OPEN_HINT_SIZE),
        INK,
        inside.width(),
    );
    let title = offer_title(ui, offer.title, inside.width());
    let hint_at = inside.left_bottom() - egui::vec2(0.0, hint.size().y);
    let title_at = hint_at - egui::vec2(0.0, OPEN_HINT_GAP + title.size().y);
    painter.galley(hint_at, hint, INK);
    painter.galley(title_at, title, INK);
    response.clicked()
}

/// The title at its size, or at the largest one `room` holds.
fn offer_title(ui: &egui::Ui, text: &str, room: f32) -> std::sync::Arc<egui::Galley> {
    let at = |size: f32| {
        let format = egui::TextFormat {
            font_id: egui::FontId::new(size, medium_family(ui.ctx())),
            extra_letter_spacing: size * OPEN_TITLE_TRACKING,
            line_height: Some(size),
            color: INK,
            ..Default::default()
        };
        let mut job = egui::text::LayoutJob::single_section(text.to_owned(), format);
        job.wrap.max_width = f32::INFINITY;
        ui.painter().layout_job(job)
    };
    let title = at(OPEN_TITLE_SIZE);
    if title.size().x <= room {
        return title;
    }
    at((OPEN_TITLE_SIZE * room / title.size().x).floor().max(1.0))
}

fn git_island(ui: &mut egui::Ui, palette: &Palette, keymap: &Keymap, rect: egui::Rect) {
    on_island(ui, palette, rect, |ui| {
        let inside = ui.max_rect();
        let header = inside.with_max_y(inside.top() + 2.0 * ZONE_PAD.y + ZONE_NAME_SIZE * 1.25);
        padded(ui, header.shrink2(ZONE_PAD), ZONE_GAP, |ui| {
            zone_name(ui, palette, keymap, "Git", Action::ToggleGitSidebar);
        });
        let section_height = (inside.bottom() - header.bottom()) / GIT_SECTIONS.len() as f32;
        for (index, (name, what)) in GIT_SECTIONS.into_iter().enumerate() {
            let top = header.bottom() + index as f32 * section_height;
            let section = egui::Rect::from_x_y_ranges(inside.x_range(), top..=top + section_height);
            ui.painter().hline(
                inside.x_range(),
                top.round(),
                egui::Stroke::new(1.0_f32, palette.border_subtle),
            );
            let text = egui::Rect::from_min_max(
                section.min + ZONE_PAD,
                section.max - egui::vec2(ZONE_PAD.x, SECTION_GAP),
            );
            padded(ui, text, SECTION_GAP, |ui| {
                ui.label(
                    egui::RichText::new(name)
                        .font(egui::FontId::new(
                            SECTION_NAME_SIZE,
                            medium_family(ui.ctx()),
                        ))
                        .color(palette.text_primary),
                );
                note(ui, palette, what);
            });
        }
    });
}

fn zone_island(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    contents: impl FnOnce(&mut egui::Ui),
) {
    on_island(ui, palette, rect, |ui| {
        let zone = ui.max_rect().shrink2(ZONE_PAD);
        padded(ui, zone, ZONE_GAP, contents);
    });
}

fn on_island(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: egui::Rect,
    contents: impl FnOnce(&mut egui::Ui),
) {
    let mut zone = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    island::show(&mut zone, palette, contents);
}

fn padded(ui: &mut egui::Ui, zone: egui::Rect, gap: f32, contents: impl FnOnce(&mut egui::Ui)) {
    let mut inside = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(zone)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    inside.spacing_mut().item_spacing.y = gap;
    contents(&mut inside);
}

/// The zone's name, its shortcut at the right edge on the same baseline.
fn zone_name(ui: &mut egui::Ui, palette: &Palette, keymap: &Keymap, name: &str, action: Action) {
    let response = painted_zone_name(ui, palette, keymap, name, action);
    let shortcut = keymap.shortcut_for(action).map(|it| it.display());
    let label = labelled(name, shortcut.as_deref());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &label));
}

fn painted_zone_name(
    ui: &mut egui::Ui,
    palette: &Palette,
    keymap: &Keymap,
    name: &str,
    action: Action,
) -> egui::Response {
    let shortcut = keymap
        .shortcut_for(action)
        .map(|shortcut| shortcut.display());
    let key = shortcut.map(|shortcut| {
        ui.painter().layout_no_wrap(
            shortcut,
            egui::FontId::proportional(ZONE_KEY_SIZE),
            palette.text_secondary,
        )
    });
    let key_room = key.as_ref().map_or(0.0, |key| key.size().x + ZONE_GAP);
    let title = ui.painter().layout(
        name.to_owned(),
        egui::FontId::new(ZONE_NAME_SIZE, medium_family(ui.ctx())),
        palette.text_primary,
        ui.available_width() - key_room,
    );
    let size = egui::vec2(ui.available_width(), title.size().y);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if let Some(key) = key {
        let drop = first_baseline(&title) - first_baseline(&key);
        let at = rect.right_top() + egui::vec2(-key.size().x, drop);
        ui.painter().galley(at, key, palette.text_secondary);
    }
    ui.painter().galley(rect.min, title, palette.text_primary);
    response
}

fn first_baseline(galley: &egui::Galley) -> f32 {
    galley.rows.first().map_or(0.0, |row| {
        row.pos.y + row.glyphs.first().map_or(0.0, |glyph| glyph.pos.y)
    })
}

/// What the zone is for, left out when the zone cannot hold it whole.
fn note(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    let format = egui::TextFormat {
        font_id: egui::FontId::proportional(NOTE_SIZE),
        line_height: Some(NOTE_LINE_HEIGHT),
        color: palette.text_secondary,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), format);
    job.wrap.max_width = ui.available_width();
    let note = ui.painter().layout_job(job);
    if note.size().y <= ui.available_height() {
        ui.label(note);
    }
}

fn labelled(name: &str, shortcut: Option<&str>) -> String {
    match shortcut {
        Some(shortcut) => format!("{name} · {shortcut}"),
        None => name.to_owned(),
    }
}
