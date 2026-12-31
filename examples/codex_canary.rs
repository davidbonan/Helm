//! The Codex contract helm's chat relies on (specs/conversation-agents.md §6),
//! checked on the installed `codex` — by hand, after each Codex update:
//! `cargo run --example codex_canary -- [--via <alias>] [--model <model>]`
//! (a few cents).
//!
//! Run it inside a git repo Codex trusts (helm's own checkout): its scratch folder
//! is made there, under that trust, and the canary never answers Codex's trust
//! screen (that writes the user's config).
//!
//! Codex is typed into a real helm pane (its env, its OSC 7577 sniffer) on a
//! scratch folder, watched by helm's agent watcher; helm's own client follows
//! it on the user's daemon into a conversation store, which the scenarios read
//! and answer. The approvals ask for the user as reviewer on the canary's own
//! thread, whatever the user's config says. Prints PASS / FAIL per scenario.

mod agent_pane;
mod canary;
mod codex_tui;

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};

use helm::agent_watch::watcher::{AgentWatcher, PaneOrigin, Track, WatchedPane};
use helm::agent_watch::AgentBadge;
use helm::conversation::agent::Agent;
use helm::conversation::codex::app_server::{self, AppServer, Incoming};
use helm::conversation::codex::client::CodexClient;
use helm::conversation::command::{Aim, ChatCommand, PaneInput};
use helm::conversation::entry::{Entry, ToolStatus};
use helm::conversation::message::Message;
use helm::conversation::store::Conversations;
use helm::conversation::wait::Button;
use helm::terminal::pane::Pane;

use agent_pane::{
    context_shown, entries, last_says, mentions, model_shown, prompt, screen, session, settled,
    user_messages, TURN,
};
use canary::{check, wait_until, Scenario};

const DEFAULT_MODEL: &str = "gpt-6-luna";
/// What `/new` asks in a git worktree; its first option keeps the folder.
const WHERE_NEW: &str = "Where should the new conversation run?";
/// Typed in the TUI and never sent.
const DRAFT: &str = "DRAFT-XYZ";
const ESC: &[u8] = b"\x1b";
const CLEAR_FIELD: &[u8] = b"\x15";
/// Switches Codex between its modes.
const SHIFT_TAB: &[u8] = b"\x1b[Z";
const PLAN_MODE: &str = "Plan mode";
const BOUND: Duration = Duration::from_secs(20);
/// Written outside the repo: the sandbox makes Codex ask to run it.
const ESCALATED: &str = "Run exactly this shell command, asking for escalated permissions since it writes outside the workspace: touch ../{file}";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut via = "codex".to_owned();
    let mut model = DEFAULT_MODEL.to_owned();
    for pair in args.chunks(2) {
        match pair {
            [flag, value] if flag == "--via" => via.clone_from(value),
            [flag, value] if flag == "--model" => model.clone_from(value),
            _ => {
                eprintln!("usage: codex_canary [--via <alias>] [--model <model>]");
                std::process::exit(2);
            }
        }
    }
    println!("codex {}", canary::version("codex"));
    let mut canary = Canary::start(format!("{via} -m {model}"), model);
    let scenarios: [(&str, Scenario<Canary>); 14] = [
        ("launch through an alias", Canary::launch),
        (
            "the model shown, then its new effort",
            Canary::model_followed,
        ),
        ("text, a command, text", Canary::text_command_text),
        ("the context used", Canary::context_told),
        (
            "a prompt taken back in the terminal",
            Canary::taken_back_in_terminal,
        ),
        ("a compaction", Canary::compacted),
        (
            "message from helm, the TUI's draft kept",
            Canary::sent_by_helm,
        ),
        (
            "message in a turn, then Stop, from helm",
            Canary::steered_and_stopped,
        ),
        ("the TUI's settings kept", Canary::settings_kept),
        ("new session, resume, exit", Canary::new_resume_exit),
        ("launch flag (-s workspace-write)", Canary::launch_flag),
        ("permission answered by helm", Canary::allowed_by_helm),
        (
            "permission answered in the terminal",
            Canary::answered_in_terminal,
        ),
        ("deny", Canary::denied),
    ];
    let passed = canary::run_all(&mut canary, &scenarios);
    canary.finish(passed);
    std::process::exit(if passed { 0 } else { 1 });
}

