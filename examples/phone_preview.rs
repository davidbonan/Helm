//! The phone page against a fake agent, for the iOS simulator (.claude/skills/mobile):
//! `cargo run --example phone_preview -- [--light] [--loopback] [--relay] [-- <agent command>...]` prints
//! the pairing URL; a command after `--` runs in the first pane, e.g. `claude --resume <id>`.
//! `--relay` also runs a local `helm-relay` serving this checkout's page and prints its pairing URL.
//! The **+** sheet launches the fake agent (as *Claude Code*) in a throwaway directory;
//! its session starts two seconds later.
//! Every pane's files (§7.3) are those of the directory the preview runs in.
//! Three more fake `claude` panes have a conversation fed by fake hooks
//! (specs/conversation.md §4): one waits on a permission, one is working, one is at
//! rest with Claude Code's suggested prompt. Two fake `codex` panes have one too: one
//! waits on two approvals after a message it refused, one asks in its terminal.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::Receiver;
use helm::agent_watch::claude_status::SessionStatus;
use helm::agent_watch::watcher::{AgentWatcher, PaneOrigin, Track, WatchedPane};
use helm::agents::Agent;
use helm::conversation::agent::Agent as ChatAgent;
use helm::conversation::capabilities::Capabilities;
use helm::conversation::event::FeedEvent;
use helm::conversation::link::AgentLink;
use helm::conversation::message::Message;
use helm::conversation::store::{Asked, Conversations, Delivery, Opened};
use helm::conversation::wait::Asker;
use helm::remote::launch::{LaunchTarget, LaunchTargets, LaunchedPane, Launcher};
use helm::remote::registry::{ExposedPane, PhoneProject, Registry};
use helm::remote::relay::RelayClient;
use helm::remote::server::{PhoneServer, PhoneServices};
use helm::terminal::pane::Pane;
use helm::theme;
use portable_pty::CommandBuilder;
use serde_json::{json, Value};

/// A full-screen agent (alt screen, like Claude Code) with a colored transcript, echoing its input.
const SESSION_START: Duration = Duration::from_secs(2);

const FAKE_AGENT: &str = r#"#include <unistd.h>
#include <string.h>
static void say(const char *s) { write(1, s, strlen(s)); }
int main(void) {
  say("\033]2;\342\234\263 Fix the phone keyboard glitch\007");
  say("\033[?1049h\033[H");
  say("\033[38;5;173m*\033[0m \033[1mWelcome to Claude Code\033[0m\r\n\r\n");
  say("\033[2m> \033[0mfix the phone keyboard glitch\r\n\r\n");
  say("\033[38;5;173m*\033[0m Reading \033[1msrc/remote/assets/app.js\033[0m\r\n");
  say("  \033[32m+ 12\033[0m \033[31m- 3\033[0m lines\r\n\r\n");
  say("\033[36mDo you want to apply this edit?\033[0m\r\n");
  say("  \033[1m1. Yes\033[0m\r\n  2. No, and tell Claude what to do\r\n\r\n");
  char b[256]; ssize_t n;
  while ((n = read(0, b, sizeof b)) > 0) write(1, b, n);
  return 0;
}
"#;

/// Claude Code at work: its status line redrawn every 100 ms, enough output for the
/// watcher's working badge; input swallowed.
const BUSY_AGENT: &str = r#"#include <string.h>
#include <termios.h>
#include <unistd.h>
int main(void) {
  struct termios raw;
  tcgetattr(0, &raw);
  cfmakeraw(&raw);
  tcsetattr(0, TCSANOW, &raw);
  const char *title = "\033]2;\342\240\202 Run the chat tests\007";
  write(1, title, strlen(title));
  const char *frames[] = {"\r\033[2K* Running the chat tests (esc to interrupt)",
                          "\r\033[2K+ Running the chat tests (esc to interrupt)"};
  for (int i = 0;; i++) {
    write(1, frames[i % 2], strlen(frames[i % 2]));
    usleep(100000);
  }
}
"#;

/// Codex asking something, as its title tells.
const ASKING_CODEX: &str = r#"#include <string.h>
#include <unistd.h>
int main(void) {
  const char *title = "\033]2;[ ! ] Action Required | helm-studio\007";
  write(1, title, strlen(title));
  pause();
}
"#;

