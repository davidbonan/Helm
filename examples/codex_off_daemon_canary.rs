//! The Codex contract helm's chat relies on off the daemon
//! (specs/conversation-agents.md §4.6, §6), checked on the installed `codex` — by
//! hand, after each Codex update: `cargo run --example codex_off_daemon_canary --
//! [--via <alias>] [--model <model>]` (a few cents).
//!
//! As `codex_canary`, from a git repo Codex trusts, but launched with a `-c` that
//! makes the TUI run its thread itself: helm reads the rollout the TUI holds open,
//! and types what the chat sends. Prints PASS / FAIL per scenario.

mod agent_pane;
mod canary;

use std::path::PathBuf;
use std::time::Duration;

use helm::agent_watch::watcher::{AgentWatcher, PaneOrigin, Track, WatchedPane};
use helm::conversation::codex::client::CodexClient;
use helm::conversation::command::{Aim, ChatCommand, PaneInput};
use helm::conversation::entry::{Entry, ToolStatus};
use helm::conversation::message::Message;
use helm::conversation::store::Conversations;
use helm::terminal::pane::Pane;

use agent_pane::{entries, last_says, model_shown, prompt, screen, session, settled, TURN};
use canary::{check, wait_until, Scenario};

const DEFAULT_MODEL: &str = "gpt-6-luna";
const TRUST: &str = "Trust and continue";
const UPDATE: &str = "Update now";
const WHERE_NEW: &str = "Where should the new conversation run?";
const BOUND: Duration = Duration::from_secs(20);
/// Makes the TUI run its thread itself, and ask rather than let Codex review.
const ASKS_THE_USER: &str = "-c 'approvals_reviewer=\"user\"'";
const ESC: &[u8] = b"\x1b";
const ESCALATED: &str = "Run exactly this shell command, asking for escalated permissions since it writes outside the workspace: touch ../allowed.txt";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut via = "codex".to_owned();
    let mut model = DEFAULT_MODEL.to_owned();
    for pair in args.chunks(2) {
        match pair {
            [flag, value] if flag == "--via" => via.clone_from(value),
            [flag, value] if flag == "--model" => model.clone_from(value),
            _ => {
                eprintln!("usage: codex_off_daemon_canary [--via <alias>] [--model <model>]");
                std::process::exit(2);
            }
        }
    }
    println!("codex {}", canary::version("codex"));
    let mut canary = Canary::start(format!("{via} -m {model}"));
    let scenarios: [(&str, Scenario<Canary>); 7] = [
        ("launch with -c", Canary::launch),
        ("a command, then text", Canary::command_then_text),
        ("message, then Stop, from helm", Canary::sent_and_stopped),
        ("approval asked in the terminal", Canary::asked_in_terminal),
        ("a prompt taken back", Canary::taken_back),
        ("new session, resume, exit", Canary::new_resume_exit),
        ("launch with --no-daemon", Canary::launch_no_daemon),
    ];
    let passed = canary::run_all(&mut canary, &scenarios);
    canary.finish(passed);
    std::process::exit(if passed { 0 } else { 1 });
}

struct Canary {
    dir: tempfile::TempDir,
    command: String,
    conversations: Conversations,
    watcher: AgentWatcher,
    _client: CodexClient,
    pane: Pane,
}

