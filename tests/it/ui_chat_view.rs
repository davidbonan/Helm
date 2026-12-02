use std::path::PathBuf;

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

use serde_json::json;

use helm::agent_watch::claude_status::ClaudeStatus;
use helm::conversation::commands::SlashCommand;
use helm::conversation::entry::{Entry, Question, Subject, ToolCall, ToolStatus};
use helm::conversation::wait::{Button, Wait};
use helm::terminal::links::LinkAction;
use helm::theme::Palette;
use helm::ui::chat_view::{chat_view, ChatAnswer, ChatFeed, ChatState};

fn tool(name: &str, subject: &str, detail: Option<&str>) -> Entry {
    Entry::Tool(ToolCall {
        name: name.to_owned(),
        subject: Some(Subject::Prose(subject.to_owned())),
        detail: detail.map(str::to_owned),
        status: ToolStatus::Done,
        image: None,
    })
}

fn feed(entries: Vec<Entry>) -> ChatState {
    let mut state = ChatState::default();
    state.replace_feed(ChatFeed {
        session_id: "s".to_owned(),
        revision: 1,
        entries,
        working: false,
        wait: None,
        terminal_dialog: false,
        commands: Vec::new(),
        cwd: PathBuf::from("/tmp"),
    });
    state.claude_running = true;
    state
}

fn harness(state: ChatState) -> Harness<'static, ChatState> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(700.0, 900.0))
        .build_ui_state(
            |ui, state: &mut ChatState| {
                chat_view(ui, &Palette::dark(), state, true);
            },
            state,
        );
    harness.run();
    harness
}

/// A turn of five calls between two messages.
fn five_calls() -> ChatState {
    feed(vec![
        Entry::User {
            text: "Fix the build".to_owned(),
            images: Vec::new(),
        },
        tool("Read", "first.rs", None),
        tool("Read", "second.rs", None),
        tool("Grep", "fn main", None),
        tool("Edit", "fourth.rs", None),
        tool("Bash", "Run the tests", Some("cargo test")),
        Entry::Assistant("The build is **green**.".to_owned()),
    ])
}

#[test]
fn a_run_of_calls_shows_its_last_three_and_unfolds_the_rest() {
    let mut harness = harness(five_calls());

    assert!(harness.query_by_label("first.rs").is_none());
    assert!(harness.query_by_label("Run the tests").is_some());

    harness.get_by_label("2 more actions ›").click();
    harness.run();

    assert!(harness.query_by_label("first.rs").is_some());
    assert!(harness.query_by_label("2 more actions ›").is_none());
}

#[test]
fn a_click_on_a_call_shows_its_command() {
    let mut harness = harness(five_calls());
    assert!(harness.query_by_label("cargo test").is_none());

    harness.get_by_label("Run the tests").click();
    harness.run();

    assert!(harness.query_by_label("cargo test").is_some());
}

#[test]
fn a_questions_card_marks_a_free_answer_and_its_outcome() {
    let harness = harness(feed(vec![Entry::Questions {
        questions: vec![Question {
            header: "Color".to_owned(),
            text: "Which color?".to_owned(),
            options: vec!["Red".to_owned(), "Blue".to_owned()],
            multi_select: false,
            answer: Some("Teal".to_owned()),
        }],
        status: ToolStatus::Done,
    }]));

    assert!(harness.query_by_label("Teal").is_some());
    assert!(harness.query_by_label("Answered").is_some());
}

#[test]
fn a_session_without_messages_says_so() {
    let harness = harness(feed(Vec::new()));
    assert!(harness.query_by_label("No messages yet").is_some());
}

/// A chat and what it reported last.
struct Answered {
    chat: ChatState,
    answer: Option<ChatAnswer>,
    to_terminal: bool,
}

