//! The opencode contract helm's chat relies on (specs/conversation-agents.md §6),
//! checked on the installed `opencode` — by hand, after each opencode update:
//! `cargo run --example opencode_canary -- [--via <alias>] [--on <server>]` (a few
//! cents, the user's default model).
//!
//! opencode is typed into a real helm pane on a scratch git repo, with this
//! build's TUI plugin and a control socket of the canary's own, served by helm's
//! own routing into a conversation store, which the scenarios read and answer.
//! It runs on a private server (`--standalone`) whose every call asks: the
//! user's shared service and config stay untouched. `--on shared` runs the short
//! list on a background service of its own, `--on custom` on an `opencode serve`
//! reached by `--server`, both in private XDG folders (opencode's free model).
//! `--via` names how to start it: an alias adding `--auto` asks no permission.
//! Prints PASS / FAIL per scenario.

mod agent_pane;
mod canary;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde_json::{json, Map, Value};

use helm::conversation::agent::Agent;
use helm::conversation::command::{Aim, ChatCommand};
use helm::conversation::entry::{Entry, ToolStatus};
use helm::conversation::opencode::plugin::{self, CLI_CONFIG_ENV};
use helm::conversation::store::Conversations;
use helm::conversation::wait::{Asker, Button};
use helm::ipc::server::Sinks;
use helm::ipc::{self, SOCKET_ENV};
use helm::terminal::pane::Pane;
use helm::terminal::pty::shell_single_quote;
use helm::workflow::runner::{RunnerConfig, WorkflowRunner};

use agent_pane::{
    context_shown, entries, last_says, mentions, model_shown, prompt, screen, session, settled,
    user_messages, TURN,
};
use canary::{check, wait_until, Scenario};

const BOUND: Duration = Duration::from_secs(20);
const MODELS_MENU: &str = "/models";
const ESC: &[u8] = b"\x1b";
const CLEAR_FIELD: &[u8] = b"\x15";
const NOTE: &str = "NOPE-4417";
/// The config of the private server `--standalone` starts: every call asks,
/// whatever the user's own config allows.
const SERVER_CONFIG_ENV: &str = "OPENCODE_CONFIG_CONTENT";
const ASK_PERMISSIONS: &str = r#"{"permission":"ask"}"#;

const PASSWORD: &str = "canary";

/// The server the TUI talks to.
#[derive(Clone, Copy, PartialEq)]
enum Server {
    Standalone,
    Shared,
    Custom,
}