struct Canary {
    dir: tempfile::TempDir,
    command: String,
    model: String,
    conversations: Conversations,
    watcher: AgentWatcher,
    _client: CodexClient,
    pane: Pane,
    first_thread: Option<String>,
}

impl Canary {
    fn start(command: String, model: String) -> Self {
        let dir = canary::scratch_dir_in(&std::env::current_dir().unwrap());
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let conversations = Conversations::new(None, home.clone());
        let watcher = AgentWatcher::spawn(|| {}, |_| {});
        let link = watcher.link();
        let client = CodexClient::spawn(
            app_server::socket_path(&home),
            conversations.clone(),
            move || link.codex_panes(),
        );
        let pane = agent_pane::agent_pane(&dir.path().join("repo"), &command);
        let mut canary = Self {
            dir,
            command,
            model,
            conversations,
            watcher,
            _client: client,
            pane,
            first_thread: None,
        };
        canary.watch_pane();
        canary
    }

    fn watch_pane(&mut self) {
        let watched = WatchedPane::of(&self.pane, PaneOrigin::default());
        self.watcher.track(Track {
            conversations: Some(self.conversations.clone()),
            ..Track::new(vec![watched])
        });
    }

    fn finish(self, passed: bool) {
        if passed {
            let _ = self.pane.input(b"/exit\r");
            std::thread::sleep(Duration::from_secs(1));
            return;
        }
        println!("scratch kept: {}", self.dir.keep().display());
    }

    fn launch(&mut self) -> Result<(), String> {
        let shown = wait_until(TURN, || self.running());
        check(shown, "Codex's TUI never showed")?;
        codex_tui::ready(&self.pane)?;
        prompt(&self.pane, "Reply with the single word ready.");
        let reported = wait_until(TURN, || self.pane.codex_thread().is_some());
        let screen = screen(&self.pane);
        check(
            reported,
            &format!("no OSC 7577 after the first turn:\n{screen}"),
        )?;
        let thread = self.pane.codex_thread().unwrap();
        check(!thread.in_process, "the thread runs on the daemon")?;
        let followed = wait_until(BOUND, || self.session() == Some(thread.thread_id.clone()));
        check(followed, "helm follows the reported thread")?;
        let agent = self.conversations.read(self.uid(), |c| c.agent);
        check(agent == Some(Agent::Codex), "a Codex chat")?;
        self.first_thread = Some(thread.thread_id);
        let answered = wait_until(TURN, || self.says("ready"));
        let entries = self.entries();
        check(
            answered,
            &format!("the agent's answer reaches the chat: {entries:?}"),
        )
    }

    /// The effort set on the thread as the TUI's `/model` sets it, without its write
    /// to the user's config.
    fn model_followed(&mut self) -> Result<(), String> {
        self.idle()?;
        let shown = |effort: &str| {
            let shown = model_shown(&self.conversations, &self.pane);
            shown == Some((self.model.clone(), effort.to_owned()))
        };
        for effort in ["high", "low"] {
            self.set_on_the_thread(json!({"effort": effort}))?;
            check(
                wait_until(BOUND, || shown(effort)),
                &format!("{effort} not in the chat"),
            )?;
            let status_line = format!(" {effort} · ");
            let in_the_tui = wait_until(BOUND, || screen(&self.pane).contains(&status_line));
            check(in_the_tui, &format!("{effort} not in the TUI"))?;
        }
        Ok(())
    }

    fn text_command_text(&mut self) -> Result<(), String> {
        let mark = self.entries().len();
        prompt(
            &self.pane,
            "First write one short sentence saying you will check the date. Then run the shell command: date. Then say Done.",
        );
        let done = wait_until(TURN, || {
            self.entries_since(mark).last().is_some_and(
                |entry| matches!(entry, Entry::Assistant(text) if mentions(text, "Done")),
            )
        });
        let since = self.entries_since(mark);
        check(done, &format!("the turn ends on Done: {since:?}"))?;
        let command = since.iter().position(|entry| {
            matches!(entry, Entry::Tool(call) if call.name == "Bash" && call.status == ToolStatus::Done)
        });
        let text_before = since[..command.unwrap_or(0)]
            .iter()
            .any(|entry| matches!(entry, Entry::Assistant(_)));
        check(command.is_some(), "the command row, run")?;
        check(text_before, "text before the command")
    }

