use crate::agent_watch::AgentBadge;
use crate::theme::{medium_family, Palette};
use crate::ui::chat_view::VIEW_SWITCH_W;
use crate::ui::host_switch::{self, marked, HostSwitch};
use crate::ui::repo_sidebar::{agent_label, paint_agent_dot};
use crate::ui::terminal_view::{GRIP_RESERVE, GRIP_TOP, PANE_CONTROL_HEIGHT};

/// The pane's grip and view switch sit centered in it.
pub const PANE_HEADER_H: f32 = PANE_CONTROL_HEIGHT + 2.0 * GRIP_TOP;
const PAD_X: f32 = 10.0;
/// Left, right and top margin of a terminal, its text in line with its title's.
pub const TERMINAL_INSET: egui::Vec2 = egui::vec2(PAD_X, 6.0);
const DOT_W: f32 = 11.0;
const DOT_GAP: f32 = 7.0;
const TITLE_SIZE: f32 = 12.5;
const FOCUS_BAR_W: f32 = 2.0;
const CONTROLS_W: f32 = GRIP_RESERVE + VIEW_SWITCH_W + PAD_X;

pub struct PaneHeader<'a> {
    pub title: &'a str,
    pub badge: AgentBadge,
    pub focused: bool,
    /// The one that runs its session.
    pub host: Option<&'a str>,
    /// Among its controls, over a terminal.
    pub switch: Option<&'a HostSwitch>,
}

/// Title line at the top of one pane of a split tab, the rest of `ui` left to the
/// pane's content (terminal.md §5); `true` when clicked.
pub fn pane_header(ui: &mut egui::Ui, palette: &Palette, header: PaneHeader<'_>) -> bool {
    let pane = ui.max_rect();
    let rect = pane.with_max_y((pane.top() + PANE_HEADER_H).min(pane.bottom()));
    let spacing = std::mem::take(&mut ui.spacing_mut().item_spacing.y);
    ui.advance_cursor_after_rect(rect);
    ui.spacing_mut().item_spacing.y = spacing;
    let hovered = ui.rect_contains_pointer(pane);
    let response = ui.interact(rect, ui.id().with("pane_header"), egui::Sense::click());
    paint_ground(ui, palette, rect, header.focused);

    let mut left = rect.left() + PAD_X;
    if header.badge != AgentBadge::None {
        let center = egui::pos2(left + DOT_W / 2.0, rect.center().y);
        paint_agent_dot(ui, palette, center, header.badge);
        left += DOT_W + DOT_GAP;
    }
    let switch_width = header
        .switch
        .map_or(0.0, |switch| host_switch::width(ui, switch));
    let controls = match hovered || header.switch.is_some_and(HostSwitch::is_told) {
        true => CONTROLS_W + switch_width,
        false => PAD_X,
    };
    let right = rect.right() - controls;
    let title = title_galley(ui, palette, &header, right - left);
    let elided = title.elided;
    let top = rect.center().y - title.size().y / 2.0;
    ui.painter()
        .galley(egui::pos2(left, top), title, palette.text_primary);

    let clicked = response.clicked();
    response.widget_info(|| {
        let label = agent_label(header.title.to_owned(), header.badge);
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, header.focused, label)
    });
    if elided {
        response.on_hover_text(header.title);
    }
    clicked
}

fn paint_ground(ui: &egui::Ui, palette: &Palette, rect: egui::Rect, focused: bool) {
    let painter = ui.painter();
    if focused {
        painter.rect_filled(rect, 0.0, palette.accent_subtle);
        let bar = rect.with_max_x(rect.left() + FOCUS_BAR_W);
        painter.rect_filled(bar, 0.0, palette.accent);
    }
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0_f32, palette.border_subtle),
    );
}

fn title_galley(
    ui: &egui::Ui,
    palette: &Palette,
    header: &PaneHeader<'_>,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let ink = if header.focused {
        palette.text_primary
    } else {
        palette.text_secondary
    };
    let font = egui::FontId::new(TITLE_SIZE, medium_family(ui.ctx()));
    let format = egui::text::TextFormat::simple(font, ink);
    let mut job = marked(palette, header.host, (header.title, format));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}