fn waiting(
    tool_name: &str,
    tool_input: serde_json::Value,
    call: Option<ToolCall>,
) -> Harness<'static, Answered> {
    let mut chat = ChatState::default();
    chat.replace_feed(ChatFeed {
        session_id: "s".to_owned(),
        revision: 1,
        entries: Vec::new(),
        working: true,
        wait: Some((
            Wait {
                request: 7,
                tool_name: tool_name.to_owned(),
                tool_input,
                suggestions: Vec::new(),
                tool_use_id: None,
            },
            call,
        )),
        terminal_dialog: false,
        commands: Vec::new(),
        cwd: PathBuf::from("/tmp"),
    });
    let mut harness = Harness::builder()
        .with_size(egui::vec2(700.0, 900.0))
        .build_ui_state(
            |ui, state: &mut Answered| {
                let output = chat_view(ui, &Palette::dark(), &mut state.chat, true);
                state.answer = output.answer.or(state.answer.take());
                state.to_terminal |= output.to_terminal;
            },
            Answered {
                chat,
                answer: None,
                to_terminal: false,
            },
        );
    harness.run();
    harness
}

fn bash_call() -> ToolCall {
    ToolCall {
        name: "Bash".to_owned(),
        subject: Some(Subject::Prose("List the files".to_owned())),
        detail: Some("ls -la".to_owned()),
        status: ToolStatus::Pending,
        image: None,
    }
}

#[test]
fn a_permission_is_answered_by_its_button() {
    let mut harness = waiting("Bash", json!({"command": "ls -la"}), Some(bash_call()));
    assert!(harness.query_by_label("Allow Bash?").is_some());
    assert!(harness.query_by_label("ls -la").is_some());

    harness.get_by_label("Deny").click();
    harness.run();

    let answer = harness.state().answer.clone().expect("answered");
    assert_eq!((answer.request, answer.button), (7, Button::Deny));
}

#[test]
fn deny_with_a_note_sends_the_typed_note() {
    let mut harness = waiting("Bash", json!({"command": "ls -la"}), Some(bash_call()));
    harness.get_by_label("Deny with a note…").click();
    harness.run();
    harness.event(egui::Event::Text("use git ls-files".to_owned()));
    harness.run();

    harness.get_by_label("Send").click();
    harness.run();

    let answer = harness.state().answer.clone().expect("answered");
    assert_eq!(answer.button, Button::DenyWithNote);
    assert_eq!(answer.message.as_deref(), Some("use git ls-files"));
}

#[test]
fn questions_are_submitted_with_the_picks() {
    let mut harness = waiting(
        "AskUserQuestion",
        json!({"questions": [
            {"question": "Which color?", "header": "Color", "multiSelect": false,
             "options": [{"label": "Red"}, {"label": "Blue", "description": "Like the sea"}]},
            {"question": "Which pets?", "header": "Pets", "multiSelect": true,
             "options": [{"label": "Cat"}, {"label": "Dog"}]}
        ]}),
        None,
    );
    assert!(harness.query_by_label("Like the sea").is_some());
    harness.get_by_label("Blue").click();
    harness.run();
    harness.get_by_label("Cat").click();
    harness.run();
    harness.get_by_label("Dog").click();
    harness.run();

    harness.get_by_label("Submit").click();
    harness.run();

    let answer = harness.state().answer.clone().expect("answered");
    assert_eq!(answer.button, Button::Submit);
    assert_eq!(
        answer.answers.map(serde_json::Value::Object),
        Some(json!({"Which color?": "Blue", "Which pets?": ["Cat", "Dog"]}))
    );
}

#[test]
fn answer_in_terminal_asks_for_the_terminal() {
    let mut harness = waiting("ExitPlanMode", json!({"plan": "## Steps"}), None);
    assert!(harness.query_by_label("Claude has a plan").is_some());

    harness.get_by_label("Answer in terminal ›").click();
    harness.run();

    assert!(harness.state().to_terminal);
}

