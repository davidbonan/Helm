use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

use serde_json::json;

use helm::agent_watch::claude_status::SessionStatus;
use helm::agent_watch::usage_limit::{LimitWindow, UsageLimit};
use helm::conversation::agent::Agent;
use helm::conversation::background::{BackgroundWork, FinishedTask, LiveTask, ScheduledPrompt};
use helm::conversation::capabilities::Capabilities;
use helm::conversation::commands::SlashCommand;
use helm::conversation::entry::{
    BackgroundRun, Entry, LineCount, Question, Subagent, Subject, TaskEnd, ToolCall, ToolStatus,
};
use helm::conversation::message::Message;
use helm::conversation::resume::PastSession;
use helm::conversation::wait::{Asker, Button, Wait};
use helm::files::search::runner::Ranked;
use helm::files::search::{SearchHit, SearchQuery};
use helm::host::switches::Position;
use helm::terminal::links::LinkAction;
use helm::theme::Palette;
use helm::ui::chat_view::{chat_view, ChatAnswer, ChatFeed, ChatState};
use helm::ui::host_switch::{HostChoice, HostSwitch};
use helm::ui::terminal_view::{GRIP_TOP, PANE_CONTROL_HEIGHT};

fn tool(name: &str, subject: &str, detail: Option<&str>) -> Entry {
    Entry::Tool(ToolCall {
        name: name.to_owned(),
        subject: Some(Subject::Prose(subject.to_owned())),
        detail: detail.map(str::to_owned),
        status: ToolStatus::Done,
        lines: None,
        image: None,
        subagent: None,
        background: None,
    })
}

fn feed(entries: Vec<Entry>) -> ChatState {
    let mut state = ChatState::default();
    state.replace_feed(ChatFeed {
        agent: Agent::Claude,
        capabilities: Capabilities::CLAUDE_CODE,
        session_id: "s".to_owned(),
        revision: 1,
        entries,
        working: false,
        compacting: false,
        wait: None,
        terminal_dialog: false,
        commands: Vec::new(),
        cwd: PathBuf::from("/tmp"),
        config: PathBuf::from("/tmp/.claude"),
        suggestion: None,
        reconnecting: false,
        queued: Vec::new(),
    });
    state.agent_running = true;
    state
}

fn harness(state: ChatState) -> Harness<'static, ChatState> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(PANE_WIDTH, 900.0))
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

fn file_call(name: &str, file: &str) -> ToolCall {
    ToolCall {
        name: name.to_owned(),
        subject: Some(Subject::File {
            path: PathBuf::from("/tmp").join(file),
            shown: file.to_owned(),
        }),
        detail: None,
        status: ToolStatus::Done,
        lines: None,
        image: None,
        subagent: None,
        background: None,
    }
}

#[test]
fn files_read_in_a_row_share_a_row_that_lists_them() {
    let reads = ["a.rs", "b.rs", "c.rs", "d.rs"].map(|file| Entry::Tool(file_call("Read", file)));
    let mut harness = harness(feed(reads.to_vec()));
    assert!(harness.query_by_label("a.rs").is_none());

    harness.get_by_label("4 files").click();
    harness.run();

    for file in ["a.rs", "d.rs"] {
        assert!(harness.query_by_label(file).is_some(), "{file}");
    }
}

#[test]
fn an_edit_shows_the_lines_it_changed() {
    let edit = ToolCall {
        lines: Some(LineCount {
            added: 24,
            removed: 9,
        }),
        ..file_call("Edit", "layout.rs")
    };
    let harness = harness(feed(vec![Entry::Tool(edit)]));

    for label in ["Edited", "layout.rs", "+24", "−9"] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
}

#[test]
fn a_nested_list_keeps_its_parent_items() {
    let list = "- fruits\n  - apple\n- tools".to_owned();
    let harness = harness(feed(vec![Entry::Assistant(list)]));

    for item in ["fruits", "apple", "tools"] {
        assert!(harness.query_by_label_contains(item).is_some(), "{item}");
    }
}

#[test]
fn a_message_keeps_its_line_breaks() {
    let harness = harness(feed(vec![Entry::User {
        text: "First line\nSecond line".to_owned(),
        images: Vec::new(),
    }]));
    harness.get_by_label("First line\nSecond line");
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
fn an_answered_question_shows_its_answer_without_the_options_left() {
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

    assert!(harness.query_by_label("Which color?").is_some());
    assert!(harness.query_by_label("Teal").is_some());
    assert!(harness.query_by_label_contains("Red").is_none());
}

#[test]
fn a_question_in_the_feed_keeps_its_line_breaks() {
    let harness = harness(feed(vec![Entry::Questions {
        questions: vec![Question {
            header: "Color".to_owned(),
            text: "Which color?\nOne only.".to_owned(),
            options: vec!["Red".to_owned()],
            multi_select: false,
            answer: None,
        }],
        status: ToolStatus::Pending,
    }]));
    harness.get_by_label("Which color?\nOne only.");
}

#[test]
fn a_shell_command_shows_as_the_user_s() {
    let harness = harness(feed(vec![Entry::Shell("git status".to_owned())]));

    assert!(harness.query_by_label_contains("! git status").is_some());
}

#[test]
fn a_session_without_messages_names_its_agent_and_where_it_works() {
    let mut state = feed(Vec::new());
    state.feed.as_mut().unwrap().agent = Agent::Codex;
    state.place = "helm-studio · main".to_owned();

    let harness = harness(state);

    assert!(harness.query_by_label("Codex").is_some());
    assert!(harness.query_by_label("helm-studio · main").is_some());
}

#[test]
fn over_the_first_message_a_chat_tells_its_agent_its_project_and_since_when() {
    let mut state = five_calls();
    state.place = "helm-studio · main".to_owned();
    state.started = Some(SystemTime::now() - Duration::from_secs(2 * 3600 + 60));

    let harness = harness(state);

    let agent = harness.get_by_label("Claude Code").rect();
    let about = harness.get_by_label("helm-studio · main · started 2h ago");
    let message = harness.get_by_label("Fix the build").rect();
    assert!(agent.bottom() < about.rect().bottom() && about.rect().bottom() < message.top());
    // The pane's controls, at its top right while it is hovered, stay clear of it.
    assert!(message.top() > GRIP_TOP + PANE_CONTROL_HEIGHT);
}

fn on_the_m1(refusal: Option<&str>) -> HostSwitch {
    HostSwitch {
        host: Some("M1".to_owned()),
        position: Position::There {
            is_out_of_reach: false,
        },
        hosts: vec!["M1".to_owned()],
        refusal: refusal.map(str::to_owned),
        has_begun: true,
        is_in_turn: false,
    }
}

/// A chat `width` wide whose session runs on the M1, the pointer away from it.
fn hosted(width: f32, mut state: ChatState) -> Harness<'static, (ChatState, Option<HostChoice>)> {
    state.status = Some(SessionStatus {
        model: Some("Opus 5.5".to_owned()),
        ..SessionStatus::default()
    });
    let mut harness = Harness::builder()
        .with_size(egui::vec2(width, 600.0))
        .build_ui_state(
            |ui, (chat, chosen): &mut (ChatState, Option<HostChoice>)| {
                let output = chat_view(ui, &Palette::dark(), chat, true);
                *chosen = chosen.or(output.host);
            },
            (state, None),
        );
    harness.run_steps(3);
    harness
}