const CODEX_THREAD: &str = "01a298ac-c973-77f2-80e8-79d5e8ab7bde";

fn compile_agent(dir: &Path) -> PathBuf {
    compile(dir, "claude", FAKE_AGENT)
}

/// A binary named `claude`, so the agent watcher reads it as Claude Code.
fn compile(dir: &Path, name: &str, code: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let source = dir.join(format!("{name}.c"));
    std::fs::write(&source, code).unwrap();
    let bin = dir.join(name);
    let status = std::process::Command::new("cc")
        .arg("-o")
        .arg(&bin)
        .arg(&source)
        .status()
        .expect("cc compiles the fake agent");
    assert!(status.success(), "fake agent compilation failed");
    bin
}

/// The fields every hook input carries, for session `name` of the preview.
fn hook(name: &str, event: &str, fields: Value) -> Value {
    let cwd = std::env::current_dir().unwrap();
    let mut input = json!({
        "hook_event_name": event,
        "session_id": name,
        "cwd": cwd,
        "transcript_path": format!("/tmp/{name}-config/projects/p/{name}.jsonl"),
    });
    input
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    input
}

fn prompt(text: &str) -> (&'static str, Value) {
    ("UserPromptSubmit", json!({"prompt": text}))
}

fn text(id: &str, text: &str) -> (&'static str, Value) {
    (
        "MessageDisplay",
        json!({"message_id": id, "index": 0, "final": true, "delta": text}),
    )
}

fn call(id: &str, name: &str, input: Value) -> (&'static str, Value) {
    (
        "PreToolUse",
        json!({"tool_use_id": id, "tool_name": name, "tool_input": input}),
    )
}

fn done(id: &str, response: Value) -> (&'static str, Value) {
    (
        "PostToolUse",
        json!({"tool_use_id": id, "tool_response": response}),
    )
}

fn failed(id: &str) -> (&'static str, Value) {
    (
        "PostToolUseFailure",
        json!({"tool_use_id": id, "error": "1 test failed", "is_interrupt": false}),
    )
}

/// A turn that exercises the feed: a pasted image, grouped tool rows (one reading
/// an image), a question answered, markdown with links, code and an image path.
fn conversation(shot: &Path) -> Vec<(&'static str, Value)> {
    let question = json!({"questions": [{
        "question": "Where should the feed rest?", "header": "Scroll", "multiSelect": false,
        "options": [{"label": "At the bottom", "description": ""}, {"label": "Where I left it", "description": ""}]
    }]});
    vec![
        prompt("[Image #1] The phone feed jumps when a tool finishes. Here is what I see — can you fix it?"),
        text("m1", "Let me look at how the feed scrolls first."),
        call("t1", "Read", json!({"file_path": "src/remote/assets/app.js"})),
        done("t1", json!({})),
        call("t2", "Grep", json!({"pattern": "scrollTop"})),
        done("t2", json!({})),
        call("t3", "Read", json!({"file_path": "specs/conversation.md"})),
        done("t3", json!({})),
        call("t4", "Read", json!({"file_path": "assets/brand/icons/icon-256.png"})),
        done("t4", json!({})),
        call("t5", "Edit", json!({"file_path": "src/remote/assets/app.js", "old_string": "a", "new_string": "b"})),
        done("t5", json!({})),
        call("t6", "Bash", json!({"command": "cargo test --test it chat", "description": "Run the chat tests"})),
        failed("t6"),
        call("q1", "AskUserQuestion", question.clone()),
        done("q1", json!({"answers": {"Where should the feed rest?": "At the bottom"}})),
        text("m2", &format!(concat!(
            "The feed now **sticks to the bottom** unless you scroll up — see `src/remote/assets/app.js:42` ",
            "and the [spec](specs/conversation.md). WebKit's notes: https://webkit.org/blog/\n\n",
            "```js\nfeed.scrollTop = feed.scrollHeight;\n```\n\n",
            "Your screenshot: {}. The avatar used in the README is assets/brand/github-avatar.png."
        ), shot.display())),
        text("summary", concat!(
            "# Summary\n\n## What changed\n\n### Feed\n\n",
            "| File | Lines | State |\n|------|------:|-------|\n",
            "| `src/remote/assets/app.js` | 42 | ~~draft~~ done |\n",
            "| specs/conversation.md | 7 | done |\n\n",
            "#### Next\n\nRun the tests on the iPhone."
        )),
        ("Stop", json!({})),
        prompt("Run the chat tests again."),
    ]
}