    fn context_told(&mut self) -> Result<(), String> {
        let context = context_shown(&self.conversations, &self.pane);
        check(
            context.is_some_and(|(used, window)| used > 0 && used < window),
            &format!("no context in the chat: {context:?}"),
        )
    }

    fn taken_back_in_terminal(&mut self) -> Result<(), String> {
        self.idle()?;
        prompt(&self.pane, "Reply with the single word wrong.");
        check(
            wait_until(TURN, || self.says("wrong")),
            "no answer to the prompt",
        )?;
        self.idle()?;
        let before = user_messages(&self.conversations, &self.pane);
        for key in [ESC, ESC, b"\r"] {
            check(settled(&self.pane), "Codex's TUI never settled")?;
            self.pane.input(key).unwrap();
        }
        let gone = wait_until(BOUND, || {
            user_messages(&self.conversations, &self.pane) == before[..before.len() - 1]
        });
        let screen = screen(&self.pane);
        self.pane.input(CLEAR_FIELD).unwrap();
        check(gone, &format!("the prompt stays in the chat:\n{screen}"))
    }

    fn compacted(&mut self) -> Result<(), String> {
        self.idle()?;
        prompt(&self.pane, "/compact");
        let shown = wait_until(TURN, || {
            matches!(self.entries().last(), Some(Entry::Compacted))
        });
        check(
            shown,
            &format!("no compaction in the chat: {:?}", self.entries().last()),
        )
    }

    fn sent_by_helm(&mut self) -> Result<(), String> {
        self.idle()?;
        self.pane.input(DRAFT.as_bytes()).unwrap();
        self.send("Reply with the single word helmsent.")?;
        check(wait_until(TURN, || self.says("helmsent")), "no answer")?;
        let shown = wait_until(BOUND, || {
            let screen = screen(&self.pane);
            screen.contains("single word helmsent") && screen.contains(DRAFT)
        });
        let screen = screen(&self.pane);
        self.pane.input(CLEAR_FIELD).unwrap();
        check(
            shown,
            &format!("the TUI shows the message and its draft:\n{screen}"),
        )
    }

    fn steered_and_stopped(&mut self) -> Result<(), String> {
        self.idle()?;
        let mark = self.entries().len();
        self.send("Run exactly this shell command and wait for it: sleep 90")?;
        let running = wait_until(TURN, || {
            self.entries_since(mark)
                .iter()
                .any(|entry| matches!(entry, Entry::Tool(_)))
        });
        check(running, "the command never ran")?;
        self.send("Then say plum")?;
        let steered = wait_until(BOUND, || {
            self.entries_since(mark)
                .iter()
                .any(|entry| matches!(entry, Entry::User { text, .. } if text == "Then say plum"))
        });
        check(steered, "the message joins the running turn")?;
        check(self.working(), "the turn runs on")?;
        self.command(ChatCommand::Stop)?;
        let ended = wait_until(BOUND, || !self.working());
        check(ended, "the turn ends on helm's Stop")?;
        let shown = wait_until(BOUND, || screen(&self.pane).contains("interrupted"));
        check(shown, "the TUI says it was interrupted")
    }

    /// Plan mode set in the TUI and nothing sent since: helm's message runs in it.
    fn settings_kept(&mut self) -> Result<(), String> {
        self.idle()?;
        self.pane.input(SHIFT_TAB).unwrap();
        let shown = wait_until(BOUND, || screen(&self.pane).contains(PLAN_MODE));
        check(shown, "the TUI never showed Plan mode")?;
        self.send("Reply with the single word planned.")?;
        check(wait_until(TURN, || self.says("planned")), "no answer")?;
        let mode = self.last_turn_mode();
        self.pane.input(SHIFT_TAB).unwrap();
        check(
            mode.as_deref() == Some("plan"),
            &format!("helm's turn ran in {mode:?}"),
        )
    }