#[test]
fn where_the_session_runs_always_shows_under_the_composer() {
    let why = "This session has begun";
    let mut states = [five_calls(), five_calls(), five_calls()];
    states[1].agent_running = false;
    states[2].feed.as_mut().unwrap().terminal_dialog = true;
    for mut state in states {
        state.switch = Some(on_the_m1(Some(why)));
        let mut harness = hosted(PANE_WIDTH, state);

        let machine = harness.get_by_label("On M1");
        assert!(machine.rect().top() > 500.0);
        machine.hover();
        harness.run_steps(8);
        harness.get_by_label_contains(why);
    }
}

#[test]
fn the_machine_is_chosen_under_the_composer_however_narrow_the_chat() {
    for width in [PANE_WIDTH, 220.0] {
        let mut state = feed(Vec::new());
        state.switch = Some(on_the_m1(None));
        let mut harness = hosted(width, state);

        let machine = harness.get_by_label("On M1");
        assert!(machine.rect().right() <= width);
        machine.click();
        harness.run_steps(3);
        harness.get_by_label("This Mac").click();
        harness.run_steps(3);

        assert_eq!(harness.state().1, Some(HostChoice::ThisMac));
    }
}

/// A chat and what it reported last.
struct Answered {
    chat: ChatState,
    answer: Option<ChatAnswer>,
    to_terminal: bool,
    typing: bool,
    stopped: bool,
}

fn waiting(
    tool_name: &str,
    tool_input: serde_json::Value,
    call: Option<ToolCall>,
) -> Harness<'static, Answered> {
    let mut chat = ChatState::default();
    chat.replace_feed(ChatFeed {
        agent: Agent::Claude,
        capabilities: Capabilities::CLAUDE_CODE,
        session_id: "s".to_owned(),
        revision: 1,
        entries: Vec::new(),
        working: true,
        compacting: false,
        wait: Some((
            Wait {
                request: 7,
                tool_name: tool_name.to_owned(),
                tool_input,
                asker: Asker::Claude {
                    suggestions: Vec::new(),
                    agent_id: None,
                },
                tool_use_id: None,
            },
            call,
        )),
        terminal_dialog: false,
        commands: Vec::new(),
        cwd: PathBuf::from("/tmp"),
        config: PathBuf::from("/tmp/.claude"),
        suggestion: None,
        reconnecting: false,
        queued: Vec::new(),
    });
    let mut harness = Harness::builder()
        .with_size(egui::vec2(PANE_WIDTH, 900.0))
        .build_ui_state(
            |ui, state: &mut Answered| {
                let output = chat_view(ui, &Palette::dark(), &mut state.chat, true);
                state.answer = output.answer.or(state.answer.take());
                state.to_terminal |= output.to_terminal;
                state.typing = output.typing;
                state.stopped |= output.stop;
            },
            Answered {
                chat,
                answer: None,
                to_terminal: false,
                typing: false,
                stopped: false,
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
        lines: None,
        image: None,
        subagent: None,
        background: None,
    }
}

#[test]
fn a_focused_pane_keeps_the_keyboard_while_claude_asks() {
    let harness = waiting("Bash", json!({"command": "ls -la"}), Some(bash_call()));

    assert!(
        harness.state().typing,
        "layout and zoom keys still reach the pane"
    );
}

#[test]
fn esc_stops_claude_however_long_it_has_waited() {
    let mut harness = waiting("Bash", json!({"command": "ls -la"}), Some(bash_call()));
    harness.state_mut().chat.feed.as_mut().unwrap().working = false;

    harness.key_press(egui::Key::Escape);
    harness.run();

    assert!(harness.state().stopped);
}