#[test]
fn a_refused_answer_says_why() {
    let mut harness = waiting("Bash", json!({"command": "ls"}), None);
    harness
        .state_mut()
        .chat
        .refuse("Claude moved on: it was answered in the terminal");
    harness.run();
    assert!(harness
        .query_by_label("Claude moved on: it was answered in the terminal")
        .is_some());
}

/// Frames as the Mac draws them: the 800 ms exit window spans many.
const FRAME: f32 = 1.0 / 60.0;

/// A chat and the messages and stops it asked for.
#[derive(Default)]
struct Composing {
    chat: ChatState,
    sent: Vec<String>,
    stopped: bool,
    next_modes: usize,
    interrupts: usize,
}

fn composing(working: bool) -> Harness<'static, Composing> {
    let mut chat = ChatState::default();
    chat.replace_feed(ChatFeed {
        session_id: "s".to_owned(),
        revision: 1,
        entries: Vec::new(),
        working,
        wait: None,
        terminal_dialog: false,
        commands: ["compact", "review-pr"]
            .into_iter()
            .map(|name| SlashCommand {
                name: name.to_owned(),
                description: format!("{name} described"),
            })
            .collect(),
        cwd: PathBuf::from("/tmp"),
    });
    chat.claude_running = true;
    let mut harness = Harness::builder()
        .with_size(egui::vec2(700.0, 600.0))
        .with_step_dt(FRAME)
        .build_ui_state(
            |ui, state: &mut Composing| {
                let output = chat_view(ui, &Palette::dark(), &mut state.chat, true);
                state.sent.extend(output.send);
                state.stopped |= output.stop;
                state.next_modes += usize::from(output.next_mode);
                state.interrupts += usize::from(output.interrupt);
            },
            Composing {
                chat,
                ..Composing::default()
            },
        );
    harness.run();
    harness
}

#[test]
fn enter_sends_the_draft_and_empties_it() {
    let mut harness = composing(false);
    harness.event(egui::Event::Text("Fix the build".to_owned()));
    harness.run();

    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["Fix the build"]);
    assert!(harness.query_by_label("Fix the build").is_none());
}

#[test]
fn without_claude_in_the_pane_the_chat_types_nothing() {
    let mut harness = composing(false);
    harness.state_mut().chat.claude_running = false;
    harness.run();
    harness.event(egui::Event::Text("rm -rf target".to_owned()));
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert!(harness.state().sent.is_empty());
    assert!(harness.query_by_label("Message Claude…").is_none());
    assert!(harness
        .query_by_label("Claude Code is not running in this pane")
        .is_some());
}

#[test]
fn a_slash_word_offers_its_commands_and_tab_fills_the_first() {
    let mut harness = composing(false);
    harness.event(egui::Event::Text("/pr".to_owned()));
    harness.run();
    assert!(harness.query_by_label("/review-pr").is_some());
    assert!(harness.query_by_label("review-pr described").is_some());
    assert!(harness.query_by_label("/compact").is_none());

    harness.key_press(egui::Key::Tab);
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["/review-pr"]);
}

#[test]
fn stop_shows_only_while_claude_works() {
    assert!(composing(false).query_by_label("Stop (Esc)").is_none());

    let mut harness = composing(true);
    harness.get_by_label("Stop (Esc)").click();
    harness.run();

    assert!(harness.state().stopped);
}

const EXIT_HINT: &str = "Press Ctrl+C again to exit";

fn press_ctrl_c(harness: &mut Harness<'static, Composing>) {
    harness.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::C);
    harness.run();
}

#[test]
fn ctrl_c_at_rest_is_typed_and_hints_that_a_second_one_exits() {
    let mut harness = composing(false);
    press_ctrl_c(&mut harness);
    assert_eq!(harness.state().interrupts, 1);
    assert!(harness.query_by_label(EXIT_HINT).is_some());

    press_ctrl_c(&mut harness);
    assert_eq!(harness.state().interrupts, 2);
    assert!(harness.query_by_label(EXIT_HINT).is_none());
}