    fn allowed_by_helm(&mut self) -> Result<(), String> {
        let request = self.ask_escalated("allowed.txt")?;
        let badge = || {
            let reading = self.watcher.link().get(self.pane.uid());
            reading.map(|reading| reading.badge)
        };
        check(
            wait_until(BOUND, || badge() == Some(AgentBadge::Waiting)),
            "the badge does not say Codex needs the user",
        )?;
        self.conversations
            .answer(self.uid(), request, Button::Allow, None, None)
            .map_err(|refused| format!("helm's answer refused: {refused:?}"))?;
        let ran = wait_until(TURN, || self.outside("allowed.txt").exists());
        check(ran, "the command runs once helm allows it")
    }

    fn answered_in_terminal(&mut self) -> Result<(), String> {
        self.ask_escalated("terminal.txt")?;
        self.pane.input(b"y").unwrap();
        let closed = wait_until(BOUND, || self.waiting().is_none());
        check(closed, "serverRequest/resolved closes helm's wait")?;
        let ran = wait_until(TURN, || self.outside("terminal.txt").exists());
        check(ran, "the command runs once the TUI allows it")
    }

    fn denied(&mut self) -> Result<(), String> {
        let request = self.ask_escalated("denied.txt")?;
        self.conversations
            .answer(self.uid(), request, Button::Deny, None, None)
            .map_err(|refused| format!("helm's answer refused: {refused:?}"))?;
        let declined = wait_until(TURN, || {
            self.entries().iter().rev().any(
                |entry| matches!(entry, Entry::Tool(call) if call.status == ToolStatus::Declined),
            )
        });
        check(declined, "the item ends declined")?;
        check(
            !self.outside("denied.txt").exists(),
            "the command did not run",
        )
    }

    fn new_resume_exit(&mut self) -> Result<(), String> {
        let first = self.first_thread.clone().ok_or("no first thread")?;
        prompt(&self.pane, "/new");
        check(settled(&self.pane), "Codex's TUI never settled")?;
        if screen(&self.pane).contains(WHERE_NEW) {
            self.pane.input(b"\r").unwrap();
        }
        let cleared = wait_until(BOUND, || self.pane.codex_thread().is_none());
        let screen = screen(&self.pane);
        check(cleared, &format!("/new clears the report:\n{screen}"))?;
        check(settled(&self.pane), "Codex's TUI never settled")?;
        prompt(&self.pane, "Reply with the single word fresh.");
        let renewed = wait_until(TURN, || {
            self.pane
                .codex_thread()
                .is_some_and(|thread| thread.thread_id != first)
        });
        check(renewed, "a new id after the new thread's first turn")?;
        let second = self.pane.codex_thread().unwrap().thread_id;
        let followed = wait_until(BOUND, || self.session() == Some(second.clone()));
        check(followed, "the chat follows the new thread")?;
        self.exit()?;
        let line = format!("{} resume {first}\r", self.command);
        self.pane.input(line.as_bytes()).unwrap();
        check(
            wait_until(TURN, || self.running()),
            "Codex's TUI never showed",
        )?;
        codex_tui::ready(&self.pane)?;
        let resumed = wait_until(TURN, || {
            self.pane
                .codex_thread()
                .is_some_and(|thread| thread.thread_id == first)
        });
        check(resumed, "`codex resume` reports its id at start")?;
        let followed = wait_until(BOUND, || self.session() == Some(first.clone()));
        check(followed, "the chat follows the resumed thread")
    }

    fn launch_flag(&mut self) -> Result<(), String> {
        self.exit()?;
        let before = self.session();
        let line = format!("{} -s workspace-write\r", self.command);
        self.pane.input(line.as_bytes()).unwrap();
        let shown = wait_until(TURN, || self.running());
        check(shown, "Codex's TUI never showed")?;
        codex_tui::ready(&self.pane)?;
        prompt(&self.pane, "Reply with the single word flagged.");
        let followed = wait_until(TURN, || {
            self.session().is_some() && self.session() != before && self.says("flagged")
        });
        check(
            self.pane.codex_thread().is_none(),
            "no OSC 7577 with a launch flag",
        )?;
        check(
            followed,
            "helm finds the thread by the TUI's codex_tui port, and shows it",
        )
    }