/// What `--via` and `--on` ask, by default plain `opencode --standalone`.
fn asked(args: &[String]) -> Option<(String, Server)> {
    let mut via = "command opencode".to_owned();
    let mut server = Server::Standalone;
    for pair in args.chunks(2) {
        match pair {
            [flag, alias] if flag == "--via" => via.clone_from(alias),
            [flag, on] if flag == "--on" => {
                server = match on.as_str() {
                    "standalone" => Server::Standalone,
                    "shared" => Server::Shared,
                    "custom" => Server::Custom,
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    Some((via, server))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((via, server)) = asked(&args) else {
        eprintln!("usage: opencode_canary [--via <alias>] [--on standalone|shared|custom]");
        std::process::exit(2);
    };
    println!("opencode {}", canary::version("opencode"));
    let mut canary = Canary::start(via, server);
    let every_server: [(&str, Scenario<Canary>); 5] = [
        ("launch", Canary::launch),
        ("a menu opened in the terminal", Canary::menu_in_terminal),
        ("permission answered by helm", Canary::allowed_by_helm),
        ("stop", Canary::stopped_by_helm),
        ("open permission after a reconnection", Canary::reconnected),
    ];
    let standalone: [(&str, Scenario<Canary>); 11] = [
        ("text, a tool, text", Canary::text_tool_text),
        ("the context used", Canary::context_told),
        ("a command of the user's own", Canary::own_command),
        ("a prompt undone in the terminal", Canary::undone),
        ("a compaction", Canary::compacted),
        (
            "permission answered in the terminal",
            Canary::answered_in_terminal,
        ),
        ("deny + message", Canary::denied_with_note),
        ("questions", Canary::questions),
        ("questions dismissed in the terminal", Canary::dismissed),
        ("subagent", Canary::subagent),
        (
            "new session, exit, the first one again",
            Canary::new_exit_and_back,
        ),
    ];
    let mut passed = canary::run_all(&mut canary, &every_server);
    if server == Server::Standalone {
        passed &= canary::run_all(&mut canary, &standalone);
    }
    canary.finish(passed);
    std::process::exit(if passed { 0 } else { 1 });
}
struct Canary {
    /// How to start opencode again in the pane.
    launch: String,
    server: Server,
    /// The `opencode serve` of `--on custom`.
    serving: Option<Child>,
    dir: tempfile::TempDir,
    conversations: Conversations,
    pane: Pane,
}

impl Canary {
    fn start(via: String, server: Server) -> Self {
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
        ipc::server::arm_sinks(Sinks {
            workflows,
            children: Default::default(),
            hosted: Default::default(),
            conversations: conversations.clone(),
        });
        let socket = dir.path().join("canary.sock");
        ipc::server::serve_on(std::os::unix::net::UnixListener::bind(&socket).unwrap());
        let config =
            plugin::cli_config_content(None, plugin::user_cli_config().as_deref(), &plugin_dir);
        let mut env = vec![
            (SOCKET_ENV, socket.to_string_lossy().into_owned()),
            (CLI_CONFIG_ENV, config),
            (SERVER_CONFIG_ENV, ASK_PERMISSIONS.to_owned()),
        ];
        let port = free_port();
        let mut serving = None;
        let launch = match server {
            Server::Standalone => format!("{via} --standalone"),
            Server::Shared => {
                env.extend(private_folders(dir.path(), port));
                via
            }
            Server::Custom => {
                env.extend(private_folders(dir.path(), port));
                env.push(("OPENCODE_PASSWORD", PASSWORD.to_owned()));
                serving = Some(serve(&dir.path().join("repo"), &env, port));
                format!("{via} --server http://127.0.0.1:{port}")
            }
        };
        let exports: String = env
            .iter()
            .map(|(name, value)| format!(" {name}={}", shell_single_quote(value)))
            .collect();
        let line = format!("export{exports}; {launch}");
        let pane = agent_pane::agent_pane(&dir.path().join("repo"), &line);
        Self {
            launch,
            server,
            serving,
            dir,
            conversations,
            pane,
        }
    }

    fn written(&self, file: &str) -> PathBuf {
        self.dir.path().join("repo").join(file)
    }

    fn finish(mut self, passed: bool) {
        prompt(&self.pane, "/exit");
        std::thread::sleep(Duration::from_secs(1));
        if self.server == Server::Shared {
            prompt(&self.pane, "command opencode service stop");
            std::thread::sleep(Duration::from_secs(3));
        }
        if let Some(serving) = &mut self.serving {
            let _ = serving.kill();
            let _ = serving.wait();
        }
        if passed {
            return;
        }
        println!("scratch kept: {}", self.dir.keep().display());
    }

    fn launch(&mut self) -> Result<(), String> {
        let hello = wait_until(TURN, || self.agent() == Some(Agent::Opencode));
        check(hello, "no hello from helm's plugin with this pane")?;
        check(settled(&self.pane), "opencode's TUI never settled")?;
        self.say("Reply with the single word ready.")?;
        let attached = wait_until(TURN, || {
            self.session()
                .is_some_and(|session| session.starts_with("ses_"))
        });
        check(attached, "no attach on the first prompt")?;
        let answered = wait_until(TURN, || self.says("ready"));
        check(answered, "the answer reaches the chat")?;
        let (model, effort) =
            model_shown(&self.conversations, &self.pane).ok_or("no model in the chat")?;
        let screen = screen(&self.pane);
        check(
            screen.contains(&model) && screen.contains(&effort),
            &format!("the chat shows {model} {effort}, the TUI:\n{screen}"),
        )
    }

    fn menu_in_terminal(&mut self) -> Result<(), String> {
        let idle = wait_until(TURN, || !self.working());
        check(idle, "the turn before never ended")?;
        let asks = || {
            self.conversations
                .read(self.uid(), |c| c.asks_in_terminal(false))
                .unwrap_or(false)
        };
        check(!asks(), "no menu is open yet")?;
        prompt(&self.pane, MODELS_MENU);
        check(
            wait_until(BOUND, asks),
            "the menu sends the chat to the terminal",
        )?;
        self.pane.input(ESC).unwrap();
        check(
            wait_until(BOUND, || !asks()),
            "the chat is back once the menu closes",
        )
    }

    fn text_tool_text(&mut self) -> Result<(), String> {
        let mark = self.say("First write one short sentence saying you will list the files. Then run the shell command: ls. Then say Done.")?;
        let since = self.allowing_until(mark, |since| {
            !self.working()
                && since.last().is_some_and(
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

    fn context_told(&mut self) -> Result<(), String> {
        let told = wait_until(BOUND, || {
            context_shown(&self.conversations, &self.pane)
                .is_some_and(|(used, window)| used > 0 && used < window)
        });
        let context = context_shown(&self.conversations, &self.pane);
        check(told, &format!("no context in the chat: {context:?}"))
    }

    fn own_command(&mut self) -> Result<(), String> {
        let mark = self.say("!echo from-the-user")?;
        let ran = wait_until(BOUND, || {
            self.entries_since(mark).iter().any(|entry| {
                matches!(entry, Entry::Tool(call) if call.name == "Bash" && call.status == ToolStatus::Done)
            })
        });
        self.pane.input(ESC).unwrap();
        check(
            ran,
            &format!("no command row: {:?}", self.entries_since(mark)),
        )
    }

    fn undone(&mut self) -> Result<(), String> {
        self.say("Reply with the single word wrong.")?;
        check(
            wait_until(TURN, || self.says("wrong")),
            "no answer to the prompt",
        )?;
        self.say("/undo")?;
        check(settled(&self.pane), "opencode's TUI never settled")?;
        self.pane.input(CLEAR_FIELD).unwrap();
        self.say("Reply with the single word right.")?;
        let replaced = wait_until(TURN, || self.says("right"));
        let messages = user_messages(&self.conversations, &self.pane);
        check(replaced, "no answer after the undo")?;
        check(
            !messages.iter().any(|message| mentions(message, "wrong")),
            &format!("the undone prompt stays: {messages:?}"),
        )
    }

    fn compacted(&mut self) -> Result<(), String> {
        self.say("/compact")?;
        let shown = wait_until(TURN, || {
            matches!(self.entries().last(), Some(Entry::Compacted))
        });
        check(
            shown,
            &format!("no compaction in the chat: {:?}", self.entries().last()),
        )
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
        self.say("Use your question tool to ask me which color I prefer, Red or Blue. Then repeat my answer.")?;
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

    fn dismissed(&mut self) -> Result<(), String> {
        self.say("Use your question tool to ask me which animal I prefer, Cat or Dog.")?;
        let asked = wait_until(TURN, || {
            self.allow_permission();
            self.waiting_form().is_some()
        });
        check(asked, "no form reached helm")?;
        std::thread::sleep(Duration::from_secs(1));
        self.pane.input(b"\x1b").unwrap();
        let closed = wait_until(BOUND, || self.waiting_form().is_none());
        check(closed, "form.cancelled closes helm's questions")
    }

    fn stopped_by_helm(&mut self) -> Result<(), String> {
        let request = self.ask("sleep 100")?;
        self.answer(request, Button::Allow, None)?;
        std::thread::sleep(Duration::from_secs(3));
        let session = self.session().ok_or("no session")?;
        self.conversations
            .command(self.uid(), Aim::Session(&session), ChatCommand::Stop)
            .map_err(|_| "the pane left its session")?;
        check(
            wait_until(BOUND, || !self.working()),
            "the turn ends on helm's Stop",
        )
    }

    /// The plugin's file rewritten: the TUI loads it again, which drops its
    /// connection and makes a new one, a permission open meanwhile.
    fn reconnected(&mut self) -> Result<(), String> {
        let before = self.ask("touch reconnected.txt")?;
        let plugin = self.dir.path().join("opencode-plugin/tui.js");
        let source = std::fs::read_to_string(&plugin).unwrap();
        std::fs::write(&plugin, format!("{source}\n// reloaded\n")).unwrap();
        let asked = wait_until(BOUND, || {
            self.waiting().is_some_and(|request| request != before)
        });
        check(asked, "the open permission reaches the new connection")?;
        let request = self.waiting().unwrap();
        self.answer(request, Button::Allow, None)?;
        let ran = wait_until(TURN, || self.written("reconnected.txt").exists());
        check(ran, "the call runs once helm allows it")
    }

    fn subagent(&mut self) -> Result<(), String> {
        let mark = self.say(
            "Use your subagent tool to have a subagent run the shell command: ls. Then say Done.",
        )?;
        let counted = |entries: &[Entry]| {
            entries.iter().any(|entry| {
                matches!(entry, Entry::Tool(call) if call.subagent.as_ref().is_some_and(|agent| agent.calls > 0))
            })
        };
        let since = self.allowing_until(mark, |since| counted(since) && !self.working());
        check(
            counted(&since),
            &format!("the subagent's calls count on its row: {since:?}"),
        )
    }

    fn new_exit_and_back(&mut self) -> Result<(), String> {
        let first = self.session().ok_or("no session")?;
        prompt(&self.pane, "/new");
        check(settled(&self.pane), "opencode's TUI never settled")?;
        self.say("Reply with the single word fresh.")?;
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
        check(ended, "the chat ends once the TUI exits")?;
        prompt(&self.pane, &format!("{} -s {first}", self.launch));
        let back = wait_until(TURN, || {
            self.conversations
                .read(self.uid(), |c| c.session_id == first && !c.ended)
                .unwrap_or(false)
                && !self.entries().is_empty()
        });
        check(
            back,
            "the first session is a live chat again, its history read",
        )
    }

    /// A file written asked of the model, and helm's wait for its permission.
    fn ask_touch(&self, file: &str) -> Result<u64, String> {
        self.ask(&format!("touch {file}"))
    }

    /// `command` asked of the model, and helm's wait for its permission.
    fn ask(&self, command: &str) -> Result<u64, String> {
        self.say(&format!("Run the shell command: {command}"))?;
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

    fn working(&self) -> bool {
        self.conversations
            .read(self.uid(), |c| c.feed.is_working())
            .unwrap_or(false)
    }

    /// `text` typed once the turn before is over: typed before, it is queued, or
    /// answers what the TUI asks. The entries held then come back counted: those
    /// after are this turn's.
    fn say(&self, text: &str) -> Result<usize, String> {
        let idle = wait_until(TURN, || !self.working() && self.waiting().is_none());
        check(idle, "the turn before never ended")?;
        let mark = self.entries().len();
        prompt(&self.pane, text);
        Ok(mark)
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

fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    listener.local_addr().unwrap().port()
}

/// opencode's folders under `dir`: its background service there listens on `port`,
/// away from the user's.
fn private_folders(dir: &Path, port: u16) -> Vec<(&'static str, String)> {
    let folder = |name: &str| {
        let folder = dir.join("xdg").join(name);
        std::fs::create_dir_all(folder.join("opencode")).unwrap();
        folder.to_string_lossy().into_owned()
    };
    let config = folder("config");
    let service = Path::new(&config).join("opencode/service.json");
    std::fs::write(service, json!({ "port": port }).to_string()).unwrap();
    vec![
        ("XDG_CONFIG_HOME", config),
        ("XDG_DATA_HOME", folder("data")),
        ("XDG_STATE_HOME", folder("state")),
        ("XDG_CACHE_HOME", folder("cache")),
    ]
}

/// The server the user would run themselves, reached by `--server`, once it listens.
fn serve(repo: &Path, env: &[(&str, String)], port: u16) -> Child {
    let serving = Command::new("opencode")
        .args(["serve", "--port", &port.to_string()])
        .envs(env.iter().map(|(name, value)| (name, value)))
        .current_dir(repo)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("opencode serve");
    let listens = wait_until(BOUND, || {
        std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
    });
    assert!(listens, "opencode serve never listened on {port}");
    serving
}