#[test]
fn a_permission_is_answered_by_its_button() {
    let mut harness = waiting("Bash", json!({"command": "ls -la"}), Some(bash_call()));
    assert!(harness.query_by_label("List the files?").is_some());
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
    harness.get_by_label("Next").click();
    harness.run();
    assert!(
        harness.query_by_label("Cat").is_none(),
        "a question without an answer holds"
    );
    harness.get_by_label("Blue").click();
    harness.run();
    harness.get_by_label("Next").click();
    harness.run();
    assert!(harness.query_by_label("2 of 2").is_some());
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
fn options_with_a_description_do_not_overlap() {
    let harness = waiting(
        "AskUserQuestion",
        json!({"questions": [{"question": "Which?", "header": "W", "multiSelect": false,
            "options": [{"label": "Red", "description": "Warm"}, {"label": "Blue"}]}]}),
        None,
    );

    let (red, blue) = (harness.get_by_label("Red"), harness.get_by_label("Blue"));
    assert!(red.rect().bottom() <= blue.rect().top());
}

#[test]
fn back_returns_to_the_answer_given() {
    let mut harness = waiting(
        "AskUserQuestion",
        json!({"questions": [
            {"question": "Which color?", "header": "Color", "multiSelect": false,
             "options": [{"label": "Red"}]},
            {"question": "Which pet?", "header": "Pet", "multiSelect": false,
             "options": [{"label": "Cat"}]}
        ]}),
        None,
    );
    for label in ["Red", "Next", "Back", "Next", "Cat", "Submit"] {
        harness.get_by_label(label).click();
        harness.run();
    }

    let answer = harness.state().answer.clone().expect("answered");
    assert_eq!(
        answer.answers.map(serde_json::Value::Object),
        Some(json!({"Which color?": "Red", "Which pet?": "Cat"}))
    );
}

#[test]
fn a_question_asked_keeps_its_line_breaks() {
    let harness = waiting(
        "AskUserQuestion",
        json!({"questions": [
            {"question": "Which color?\nOne only.", "header": "Color", "multiSelect": false,
             "options": [{"label": "Red"}]}
        ]}),
        None,
    );
    harness.get_by_label("Which color?\nOne only.");
}

const LONG_DESCRIPTION: &str = "Read the dimmed text after the prompt in the terminal \
     grid, show it as ghost text in the composer and let Tab fill it, which works as long \
     as the TUI keeps drawing it the same way";

fn many_options() -> serde_json::Value {
    let options: Vec<_> = (1..=20)
        .map(|n| json!({"label": format!("Pick {n}"), "description": LONG_DESCRIPTION}))
        .collect();
    json!({"questions": [{"question": "Which one?", "header": "One", "multiSelect": false,
                          "options": options}]})
}

#[test]
fn a_long_description_wraps_inside_the_window() {
    let harness = waiting("AskUserQuestion", many_options(), None);

    let description = harness
        .get_all_by_label(LONG_DESCRIPTION)
        .next()
        .expect("shown");
    assert!(description.rect().max.x <= 700.0);
}

#[test]
fn many_options_scroll_over_their_buttons() {
    let harness = waiting("AskUserQuestion", many_options(), None);

    assert!(harness.get_by_label("Submit").rect().max.y <= 900.0);
}

#[test]
fn the_questions_asked_are_not_repeated_in_the_feed() {
    let mut harness = waiting(
        "AskUserQuestion",
        json!({"questions": [{"question": "Which color?", "header": "Color",
                              "multiSelect": false, "options": [{"label": "Red"}]}]}),
        None,
    );
    let feed = harness.state_mut().chat.feed.as_mut().expect("feed");
    feed.entries = vec![Entry::Questions {
        questions: vec![Question {
            header: "Color".to_owned(),
            text: "Which color?".to_owned(),
            options: vec!["Red".to_owned()],
            multi_select: false,
            answer: None,
        }],
        status: ToolStatus::Pending,
    }];
    harness.run();

    assert_eq!(harness.query_all_by_label("Which color?").count(), 1);
}

#[test]
fn the_plan_shown_is_not_repeated_in_the_feed() {
    let mut harness = waiting("ExitPlanMode", json!({"plan": "Rename the module"}), None);
    let feed = harness.state_mut().chat.feed.as_mut().expect("feed");
    feed.entries = vec![Entry::Plan {
        markdown: "Rename the module".to_owned(),
        status: ToolStatus::Pending,
    }];
    harness.run();

    assert_eq!(harness.query_all_by_label("Rename the module").count(), 1);
}

#[test]
fn answer_in_terminal_asks_for_the_terminal() {
    let mut harness = waiting("ExitPlanMode", json!({"plan": "## Steps"}), None);
    assert!(harness.query_by_label("Claude has a plan").is_some());

    harness.get_by_label("Answer in terminal").click();
    harness.run();

    assert!(harness.state().to_terminal);
}

#[test]
fn a_refused_answer_says_why() {
    let mut harness = waiting("Bash", json!({"command": "ls"}), None);
    harness
        .state_mut()
        .chat
        .refuse("Claude moved on: it was answered in the terminal".to_owned());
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
    focused: bool,
    sent: Vec<String>,
    sent_images: Vec<PathBuf>,
    stopped: bool,
    withdrawals: usize,
    to_terminal: bool,
    interrupts: usize,
    sessions_asked: bool,
    attach_asked: bool,
    mention_query: Option<String>,
}

fn composing(working: bool) -> Harness<'static, Composing> {
    let mut chat = ChatState::default();
    chat.replace_feed(ChatFeed {
        agent: Agent::Claude,
        capabilities: Capabilities::CLAUDE_CODE,
        session_id: "s".to_owned(),
        revision: 1,
        entries: Vec::new(),
        working,
        compacting: false,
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
        config: PathBuf::from("/tmp/.claude"),
        suggestion: None,
        reconnecting: false,
        queued: Vec::new(),
    });
    chat.agent_running = true;
    let mut harness = Harness::builder()
        .with_size(egui::vec2(700.0, 600.0))
        .with_step_dt(FRAME)
        .build_ui_state(
            |ui, state: &mut Composing| {
                let output = chat_view(ui, &Palette::dark(), &mut state.chat, state.focused);
                if let Some(message) = output.send {
                    state.sent.push(message.text);
                    state.sent_images.extend(message.images);
                }
                state.stopped |= output.stop;
                state.to_terminal |= output.to_terminal;
                state.sessions_asked |= output.list_sessions;
                state.attach_asked |= output.attach;
                state.interrupts += output.interrupts;
                state.withdrawals += usize::from(output.withdraw_queued);
                state.mention_query = output.mention_query;
            },
            Composing {
                chat,
                focused: true,
                ..Composing::default()
            },
        );
    harness.run();
    harness
}

/// Claude works, and holds `messages` typed meanwhile.
fn composing_with_queued(messages: &[&str]) -> Harness<'static, Composing> {
    let mut harness = composing(true);
    let feed = harness.state_mut().chat.feed.as_mut().unwrap();
    feed.queued = messages
        .iter()
        .map(|text| Entry::User {
            text: (*text).to_owned(),
            images: Vec::new(),
        })
        .collect();
    // A panel takes the size it measured the frame before: the tray settles on the second.
    harness.run();
    harness.run();
    harness
}

#[test]
fn a_queued_message_shows_over_the_composer_and_edits_back_into_the_draft() {
    let mut harness = composing_with_queued(&["Also say banana"]);
    assert!(harness.query_by_label("Also say banana").is_some());

    harness.get_by_label("Edit queued messages (↑)").click();
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().withdrawals, 1);
    assert_eq!(harness.state().sent, ["Also say banana"]);
}

#[test]
fn up_in_the_empty_field_edits_the_queued_messages_as_the_terminal_does() {
    let mut harness = composing_with_queued(&["Also say banana", "Then say plum"]);

    harness.key_press(egui::Key::ArrowUp);
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().withdrawals, 1);
    assert_eq!(harness.state().sent, ["Also say banana\nThen say plum"]);
}

#[test]
fn cancelling_the_queued_messages_leaves_the_draft_alone() {
    let mut harness = composing_with_queued(&["Also say banana"]);
    harness.event(egui::Event::Text("Fix".to_owned()));
    harness.run();

    harness.get_by_label("Cancel queued messages").click();
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().withdrawals, 1);
    assert_eq!(harness.state().sent, ["Fix"]);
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
fn typing_goes_on_after_a_dropped_image() {
    let mut harness = composing(false);
    harness.event(egui::Event::Text("Look at".to_owned()));
    harness.run();

    harness.input_mut().dropped_files.push(egui::DroppedFile {
        path: Some(PathBuf::from("/tmp/shot.png")),
        ..Default::default()
    });
    harness.run();
    harness.event(egui::Event::Text("and fix it".to_owned()));
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["Look at [Image #1] and fix it"]);
    assert_eq!(
        harness.state().sent_images,
        [PathBuf::from("/tmp/shot.png")]
    );
}

#[test]
fn typing_goes_on_after_the_queued_messages_taken_back() {
    let mut harness = composing_with_queued(&["Also say banana"]);

    harness.key_press(egui::Key::ArrowUp);
    harness.run();
    harness.event(egui::Event::Text(" twice".to_owned()));
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["Also say banana twice"]);
}

#[test]
fn a_pane_losing_the_focus_releases_the_keyboard() {
    let mut harness = composing(false);
    harness.event(egui::Event::Text("Fix".to_owned()));
    harness.run();

    harness.state_mut().focused = false;
    harness.run();

    assert!(harness.ctx.memory(|memory| memory.focused().is_none()));
}

fn topmost_pane_wide_fill(harness: &Harness<'_, Composing>) -> egui::Color32 {
    let fills = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(shape) => Some((shape.rect, shape.fill)),
            _ => None,
        });
    let (pane, _) = fills
        .clone()
        .max_by(|(a, _), (b, _)| a.area().total_cmp(&b.area()))
        .expect("the chat fills its pane");
    fills
        .rev()
        .find(|(rect, _)| *rect == pane)
        .map(|(_, fill)| fill)
        .expect("the chat fills its pane")
}

#[test]
fn a_pane_without_the_focus_dims_as_an_unfocused_split() {
    let mut harness = composing(false);
    assert!(topmost_pane_wide_fill(&harness).is_opaque());

    harness.state_mut().focused = false;
    harness.run();

    assert!(!topmost_pane_wide_fill(&harness).is_opaque());
}