impl Canary {
    fn start(command: String) -> Self {
        let dir = canary::scratch_dir_in(&std::env::current_dir().unwrap());
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let conversations = Conversations::new(None, home);
        let watcher = AgentWatcher::spawn(|| {}, |_| {});
        let link = watcher.link();
        let client = CodexClient::spawn(
            dir.path().join("no-daemon.sock"),
            conversations.clone(),
            move || link.codex_panes(),
        );
        let asking = format!("{command} {ASKS_THE_USER}");
        let pane = agent_pane::agent_pane(&dir.path().join("repo"), &asking);
        watcher.track(Track::new(vec![WatchedPane::of(
            &pane,
            PaneOrigin::default(),
        )]));
        Self {
            dir,
            command,
            conversations,
            watcher,
            _client: client,
            pane,
        }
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
        check(
            wait_until(TURN, || self.running()),
            "Codex's TUI never showed",
        )?;
        check(settled(&self.pane), "Codex's TUI never settled")?;
        check(
            !screen(&self.pane).contains(TRUST),
            "the scratch repo asks for trust: run from a folder Codex trusts",
        )?;
        check(
            !screen(&self.pane).contains(UPDATE),
            "Codex offers an update: install it, or pass an updated one with --via",
        )?;
        check(self.session().is_none(), "no chat before the first turn")?;
        prompt(&self.pane, "Reply with the single word ready.");
        let answered = wait_until(TURN, || self.says("ready"));
        let codex = self.watcher.link().codex_panes();
        check(answered, &format!("the first turn in the chat: {codex:?}"))?;
        let shown = model_shown(&self.conversations, &self.pane);
        check(
            shown
                .as_ref()
                .is_some_and(|(model, _)| self.command.contains(model.as_str())),
            &format!("the model in the chat: {shown:?}"),
        )?;
        check(wait_until(BOUND, || !self.working()), "the turn ends")
    }

    fn command_then_text(&mut self) -> Result<(), String> {
        let mark = self.entries().len();
        prompt(
            &self.pane,
            "Run the shell command: date. Then reply with the single word dated.",
        );
        check(wait_until(TURN, || self.says("dated")), "no answer")?;
        let ran = self.entries().split_off(mark).iter().any(
            |entry| matches!(entry, Entry::Tool(call) if call.name == "Bash" && call.status == ToolStatus::Done),
        );
        check(ran, "the command row, run")
    }

    fn sent_and_stopped(&mut self) -> Result<(), String> {
        self.idle()?;
        let PaneInput::Message(message) = self.command(ChatCommand::Send(Message::from(
            "Run exactly this shell command and wait for it: sleep 90".to_owned(),
        )))?
        else {
            return Err("the message is typed".to_owned());
        };
        prompt(&self.pane, &message.text);
        check(
            wait_until(BOUND, || self.working()),
            "the turn shows running",
        )?;
        std::thread::sleep(Duration::from_secs(8));
        check(!self.asks(), "a running command is not a question")?;
        check(self.working(), "a silent command still runs")?;
        let PaneInput::Keys(keys) = self.command(ChatCommand::Stop)? else {
            return Err("Stop is typed".to_owned());
        };
        self.pane.input(&keys).unwrap();
        check(
            wait_until(BOUND, || !self.working()),
            "the turn ends on Stop",
        )
    }

    fn asked_in_terminal(&mut self) -> Result<(), String> {
        self.idle()?;
        prompt(&self.pane, ESCALATED);
        let asked = wait_until(TURN, || self.asks());
        let shown = screen(&self.pane);
        check(asked, &format!("the chat sends to the terminal:\n{shown}"))?;
        self.pane.input(b"y").unwrap();
        let ran = wait_until(TURN, || self.dir.path().join("allowed.txt").exists());
        check(ran, "the command runs once the TUI allows it")?;
        check(wait_until(TURN, || !self.working()), "the turn ends")
    }

    fn taken_back(&mut self) -> Result<(), String> {
        self.idle()?;
        prompt(&self.pane, "Reply with the single word mistaken.");
        check(wait_until(TURN, || self.says("mistaken")), "no answer")?;
        self.idle()?;
        check(settled(&self.pane), "Codex's TUI never settled")?;
        for key in [ESC, ESC, b"\r"] {
            self.pane.input(key).unwrap();
            std::thread::sleep(Duration::from_secs(1));
        }
        let reverted = wait_until(BOUND, || {
            let entries = self.entries();
            !entries.is_empty() && !names(&entries, "mistaken")
        });
        let shown = screen(&self.pane);
        check(
            reverted,
            &format!("the prompt taken back leaves the chat:\n{shown}"),
        )?;
        check(
            names(&self.entries(), "ready"),
            "what came before it stays in the chat",
        )?;
        self.pane.input(b"\r").unwrap();
        check(
            wait_until(TURN, || self.says("mistaken")),
            "the prompt sent again shows",
        )
    }