#[test]
fn the_exit_hint_goes_once_claude_code_stops_waiting_for_the_second_ctrl_c() {
    let mut harness = composing(false);
    press_ctrl_c(&mut harness);

    harness.run_steps((1.0 / FRAME) as usize);

    assert!(harness.query_by_label(EXIT_HINT).is_none());
}

#[test]
fn ctrl_c_while_claude_works_interrupts_without_the_exit_hint() {
    let mut harness = composing(true);
    press_ctrl_c(&mut harness);

    assert_eq!(harness.state().interrupts, 1);
    assert!(harness.query_by_label(EXIT_HINT).is_none());
}

/// A chat in `cwd` and the link it asked to open.
struct Linking {
    chat: ChatState,
    opened: Option<LinkAction>,
}

fn linking(cwd: &std::path::Path, entries: Vec<Entry>) -> Harness<'static, Linking> {
    let mut chat = feed(entries);
    if let Some(feed) = chat.feed.as_mut() {
        feed.cwd = cwd.to_owned();
    }
    let mut harness = Harness::builder()
        .with_size(egui::vec2(700.0, 600.0))
        .build_ui_state(
            |ui, state: &mut Linking| {
                let output = chat_view(ui, &Palette::dark(), &mut state.chat, true);
                state.opened = output.open.or(state.opened.take());
            },
            Linking { chat, opened: None },
        );
    harness.run();
    harness
}

#[test]
fn a_path_claude_names_opens_at_its_line() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").unwrap();
    let mut harness = linking(
        dir.path(),
        vec![Entry::Assistant(
            "The fix is in `src/main.rs:1`.".to_owned(),
        )],
    );

    harness
        .get_by_label(&format!(
            "file://{}:1",
            dir.path().join("src/main.rs").display()
        ))
        .click();
    harness.run();

    assert_eq!(
        harness.state().opened,
        Some(LinkAction::File {
            path: dir.path().join("src/main.rs"),
            line: Some(1),
            column: None,
        })
    );
}

#[test]
fn a_url_claude_names_opens_as_a_url() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = linking(
        dir.path(),
        vec![Entry::Assistant(
            "See https://example.com/docs for more.".to_owned(),
        )],
    );

    harness.get_by_label("https://example.com/docs").click();
    harness.run();

    assert_eq!(
        harness.state().opened,
        Some(LinkAction::Url("https://example.com/docs".to_owned()))
    );
}

#[test]
fn a_file_a_call_works_on_opens_from_its_row() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.md"), "# Notes\n").unwrap();
    let mut harness = linking(
        dir.path(),
        vec![Entry::Tool(ToolCall {
            name: "Read".to_owned(),
            subject: Some(Subject::File {
                path: dir.path().join("notes.md"),
                shown: "notes.md".to_owned(),
            }),
            detail: None,
            status: ToolStatus::Done,
            image: None,
        })],
    );

    harness.get_by_label("notes.md").click();
    harness.run();

    assert!(matches!(
        harness.state().opened,
        Some(LinkAction::File { ref path, .. }) if path == &dir.path().join("notes.md")
    ));
}

#[test]
fn the_status_bar_shows_the_session_and_its_mode_moves_on_when_clicked() {
    let mut harness = composing(false);
    harness.state_mut().chat.status = Some(ClaudeStatus {
        model: Some("claude-opus-5-5".to_owned()),
        effort: Some("high".to_owned()),
        context: Some(226_000),
        compact_window: Some(450_000),
        permission_mode: Some("auto".to_owned()),
        account: Some("PERSO".to_owned()),
    });
    harness.run();

    for label in ["Opus 5.5", "· high", "50%", "226k / 450k", "PERSO"] {
        assert!(harness.query_by_label(label).is_some(), "{label} shown");
    }
    harness.get_by_label("auto").click();
    harness.run();

    assert_eq!(harness.state().next_modes, 1);
}