#[test]
fn shift_enter_breaks_the_line_without_sending() {
    let mut harness = composing(false);
    harness.event(egui::Event::Text("Fix".to_owned()));
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    harness.event(egui::Event::Text("the build".to_owned()));
    harness.run();
    assert!(harness.state().sent.is_empty());

    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["Fix\nthe build"]);
}

fn add_line(harness: &mut Harness<'_, Composing>, text: &str) {
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    harness.event(egui::Event::Text(text.to_owned()));
}

fn composer_card_height(harness: &Harness<'_, Composing>) -> f32 {
    harness
        .output()
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(card)
                if card.corner_radius == egui::CornerRadius::same(22)
                    && card.stroke != egui::Stroke::NONE =>
            {
                Some(card.rect.height())
            }
            _ => None,
        })
        .expect("the composer's card")
}

#[test]
fn the_field_grows_up_to_ten_rows_then_scrolls() {
    let mut harness = composing(false);
    harness.event(egui::Event::Text("line 1".to_owned()));
    harness.run();
    let one_row = composer_card_height(&harness);

    for line in 2..=10 {
        add_line(&mut harness, &format!("line {line}"));
    }
    harness.run();
    let ten_rows = composer_card_height(&harness);
    add_line(&mut harness, "line 11");
    harness.run();
    let capped = composer_card_height(&harness);
    add_line(&mut harness, "line 12");
    harness.run();

    assert!(ten_rows - one_row > 120.0, "{one_row} → {ten_rows}");
    assert_eq!(composer_card_height(&harness), capped);
}

#[test]
fn the_buttons_stay_on_the_last_row_of_a_field_that_grows() {
    let mut harness = composing(false);
    for line in 1..=5 {
        add_line(&mut harness, &format!("line {line}"));
    }
    harness.run();

    let field = harness
        .get_by_role(egui::accesskit::Role::MultilineTextInput)
        .rect();
    for button in ["Attach files", "Send (Enter)"] {
        let rect = harness.get_by_label(button).rect();
        assert!(field.bottom() - rect.bottom() < 10.0, "{button}");
        assert!(!field.intersects(rect), "{button}");
    }
}

#[test]
fn the_plus_asks_for_the_files_to_attach() {
    let mut harness = composing(false);

    harness.get_by_label("Attach files").click();
    harness.run();

    assert!(harness.state().attach_asked);
}

#[test]
fn an_attached_image_is_taken_out_of_the_draft_by_its_cross() {
    let mut harness = composing(false);
    harness.input_mut().dropped_files.push(egui::DroppedFile {
        path: Some(PathBuf::from("/tmp/shot.png")),
        ..Default::default()
    });
    harness.run();

    harness.get_by_label("Remove image 1").click();
    harness.run();

    assert!(harness.query_by_label("Remove image 1").is_none());
    harness.get_by_label("Send (Enter)").click();
    harness.run();
    assert!(harness.state().sent.is_empty(), "nothing left to send");
}

#[test]
fn an_image_claude_embeds_is_read_from_the_session_s_folder() {
    let harness = harness(feed(vec![Entry::Assistant(
        "![After](out/shot.png)".into(),
    )]));

    let wanted = helm::ui::embedded_images::take_wanted(&harness.ctx);
    assert_eq!(wanted, ["helm-chat-file:///tmp/out/shot.png"]);
}

#[test]
fn an_embedded_image_named_with_a_space_is_read_under_that_name() {
    let harness = harness(feed(vec![Entry::Assistant(
        "![After](out/my%20shot.png)".into(),
    )]));

    let wanted = helm::ui::embedded_images::take_wanted(&harness.ctx);
    assert_eq!(wanted, ["helm-chat-file:///tmp/out/my shot.png"]);
}

#[test]
fn an_embedded_image_its_message_also_names_shows_once() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("shot.png"), "").unwrap();

    let harness = linking(
        dir.path(),
        vec![Entry::Assistant(
            "![After](shot.png)\n\nSaved as `./shot.png`".into(),
        )],
    );

    assert!(harness.query_by_label("After").is_some());
    assert!(harness.query_by_label("shot.png").is_none());
}

/// A composer under a conversation of two prompts, Claude's answer between.
fn composing_after_two_prompts() -> Harness<'static, Composing> {
    let prompt = |text: &str| Entry::User {
        text: text.to_owned(),
        images: Vec::new(),
    };
    let mut harness = composing(false);
    harness.state_mut().chat.feed.as_mut().unwrap().entries = vec![
        prompt("Fix the build"),
        Entry::Assistant("Fixed.".to_owned()),
        prompt("Now the tests"),
    ];
    harness.run();
    harness
}

#[test]
fn up_recalls_a_shell_command_with_its_bang() {
    let mut harness = composing(false);
    harness.state_mut().chat.feed.as_mut().unwrap().entries =
        vec![Entry::Shell("cargo test".to_owned())];
    harness.run();

    harness.key_press(egui::Key::ArrowUp);
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["!cargo test"]);
}

#[test]
fn up_walks_back_through_the_conversations_prompts() {
    let mut harness = composing_after_two_prompts();
    harness.key_press(egui::Key::ArrowUp);
    harness.run();
    harness.key_press(egui::Key::ArrowUp);
    harness.run();

    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["Fix the build"]);
}

#[test]
fn down_past_the_last_prompt_gives_the_draft_back() {
    let mut harness = composing_after_two_prompts();
    harness.event(egui::Event::Text("Half typed".to_owned()));
    harness.run();
    harness.key_press(egui::Key::ArrowUp);
    harness.run();

    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["Half typed"]);
}

#[test]
fn up_below_the_drafts_first_row_moves_the_caret_instead_of_recalling() {
    let mut harness = composing_after_two_prompts();
    harness.event(egui::Event::Text("Fix".to_owned()));
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    harness.event(egui::Event::Text("the lint".to_owned()));
    harness.run();

    harness.key_press(egui::Key::ArrowUp);
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["Fix\nthe lint"]);
}

#[test]
fn a_command_only_the_terminal_shows_sends_and_shows_the_terminal() {
    let mut harness = composing(false);
    harness.event(egui::Event::Text("/help".to_owned()));
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["/help"]);
    assert!(harness.state().to_terminal);
}

#[test]
fn resume_in_a_codex_chat_goes_to_codexs_menu_not_to_claudes_sessions() {
    let mut harness = composing(false);
    harness.state_mut().chat.feed.as_mut().unwrap().agent = Agent::Codex;
    harness.event(egui::Event::Text("/resume".to_owned()));
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["/resume"]);
    assert!(harness.state().to_terminal);
    assert!(!harness.state().sessions_asked);
}

fn past(id: &str, title: &str, branch: &str) -> PastSession {
    PastSession {
        id: id.to_owned(),
        title: title.to_owned(),
        branch: Some(branch.to_owned()),
        modified: std::time::SystemTime::now() - std::time::Duration::from_secs(240),
    }
}

