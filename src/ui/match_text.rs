//! A fuzzy match's text, the chars the query matched inked apart: the command
//! palette's rows (keybindings.md §1), the files search hits (files.md §3.2).

use egui::text::{LayoutJob, TextFormat, TextWrapping};

pub struct MatchStyle {
    pub font: egui::FontId,
    pub color: egui::Color32,
    pub highlight: egui::Color32,
    /// Truncated past it, on one line.
    pub max_width: f32,
}

/// `text`, the chars at `matched` in `style.highlight`.
pub fn highlighted(text: &str, matched: &[usize], style: MatchStyle) -> LayoutJob {
    let mut job = LayoutJob {
        wrap: TextWrapping::truncate_at_width(style.max_width),
        ..Default::default()
    };
    let ink = |is_matched: bool| {
        if is_matched {
            style.highlight
        } else {
            style.color
        }
    };
    let mut run = String::new();
    let mut run_matched = false;
    for (index, c) in text.chars().enumerate() {
        let is_matched = matched.contains(&index);
        if is_matched != run_matched && !run.is_empty() {
            job.append(
                &run,
                0.0,
                TextFormat::simple(style.font.clone(), ink(run_matched)),
            );
            run.clear();
        }
        run_matched = is_matched;
        run.push(c);
    }
    job.append(
        &run,
        0.0,
        TextFormat::simple(style.font.clone(), ink(run_matched)),
    );
    job
}
