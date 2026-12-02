//! What the phone offers while Claude waits on a menu (specs/conversation.md §5):
//! buttons when the screen's menu and the transcript's last entry describe the
//! same wait — or, for a question or a plan approval, when the screen alone is
//! unmistakable — and the keys that answer it one checked step at a time.

use std::cmp::Ordering;

use crate::conversation::screen::{Menu, MenuOption, QuestionTab};
use crate::conversation::tier::Tier;
use crate::conversation::transcript::{Entry, Question, ToolStatus, Transcript};

/// The free-text answer of a question, answered in the terminal (§2).
const FREE_TEXT: &str = "Type something";
const CHAT_ABOUT_THIS: &str = "Chat about this";
const BROADER: [&str; 4] = ["always allow", "auto mode", "don't ask", "bypass"];
/// The plan-approval menu's prompt, word for word.
const PLAN_APPROVAL: &str =
    "Claude has written up a plan and is ready to execute. Would you like to proceed?";
/// The plan-approval menu's feedback option, as its placeholder shows it.
const PLAN_FEEDBACK: &str = "Tell Claude what to change";
/// The options of a multi-question menu's *Review your answers* tab.
const REVIEW_OPTIONS: [&str; 2] = ["Submit answers", "Cancel"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    /// The pending tool call at `entry` asks for permission.
    Permission { entry: usize },
    /// Question `question` of the pending Questions entry at `entry`; with no
    /// `entry`, the screen alone shows a question, `question` its tab.
    Question {
        entry: Option<usize>,
        question: usize,
    },
    /// The pending Plan entry at `entry`; with no `entry`, the screen alone shows
    /// a plan approval.
    Plan { entry: Option<usize> },
    /// The *Review your answers* tab closing a multi-question menu.
    Review,
    /// A wait helm does not answer — a menu without transcript counterpart, a
    /// mismatch, a lowered tier: no button, *Answer in terminal ›*.
    InTerminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionStyle {
    Primary,
    Broader,
    Danger,
    Minor,
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptOption {
    /// Its index in the menu, what an answer targets.
    pub index: usize,
    pub label: String,
    pub detail: String,
    pub style: OptionStyle,
    pub checked: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    /// [`Menu::key`] of the menu it answers.
    pub menu: String,
    pub kind: PromptKind,
    pub options: Vec<PromptOption>,
    /// Label of the button answering `Esc`; `None` when a `No…` option declines.
    pub decline: Option<&'static str>,
    /// Plan mode's draft, for a plan approval the transcript has no Plan entry for.
    pub drafted_plan: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keystroke {
    Up,
    Down,
    Enter,
    Space,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// One row toward the target; the answer goes on once the cursor sits on `cursor`.
    Move { keystroke: Keystroke, cursor: usize },
    /// The cursor is on the target: the last key, `Space` toggling a checkbox.
    Select(Keystroke),
}

/// The prompt for `menu`, shown while Claude waits with `transcript` read so far.
pub fn prompt(transcript: &Transcript, menu: &Menu, tier: Tier) -> Prompt {
    let kind = match tier {
        Tier::Chat => answerable_kind(transcript.entries(), menu).unwrap_or(PromptKind::InTerminal),
        Tier::MenusInTerminal | Tier::TerminalOnly(_) => PromptKind::InTerminal,
    };
    let options = match kind {
        PromptKind::InTerminal => Vec::new(),
        _ => offered_options(menu),
    };
    let drafted_plan = match kind {
        PromptKind::Plan { entry: None } => transcript.drafted_plan().map(str::to_owned),
        _ => None,
    };
    Prompt {
        menu: menu.key(),
        kind,
        decline: decline(kind, &options),
        options,
        drafted_plan,
    }
}

/// The next key answering `target` in `menu` as the screen shows it now; `None`
/// for an option the menu does not have.
pub fn next_step(menu: &Menu, target: usize) -> Option<Step> {
    let option = menu.options.get(target)?;
    let step = match target.cmp(&menu.cursor) {
        Ordering::Less => Step::Move {
            keystroke: Keystroke::Up,
            cursor: menu.cursor - 1,
        },
        Ordering::Greater => Step::Move {
            keystroke: Keystroke::Down,
            cursor: menu.cursor + 1,
        },
        Ordering::Equal if option.checked.is_some() => Step::Select(Keystroke::Space),
        Ordering::Equal => Step::Select(Keystroke::Enter),
    };
    Some(step)
}

/// The table of §5: a pending last entry must agree with the menu; with none, the
/// screen alone may show a question or a plan approval.
fn answerable_kind(entries: &[Entry], menu: &Menu) -> Option<PromptKind> {
    let pending = entries
        .len()
        .checked_sub(1)
        .filter(|&last| entries[last].status() == Some(ToolStatus::Pending));
    match pending {
        Some(entry) => agreed_kind(entries, entry, menu),
        None => screen_kind(menu),
    }
}

/// The pending entry at `entry` and the menu describe the same wait.
fn agreed_kind(entries: &[Entry], entry: usize, menu: &Menu) -> Option<PromptKind> {
    match &entries[entry] {
        Entry::Tool(_) => {
            let first = menu.options.first()?;
            begins_with(&first.label, "Yes").then_some(PromptKind::Permission { entry })
        }
        Entry::Questions { questions, .. } => shown_question(questions, menu)
            .map(|question| PromptKind::Question {
                entry: Some(entry),
                question,
            })
            .or_else(|| is_review(menu).then_some(PromptKind::Review)),
        Entry::Plan { .. } => has_yes(menu).then_some(PromptKind::Plan { entry: Some(entry) }),
        _ => None,
    }
}

/// Claude Code may draw a question or a plan approval before writing its call to
/// the transcript: either reads from the screen alone when its shape is unmistakable.
fn screen_kind(menu: &Menu) -> Option<PromptKind> {
    if is_question_menu(menu) {
        Some(PromptKind::Question {
            entry: None,
            question: shown_tab(&menu.tabs),
        })
    } else if is_plan_approval(menu) {
        Some(PromptKind::Plan { entry: None })
    } else if is_review(menu) {
        Some(PromptKind::Review)
    } else {
        None
    }
}

/// A free-text option, under `Chat about this` or a tab bar: an `AskUserQuestion`
/// question, not its *Review your answers* tab.
fn is_question_menu(menu: &Menu) -> bool {
    let has_free_text = menu
        .options
        .iter()
        .any(|option| option.label.starts_with(FREE_TEXT));
    let has_chat = menu
        .options
        .iter()
        .any(|option| option.label == CHAT_ABOUT_THIS);
    has_free_text && (has_chat || !menu.tabs.is_empty())
}

/// Its options alone under a tab bar: the review quotes the questions it closes.
fn is_review(menu: &Menu) -> bool {
    !menu.tabs.is_empty()
        && menu
            .options
            .iter()
            .map(|option| option.label.as_str())
            .eq(REVIEW_OPTIONS)
}

fn is_plan_approval(menu: &Menu) -> bool {
    compact(&menu.prompt.concat()) == compact(PLAN_APPROVAL)
        && has_yes(menu)
        && menu
            .options
            .iter()
            .any(|option| option.label == PLAN_FEEDBACK)
}

/// The tab of the question shown: the bar marks it by colour only, so the first
/// unanswered one — Claude Code moves on after each answer — else the last.
fn shown_tab(tabs: &[QuestionTab]) -> usize {
    tabs.iter()
        .position(|tab| !tab.answered)
        .unwrap_or(tabs.len().saturating_sub(1))
}

fn has_yes(menu: &Menu) -> bool {
    menu.options
        .iter()
        .any(|option| begins_with(&option.label, "Yes"))
}

/// The question whose text the menu's prompt shows, with all its options listed.
fn shown_question(questions: &[Question], menu: &Menu) -> Option<usize> {
    let prompt = compact(&menu.prompt.concat());
    let labels: Vec<String> = menu
        .options
        .iter()
        .map(|option| compact(&option.label))
        .collect();
    questions.iter().position(|question| {
        prompt.contains(&compact(&question.text))
            && question
                .options
                .iter()
                .all(|label| labels.contains(&compact(label)))
    })
}

/// Whitespace dropped: the screen wraps text where the transcript does not.
fn compact(text: &str) -> String {
    text.split_whitespace().collect()
}

fn offered_options(menu: &Menu) -> Vec<PromptOption> {
    menu.options
        .iter()
        .enumerate()
        .filter(|(_, option)| !option.label.starts_with(FREE_TEXT))
        .map(|(index, option)| prompt_option(index, option))
        .collect()
}

fn prompt_option(index: usize, option: &MenuOption) -> PromptOption {
    PromptOption {
        index,
        label: option.label.clone(),
        detail: option.detail.clone(),
        style: style(&option.label),
        checked: option.checked,
    }
}

fn style(label: &str) -> OptionStyle {
    let lower = label.to_lowercase();
    if label == "Yes" || label == REVIEW_OPTIONS[0] {
        OptionStyle::Primary
    } else if begins_with(label, "No") {
        OptionStyle::Danger
    } else if label == CHAT_ABOUT_THIS {
        OptionStyle::Minor
    } else if BROADER.iter().any(|words| lower.contains(words)) {
        OptionStyle::Broader
    } else {
        OptionStyle::Plain
    }
}

/// A question is skipped with `Esc` even when `No` is one of its answers.
fn decline(kind: PromptKind, options: &[PromptOption]) -> Option<&'static str> {
    match kind {
        PromptKind::InTerminal | PromptKind::Review => None,
        PromptKind::Question { .. } => Some("Skip"),
        _ if options
            .iter()
            .any(|option| option.style == OptionStyle::Danger) =>
        {
            None
        }
        PromptKind::Plan { .. } => Some("Reject"),
        PromptKind::Permission { .. } => Some("Decline"),
    }
}

/// `label` starts with the whole word `word`: `No, and…` does, `None` does not.
fn begins_with(label: &str, word: &str) -> bool {
    label.split(|c: char| !c.is_alphanumeric()).next() == Some(word)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::conversation::screen::read_screen;
    use crate::conversation::tier::Unavailable;
    use crate::conversation::transcript::Transcript;

    const FINISHED: &str = include_str!("../../tests/fixtures/conversation/finished.jsonl");
    const MULTI_SKIPPED: &str =
        include_str!("../../tests/fixtures/conversation/multi_skipped.jsonl");
    const PLAN_APPROVED: &str =
        include_str!("../../tests/fixtures/conversation/plan_approved.jsonl");

    const PERMISSION: &str =
        include_str!("../../tests/fixtures/conversation/screens/permission.txt");
    const QUESTION: &str = include_str!("../../tests/fixtures/conversation/screens/question.txt");
    const QUESTION_DOWN: &str =
        include_str!("../../tests/fixtures/conversation/screens/question_down.txt");
    const MULTI_SECOND: &str =
        include_str!("../../tests/fixtures/conversation/screens/multi_second.txt");
    const MULTI_SECOND_CHECKED: &str =
        include_str!("../../tests/fixtures/conversation/screens/multi_second_checked.txt");
    const MULTI_REVIEW: &str =
        include_str!("../../tests/fixtures/conversation/screens/multi_review.txt");
    const PLAN: &str = include_str!("../../tests/fixtures/conversation/screens/plan.txt");
    const MODEL: &str = include_str!("../../tests/fixtures/conversation/screens/model.txt");

    /// `finished.jsonl` cut right after the `Bash` call, after the question, then
    /// at the user's message asking for a question, for a plan, and once the plan
    /// file is written, before `ExitPlanMode`.
    const BASH_PENDING: usize = 9;
    const QUESTION_PENDING: usize = 14;
    const QUESTION_ASKED: usize = 13;
    const PLAN_ASKED: usize = 17;
    const PLAN_DRAFTED: usize = 21;
    /// `multi_skipped.jsonl` and `plan_approved.jsonl` cut before their result,
    /// then at the user's message.
    const CALL_PENDING: usize = 2;
    const CALL_ASKED: usize = 1;

    fn transcript(fixture: &str, lines: usize) -> Transcript {
        let mut read = Transcript::new("/Users/me/dev/demo".into(), "/Users/me".into());
        for line in fixture.lines().take(lines) {
            read.ingest(line);
        }
        read
    }

    fn menu(capture: &str) -> Menu {
        let rows: Vec<String> = capture.lines().map(str::to_owned).collect();
        read_screen(&rows, 46, Path::new("/Users/me"))
            .menu
            .expect("a menu")
    }

    fn prompt_in_chat(fixture: &str, lines: usize, capture: &str) -> Prompt {
        prompt(&transcript(fixture, lines), &menu(capture), Tier::Chat)
    }

    fn styles(prompt: &Prompt) -> Vec<(&str, OptionStyle)> {
        prompt
            .options
            .iter()
            .map(|option| (option.label.as_str(), option.style))
            .collect()
    }

    #[test]
    fn a_pending_tool_and_a_yes_menu_make_a_permission() {
        let prompt = prompt_in_chat(FINISHED, BASH_PENDING, PERMISSION);

        assert_eq!(prompt.kind, PromptKind::Permission { entry: 1 });
        assert_eq!(prompt.menu, menu(PERMISSION).key());
    }

    #[test]
    fn permission_options_are_styled_and_no_declines() {
        let prompt = prompt_in_chat(FINISHED, BASH_PENDING, PERMISSION);

        assert_eq!(
            styles(&prompt),
            [
                ("Yes", OptionStyle::Primary),
                (
                    "Yes, and always allow access to …/spike/work from this project",
                    OptionStyle::Broader
                ),
                ("Yes, and switch to auto mode", OptionStyle::Broader),
                ("No", OptionStyle::Danger),
            ]
        );
        assert_eq!(prompt.decline, None);
    }

    #[test]
    fn a_pending_tool_under_a_question_menu_is_answered_in_terminal() {
        let prompt = prompt_in_chat(FINISHED, BASH_PENDING, QUESTION);

        assert_eq!(prompt.kind, PromptKind::InTerminal);
        assert!(prompt.options.is_empty());
    }

    #[test]
    fn a_shown_question_hides_free_text_and_is_skipped() {
        let prompt = prompt_in_chat(FINISHED, QUESTION_PENDING, QUESTION);

        assert!(matches!(
            prompt.kind,
            PromptKind::Question {
                entry: Some(_),
                question: 0
            }
        ));
        assert_eq!(
            styles(&prompt),
            [
                ("Red", OptionStyle::Plain),
                ("Blue", OptionStyle::Plain),
                ("Chat about this", OptionStyle::Minor),
            ]
        );
        assert_eq!(prompt.decline, Some("Skip"));
    }

    #[test]
    fn the_second_question_of_several_is_the_one_shown() {
        let prompt = prompt_in_chat(MULTI_SKIPPED, CALL_PENDING, MULTI_SECOND_CHECKED);

        assert_eq!(
            prompt.kind,
            PromptKind::Question {
                entry: Some(1),
                question: 1
            }
        );
    }

    #[test]
    fn the_review_tab_quoting_the_questions_submits_from_the_chat() {
        let prompt = prompt_in_chat(MULTI_SKIPPED, CALL_PENDING, MULTI_REVIEW);

        assert_eq!(prompt.kind, PromptKind::Review);
        assert_eq!(
            styles(&prompt),
            [
                ("Submit answers", OptionStyle::Primary),
                ("Cancel", OptionStyle::Plain)
            ]
        );
        assert_eq!(prompt.decline, None);
    }

    #[test]
    fn a_question_whose_text_the_menu_does_not_show_is_answered_in_terminal() {
        let prompt = prompt_in_chat(MULTI_SKIPPED, CALL_PENDING, QUESTION);

        assert_eq!(prompt.kind, PromptKind::InTerminal);
    }

    #[test]
    fn a_question_missing_one_of_its_options_is_answered_in_terminal() {
        let other_options = QUESTION.replace("2. Blue", "2. Green");

        let prompt = prompt_in_chat(FINISHED, QUESTION_PENDING, &other_options);

        assert_eq!(prompt.kind, PromptKind::InTerminal);
    }

    #[test]
    fn a_pending_plan_and_a_yes_option_make_a_plan_rejected_by_escape() {
        let prompt = prompt_in_chat(PLAN_APPROVED, CALL_PENDING, PLAN);

        assert_eq!(prompt.kind, PromptKind::Plan { entry: Some(1) });
        assert_eq!(prompt.decline, Some("Reject"));
        assert_eq!(prompt.drafted_plan, None);
    }

    #[test]
    fn a_pending_plan_under_a_menu_without_yes_is_answered_in_terminal() {
        let prompt = prompt_in_chat(PLAN_APPROVED, CALL_PENDING, QUESTION);

        assert_eq!(prompt.kind, PromptKind::InTerminal);
    }

    #[test]
    fn a_menu_without_pending_entry_is_answered_in_terminal() {
        let whole = FINISHED.lines().count();

        let prompt = prompt_in_chat(FINISHED, whole, MODEL);

        assert_eq!(prompt.kind, PromptKind::InTerminal);
        assert_eq!(prompt.decline, None);
    }

    #[test]
    fn a_question_on_screen_before_its_call_is_written_reads_from_the_screen() {
        let prompt = prompt_in_chat(FINISHED, QUESTION_ASKED, QUESTION);

        assert_eq!(
            prompt.kind,
            PromptKind::Question {
                entry: None,
                question: 0
            }
        );
        assert_eq!(
            styles(&prompt),
            [
                ("Red", OptionStyle::Plain),
                ("Blue", OptionStyle::Plain),
                ("Chat about this", OptionStyle::Minor),
            ]
        );
        assert_eq!(prompt.decline, Some("Skip"));
    }

    #[test]
    fn a_screen_only_question_is_the_first_unanswered_tab() {
        let prompt = prompt_in_chat(MULTI_SKIPPED, CALL_ASKED, MULTI_SECOND);

        assert_eq!(
            prompt.kind,
            PromptKind::Question {
                entry: None,
                question: 1
            }
        );
    }

    #[test]
    fn a_screen_only_review_tab_submits_from_the_chat() {
        let prompt = prompt_in_chat(MULTI_SKIPPED, CALL_ASKED, MULTI_REVIEW);

        assert_eq!(prompt.kind, PromptKind::Review);
    }

    #[test]
    fn a_plan_approval_before_its_call_is_written_carries_the_drafted_plan() {
        let prompt = prompt_in_chat(FINISHED, PLAN_DRAFTED, PLAN);

        assert_eq!(prompt.kind, PromptKind::Plan { entry: None });
        assert!(prompt
            .drafted_plan
            .is_some_and(|plan| plan.starts_with("# Create hello.txt")));
    }

    #[test]
    fn a_plan_approval_without_any_draft_carries_no_plan() {
        let prompt = prompt_in_chat(FINISHED, PLAN_ASKED, PLAN);

        assert_eq!(prompt.kind, PromptKind::Plan { entry: None });
        assert_eq!(prompt.drafted_plan, None);
    }

    #[test]
    fn a_permission_menu_without_pending_call_is_answered_in_terminal() {
        let prompt = prompt_in_chat(FINISHED, QUESTION_ASKED, PERMISSION);

        assert_eq!(prompt.kind, PromptKind::InTerminal);
    }

    #[test]
    fn menus_in_terminal_turns_an_agreed_permission_into_terminal() {
        let transcript = transcript(FINISHED, BASH_PENDING);

        let prompt = prompt(&transcript, &menu(PERMISSION), Tier::MenusInTerminal);

        assert_eq!(prompt.kind, PromptKind::InTerminal);
    }

    #[test]
    fn terminal_only_offers_no_button() {
        let transcript = transcript(FINISHED, BASH_PENDING);
        let tier = Tier::TerminalOnly(Unavailable::UnknownFormat);

        assert!(prompt(&transcript, &menu(PERMISSION), tier)
            .options
            .is_empty());
    }

    #[test]
    fn a_target_below_the_cursor_moves_down_one_row() {
        assert_eq!(
            next_step(&menu(QUESTION), 1),
            Some(Step::Move {
                keystroke: Keystroke::Down,
                cursor: 1
            })
        );
    }

    #[test]
    fn a_target_above_the_cursor_moves_up_one_row() {
        assert_eq!(
            next_step(&menu(QUESTION_DOWN), 0),
            Some(Step::Move {
                keystroke: Keystroke::Up,
                cursor: 0
            })
        );
    }

    #[test]
    fn the_cursor_on_the_target_presses_enter() {
        assert_eq!(
            next_step(&menu(QUESTION_DOWN), 1),
            Some(Step::Select(Keystroke::Enter))
        );
    }

    #[test]
    fn the_cursor_on_a_checkbox_target_presses_space() {
        assert_eq!(
            next_step(&menu(MULTI_SECOND_CHECKED), 1),
            Some(Step::Select(Keystroke::Space))
        );
    }

    #[test]
    fn a_target_the_menu_does_not_have_has_no_step() {
        assert_eq!(next_step(&menu(QUESTION), 9), None);
    }
}