/// `/resume` typed, the app answering with the folder's sessions.
fn picking() -> Harness<'static, Composing> {
    let mut harness = composing(false);
    harness.event(egui::Event::Text("/resume".to_owned()));
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(harness.state().sessions_asked);
    harness.state_mut().chat.show_sessions(vec![
        past("s1", "Pager fix", "main"),
        past("s2", "Auth tokens", "feat/auth"),
    ]);
    harness.run();
    harness
}

#[test]
fn resume_alone_opens_the_picker_and_a_click_resumes_the_session() {
    let mut harness = picking();
    assert!(harness.state().sent.is_empty(), "nothing typed into Claude");
    assert!(!harness.state().to_terminal);

    harness.get_by_label("Auth tokens").click();
    harness.run();

    assert_eq!(harness.state().sent, ["/resume s2"]);
    assert!(harness.query_by_label("Resume a session").is_none());
}

#[test]
fn the_picker_filters_as_typed_and_enter_resumes_the_first_match() {
    let mut harness = picking();
    harness.event(egui::Event::Text("pager".to_owned()));
    harness.run();
    assert!(harness.query_by_label("Auth tokens").is_none());

    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["/resume s1"]);
}

#[test]
fn escape_closes_the_picker() {
    let mut harness = picking();
    harness.key_press(egui::Key::Escape);
    harness.run();

    assert!(harness.query_by_label("Resume a session").is_none());
    assert!(harness.state().sent.is_empty());
}

#[test]
fn without_claude_in_the_pane_the_chat_types_nothing() {
    let mut harness = composing(false);
    harness.state_mut().chat.agent_running = false;
    harness.run();
    harness.event(egui::Event::Text("rm -rf target".to_owned()));
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert!(harness.state().sent.is_empty());
    assert!(harness
        .query_by_role(egui::accesskit::Role::MultilineTextInput)
        .is_none());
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
fn a_slash_word_in_the_middle_of_the_draft_offers_its_commands() {
    let mut harness = composing(false);
    harness.event(egui::Event::Text("then run /rev".to_owned()));
    harness.run();
    assert!(harness.query_by_label("/review-pr").is_some());

    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["then run /review-pr"]);
}

#[test]
fn down_walks_the_slash_list_and_enter_takes_the_highlighted_command() {
    let mut harness = composing_after_two_prompts();
    harness.event(egui::Event::Text("/".to_owned()));
    harness.run();

    for key in [
        egui::Key::ArrowDown,
        egui::Key::ArrowUp,
        egui::Key::ArrowDown,
    ] {
        harness.key_press(key);
        harness.run();
    }
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(
        harness.state().sent.is_empty(),
        "Enter completes, it does not send"
    );
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["/review-pr"]);
}

#[test]
fn enter_on_a_command_typed_in_full_sends_it() {
    let mut harness = composing(false);
    harness.event(egui::Event::Text("/compact".to_owned()));
    harness.run();
    assert!(harness.query_by_label("/compact").is_some());

    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["/compact"]);
}

#[test]
fn the_feed_says_claude_is_working_until_the_turn_ends() {
    let mut harness = composing(true);
    assert!(harness.query_by_label("Claude is working").is_some());

    harness.state_mut().chat.feed.as_mut().unwrap().working = false;
    harness.run();

    assert!(harness.query_by_label("Claude is working").is_none());
}

#[test]
fn the_feed_says_the_conversation_is_compacting_while_it_compacts() {
    let mut harness = composing(true);
    harness.state_mut().chat.feed.as_mut().unwrap().compacting = true;
    harness.run();

    assert!(harness.query_by_label("Compacting conversation").is_some());
    assert!(harness.query_by_label("Claude is working").is_none());
}

#[test]
fn claude_codes_suggestion_shows_in_the_empty_field_and_tab_takes_it() {
    let mut harness = composing(false);
    harness.state_mut().chat.feed.as_mut().unwrap().suggestion = Some("commit the fix".to_owned());
    harness.run();
    assert!(harness
        .query_by(|node| node.placeholder() == Some("commit the fix"))
        .is_some());

    harness.key_press(egui::Key::Tab);
    harness.run();
    harness.event(egui::Event::Text(" and push".to_owned()));
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["commit the fix and push"]);
}

#[test]
fn stop_shows_only_while_claude_works() {
    assert!(composing(false).query_by_label("Stop (Esc)").is_none());

    let mut harness = composing(true);
    harness.get_by_label("Stop (Esc)").click();
    harness.run();

    assert!(harness.state().stopped);
}

fn file_hit(path: &str) -> SearchHit {
    SearchHit {
        path: path.to_owned(),
        symlink: false,
        ignored: false,
        name_matched: Vec::new(),
        folder_matched: Vec::new(),
    }
}

fn ranked(query: &str, paths: &[&str]) -> Option<Ranked> {
    Some(Ranked {
        query: SearchQuery {
            text: query.to_owned(),
            hide_ignored: true,
        },
        hits: paths.iter().map(|path| file_hit(path)).collect(),
        truncated: false,
    })
}

/// The draft `typed`, the files ranked against `ranked_for` shown.
fn mentioning(typed: &str, ranked_for: &str) -> Harness<'static, Composing> {
    let mut harness = composing(false);
    harness.event(egui::Event::Text(typed.to_owned()));
    harness.run();
    let files = ranked(ranked_for, &["src/main.rs", "src/map.rs"]);
    harness.state_mut().chat.show_files(files);
    harness.run();
    harness
}

#[test]
fn an_at_word_lists_the_session_s_files_and_tab_takes_one() {
    let mut harness = mentioning("explain @ma", "ma");
    assert_eq!(harness.state().mention_query.as_deref(), Some("ma"));
    assert!(harness.query_by_label("map.rs").is_some());
    harness.key_press(egui::Key::Tab);
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["explain @src/main.rs"]);
}

#[test]
fn files_ranked_for_another_word_are_not_listed() {
    let harness = mentioning("explain @max", "ma");

    assert!(harness.query_by_label("map.rs").is_none());
}

#[test]
fn enter_on_an_at_word_completes_it_then_sends() {
    let mut harness = mentioning("explain @ma", "ma");

    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(harness.state().sent.is_empty());
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["explain @src/main.rs"]);
}

#[test]
fn a_letter_typed_keeps_the_files_it_still_names_until_ranked_again() {
    let harness = mentioning("explain @mai", "ma");

    assert!(harness.query_by_label("main.rs").is_some());
    assert!(harness.query_by_label("map.rs").is_none());
}

#[test]
fn esc_closes_the_list_without_stopping_claude() {
    let mut harness = composing(true);
    harness.event(egui::Event::Text("/co".to_owned()));
    harness.run_steps(2);
    assert!(harness.query_by_label("/compact").is_some());

    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);

    assert!(harness.query_by_label("/compact").is_none());
    assert!(!harness.state().stopped);
}

#[test]
fn shell_mode_says_so_and_lists_nothing() {
    let mut harness = composing(false);
    harness.event(egui::Event::Text("!ls /co".to_owned()));
    harness.run();

    assert!(harness.query_by_label("Runs in your shell").is_some());
    assert!(harness.query_by_label("/compact").is_none());
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(harness.state().sent, ["!ls /co"]);
}

