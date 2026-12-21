//! The opencode contract helm's chat relies on (specs/conversation-agents.md §6),
//! checked on the installed `opencode` — by hand, after each opencode update:
//! `cargo run --example opencode_canary -- [--via <alias>]` (a few cents, the
//! user's default model).
//!
//! opencode is typed into a real helm pane on a scratch git repo, with this
//! build's TUI plugin and a control socket of the canary's own, served by helm's
//! own routing into a conversation store, which the scenarios read and answer.
//! It runs on a private server (`--standalone`) whose every call asks: the
//! user's shared service and config stay untouched.
//! `--via` names how to start it: an alias adding `--auto` asks no permission.
//! Prints PASS / FAIL per scenario.

mod agent_pane;
mod canary;

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Map, Value};

use helm::conversation::agent::Agent;
use helm::conversation::entry::{Entry, ToolStatus};
use helm::conversation::opencode::plugin::{self, CLI_CONFIG_ENV};
use helm::conversation::store::Conversations;
use helm::conversation::wait::{Asker, Button};
use helm::ipc::{self, HookSinks, SOCKET_ENV};
use helm::terminal::pane::Pane;
use helm::terminal::pty::shell_single_quote;
use helm::workflow::runner::{RunnerConfig, WorkflowRunner};

use agent_pane::{entries, last_says, mentions, prompt, screen, session, settled, TURN};
use canary::{check, wait_until, Scenario};

const BOUND: Duration = Duration::from_secs(20);
const NOTE: &str = "NOPE-4417";
/// The config of the private server `--standalone` starts: every call asks,
/// whatever the user's own config allows.
const SERVER_CONFIG_ENV: &str = "OPENCODE_CONFIG_CONTENT";
const ASK_PERMISSIONS: &str = r#"{"permission":"ask"}"#;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let via = match args.as_slice() {
        [flag, alias] if flag == "--via" => alias.clone(),
        [] => "command opencode".to_owned(),
        _ => {
            eprintln!("usage: opencode_canary [--via <alias>]");
            std::process::exit(2);
        }
    };
    println!("opencode {}", canary::version("opencode"));
    let mut canary = Canary::start(&via);
    let scenarios: [(&str, Scenario<Canary>); 7] = [
        ("launch", Canary::launch),
        ("text, a tool, text", Canary::text_tool_text),
        ("permission answered by helm", Canary::allowed_by_helm),
        (
            "permission answered in the terminal",
            Canary::answered_in_terminal,
        ),
        ("deny + message", Canary::denied_with_note),
        ("questions", Canary::questions),
        ("new session, exit", Canary::new_and_exit),
    ];
    let passed = canary::run_all(&mut canary, &scenarios);
    canary.finish(passed);
    std::process::exit(if passed { 0 } else { 1 });
}

struct Canary {
    dir: tempfile::TempDir,
    conversations: Conversations,
    pane: Pane,
}

impl Canary {
    fn start(via: &str) -> Self {
        let dir = canary::scratch_repo_in(&std::env::temp_dir());
        let plugin_dir = dir.path().join("opencode-plugin");
        plugin::install(&plugin_dir).unwrap();
        let conversations = Conversations::new(None, std::env::var_os("HOME").unwrap().into());
        let workflows = WorkflowRunner::new(
            RunnerConfig {
                claude: "claude".to_owned(),
            },
            || {},
        );
        ipc::arm_hooks(HookSinks {
            workflows,
            conversations: conversations.clone(),
        });
        let socket = dir.path().join("canary.sock");
        ipc::serve_on(std::os::unix::net::UnixListener::bind(&socket).unwrap());
        let config =
            plugin::cli_config_content(None, plugin::user_cli_config().as_deref(), &plugin_dir);
        let line = format!(
            "export {SOCKET_ENV}={} {CLI_CONFIG_ENV}={} {SERVER_CONFIG_ENV}={}; {via} --standalone",
            shell_single_quote(&socket.to_string_lossy()),
            shell_single_quote(&config),
            shell_single_quote(ASK_PERMISSIONS),
        );
        let pane = agent_pane::agent_pane(&dir.path().join("repo"), &line);
        Self {
            dir,
            conversations,
            pane,
        }
    }