/// A turn over with work left behind: a shell that ended, a shell and an agent
/// still running, a scheduled prompt.
fn background_work() -> Vec<(&'static str, Value)> {
    let shell = |command: &str, description: &str| json!({"command": command, "description": description, "run_in_background": true});
    let running = json!([
        {"id": "bg2", "type": "shell", "status": "running", "description": "Run the UI e2e tests"},
        {"id": "ag1", "type": "subagent", "status": "running", "description": "Survey sidebar agent badges"},
    ]);
    vec![
        call(
            "b1",
            "Bash",
            shell("cargo check --tests", "Type-check the crate and its tests"),
        ),
        done("b1", json!({"backgroundTaskId": "bg1"})),
        call(
            "b2",
            "Bash",
            shell("cargo test --test it ui", "Run the UI e2e tests"),
        ),
        done("b2", json!({"backgroundTaskId": "bg2"})),
        call(
            "a1",
            "Agent",
            json!({"description": "Survey sidebar agent badges", "subagent_type": "general-purpose"}),
        ),
        (
            "SubagentStart",
            json!({"agent_id": "ag1", "agent_type": "general-purpose"}),
        ),
        done("a1", json!({"status": "async_launched", "agentId": "ag1"})),
        (
            "PreToolUse",
            json!({"agent_id": "ag1", "tool_use_id": "s1", "tool_name": "Read",
                   "tool_input": {"file_path": "src/ui/repo_sidebar.rs"}}),
        ),
        text("m4", "Started. I'll report as each one lands."),
        (
            "Stop",
            json!({"background_tasks": running, "session_crons": []}),
        ),
        prompt(concat!(
            "<task-notification>\n<task-id>bg1</task-id>\n<tool-use-id>b1</tool-use-id>\n",
            "<status>completed</status>\n<summary>Background command \"Type-check the crate ",
            "and its tests\" completed (exit code 0)</summary>\n</task-notification>"
        )),
        text(
            "m5",
            "The type-check is clean. Still waiting on the e2e run and the survey.",
        ),
        (
            "Stop",
            json!({"background_tasks": running,
                   "session_crons": [{"id": "c1", "schedule": "*/30 * * * *", "recurring": true,
                                      "prompt": "check the deploy"}]}),
        ),
    ]
}