#[test]
fn esc_in_the_field_stops_claude_s_turn() {
    let mut harness = composing(true);

    harness.key_press(egui::Key::Escape);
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

#[test]
fn two_ctrl_c_in_one_slow_frame_both_reach_claude() {
    let mut harness = composing(false);

    harness.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::C);
    press_ctrl_c(&mut harness);

    assert_eq!(harness.state().interrupts, 2);
}

#[test]
fn ctrl_c_after_the_one_that_interrupted_hints_the_exit_before_the_turn_is_seen_over() {
    let mut harness = composing(true);
    press_ctrl_c(&mut harness);
    press_ctrl_c(&mut harness);

    assert!(harness.query_by_label(EXIT_HINT).is_some());
}

#[test]
fn ctrl_c_twice_exits_from_a_dialog_only_the_terminal_shows() {
    let mut harness = composing(false);
    if let Some(feed) = harness.state_mut().chat.feed.as_mut() {
        feed.terminal_dialog = true;
    }
    harness.run();

    press_ctrl_c(&mut harness);
    press_ctrl_c(&mut harness);

    assert_eq!(harness.state().interrupts, 2);
}

/// A chat in `cwd` and what its links asked for.
struct Linking {
    chat: ChatState,
    opened: Option<LinkAction>,
    revealed: Option<PathBuf>,
    stopped: bool,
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
                state.revealed = output.reveal.or(state.revealed.take());
                state.stopped |= output.stop;
            },
            Linking {
                chat,
                opened: None,
                revealed: None,
                stopped: false,
            },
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
fn a_url_in_the_plan_shown_opens_as_a_url() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = linking(dir.path(), Vec::new());
    let feed = harness.state_mut().chat.feed.as_mut().expect("feed");
    feed.wait = Some((
        Wait {
            request: 7,
            tool_name: "ExitPlanMode".to_owned(),
            tool_input: json!({"plan": "Follow https://example.com/guide"}),
            asker: Asker::Claude {
                suggestions: Vec::new(),
                agent_id: None,
            },
            tool_use_id: None,
        },
        None,
    ));
    harness.run();
    // The sheet's panel settles one frame after it opens.
    harness.step();

    harness.get_by_label("https://example.com/guide").click();
    harness.run();

    assert_eq!(
        harness.state().opened,
        Some(LinkAction::Url("https://example.com/guide".to_owned()))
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
            lines: None,
            image: None,
            subagent: None,
            background: None,
        })],
    );

    harness.get_by_label("notes.md").click();
    harness.run();

    assert!(matches!(
        harness.state().opened,
        Some(LinkAction::File { ref path, .. }) if path == &dir.path().join("notes.md")
    ));
}

/// Right-clicks the link named `link`, then picks `entry` in its menu; returns what
/// was copied.
fn pick_in_link_menu(
    harness: &mut Harness<'_, Linking>,
    link: &str,
    entry: &str,
) -> Option<String> {
    harness.get_by_label(link).click_secondary();
    harness.run();
    harness.get_by_label(entry).click();
    harness.step();
    let commands = &harness.output().platform_output.commands;
    commands.iter().find_map(|command| match command {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    })
}

const NAMED_URL: &str = "https://example.com/docs";

fn naming_a_url() -> Harness<'static, Linking> {
    let said = format!("See {NAMED_URL} for more.");
    linking(std::path::Path::new("/tmp"), vec![Entry::Assistant(said)])
}

#[test]
fn a_url_s_menu_copies_it_without_opening_it() {
    let mut harness = naming_a_url();

    let copied = pick_in_link_menu(&mut harness, NAMED_URL, "Copy link");

    assert_eq!(copied.as_deref(), Some(NAMED_URL));
    assert_eq!(harness.state().opened, None);
}

#[test]
fn a_url_s_menu_opens_it_as_a_click_does() {
    let mut harness = naming_a_url();

    pick_in_link_menu(&mut harness, NAMED_URL, "Open link");

    assert_eq!(
        harness.state().opened,
        Some(LinkAction::Url(NAMED_URL.to_owned()))
    );
}

#[test]
fn a_path_s_menu_copies_it_without_its_line_and_reveals_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("main.rs");
    std::fs::write(&file, "fn main() {}\n").unwrap();
    let said = Entry::Assistant("The fix is in `main.rs:1`.".to_owned());
    let mut harness = linking(dir.path(), vec![said]);
    let link = format!("file://{}:1", file.display());

    let copied = pick_in_link_menu(&mut harness, &link, "Copy path");
    assert_eq!(copied.as_deref(), file.to_str());

    harness.run();
    pick_in_link_menu(&mut harness, &link, "Reveal in Finder");
    assert_eq!(harness.state().revealed.as_ref(), Some(&file));
}

#[test]
fn a_call_s_file_has_the_menu_of_a_link() {
    let read = Entry::Tool(file_call("Read", "notes.md"));
    let mut harness = linking(std::path::Path::new("/tmp"), vec![read]);

    let copied = pick_in_link_menu(&mut harness, "notes.md", "Copy path");

    assert_eq!(copied.as_deref(), Some("/tmp/notes.md"));
}

#[test]
fn esc_closes_a_link_s_menu_without_stopping_claude() {
    let mut harness = naming_a_url();
    harness
        .state_mut()
        .chat
        .feed
        .as_mut()
        .expect("feed")
        .working = true;
    harness.step();
    harness.get_by_label(NAMED_URL).click_secondary();
    harness.step();
    harness.step();
    assert!(harness.query_by_label("Copy link").is_some());

    harness.key_press(egui::Key::Escape);
    harness.step();
    harness.step();
    assert!(harness.query_by_label("Copy link").is_none());
    assert!(!harness.state().stopped);

    harness.key_press(egui::Key::Escape);
    harness.step();
    assert!(harness.state().stopped);
}

#[test]
fn the_session_shows_around_the_composer_and_its_model_menu_switches_the_model() {
    let mut harness = composing(false);
    harness.state_mut().chat.status = Some(SessionStatus {
        model: Some("Opus 5.5".to_owned()),
        effort: Some("high".to_owned()),
        context: Some(226_000),
        compact_window: Some(450_000),
        account: Some("PERSO".to_owned()),
        limits: usage_limits(),
    });
    harness.run();

    for label in ["Opus 5.5, high", "50%", "PERSO"] {
        assert!(harness.query_by_label(label).is_some(), "{label} shown");
    }
    harness.get_by_label("Opus 5.5, high").click();
    harness.run();
    harness.get_by_label("Sonnet").click();
    harness.run();

    assert_eq!(harness.state().sent, ["/model sonnet"]);
    assert!(!harness.state().to_terminal);
}

#[test]
fn a_codex_chat_shows_its_model_without_a_menu() {
    let mut harness = composing(false);
    let chat = &mut harness.state_mut().chat;
    let feed = chat.feed.as_mut().unwrap();
    feed.agent = Agent::Codex;
    feed.capabilities = Capabilities::CODEX;
    chat.status = Some(SessionStatus {
        model: Some("gpt-6.3-astra".to_owned()),
        effort: Some("high".to_owned()),
        ..SessionStatus::default()
    });
    harness.run();

    harness.get_by_label("gpt-6.3-astra, high").click();
    harness.run();

    assert!(harness.query_by_label("Sonnet").is_none());
}

