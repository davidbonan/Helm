//! What a Claude Code pane's screen shows now (specs/conversation.md §4): the menu
//! Claude waits on and its activity line, read from the grid's rows as text.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;

use crate::conversation::transcript::shortened_path;

const MARKER: char = '❯';
const SPINNER_GLYPHS: &str = "·✢✳✶✻✽*";
const KEY_HINTS: [&str; 8] = [
    "shift+", "ctrl+", "alt+", "cmd+", "esc to", "tab to", "enter to", "↑/↓",
];
const WORKING: &str = "esc to interrupt";
/// The unnumbered row ending a multiSelect question: `Next` while questions follow.
const SUBMIT_ROWS: [&str; 2] = ["Submit", "Next"];
/// Bottom rows where Claude's status line sits.
const STATUS_ROWS: usize = 6;
/// Rows above the options read as the menu's prompt, at most.
const PROMPT_ROWS: usize = 14;
/// Drawn cells a row of box-drawing chars needs to count as a rule.
const RULE_MIN: usize = 8;
const TAB_UNANSWERED: char = '☐';
const TAB_ANSWERED: char = '☒';

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuOption {
    pub label: String,
    pub detail: String,
    /// A checkbox option: whether it is ticked.
    pub checked: Option<bool>,
}

/// One question's tab in the bar above an `AskUserQuestion` menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionTab {
    pub header: String,
    /// `☒`: the question has an answer, `☐`: not yet.
    pub answered: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    /// Paragraphs above the options: the question.
    pub prompt: Vec<String>,
    /// The question tabs above the prompt (`←  ☒ Color  ☐ Pets  ✔ Submit  →`),
    /// `Submit` left out; empty for any other menu.
    pub tabs: Vec<QuestionTab>,
    pub options: Vec<MenuOption>,
    pub cursor: usize,
}