    fn written(&self, file: &str) -> PathBuf {
        self.dir.path().join("repo").join(file)
    }

    fn finish(self, passed: bool) {
        let _ = self.pane.input(b"/exit\r");
        std::thread::sleep(Duration::from_secs(1));
        if passed {
            return;
        }
        println!("scratch kept: {}", self.dir.keep().display());
    }

    fn launch(&mut self) -> Result<(), String> {
        let hello = wait_until(TURN, || self.agent() == Some(Agent::Opencode));
        check(hello, "no hello from helm's plugin with this pane")?;
        check(settled(&self.pane), "opencode's TUI never settled")?;
        prompt(&self.pane, "Reply with the single word ready.");
        let attached = wait_until(TURN, || {
            self.session()
                .is_some_and(|session| session.starts_with("ses_"))
        });
        check(attached, "no attach on the first prompt")?;
        let answered = wait_until(TURN, || self.says("ready"));
        check(answered, "the answer reaches the chat")
    }

    fn text_tool_text(&mut self) -> Result<(), String> {
        let mark = self.entries().len();
        prompt(
            &self.pane,
            "First write one short sentence saying you will list the files. Then run the shell command: ls. Then say Done.",
        );
        let since = self.allowing_until(mark, |since| {
            since.last().is_some_and(
                |entry| matches!(entry, Entry::Assistant(text) if mentions(text, "Done")),
            )
        });
        check(
            since
                .last()
                .is_some_and(|entry| matches!(entry, Entry::Assistant(_))),
            &format!("the turn ends on text: {since:?}"),
        )?;
        let tool = since.iter().position(|entry| {
            matches!(entry, Entry::Tool(call) if call.name == "Bash" && call.status == ToolStatus::Done)
        });
        check(tool.is_some(), "the tool row, succeeded")?;
        let text_before = since[..tool.unwrap()]
            .iter()
            .any(|entry| matches!(entry, Entry::Assistant(_)));
        check(text_before, "text before the tool")
    }

    fn allowed_by_helm(&mut self) -> Result<(), String> {
        let request = self.ask_touch("allowed.txt")?;
        self.answer(request, Button::Allow, None)?;
        let ran = wait_until(TURN, || self.written("allowed.txt").exists());
        check(ran, "the call runs once helm allows it")
    }

    fn answered_in_terminal(&mut self) -> Result<(), String> {
        let request = self.ask_touch("terminal.txt")?;
        self.pane.input(b"\r").unwrap();
        let closed = wait_until(BOUND, || self.waiting() != Some(request));
        check(closed, "permission.replied closes helm's wait")?;
        let ran = wait_until(TURN, || self.written("terminal.txt").exists());
        check(ran, "the call runs once the TUI allows it")
    }

    fn denied_with_note(&mut self) -> Result<(), String> {
        let mark = self.entries().len();
        let request = self.ask_touch("denied.txt")?;
        let note = format!("Not now, reply {NOTE}");
        self.answer(request, Button::DenyWithNote, Some(&note))?;
        let told = wait_until(TURN, || self.says(NOTE));
        let failed = self.entries_since(mark).iter().any(|entry| {
            matches!(entry, Entry::Tool(call) if matches!(call.status, ToolStatus::Declined | ToolStatus::Error))
        });
        check(failed, "the call fails as rejected")?;
        check(!self.written("denied.txt").exists(), "the call did not run")?;
        check(told, "the message reaches the model")
    }