#[test]
fn a_chat_whose_agent_connection_dropped_types_nothing_and_says_so() {
    let mut harness = composing(false);
    let feed = harness.state_mut().chat.feed.as_mut().unwrap();
    feed.agent = Agent::Codex;
    feed.capabilities = Capabilities::CODEX;
    feed.reconnecting = true;
    harness.run();
    harness.event(egui::Event::Text("go on".to_owned()));
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert!(harness.state().sent.is_empty());
    assert!(harness.query_by_label("Reconnecting to Codex…").is_some());
}

#[test]
fn a_message_no_session_took_is_back_in_the_draft() {
    let mut harness = composing(false);

    harness
        .state_mut()
        .chat
        .give_back(Message::from("fix the build".to_owned()));
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();

    assert_eq!(harness.state().sent, ["fix the build"]);
}

#[test]
fn codex_and_opencode_offer_no_model_to_switch() {
    for (agent, capabilities) in [
        (Agent::Codex, Capabilities::CODEX),
        (Agent::Opencode, Capabilities::OPENCODE),
    ] {
        let mut harness = composing(false);
        let feed = harness.state_mut().chat.feed.as_mut().unwrap();
        feed.agent = agent;
        feed.capabilities = capabilities;
        harness.run();

        assert!(harness.query_by_label("Model").is_none(), "{agent:?}");
    }
}

#[test]
fn a_narrow_pane_keeps_the_model_beside_a_nearly_full_context() {
    let mut harness = composing(false);
    harness.set_size(egui::vec2(320.0, 600.0));
    harness.state_mut().chat.status = Some(SessionStatus {
        model: Some("Opus 5.5".to_owned()),
        effort: Some("high".to_owned()),
        context: Some(390_000),
        compact_window: Some(450_000),
        account: Some("PERSO".to_owned()),
        limits: usage_limits_at(90),
    });
    harness.run();

    for label in ["Opus 5.5, high", "7d 90%", "86%", "PERSO"] {
        assert!(harness.query_by_label(label).is_some(), "{label} shown");
    }
}

#[test]
fn the_model_menu_sets_the_effort_too() {
    let mut harness = composing(false);
    harness.state_mut().chat.status = Some(SessionStatus {
        effort: Some("high".to_owned()),
        ..SessionStatus::default()
    });
    harness.run();

    harness.get_by_label("Model, high").click();
    harness.run();
    harness.get_by_label("xhigh").click();
    harness.run();

    assert_eq!(harness.state().sent, ["/effort xhigh"]);
    assert!(!harness.state().to_terminal);
}

/// Half the context used, the 5 h limit at 23 %.
fn usage(weekly_percent: u64) -> SessionStatus {
    SessionStatus {
        context: Some(226_000),
        compact_window: Some(450_000),
        limits: usage_limits_at(weekly_percent),
        ..SessionStatus::default()
    }
}

#[test]
fn a_click_on_the_context_details_it_with_the_limits() {
    let mut harness = composing(false);
    harness.state_mut().chat.status = Some(usage(41));
    harness.run();
    assert!(harness.query_by_label("Weekly limit").is_none());

    harness.get_by_label("50%").click();
    harness.run();
    for label in [
        "226k / 450k tokens",
        "5-hour limit",
        "23%",
        "Weekly limit",
        "41%",
    ] {
        assert!(harness.query_by_label(label).is_some(), "{label} shown");
    }
}

#[test]
fn only_a_limit_nearly_used_up_shows_without_a_click() {
    let mut harness = composing(false);
    harness.state_mut().chat.status = Some(usage(86));
    harness.run();

    assert!(harness.query_by_label("7d 86%").is_some());
    assert!(harness.query_by_label("5h 23%").is_none());
}

#[test]
fn the_limits_open_before_any_context_is_known() {
    let mut harness = composing(false);
    harness.state_mut().chat.status = Some(SessionStatus {
        limits: usage_limits(),
        ..SessionStatus::default()
    });
    harness.run();

    harness.get_by_label("Usage").click();
    harness.run();

    assert!(harness.query_by_label("Weekly limit").is_some());
}

fn usage_limits() -> Vec<UsageLimit> {
    usage_limits_at(41)
}

fn usage_limits_at(weekly_percent: u64) -> Vec<UsageLimit> {
    [
        (LimitWindow::FiveHour, 23),
        (LimitWindow::SevenDay, weekly_percent),
    ]
    .map(|(window, percent)| UsageLimit {
        window,
        percent,
        resets_at: None,
    })
    .to_vec()
}

/// [`harness`] for a chat that shows a spinner: frames a spinner's repaint outlasts.
fn animated(state: ChatState) -> Harness<'static, ChatState> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(PANE_WIDTH, 900.0))
        .with_step_dt(FRAME)
        .build_ui_state(
            |ui, state: &mut ChatState| {
                chat_view(ui, &Palette::dark(), state, true);
            },
            state,
        );
    harness.run();
    harness
}

/// A shell that has run for a while, and a prompt scheduled every half hour.
fn background_work() -> BackgroundWork {
    BackgroundWork {
        tasks: vec![LiveTask {
            id: "b1".to_owned(),
            label: "Shell".to_owned(),
            description: "Run the UI e2e tests".to_owned(),
            actions: None,
            opened_at: std::time::SystemTime::now(),
        }],
        finished: Vec::new(),
        scheduled: vec![ScheduledPrompt {
            schedule: "*/30 * * * *".to_owned(),
            prompt: "check the deploy".to_owned(),
        }],
    }
}

#[test]
fn an_agent_in_the_background_shows_its_tag_its_count_and_its_latest_call() {
    let mut agent = bash_call();
    agent.name = "Agent".to_owned();
    agent.status = ToolStatus::Done;
    agent.subagent = Some(Subagent {
        calls: 9,
        latest: Some("Read src/agents.rs".to_owned()),
    });
    agent.background = Some(BackgroundRun {
        opened_at: std::time::SystemTime::now(),
        running: true,
    });

    let harness = animated(feed(vec![Entry::Tool(agent)]));

    for label in ["Agent", "background", "9 actions", "Read src/agents.rs"] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
}

#[test]
fn a_background_task_that_ended_is_a_row_with_its_status() {
    let end = Entry::Background(TaskEnd {
        subject: Some(Subject::Prose("Capture benchmark sites".to_owned())),
        status: "failed".to_owned(),
    });

    let harness = harness(feed(vec![tool("Read", "first.rs", None), end]));

    for label in ["Background", "failed", "Capture benchmark sites"] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
}

#[test]
fn a_monitor_event_is_a_row_with_what_it_reported() {
    let event = Entry::MonitorEvent("E_open_page.sql rows=5001".to_owned());

    let harness = harness(feed(vec![tool("Read", "first.rs", None), event]));

    for label in ["Monitor", "E_open_page.sql rows=5001"] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
}

#[test]
fn the_background_strip_unfolds_what_runs_and_what_is_scheduled() {
    let mut state = feed(Vec::new());
    state.background = background_work();
    let mut harness = harness(state);
    let headline = "Waiting on 1 background task · 1 scheduled";
    assert!(harness.query_by_label("Run the UI e2e tests").is_none());

    harness.get_by_label(headline).click();
    harness.run();

    for label in [
        "Shell",
        "Run the UI e2e tests",
        "Scheduled",
        "check the deploy",
        "every 30 min",
    ] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
}