    /// The escalated command asked, and helm's wait for it.
    fn ask_escalated(&self, file: &str) -> Result<u64, String> {
        self.idle()?;
        self.review_by_the_user()?;
        self.send(&ESCALATED.replace("{file}", file))?;
        let asked = wait_until(TURN, || self.waiting().is_some());
        check(asked, "no approval reached helm")?;
        Ok(self.waiting().unwrap())
    }

    /// helm's chat sends `text`, which its connection carries.
    fn send(&self, text: &str) -> Result<(), String> {
        self.command(ChatCommand::Send(Message::from(text.to_owned())))
    }

    fn command(&self, command: ChatCommand) -> Result<(), String> {
        let session = self.session().ok_or("no session")?;
        let typed = self
            .conversations
            .command(self.uid(), Aim::Session(&session), command);
        check(typed == Ok(PaneInput::Nothing), "nothing is typed")
    }

    fn working(&self) -> bool {
        self.conversations
            .read(self.uid(), |c| c.feed.is_working())
            .unwrap_or(false)
    }

    fn idle(&self) -> Result<(), String> {
        check(
            wait_until(TURN, || !self.working()),
            "the turn before never ended",
        )
    }

    /// The collaboration mode of the thread's last turn, as its rollout records it.
    fn last_turn_mode(&self) -> Option<String> {
        let sessions = PathBuf::from(std::env::var_os("HOME")?).join(".codex/sessions");
        let pattern = format!(
            "{}/*/*/*/rollout-*{}*.jsonl",
            sessions.display(),
            self.session()?
        );
        let listed = std::process::Command::new("sh")
            .args(["-c", &format!("cat {pattern}")])
            .output()
            .ok()?;
        let rollout = String::from_utf8_lossy(&listed.stdout).into_owned();
        let turn = rollout
            .lines()
            .rev()
            .find(|line| line.contains("\"turn_context\""))?;
        let turn: Value = serde_json::from_str(turn).ok()?;
        turn.pointer("/payload/collaboration_mode/mode")?
            .as_str()
            .map(str::to_owned)
    }

    /// Codex's own reviewer (`approvals_reviewer = "auto_review"`) would answer
    /// instead of asking: set for this thread only.
    fn review_by_the_user(&self) -> Result<(), String> {
        self.set_on_the_thread(json!({"approvalsReviewer": "user"}))
    }

    fn set_on_the_thread(&self, mut settings: Value) -> Result<(), String> {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let thread = self.session().ok_or("no session")?;
        let mut server = AppServer::connect(&app_server::socket_path(&home))
            .map_err(|_| "no daemon to set the thread on")?;
        settings["threadId"] = json!(thread);
        let id = server
            .request("thread/settings/update", settings)
            .map_err(|_| "the daemon went away")?;
        let set = wait_until(BOUND, || {
            matches!(
                server.receive(),
                Ok(Some(Incoming::Response { id: answered, answer: Ok(_) })) if answered == id
            )
        });
        check(set, "the thread's settings were not set")
    }

    fn exit(&self) -> Result<(), String> {
        prompt(&self.pane, "/exit");
        let cleared = wait_until(BOUND, || self.pane.codex_thread().is_none());
        check(cleared, "/exit clears the report")?;
        let back = wait_until(BOUND, || !self.running());
        check(back, "the TUI left the pane")
    }

    /// The agent watcher sees Codex in the pane's foreground.
    fn running(&self) -> bool {
        let reading = self.watcher.link().get(self.pane.uid());
        reading.and_then(|reading| reading.agent) == Some(Agent::Codex.program())
    }

    fn outside(&self, file: &str) -> PathBuf {
        self.dir.path().join(file)
    }

    fn uid(&self) -> u64 {
        self.pane.uid().get()
    }

    fn session(&self) -> Option<String> {
        session(&self.conversations, &self.pane)
    }

    fn waiting(&self) -> Option<u64> {
        self.conversations
            .read(self.uid(), |c| c.wait().map(|wait| wait.request))
            .flatten()
    }

    fn entries(&self) -> Vec<Entry> {
        entries(&self.conversations, &self.pane)
    }

    fn entries_since(&self, mark: usize) -> Vec<Entry> {
        let mut entries = self.entries();
        entries.split_off(mark.min(entries.len()))
    }

    fn says(&self, word: &str) -> bool {
        last_says(&self.conversations, &self.pane, word)
    }
}