impl Menu {
    /// Identity of the menu — its prompt, tab headers and option labels, neither the
    /// cursor nor the checkboxes — so an answer in progress can tell it is still the
    /// one shown.
    pub fn key(&self) -> String {
        let mut hasher = DefaultHasher::new();
        self.prompt.hash(&mut hasher);
        for tab in &self.tabs {
            tab.header.hash(&mut hasher);
        }
        for option in &self.options {
            option.label.hash(&mut hasher);
        }
        format!("{:016x}", hasher.finish())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScreenState {
    pub menu: Option<Menu>,
    /// Claude's spinner line, e.g. `Pondering… 12s`.
    pub activity: Option<String>,
    pub working: bool,
}

impl ScreenState {
    /// The menu, when it is still the one [`Menu::key`] named.
    pub fn showing(&self, key: &str) -> Option<&Menu> {
        self.menu.as_ref().filter(|menu| menu.key() == key)
    }
}

/// Reads the screen's `rows`, top to bottom, of a grid `cols` wide; a path under
/// `home` shows from `~/`.
pub fn read_screen(rows: &[String], cols: usize, home: &Path) -> ScreenState {
    let grid: Vec<Vec<char>> = rows
        .iter()
        .map(|row| row.trim_end().chars().collect())
        .collect();
    ScreenState {
        menu: menu(&grid, cols, home),
        activity: rows.iter().rev().find_map(|row| activity(row)),
        working: rows
            .iter()
            .rev()
            .take(STATUS_ROWS)
            .any(|row| row.contains(WORKING)),
    }
}

/// The rows of the menu around its cursor row.
struct Block {
    top: usize,
    bottom: usize,
    cursor_row: usize,
    /// Column where an option's number starts.
    option_col: usize,
}

fn menu(grid: &[Vec<char>], cols: usize, home: &Path) -> Option<Menu> {
    if has_input_box(grid) {
        return None;
    }
    let block = block(grid)?;
    let (mut options, cursor) = options(grid, &block, cols);
    if options.len() < 2 {
        return None;
    }
    for option in &mut options {
        tidy(option, home);
    }
    Some(Menu {
        prompt: prompt(grid, block.top, cols),
        tabs: question_tabs(grid, block.top),
        options,
        cursor,
    })
}

/// The prompt input box: a `❯` row between two rules — Claude waits on no menu.
fn has_input_box(grid: &[Vec<char>]) -> bool {
    grid.windows(3)
        .any(|rows| is_rule(&rows[0]) && is_marker(&rows[1]) && is_rule(&rows[2]))
}

fn block(grid: &[Vec<char>]) -> Option<Block> {
    let cursor_row = grid.iter().rposition(|row| is_marker(row))?;
    let option_col = option_col(grid, cursor_row)?;
    let in_block = |row: &[char]| is_marker(row) || indent(row).is_some_and(|at| at >= option_col);

    let mut top = cursor_row;
    while top > 0 && in_block(&grid[top - 1]) {
        top -= 1;
    }
    let mut bottom = cursor_row;
    loop {
        let next = bottom + 1;
        if next < grid.len() && in_block(&grid[next]) {
            bottom = next;
        } else if next + 1 < grid.len() && is_rule(&grid[next]) && in_block(&grid[next + 1]) {
            bottom = next + 1;
        } else {
            break;
        }
    }
    Some(Block {
        top,
        bottom,
        cursor_row,
        option_col,
    })
}

/// Column where an option's number starts: the cursor's option, or on the
/// unnumbered `Submit` row, the closest numbered option above it.
fn option_col(grid: &[Vec<char>], cursor_row: usize) -> Option<usize> {
    let marker_col = indent(&grid[cursor_row])?;
    let after_marker = indent(&grid[cursor_row][marker_col + 1..])? + marker_col + 1;
    if !is_submit_row(&row_text(&grid[cursor_row][after_marker..])) {
        return Some(after_marker);
    }
    grid[..cursor_row]
        .iter()
        .rev()
        .take_while(|row| indent(row).is_some())
        .find_map(|row| indent(row).filter(|&at| row[at].is_ascii_digit()))
}

fn is_submit_row(text: &str) -> bool {
    SUBMIT_ROWS.contains(&text)
}

/// The block's options and the cursor's: a numbered row starts an option, the
/// rows under it continue its label when wrapped, else make its detail.
fn options(grid: &[Vec<char>], block: &Block, cols: usize) -> (Vec<MenuOption>, usize) {
    let mut options: Vec<MenuOption> = Vec::new();
    let mut cursor = 0;
    let mut in_detail = false;
    let mut previous_len = 0;
    let mut label_col = block.option_col;
    for (index, row) in grid
        .iter()
        .enumerate()
        .take(block.bottom + 1)
        .skip(block.top)
    {
        if is_rule(row) {
            continue;
        }
        let text = row_text(row);
        if index == block.cursor_row || indent(row) == Some(block.option_col) {
            if index == block.cursor_row {
                cursor = options.len();
            }
            let option = parse_option(&without_number(
                text.trim_start_matches(MARKER).trim_start(),
            ));
            label_col = row.len() - option.label.chars().count();
            options.push(option);
            in_detail = false;
        } else if is_submit_row(&text) {
            options.push(parse_option(&text));
            in_detail = false;
        } else if let Some(option) = options.last_mut() {
            let first_word = text
                .split_whitespace()
                .next()
                .map_or(0, |w| w.chars().count());
            let wrapped = previous_len + 1 + first_word > cols.saturating_sub(2);
            if indent(row).is_some_and(|col| col > label_col) {
                option.label.push(' ');
                option.label.push_str(&text);
            } else if wrapped {
                let continued = if in_detail {
                    &mut option.detail
                } else {
                    &mut option.label
                };
                if previous_len + 1 < cols {
                    continued.push(' ');
                }
                continued.push_str(&text);
            } else {
                if !option.detail.is_empty() {
                    option.detail.push(' ');
                }
                option.detail.push_str(&text);
                in_detail = true;
            }
        }
        previous_len = row.len();
    }
    (options, cursor)
}

/// An option from its label row, a `[ ]` / `[✔]` checkbox read as its state.
fn parse_option(label: &str) -> MenuOption {
    let (checked, label) = checkbox(label);
    MenuOption {
        label: label.to_owned(),
        detail: String::new(),
        checked,
    }
}

fn checkbox(label: &str) -> (Option<bool>, &str) {
    let Some(rest) = label.strip_prefix('[') else {
        return (None, label);
    };
    let mut chars = rest.chars();
    let mark = chars.next();
    match (mark, chars.as_str().strip_prefix("] ")) {
        (Some(' '), Some(after)) => (Some(false), after),
        (Some(_), Some(after)) => (Some(true), after),
        _ => (None, label),
    }
}

fn tidy(option: &mut MenuOption, home: &Path) {
    option.label = collapse_columns(&option.label);
    if option.detail.is_empty() {
        if let Some((label, detail)) = option.label.split_once(" · ") {
            option.detail = detail.to_owned();
            option.label = label.to_owned();
        }
    }
    option.label = shorten_paths(&option.label, home);
    option.detail = without_key_hints(&option.detail);
    if option.detail == option.label {
        option.detail.clear();
    }
}

/// The rows between the menu's options and the rule above them, top to bottom.
fn prompt_rows(grid: &[Vec<char>], top: usize) -> Vec<&Vec<char>> {
    let mut rows: Vec<&Vec<char>> = grid[top.saturating_sub(PROMPT_ROWS)..top]
        .iter()
        .rev()
        .take_while(|row| !is_rule(row))
        .collect();
    rows.reverse();
    rows
}

/// The question above the options, as paragraphs: wrapped rows joined; tab bars,
/// `Tip:` lines and key hints dropped.
fn prompt(grid: &[Vec<char>], top: usize, cols: usize) -> Vec<String> {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut open = false;
    let mut previous_len = 0;
    for row in prompt_rows(grid, top) {
        let text = row_text(row);
        if text.is_empty() || is_chrome(&text) {
            open = false;
            continue;
        }
        match paragraphs.last_mut() {
            Some(paragraph) if open => {
                if previous_len + 1 < cols {
                    paragraph.push(' ');
                }
                paragraph.push_str(&text);
            }
            _ => paragraphs.push(text),
        }
        open = true;
        previous_len = row.len();
    }
    paragraphs
}

fn is_chrome(text: &str) -> bool {
    is_tab_bar(text) || text.starts_with("Tip:") || without_key_hints(text).is_empty()
}

/// `←  ☒ Color  ☐ Pets  ✔ Submit  →`, or ` ☐ Color` alone over a single question.
fn is_tab_bar(text: &str) -> bool {
    text.starts_with(['←', TAB_UNANSWERED, TAB_ANSWERED])
}

/// The question tabs of the bar above the prompt; none without a bar.
fn question_tabs(grid: &[Vec<char>], top: usize) -> Vec<QuestionTab> {
    let Some(bar) = prompt_rows(grid, top)
        .into_iter()
        .map(|row| row_text(row))
        .find(|text| is_tab_bar(text))
    else {
        return Vec::new();
    };
    bar.trim_start_matches('←')
        .trim_end_matches('→')
        .split("  ")
        .filter_map(|item| {
            let item = item.trim();
            let (answered, header) = match item.strip_prefix(TAB_UNANSWERED) {
                Some(header) => (false, header),
                None => (true, item.strip_prefix(TAB_ANSWERED)?),
            };
            Some(QuestionTab {
                header: header.trim().to_owned(),
                answered,
            })
        })
        .collect()
}

/// `✻ Pondering… (12s · ↓ 1.2k tokens · esc to interrupt)` → `Pondering… 12s`.
fn activity(row: &str) -> Option<String> {
    let mut chars = row.trim().chars();
    if !SPINNER_GLYPHS.contains(chars.next()?) {
        return None;
    }
    let (verb, tail) = chars.as_str().trim_start().split_once('…')?;
    let facts: Vec<&str> = tail
        .trim()
        .strip_prefix('(')?
        .strip_suffix(')')?
        .split(" · ")
        .filter(|fact| !fact.starts_with(['↓', '↑']) && !fact.contains("interrupt"))
        .collect();
    Some(format!("{verb}… {}", facts.join(" · ")))
}

fn indent(row: &[char]) -> Option<usize> {
    row.iter().position(|c| !c.is_whitespace())
}

fn is_rule(row: &[char]) -> bool {
    let drawn = row.iter().filter(|c| !c.is_whitespace()).count();
    drawn >= RULE_MIN
        && row
            .iter()
            .all(|c| c.is_whitespace() || matches!(c, '─' | '╌' | '▔' | '━'))
}

fn is_marker(row: &[char]) -> bool {
    indent(row).is_some_and(|at| row[at] == MARKER)
}

fn row_text(row: &[char]) -> String {
    row.iter().collect::<String>().trim().to_owned()
}

/// `1. Yes` → `Yes`; `▸` marks an option without a number.
fn without_number(text: &str) -> String {
    let text = text.trim_start_matches('▸').trim_start();
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    match text[digits..].strip_prefix('.') {
        Some(rest) if digits > 0 => rest.trim_start().to_owned(),
        _ => text.to_owned(),
    }
}

fn without_key_hints(text: &str) -> String {
    text.split(" · ")
        .filter(|part| {
            let lower = part.to_lowercase();
            !KEY_HINTS.iter().any(|hint| lower.contains(hint))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn shorten_paths(text: &str, home: &Path) -> String {
    text.split(' ')
        .map(|word| {
            if word.starts_with('/') || word.starts_with("~/") {
                shortened_path(Path::new(word), home)
            } else {
                word.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Columns of a table-like option (`Opus 5.5      For complex work`) joined by ` — `.
fn collapse_columns(text: &str) -> String {
    text.split("  ")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" — ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERMISSION: &str =
        include_str!("../../tests/fixtures/conversation/screens/permission.txt");
    const QUESTION: &str = include_str!("../../tests/fixtures/conversation/screens/question.txt");
    const QUESTION_DOWN: &str =
        include_str!("../../tests/fixtures/conversation/screens/question_down.txt");
    const MULTI_SECOND: &str =
        include_str!("../../tests/fixtures/conversation/screens/multi_second.txt");
    const MULTI_SECOND_CHECKED: &str =
        include_str!("../../tests/fixtures/conversation/screens/multi_second_checked.txt");
    /// `multi_second_checked` as the first of two questions: its row reads `Next`.
    const MULTI_FIRST_NEXT: &str =
        include_str!("../../tests/fixtures/conversation/screens/multi_first_next.txt");
    const MULTI_SUBMIT: &str =
        include_str!("../../tests/fixtures/conversation/screens/multi_submit.txt");
    const PLAN: &str = include_str!("../../tests/fixtures/conversation/screens/plan.txt");
    const MODEL: &str = include_str!("../../tests/fixtures/conversation/screens/model.txt");
    const WORKING_SCREEN: &str =
        include_str!("../../tests/fixtures/conversation/screens/working.txt");
    const INTERRUPTED: &str =
        include_str!("../../tests/fixtures/conversation/screens/interrupted.txt");

    /// Width of the tmux pane the captures come from.
    const COLS: usize = 46;

    fn read(capture: &str) -> ScreenState {
        let rows: Vec<String> = capture.lines().map(str::to_owned).collect();
        read_screen(&rows, COLS, Path::new("/Users/me"))
    }

    fn menu_of(capture: &str) -> Menu {
        read(capture).menu.expect("a menu")
    }

    fn labels(menu: &Menu) -> Vec<&str> {
        menu.options
            .iter()
            .map(|option| option.label.as_str())
            .collect()
    }

    #[test]
    fn a_permission_reads_its_options_with_wrapped_path_and_inline_detail() {
        let menu = menu_of(PERMISSION);

        assert_eq!(menu.prompt, ["Do you want to proceed?"]);
        assert_eq!(
            labels(&menu),
            [
                "Yes",
                "Yes, and always allow access to …/spike/work from this project",
                "Yes, and switch to auto mode",
                "No",
            ]
        );
        assert_eq!(
            menu.options[2].detail,
            "auto mode handles these prompts for you"
        );
        assert_eq!(menu.cursor, 0);
    }

    #[test]
    fn a_question_reads_its_header_text_and_option_descriptions() {
        let menu = menu_of(QUESTION);

        assert_eq!(menu.prompt, ["Do you prefer red or blue?"]);
        assert_eq!(
            menu.tabs,
            [QuestionTab {
                header: "Color".into(),
                answered: false
            }]
        );
        assert_eq!(
            labels(&menu),
            ["Red", "Blue", "Type something.", "Chat about this"]
        );
        assert_eq!(menu.options[1].detail, "Prefer blue");
    }

    #[test]
    fn the_tab_bar_reads_each_question_answered_or_not_without_submit() {
        let tabs: Vec<(String, bool)> = menu_of(MULTI_SECOND)
            .tabs
            .into_iter()
            .map(|tab| (tab.header, tab.answered))
            .collect();

        assert_eq!(tabs, [("Color".into(), true), ("Pets".into(), false)]);
    }

    #[test]
    fn the_cursor_is_the_marked_option() {
        assert_eq!(menu_of(QUESTION_DOWN).cursor, 1);
    }

    #[test]
    fn a_multi_select_reads_checkboxes_and_keeps_submit() {
        let menu = menu_of(MULTI_SECOND_CHECKED);

        assert_eq!(
            menu.prompt,
            ["Which pets do you have or want? (select all that apply)"]
        );
        let checked: Vec<(&str, Option<bool>)> = menu
            .options
            .iter()
            .map(|option| (option.label.as_str(), option.checked))
            .collect();
        assert_eq!(
            checked,
            [
                ("Cats", Some(false)),
                ("Dogs", Some(true)),
                ("Fish", Some(false)),
                ("Type something", Some(false)),
                ("Submit", None),
                ("Chat about this", None),
            ]
        );
        assert_eq!(menu.cursor, 1);
    }

    #[test]
    fn a_multi_select_followed_by_questions_keeps_next() {
        let menu = menu_of(MULTI_FIRST_NEXT);

        assert_eq!(
            labels(&menu),
            [
                "Cats",
                "Dogs",
                "Fish",
                "Type something",
                "Next",
                "Chat about this"
            ]
        );
    }

    #[test]
    fn the_cursor_on_submit_keeps_the_numbered_options_above() {
        let menu = menu_of(MULTI_SUBMIT);

        assert_eq!(
            labels(&menu),
            [
                "Cats",
                "Dogs",
                "Fish",
                "Type something",
                "Submit",
                "Chat about this"
            ]
        );
        assert_eq!(menu.cursor, 4);
        assert_eq!(menu.options[2].checked, Some(true));
    }

    #[test]
    fn a_plan_approval_drops_the_key_hint_under_an_option() {
        let menu = menu_of(PLAN);

        assert_eq!(
            menu.prompt,
            ["Claude has written up a plan and is ready to execute. Would you like to proceed?"]
        );
        assert_eq!(
            labels(&menu),
            [
                "Yes, and use auto mode",
                "Yes, manually approve edits",
                "Tell Claude what to change",
            ]
        );
        assert_eq!(menu.options[2].detail, "");
    }

    #[test]
    fn the_model_picker_reads_as_a_menu() {
        let menu = menu_of(MODEL);

        assert_eq!(menu.options.len(), 6);
        assert!(menu.options[menu.cursor].label.starts_with("Haiku 5.5"));
    }

    #[test]
    fn the_prompt_input_box_means_no_menu() {
        assert_eq!(read(INTERRUPTED).menu, None);
    }

    #[test]
    fn the_spinner_line_gives_the_activity_while_working() {
        let screen = read(WORKING_SCREEN);

        assert_eq!(screen.activity.as_deref(), Some("Scurrying… 1s · thinking"));
        assert!(screen.working);
    }

    #[test]
    fn an_interrupted_turn_is_not_working() {
        let screen = read(INTERRUPTED);

        assert_eq!(screen.activity, None);
        assert!(!screen.working);
    }

    #[test]
    fn the_menu_key_ignores_the_cursor_and_the_checkboxes() {
        assert_eq!(menu_of(QUESTION).key(), menu_of(QUESTION_DOWN).key());
        assert_eq!(
            menu_of(MULTI_SECOND).key(),
            menu_of(MULTI_SECOND_CHECKED).key()
        );
    }

    #[test]
    fn another_menu_is_not_showing_the_key_seen() {
        let seen = menu_of(QUESTION).key();

        assert!(read(QUESTION_DOWN).showing(&seen).is_some());
        assert!(read(PERMISSION).showing(&seen).is_none());
    }
}