#[test]
fn a_task_over_is_put_away_behind_a_count_unless_it_failed() {
    let mut state = feed(Vec::new());
    state.background = background_work();
    let over = |description: &str, has_failed: bool| FinishedTask {
        task: LiveTask {
            description: description.to_owned(),
            ..state.background.tasks[0].clone()
        },
        ended_at: std::time::SystemTime::now() - std::time::Duration::from_secs(120),
        has_failed,
    };
    state.background.finished = vec![over("Type-check", false), over("Lint", true)];
    let mut harness = harness(state);
    assert!(harness.query_by_label("Lint").is_none(), "folded");

    let headline = "Waiting on 1 background task · 1 scheduled";
    harness.get_by_label(headline).click();
    harness.run();
    assert!(harness.query_by_label("Type-check").is_none());
    for label in ["Lint", "failed"] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }

    harness.get_by_label("1 finished").click();
    harness.run();
    for label in ["Type-check", "2m ago"] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
}

#[test]
fn the_background_strip_says_once_what_claude_waits_on() {
    let mut state = feed(vec![tool("Bash", "Run the UI e2e tests", None)]);
    state.background = background_work();
    let mut harness = animated(state);
    let waiting = harness.query_all_by_label_contains("Waiting on");
    assert_eq!(waiting.count(), 1);

    harness.state_mut().feed.as_mut().unwrap().working = true;
    harness.run();

    assert!(harness.query_by_label_contains("Waiting on").is_none());
    assert!(harness
        .query_by_label("1 running in background · 1 scheduled")
        .is_some());
}

#[test]
fn a_long_background_list_scrolls_and_leaves_the_feed_in_view() {
    let mut state = feed(vec![Entry::Assistant("Last words".to_owned())]);
    let shell = background_work().tasks.remove(0);
    state.background.tasks = (0..25)
        .map(|n| LiveTask {
            id: format!("b{n}"),
            description: format!("Task {n}"),
            ..shell.clone()
        })
        .collect();
    let mut harness = harness(state);
    let headline = "Waiting on 25 background tasks";
    harness.get_by_label(headline).click();
    harness.run();
    let head = harness.get_by_label(headline).rect();
    assert!(head.top() > 400.0, "room left over the strip: {head:?}");

    let list = harness.get_by_label("Task 1").rect().center();
    let last = |harness: &Harness<'_, ChatState>| harness.get_by_label("Task 24").rect().bottom();
    let field = harness.get_by_role(egui::accesskit::Role::MultilineTextInput);
    let composer = field.rect().top();
    assert!(last(&harness) > composer);
    harness.hover_at(list);
    for _ in 0..20 {
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -100.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run();
    }
    assert!(last(&harness) < composer, "the last task scrolls into view");
}

#[test]
fn a_folded_run_keeps_the_agents_at_work_in_view() {
    let agent = |n: usize| {
        let mut agent = bash_call();
        agent.name = "Agent".to_owned();
        agent.status = ToolStatus::Pending;
        agent.subagent = Some(Subagent {
            calls: 2,
            latest: Some(format!("Read {n}.rs")),
        });
        Entry::Tool(agent)
    };
    let mut entries = vec![tool("Grep", "fn main", None)];
    entries.extend((0..5).map(agent));

    let harness = animated(feed(entries));

    assert!(harness.query_by_label("1 more action ›").is_some());
    for n in 0..5 {
        let latest = format!("Read {n}.rs");
        assert!(harness.query_by_label(&latest).is_some(), "{latest}");
    }
}

#[test]
fn a_long_feed_draws_only_the_messages_in_view() {
    let messages = (0..200).map(|n| Entry::Assistant(format!("Message {n}")));
    let mut harness = harness(feed(messages.collect()));
    harness.run();

    assert!(harness.query_by_label("Message 199").is_some());
    assert!(harness.query_by_label("Message 0").is_none());

    let over_feed = harness.get_by_label("Message 199").rect().center();
    for _ in 0..40 {
        harness.event(egui::Event::PointerMoved(over_feed));
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 400.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::default(),
        });
        harness.step();
    }
    harness.run();

    assert!(harness.query_by_label("Message 0").is_some());
    assert!(harness.query_by_label("Message 199").is_none());
}

const PANE_WIDTH: f32 = 700.0;
const COLUMN_PAD: f32 = 16.0;

/// Where a user message drawn after `before` ends: it hangs on the column's right edge.
fn right_of_a_message_after(before: Entry) -> f32 {
    let marker = Entry::User {
        text: "marker".to_owned(),
        images: Vec::new(),
    };
    let harness = harness(feed(vec![before, marker]));
    harness.get_by_label("marker").rect().right()
}

#[test]
fn a_table_stays_inside_the_column() {
    let long = "a sentence long enough to ask for far more than its share of the column";
    let tables = [
        "| A | B | C | D |\n|---|---|---|--:|\n| a | b | c | last |".to_owned(),
        format!("| A | B | C | D | E |\n|---|---|---|---|--:|\n| {long} | {long} | c | d | last |"),
        format!(
            "{}| H |\n{}|--:|\n{}| last |",
            "| h ".repeat(19),
            "|---".repeat(19),
            "| c ".repeat(19)
        ),
    ];
    for table in tables {
        let harness = harness(feed(vec![Entry::Assistant(table)]));
        let right = harness.get_by_label("last").rect().right();
        assert!(right <= PANE_WIDTH - COLUMN_PAD, "{right}");
    }
}

#[test]
fn a_block_wider_than_the_column_leaves_the_next_one_its_width() {
    let fitting = right_of_a_message_after(Entry::Assistant("fits".to_owned()));
    let quote = format!("> {}", "word ".repeat(120));
    assert_eq!(right_of_a_message_after(Entry::Assistant(quote)), fitting);
}

/// The chat of `state` and the messages it sent.
fn sending(state: ChatState) -> Harness<'static, (ChatState, Vec<String>)> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(PANE_WIDTH, 900.0))
        .build_ui_state(
            |ui, (chat, sent): &mut (ChatState, Vec<String>)| {
                let output = chat_view(ui, &Palette::dark(), chat, true);
                sent.extend(output.send.map(|message| message.text));
            },
            (state, Vec::new()),
        );
    harness.run();
    harness
}

#[test]
fn an_option_the_agent_offers_is_sent_as_the_next_message() {
    let mut harness = sending(feed(vec![
        Entry::Assistant("Which language should the script use?".into()),
        Entry::Choices(vec!["Python".into(), "Bash".into()]),
    ]));

    harness.get_by_label("Bash").click();
    harness.run();

    assert_eq!(harness.state().1, ["Bash"]);
}

#[test]
fn an_agent_that_exited_sends_no_option() {
    let mut state = feed(vec![Entry::Choices(vec!["Bash".into()])]);
    state.agent_running = false;
    let mut harness = sending(state);

    harness.get_by_label("Bash").click();
    harness.run();

    assert!(harness.state().1.is_empty());
}