/// Claude's files for the session `name` that process `pid` runs: what its status
/// line shows — auto at half its window, or plan nearly full.
fn write_status_line(config: &Path, pid: u32, name: &str) {
    let (mode, cache_read) = if name == "waiting" {
        ("auto", 225_000)
    } else {
        ("plan", 386_000)
    };
    let session = json!({"sessionId": name, "cwd": std::env::current_dir().unwrap()});
    let transcript = [
        json!({"type": "api-request", "querySource": "repl_main_thread", "params": {"output_config": {"effort": "high"}}}),
        json!({"type": "assistant", "message": {"model": "claude-opus-5-5", "usage": {"input_tokens": 2, "cache_read_input_tokens": cache_read}}}),
        json!({"type": "permission-mode", "permissionMode": mode}),
    ]
    .map(|entry| format!("{entry}\n"))
    .concat();
    for (path, text) in [
        (format!("sessions/{pid}.json"), session.to_string()),
        (format!("projects/preview/{name}.jsonl"), transcript),
        (
            "settings.json".to_owned(),
            r#"{"autoCompactWindow": 450000}"#.to_owned(),
        ),
    ] {
        let file = config.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
}

/// The preview's Codex: what the phone asks of it is printed.
struct PrintedLink;

impl AgentLink for PrintedLink {
    fn answer(&self, decision: Value) -> bool {
        eprintln!("codex answered: {decision}");
        true
    }

    fn interrupt(&self, session: &str) {
        eprintln!("codex interrupted: {session}");
    }

    fn send(&self, _session: &str, message: Message) -> Option<Message> {
        eprintln!("codex sent: {}", message.text);
        None
    }
}

/// A Codex thread of `capabilities` in the middle of a turn.
fn open_codex(conversations: &Conversations, pane: u64, capabilities: Capabilities) {
    let user = |prompt: &str| FeedEvent::UserPrompt {
        prompt: prompt.to_owned(),
        images: Vec::new(),
    };
    let text = |id: &str, text: &str| FeedEvent::Text {
        message_id: id.to_owned(),
        text: text.to_owned(),
    };
    let ran = json!({"command": "cargo test --test it codex"});
    let history = vec![
        user("Why does the Codex chat go idle during a long command?"),
        text("c1", "I'll run the Codex tests first."),
        FeedEvent::tool_start("c2".to_owned(), "Bash", Some(&ran)),
        FeedEvent::ToolDone {
            tool_use_id: "c2".to_owned(),
            answers: None,
            spawned: Default::default(),
        },
        text(
            "c3",
            "The badge reads the terminal, which stays **silent** while a command runs.",
        ),
        FeedEvent::Stop,
        user("Fix it"),
    ];
    conversations.open_session(
        pane,
        Opened {
            agent: ChatAgent::Codex,
            capabilities,
            session_id: CODEX_THREAD.to_owned(),
            cwd: std::env::current_dir().unwrap(),
            history: Some(history),
            running: true,
            link: Arc::new(PrintedLink),
        },
    );
    let status = SessionStatus {
        model: Some("gpt-6.3-astra".to_owned()),
        effort: Some("high".to_owned()),
        ..SessionStatus::default()
    };
    conversations.tell_status(pane, CODEX_THREAD, status);
}

/// A message Codex refused, then two approvals it asks at once.
fn refuse_then_ask(conversations: &Conversations, pane: u64) {
    let refused = FeedEvent::MessageRefused {
        text: "And the opencode one".to_owned(),
        images: Vec::new(),
    };
    let said = ChatAgent::Codex.did_not_take("the thread is draining");
    for event in [refused, FeedEvent::CommandFailed { said }] {
        conversations.apply(pane, CODEX_THREAD, &event);
    }
    for (id, command) in [(1, "touch ../outside.txt"), (2, "rm ../outside.txt")] {
        let asked = Asked {
            tool_name: "Bash".to_owned(),
            tool_input: json!({"command": command, "description": "Writes outside the workspace"}),
            asker: Asker::Codex {
                rpc_id: json!(id),
                for_session: true,
            },
            tool_use_id: None,
        };
        conversations.ask(pane, CODEX_THREAD, asked);
    }
}

/// The 5 h window half gone, the weekly one nearly used up.
fn usage_limits() -> (&'static str, Value) {
    let in_hours = |hours: u64| {
        let at = std::time::SystemTime::now() + std::time::Duration::from_secs(hours * 3600);
        at.duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
    };
    (
        "UsageLimits",
        json!({"limits": [
            {"window": "five_hour", "used_percent": 48, "resets_at_ms": in_hours(2)},
            {"window": "seven_day", "used_percent": 86.5, "resets_at_ms": in_hours(76)},
        ]}),
    )
}

/// Feeds session `name` to pane `pane`; a permission request waits on its own
/// thread and prints the phone's decision.
fn deliver(conversations: &Conversations, pane: u64, name: &str, events: Vec<(&str, Value)>) {
    for (event, fields) in events {
        match conversations.deliver(pane, &hook(name, event, fields)) {
            Delivery::Taken => {}
            Delivery::Wait { decision, .. } => {
                std::thread::spawn(move || {
                    eprintln!("decision: {:?}", decision.recv());
                });
            }
        }
    }
}

/// No UI adopts a launched pane in the preview: it is kept here, its Claude
/// session starting after a moment as a real one does.
fn start_sessions(conversations: &Conversations, launches: &Receiver<LaunchedPane>) {
    let mut kept = Vec::new();
    for launched in launches {
        std::thread::sleep(SESSION_START);
        let events = vec![("SessionStart", json!({"source": "startup"}))];
        deliver(conversations, launched.pane.uid().get(), "launched", events);
        kept.push(launched);
    }
}

fn exposed(pane: &Pane, project: &str, tab: &str, worktree: &Path) -> ExposedPane {
    ExposedPane {
        uid: pane.uid(),
        project: project.to_owned(),
        branch: Some("main".to_owned()),
        tab: tab.to_owned(),
        line_stats: (0, 0),
        worktree: worktree.to_path_buf(),
        handle: pane.handle(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (flags, command) = match args.iter().position(|arg| arg == "--") {
        Some(split) => (&args[..split], &args[split + 1..]),
        None => (&args[..], &[][..]),
    };
    let has = |flag: &str| flags.iter().any(|arg| arg == flag);
    let dir = tempfile::tempdir().unwrap();
    let bin = compile_agent(dir.path());
    // In the worktree, as helm spawns a pane: the paths they print resolve against it.
    let in_worktree = |program: &std::ffi::OsStr| {
        let mut command = CommandBuilder::new(program);
        command.cwd(std::env::current_dir().unwrap());
        command
    };
    let fake = || in_worktree(bin.as_os_str());
    let first = match command {
        [program, rest @ ..] => {
            let mut real = in_worktree(program.as_ref());
            real.args(rest);
            real
        }
        [] => fake(),
    };
    let mut panes: Vec<Pane> = [first, fake(), fake()]
        .into_iter()
        .map(|cmd| Pane::from_command(cmd, 40, 60, || {}).unwrap())
        .collect();
    let shot = dir.path().join("feed-shot.png");
    std::fs::copy("assets/brand/github-social-preview.png", &shot).unwrap();
    let conversations = Conversations::new(None, std::env::var_os("HOME").unwrap().into());
    for (name, agent) in [
        ("waiting", FAKE_AGENT),
        ("working", BUSY_AGENT),
        ("suggesting", FAKE_AGENT),
    ] {
        let bin = compile(&dir.path().join(name), "claude", agent);
        let config = dir.path().join(name).join(".claude-perso");
        let mut command = in_worktree(bin.as_os_str());
        command.env("CLAUDE_CONFIG_DIR", &config);
        let pane = Pane::from_command(command, 40, 60, || {}).unwrap();
        write_status_line(&config, pane.shell_pid().unwrap(), name);
        // Earlier turns: more than the 40 entries sent first, so scrolling up pages them in.
        let mut events = vec![("SessionStart", json!({"source": "startup"}))];
        if name == "waiting" {
            for turn in 1..=30 {
                events.push(prompt(&format!("Earlier question {turn}")));
                events.push(text(
                    &format!("e{turn}"),
                    &format!("Earlier answer {turn}."),
                ));
                events.push(("Stop", json!({})));
            }
        }
        events.extend(conversation(&shot));
        events.push(usage_limits());
        if name == "waiting" {
            let spike = json!({"command": "echo spike > spike.txt", "description": "Write \"spike\" into spike.txt"});
            events.push(call("t7", "Bash", spike.clone()));
            events.push((
                "PermissionRequest",
                json!({"tool_name": "Bash", "tool_input": spike, "permission_suggestions": [
                    {"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "echo:*"}],
                     "behavior": "allow", "destination": "localSettings"}
                ]}),
            ));
        } else if name == "working" {
            events.push(text("m3", "Running them now."));
        } else {
            events.push(text("m3", "The parser is fixed."));
            events.extend(background_work());
            events.push((
                "PromptSuggestion",
                json!({"text": "add a test for the parser"}),
            ));
        }
        deliver(&conversations, pane.uid().get(), name, events);
        panes.push(pane);
    }
    let quiet = compile(&dir.path().join("codex-daemon"), "codex", FAKE_AGENT);
    let asking = compile(&dir.path().join("codex-alone"), "codex", ASKING_CODEX);
    for (bin, capabilities) in [
        (quiet, Capabilities::CODEX),
        (asking, Capabilities::CODEX_OFF_DAEMON),
    ] {
        let pane = Pane::from_command(in_worktree(bin.as_os_str()), 40, 60, || {}).unwrap();
        open_codex(&conversations, pane.uid().get(), capabilities);
        panes.push(pane);
    }
    refuse_then_ask(&conversations, panes[6].uid().get());
    let watcher = AgentWatcher::spawn(|| {}, |_| {});
    watcher.track(Track::new(
        panes
            .iter()
            .map(|pane| WatchedPane::of(pane, PaneOrigin::default()))
            .collect(),
    ));
    let registry = Registry::default();
    registry.attach_conversations(conversations.clone());
    let cwd = std::env::current_dir().unwrap();
    let avoda = dir.path().join("avoda");
    let dirty = |pane: ExposedPane| ExposedPane {
        line_stats: (48, 12),
        ..pane
    };
    registry.publish(
        vec![
            dirty(exposed(&panes[0], "helm-studio", "Tab 1", &cwd)),
            dirty(exposed(&panes[1], "helm-studio", "Tab 2", &cwd)),
            exposed(&panes[2], "avoda", "Tab 1", &avoda),
            dirty(exposed(&panes[3], "helm-studio", "Chat waiting", &cwd)),
            dirty(exposed(&panes[4], "helm-studio", "Chat working", &cwd)),
            dirty(exposed(&panes[5], "helm-studio", "Chat suggesting", &cwd)),
            exposed(&panes[6], "helm-studio", "Codex asking", &cwd),
            exposed(&panes[7], "helm-studio", "Codex off the daemon", &cwd),
        ],
        Some(watcher.link()),
        theme::preset("helm", !has("--light")),
    );
    let target = |name: &str, project: &str, branch: &str, worktree: bool| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        LaunchTarget::new(path, project.to_owned(), Some(branch.to_owned()), worktree)
    };
    let fake_command = bin.display().to_string();
    registry.publish_targets(LaunchTargets {
        entries: vec![
            target("helm-studio", "helm-studio", "main", false),
            target("phone-launch", "helm-studio", "feat/phone-launch", true),
            target("avoda", "avoda", "develop", false),
        ],
        agents: vec![
            Agent::new("Claude Code", &fake_command),
            Agent::new("Codex", &fake_command),
        ],
    });
    registry.publish_projects(vec![
        PhoneProject {
            root: cwd.clone(),
            name: "helm-studio".to_owned(),
            hidden: false,
            entries: vec![
                cwd,
                dir.path().join("helm-studio"),
                dir.path().join("phone-launch"),
            ],
        },
        PhoneProject {
            root: avoda.clone(),
            name: "avoda".to_owned(),
            hidden: false,
            entries: vec![avoda],
        },
        PhoneProject {
            root: dir.path().join("billing"),
            name: "billing".to_owned(),
            hidden: true,
            entries: Vec::new(),
        },
    ]);
    let (launcher, launches) = Launcher::channel(|| {});
    std::thread::spawn(move || start_sessions(&conversations, &launches));
    let services = PhoneServices::unpersisted(registry, launcher);
    let relay = has("--relay").then(|| start_relay(&services));
    let server = if has("--loopback") {
        PhoneServer::start_on_address([127, 0, 0, 1].into(), services).expect("bind the loopback")
    } else {
        PhoneServer::start(services).expect("a LAN address, like the real phone")
    };
    println!("{}", server.offer_pairing().expect("a bound server"));
    if let Some((client, _pages)) = &relay {
        println!("{}", client.offer_pairing());
    }
    for pane in &panes {
        println!("#/pane/{}", pane.uid().get());
    }
    loop {
        std::thread::park();
    }
}

/// A `helm-relay` on the loopback serving `src/remote/assets` as this version's page
/// (specs/relay.md §11, dev builds), its allowlist holding this Mac's room only.
fn start_relay(services: &PhoneServices) -> (RelayClient, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let page = dir.path().join("pages").join(env!("CARGO_PKG_VERSION"));
    std::fs::create_dir_all(&page).unwrap();
    for asset in std::fs::read_dir("src/remote/assets").unwrap() {
        let asset = asset.unwrap();
        if asset.file_type().unwrap().is_file() {
            std::fs::copy(asset.path(), page.join(asset.file_name())).unwrap();
        }
    }
    let secret = services.devices.edit(|book| book.relay.room_secret());
    let rooms = dir.path().join("rooms");
    std::fs::write(&rooms, format!("{}\n", helm_relay::room_id(&secret))).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let config = helm_relay::server::Config::new(dir.path().join("pages"), rooms);
    std::thread::spawn(move || helm_relay::server::serve(listener, config));
    let client = RelayClient::start_at(&format!("ws://{address}"), services.clone())
        .expect("the relay client starts");
    (client, dir)
}
