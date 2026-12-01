//! The phone page against a fake agent, for the iOS simulator (.claude/skills/mobile):
//! `cargo run --example phone_preview -- [--light] [--loopback] [-- <agent command>...]` prints
//! the pairing URL; a command after `--` runs in the first pane, e.g. `claude --resume <id>`.
//! The **+** sheet launches the fake agent (as *Claude Code*) in a throwaway directory.
//! Every pane's files (§7.3) are those of the directory the preview runs in.
//! Two more fake `claude` panes have a conversation (specs/conversation.md §8): one
//! waits on a permission menu, the other is working.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use helm::agent_watch::claude_session::project_dir_name;
use helm::agent_watch::probe;
use helm::agent_watch::watcher::{AgentWatcher, PaneOrigin, Track, WatchedPane};
use helm::agents::Agent;
use helm::remote::launch::{LaunchTarget, LaunchTargets, Launcher};
use helm::remote::registry::{ExposedPane, PhoneProject, Registry};
use helm::remote::server::{PhoneServer, PhoneServices};
use helm::terminal::pane::Pane;
use helm::theme;
use portable_pty::CommandBuilder;
use serde_json::{json, Value};

/// A full-screen agent (alt screen, like Claude Code) with a colored transcript, echoing its input.
const FAKE_AGENT: &str = r#"#include <unistd.h>
#include <string.h>
static void say(const char *s) { write(1, s, strlen(s)); }
int main(void) {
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

/// A Claude Code screen copied from `argv[1]`, input swallowed (raw mode: nothing echoed).
const CHAT_AGENT: &str = r#"#include <fcntl.h>
#include <termios.h>
#include <unistd.h>
int main(int argc, char **argv) {
  struct termios raw;
  tcgetattr(0, &raw);
  cfmakeraw(&raw);
  tcsetattr(0, TCSANOW, &raw);
  char b[4096]; ssize_t n;
  write(1, "\033[H\033[2J", 7);
  int screen = open(argv[1], O_RDONLY);
  while ((n = read(screen, b, sizeof b)) > 0) write(1, b, n);
  while (read(0, b, sizeof b) > 0) {}
  return 0;
}
"#;

const PERMISSION_SCREEN: &str =
    include_str!("../tests/fixtures/conversation/screens/permission.txt");
const WORKING_SCREEN: &str = include_str!("../tests/fixtures/conversation/screens/working.txt");
/// A 1×1 PNG, as Claude Code stores an image pasted with its bytes.
const PIXEL_PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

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

/// A fake `claude` drawing `screen`, its session files under `config` like Claude Code's.
fn chat_pane(dir: &Path, name: &str, screen: &str) -> (Pane, PathBuf) {
    let bin = compile(&dir.join(name), "claude", CHAT_AGENT);
    let screen_file = dir.join(format!("{name}.screen"));
    std::fs::write(&screen_file, screen.trim_end().replace('\n', "\r\n")).unwrap();
    let config = dir.join(format!("{name}-config"));
    let mut command = CommandBuilder::new(bin);
    command.arg(&screen_file);
    command.env("CLAUDE_CONFIG_DIR", &config);
    command.cwd(std::env::current_dir().unwrap());
    (Pane::from_command(command, 40, 60, || {}).unwrap(), config)
}

/// Writes the session file of the pane's `claude` process and its transcript.
fn write_session(pane: &Pane, config: &Path, id: &str, lines: &[Value]) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let pid = loop {
        let found = pane
            .foreground_pgid()
            .and_then(probe::foreground_agent_pid)
            .map(|(pid, _)| pid);
        match found {
            Some(pid) => break pid,
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            None => panic!("the fake claude never reached the foreground"),
        }
    };
    let cwd = std::env::current_dir().unwrap();
    let sessions = config.join("sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    let session = json!({ "pid": pid, "sessionId": id, "cwd": cwd });
    std::fs::write(sessions.join(format!("{pid}.json")), session.to_string()).unwrap();
    let project = config.join("projects").join(project_dir_name(&cwd));
    std::fs::create_dir_all(&project).unwrap();
    let transcript: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(project.join(format!("{id}.jsonl")), transcript).unwrap();
}

fn user(content: Value) -> Value {
    json!({"type": "user", "message": {"role": "user", "content": content}})
}

fn assistant(content: Value) -> Value {
    json!({"type": "assistant", "message": {"role": "assistant", "content": content}})
}

/// Claude Code's `isMeta` line naming where the last message's pasted image came from.
fn image_source(path: &Path) -> Value {
    let mut line =
        user(json!([{"type": "text", "text": format!("[Image: source: {}]", path.display())}]));
    line["isMeta"] = json!(true);
    line
}

fn tool_use(id: &str, name: &str, input: Value) -> Value {
    assistant(json!([{"type": "tool_use", "id": id, "name": name, "input": input}]))
}

fn tool_result(id: &str, content: Value, is_error: bool) -> Value {
    user(
        json!([{"type": "tool_result", "tool_use_id": id, "content": content, "is_error": is_error}]),
    )
}

/// A turn that exercises the feed: an attached image outside the worktree, grouped
/// tool rows (one reading an image), a question answered, markdown with links and code.
fn conversation(shot: &Path) -> Vec<Value> {
    let image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": PIXEL_PNG}});
    let mut answered = tool_result("q1", json!("User answered."), false);
    answered["toolUseResult"] =
        json!({"answers": {"Where should the feed rest?": "At the bottom"}});
    vec![
        user(
            json!([{"type": "text", "text": "[Image #1] The phone feed jumps when a tool finishes. Here is what I see — can you fix it?"}, image]),
        ),
        image_source(shot),
        assistant(json!([{"type": "text", "text": "Let me look at how the feed scrolls first."}])),
        tool_use(
            "t1",
            "Read",
            json!({"file_path": "src/remote/assets/app.js"}),
        ),
        tool_result("t1", json!("…"), false),
        tool_use("t2", "Grep", json!({"pattern": "scrollTop"})),
        tool_result("t2", json!("…"), false),
        tool_use("t3", "Read", json!({"file_path": "specs/conversation.md"})),
        tool_result("t3", json!("…"), false),
        tool_use(
            "t4",
            "Read",
            json!({"file_path": "assets/brand/icons/icon-256.png"}),
        ),
        tool_result("t4", json!([image]), false),
        tool_use(
            "t5",
            "Edit",
            json!({"file_path": "src/remote/assets/app.js", "old_string": "a", "new_string": "b"}),
        ),
        tool_result("t5", json!("…"), false),
        tool_use(
            "t6",
            "Bash",
            json!({"command": "cargo test --test it chat", "description": "Run the chat tests"}),
        ),
        tool_result("t6", json!("error: 1 test failed"), true),
        tool_use(
            "q1",
            "AskUserQuestion",
            json!({"questions": [{
                "question": "Where should the feed rest?", "header": "Scroll", "multiSelect": false,
                "options": [{"label": "At the bottom", "description": ""}, {"label": "Where I left it", "description": ""}]
            }]}),
        ),
        answered,
        assistant(json!([{"type": "text", "text": concat!(
            "The feed now **sticks to the bottom** unless you scroll up — see `src/remote/assets/app.js:42` ",
            "and the [spec](specs/conversation.md). WebKit's notes: https://webkit.org/blog/\n\n",
            "```js\nfeed.scrollTop = feed.scrollHeight;\n```\n\n",
            "The avatar used in the README is assets/brand/github-avatar.png."
        )}])),
        user(json!("Run the chat tests again.")),
    ]
}

fn exposed(pane: &Pane, project: &str, tab: &str, worktree: &Path) -> ExposedPane {
    ExposedPane {
        uid: pane.uid(),
        project: project.to_owned(),
        branch: Some("main".to_owned()),
        tab: tab.to_owned(),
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
    // Earlier turns: more than the 40 entries sent first, so scrolling up pages them in.
    let mut waiting_lines: Vec<Value> = (1..=30)
        .flat_map(|turn| {
            [
                user(json!(format!("Earlier question {turn}"))),
                assistant(json!([{"type": "text", "text": format!("Earlier answer {turn}.")}])),
            ]
        })
        .collect();
    waiting_lines.extend(conversation(&shot));
    waiting_lines.push(tool_use(
        "t7",
        "Bash",
        json!({"command": "echo spike > spike.txt", "description": "Write \"spike\" into spike.txt"}),
    ));
    let mut working_lines = conversation(&shot);
    working_lines.push(assistant(
        json!([{"type": "text", "text": "Running them now."}]),
    ));
    for (name, screen, lines) in [
        ("waiting", PERMISSION_SCREEN, waiting_lines),
        ("working", WORKING_SCREEN, working_lines),
    ] {
        let (pane, config) = chat_pane(dir.path(), name, screen);
        write_session(&pane, &config, name, &lines);
        panes.push(pane);
    }
    let watcher = AgentWatcher::spawn(|| {}, |_| {});
    watcher.track(Track::new(
        panes
            .iter()
            .map(|pane| WatchedPane::of(pane, PaneOrigin::default()))
            .collect(),
    ));
    let registry = Registry::default();
    let cwd = std::env::current_dir().unwrap();
    let avoda = dir.path().join("avoda");
    registry.publish(
        vec![
            exposed(&panes[0], "helm-studio", "Tab 1", &cwd),
            exposed(&panes[1], "helm-studio", "Tab 2", &cwd),
            exposed(&panes[2], "avoda", "Tab 1", &avoda),
            exposed(&panes[3], "helm-studio", "Chat waiting", &cwd),
            exposed(&panes[4], "helm-studio", "Chat working", &cwd),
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
    // Launched panes wait here forever: no UI adopts them in the preview.
    let (launcher, _launches) = Launcher::channel(|| {});
    let services = PhoneServices::unpersisted(registry, launcher);
    let server = if has("--loopback") {
        PhoneServer::start_on_address([127, 0, 0, 1].into(), services).expect("bind the loopback")
    } else {
        PhoneServer::start(services).expect("a LAN address, like the real phone")
    };
    println!("{}", server.offer_pairing().expect("a bound server"));
    for pane in &panes {
        println!("#/pane/{}", pane.uid().get());
    }
    loop {
        std::thread::park();
    }
}