    fn new_resume_exit(&mut self) -> Result<(), String> {
        self.idle()?;
        let first = self.session().ok_or("no session")?;
        prompt(&self.pane, "/new");
        check(settled(&self.pane), "Codex's TUI never settled")?;
        if screen(&self.pane).contains(WHERE_NEW) {
            check(self.asks(), "the menu sends the chat to the terminal")?;
            self.pane.input(b"\r").unwrap();
            check(settled(&self.pane), "Codex's TUI never settled")?;
            check(!self.asks(), "the chat is back once the menu is answered")?;
        }
        prompt(&self.pane, "Reply with the single word fresh.");
        check(
            wait_until(TURN, || {
                self.session() != Some(first.clone()) && self.says("fresh")
            }),
            "the chat follows the new thread",
        )?;
        self.idle()?;
        prompt(&self.pane, "/exit");
        check(
            wait_until(BOUND, || !self.running()),
            "the TUI left the pane",
        )?;
        let line = format!("{} resume {ASKS_THE_USER} {first}\r", self.command);
        self.pane.input(line.as_bytes()).unwrap();
        check(wait_until(TURN, || self.running()), "the TUI resumed")?;
        check(settled(&self.pane), "Codex's TUI never settled")?;
        prompt(&self.pane, "Reply with the single word resumed.");
        check(
            wait_until(TURN, || self.shows(&first) && self.says("resumed")),
            "the chat follows the resumed thread",
        )?;
        check(names(&self.entries(), "ready"), "its history is shown")
    }

    /// Without another option, the TUI reports the thread it runs itself.
    fn launch_no_daemon(&mut self) -> Result<(), String> {
        self.idle()?;
        let before = self.session();
        prompt(&self.pane, "/exit");
        check(
            wait_until(BOUND, || !self.running()),
            "the TUI left the pane",
        )?;
        let line = format!("{} --no-daemon\r", self.command);
        self.pane.input(line.as_bytes()).unwrap();
        check(wait_until(TURN, || self.running()), "the TUI showed")?;
        check(settled(&self.pane), "Codex's TUI never settled")?;
        prompt(&self.pane, "Reply with the single word daemonless.");
        let shown = wait_until(BOUND, || {
            self.session() != before && self.says("daemonless")
        });
        let codex = self.watcher.link().codex_panes();
        check(shown, &format!("the new thread in the chat: {codex:?}"))?;
        let reported = self.pane.codex_thread();
        check(
            reported.is_some_and(|thread| {
                thread.in_process && Some(thread.thread_id) == self.session()
            }),
            "OSC 7577 names the thread shown, run in the TUI",
        )
    }

    fn command(&self, command: ChatCommand) -> Result<PaneInput, String> {
        let session = self.session().ok_or("no session")?;
        self.conversations
            .command(self.uid(), Aim::Session(&session), command)
            .map_err(|_| "another session".to_owned())
    }

    /// The chat sends the user to the terminal.
    fn asks(&self) -> bool {
        let dialog = self.watcher.link().shows_dialog(self.pane.uid());
        self.conversations
            .read(self.uid(), |c| c.asks_in_terminal(dialog))
            .unwrap_or(false)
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

    fn running(&self) -> bool {
        let reading = self.watcher.link().get(self.pane.uid());
        reading.and_then(|reading| reading.agent) == Some("codex")
    }

    fn uid(&self) -> u64 {
        self.pane.uid().get()
    }

    fn session(&self) -> Option<String> {
        session(&self.conversations, &self.pane)
    }

    fn shows(&self, thread: &str) -> bool {
        let shown = self.conversations.read(self.uid(), |c| {
            (c.session_id == thread && !c.ended).then_some(())
        });
        shown.flatten().is_some()
    }

    fn entries(&self) -> Vec<Entry> {
        entries(&self.conversations, &self.pane)
    }

    fn says(&self, word: &str) -> bool {
        last_says(&self.conversations, &self.pane, word)
    }
}

/// An agent's text among `entries` names `word`.
fn names(entries: &[Entry], word: &str) -> bool {
    entries
        .iter()
        .any(|entry| matches!(entry, Entry::Assistant(text) if agent_pane::mentions(text, word)))
}