    fn questions(&mut self) -> Result<(), String> {
        prompt(
            &self.pane,
            "Use your question tool to ask me which color I prefer, Red or Blue. Then repeat my answer.",
        );
        let asked = wait_until(TURN, || {
            self.allow_permission();
            self.waiting_form().is_some()
        });
        check(asked, "no form reached helm")?;
        let (request, question) = self.waiting_form().unwrap();
        let mut answers = Map::new();
        answers.insert(question, json!("Blue"));
        self.conversations
            .answer(self.uid(), request, Button::Submit, Some(&answers), None)
            .map_err(|refused| format!("helm's answer refused: {refused:?}"))?;
        let told = wait_until(TURN, || self.says("Blue"));
        check(told, "the answer reaches the model")
    }

    fn new_and_exit(&mut self) -> Result<(), String> {
        let first = self.session().ok_or("no session")?;
        prompt(&self.pane, "/new");
        check(settled(&self.pane), "opencode's TUI never settled")?;
        prompt(&self.pane, "Reply with the single word fresh.");
        let followed = wait_until(TURN, || {
            self.session().is_some_and(|session| session != first)
        });
        let screen = screen(&self.pane);
        check(followed, &format!("attach follows /new:\n{screen}"))?;
        prompt(&self.pane, "/exit");
        let ended = wait_until(BOUND, || {
            self.conversations
                .read(self.uid(), |c| c.ended)
                .unwrap_or(true)
        });
        check(ended, "the chat ends once the TUI exits")
    }

    /// A file written asked of the model, and helm's wait for its permission.
    fn ask_touch(&self, file: &str) -> Result<u64, String> {
        prompt(&self.pane, &format!("Run the shell command: touch {file}"));
        let asked = wait_until(TURN, || self.waiting().is_some());
        let screen = screen(&self.pane);
        check(
            asked,
            &format!("no permission reached helm (an alias adding `--auto`?):\n{screen}"),
        )?;
        Ok(self.waiting().unwrap())
    }

    /// The entries since `mark` once `done`, helm allowing what is asked meanwhile.
    fn allowing_until(&self, mark: usize, done: impl Fn(&[Entry]) -> bool) -> Vec<Entry> {
        wait_until(TURN, || {
            self.allow_permission();
            done(&self.entries_since(mark))
        });
        self.entries_since(mark)
    }

    /// The permission helm waits on, if any, allowed: not a form.
    fn allow_permission(&self) {
        let permission = self
            .conversations
            .read(self.uid(), |c| {
                let wait = c.wait()?;
                matches!(wait.asker, Asker::OpencodePermission { .. }).then_some(wait.request)
            })
            .flatten();
        if let Some(request) = permission {
            let _ = self.answer(request, Button::Allow, None);
        }
    }

    fn answer(&self, request: u64, button: Button, note: Option<&str>) -> Result<(), String> {
        self.conversations
            .answer(self.uid(), request, button, None, note)
            .map_err(|refused| format!("helm's answer refused: {refused:?}"))
    }

    fn uid(&self) -> u64 {
        self.pane.uid().get()
    }

    fn agent(&self) -> Option<Agent> {
        self.conversations.read(self.uid(), |c| c.agent)
    }

    fn session(&self) -> Option<String> {
        session(&self.conversations, &self.pane)
    }

    fn waiting(&self) -> Option<u64> {
        self.conversations
            .read(self.uid(), |c| c.wait().map(|wait| wait.request))
            .flatten()
    }

    /// The form helm waits on, and its first question's text.
    fn waiting_form(&self) -> Option<(u64, String)> {
        self.conversations
            .read(self.uid(), |c| {
                let wait = c.wait()?;
                if !matches!(wait.asker, Asker::OpencodeForm { .. }) {
                    return None;
                }
                let question = first_question(&wait.tool_input)?;
                Some((wait.request, question))
            })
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

fn first_question(input: &Value) -> Option<String> {
    let question = input["questions"].as_array()?.first()?;
    question["question"].as_str().map(str::to_owned)
}
