//! Claude Code's hooks contract (specs/conversation.md §10), checked on the
//! installed `claude` with Haiku — by hand, after each Claude Code update:
//! `cargo run --example claude_canary -- [--via <alias>]` (a few cents).
//!
//! Claude Code runs in tmux on a scratch git repo with helm's plugin and
//! `HELM_PANE`; each hook runs this binary (`hook`), which logs its input then
//! sends it to this canary's own control socket, served by helm's own hook
//! delivery and conversation store. A hook killed by `Esc` logs no release.
//! Prints PASS / FAIL per scenario; a FAIL keeps the scratch directory.

use std::borrow::Cow;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use helm::claude_plugin::{self, PLUGIN_DIRS_ENV};
use helm::conversation::entry::Entry;
use helm::conversation::store::Conversations;
use helm::conversation::wait::Button;
use helm::ipc::{self, HookSinks, Request, Response};
use helm::terminal::pane::PANE_ENV;
use helm::workflow::runner::{RunnerConfig, WorkflowRunner};
use serde_json::{json, Map, Value};

const HOOK_ARG: &str = "hook";
const SOCKET_ENV: &str = "CANARY_SOCKET";
const LOG_ENV: &str = "CANARY_LOG";
const PANE: u64 = 1;
const TMUX_SOCKET: &str = "helm-canary";
const TMUX_SESSION: &str = "canary";
const TURN: Duration = Duration::from_secs(120);
const NOTE: &str = "NOPE-4417";
const AGENT_TOOL: &str = "Agent";
const TRUST: &str = "Yes, I trust this folder";
const TRUSTED: &str = "❯ Yes, I trust this folder";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some(HOOK_ARG) {
        return run_hook();
    }
    let via = match args.as_slice() {
        [flag, alias] if flag == "--via" => alias.clone(),
        [] => "claude".to_owned(),
        _ => {
            eprintln!("usage: claude_canary [--via <alias>]");
            std::process::exit(2);
        }
    };
    std::process::exit(if Canary::start(&via).run() { 0 } else { 1 });
}

/// One hook of Claude Code: logged, delivered, its decision printed, released.
fn run_hook() {
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    let Ok(input) = serde_json::from_str::<Value>(&text) else {
        return;
    };
    let log = PathBuf::from(std::env::var_os(LOG_ENV).unwrap_or_default());
    let pane = std::env::var(PANE_ENV).ok();
    append(&log, json!({"kind": "hook", "pane": pane, "input": input}));
    let request = Request::Hook {
        pane: pane.and_then(|pane| pane.parse().ok()),
        run: None,
        input: input.clone(),
    };
    let socket = PathBuf::from(std::env::var_os(SOCKET_ENV).unwrap_or_default());
    let output = match ipc::request_waiting_at(&socket, &request) {
        Ok(Response::Decision { output }) => output,
        _ => None,
    };
    if let Some(output) = &output {
        println!("{output}");
    }
    append(
        &log,
        json!({"kind": "released", "event": input["hook_event_name"], "output": output}),
    );
}

fn append(log: &Path, mut line: Value) {
    line["at"] = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
        .into();
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
    {
        // Hooks run in parallel: one write per line keeps each line whole.
        let _ = file.write_all(format!("{line}\n").as_bytes());
    }
}

type Scenario = fn(&mut Canary) -> Result<(), String>;

struct Canary {
    dir: tempfile::TempDir,
    log: PathBuf,
    socket: PathBuf,
    command: String,
    conversations: Conversations,
    /// The first session's id, resumed at the end.
    first_session: Option<String>,
}

/// The hook log from a mark on.
struct Since(Vec<Value>);

impl Since {
    fn hooks(&self) -> impl Iterator<Item = &Value> {
        self.0
            .iter()
            .filter(|line| line["kind"] == "hook")
            .map(|line| &line["input"])
    }

    fn hook(&self, event: &str) -> Option<&Value> {
        self.hooks().find(|input| input["hook_event_name"] == event)
    }

    fn position(&self, test: impl Fn(&Value) -> bool) -> Option<usize> {
        self.0.iter().position(test)
    }

    fn hook_at(&self, event: &str) -> Option<usize> {
        self.position(|line| line["kind"] == "hook" && line["input"]["hook_event_name"] == event)
    }

    fn released_at(&self, event: &str) -> Option<usize> {
        self.position(|line| line["kind"] == "released" && line["event"] == event)
    }

    fn released(&self, event: &str) -> Option<&Value> {
        self.released_at(event).map(|at| &self.0[at]["output"])
    }

    fn tool_hook_at(&self, event: &str, tool: &str) -> Option<usize> {
        self.position(|line| {
            line["input"]["hook_event_name"] == event && line["input"]["tool_name"] == tool
        })
    }

    fn tool_hook(&self, event: &str, tool: &str) -> Option<&Value> {
        self.tool_hook_at(event, tool)
            .map(|at| &self.0[at]["input"])
    }

    fn stops(&self) -> impl Iterator<Item = &Value> {
        self.hooks()
            .filter(|input| input["hook_event_name"] == "Stop")
    }

    fn subagent_calls(&self) -> Vec<&Value> {
        self.hooks()
            .filter(|input| {
                input["hook_event_name"] == "PreToolUse" && !input["agent_id"].is_null()
            })
            .collect()
    }

    fn notification_at(&self, task: &str) -> Option<usize> {
        self.position(|line| {
            line["input"]["hook_event_name"] == "UserPromptSubmit"
                && line["input"]["prompt"]
                    .as_str()
                    .is_some_and(|prompt| prompt.contains(&format!("<task-id>{task}</task-id>")))
        })
    }

    fn notification(&self, task: &str) -> Option<&str> {
        self.0[self.notification_at(task)?]["input"]["prompt"].as_str()
    }

    fn stop_after(&self, at: usize) -> Option<&Value> {
        self.0[at..]
            .iter()
            .map(|line| &line["input"])
            .find(|input| input["hook_event_name"] == "Stop")
    }
}

impl Canary {
    fn start(via: &str) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("canary")
            .tempdir()
            .expect("a scratch directory");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [
            &["init", "-q"][..],
            &[
                "-c",
                "user.name=canary",
                "-c",
                "user.email=canary@localhost",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "start",
            ],
        ] {
            Command::new("git")
                .args(args)
                .current_dir(&repo)
                .status()
                .unwrap();
        }
        let exe = std::env::current_exe().unwrap();
        claude_plugin::install(&dir.path().join("plugin"), &exe).unwrap();
        // The account's own default mode (auto, …) would skip the dialogs.
        let command = format!("{via} --model haiku --permission-mode default");
        let conversations = Conversations::new(
            Some(dir.path().join("journal")),
            std::env::var_os("HOME").unwrap().into(),
        );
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
        Self {
            log: dir.path().join("hooks.jsonl"),
            socket,
            command,
            conversations,
            first_session: None,
            dir,
        }
    }

    fn run(mut self) -> bool {
        let version = Command::new("sh")
            .args(["-c", "claude --version"])
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .unwrap_or_default();
        println!("claude {version}");
        let scenarios: [(&str, Scenario); 12] = [
            ("launch through an alias", Self::launch),
            ("text, a Bash call, text", Self::text_bash_text),
            ("a prompt typed while Claude writes", Self::queued_prompt),
            (
                "permission answered in the terminal",
                Self::answered_in_terminal,
            ),
            ("permission, Esc in the terminal", Self::escaped),
            ("deny + message", Self::denied_with_note),
            (
                "questions, one multiSelect, one free answer",
                Self::questions,
            ),
            ("plan approval", Self::plan),
            ("an Agent whose subagent calls a tool", Self::agent),
            (
                "a Bash with run_in_background, left to end",
                Self::background_bash,
            ),
            ("a scheduled prompt (/loop)", Self::scheduled_prompt),
            ("/clear, --resume", Self::clear_and_resume),
        ];
        let mut passed = true;
        for (name, scenario) in scenarios {
            match scenario(&mut self) {
                Ok(()) => println!("PASS  {name}"),
                Err(why) => {
                    passed = false;
                    println!("FAIL  {name}: {why}");
                }
            }
        }
        tmux(&["kill-server"]);
        if passed {
            return true;
        }
        let kept = self.dir.keep();
        println!("hook log kept: {}", kept.join("hooks.jsonl").display());
        false
    }

    fn launch(&mut self) -> Result<(), String> {
        let command = self.command.clone();
        let mark = self.mark();
        self.open_tmux(&command);
        let start = self.wait(mark, TURN, |since| since.hook("SessionStart").is_some());
        let line = start
            .0
            .iter()
            .find(|line| line["input"]["hook_event_name"] == "SessionStart")
            .ok_or("no SessionStart")?;
        check(
            line["pane"].as_str().and_then(|pane| pane.parse().ok()) == Some(PANE),
            "HELM_PANE reaches the hooks",
        )?;
        check(line["input"]["source"] == "startup", "source: startup")?;
        self.first_session = line["input"]["session_id"].as_str().map(str::to_owned);
        std::thread::sleep(Duration::from_secs(3));
        Ok(())
    }

    fn text_bash_text(&mut self) -> Result<(), String> {
        let mark = self.prompt(
            "First write one short sentence saying you will check the date. Then run the bash command: date > now.txt. Then say Done.",
        );
        self.wait_for_hook(mark, "PermissionRequest")?;
        self.answer(Button::Allow, None, None)?;
        let since = self.wait(mark, TURN, |since| since.hook("Stop").is_some());
        let order = [
            "UserPromptSubmit",
            "PreToolUse",
            "PermissionRequest",
            "PostToolUse",
            "Stop",
        ]
        .map(|event| since.hook_at(event));
        check(
            order.iter().all(Option::is_some) && order.windows(2).all(|pair| pair[0] < pair[1]),
            &format!("hook order {order:?}"),
        )?;
        let pre = since.hook("PreToolUse").unwrap();
        let post = since.hook("PostToolUse").unwrap();
        check(
            pre["tool_use_id"] == post["tool_use_id"],
            "same tool_use_id",
        )?;
        let texts = since
            .hooks()
            .filter(|input| input["hook_event_name"] == "MessageDisplay")
            .count();
        check(
            texts >= 2,
            &format!("MessageDisplay before and after ({texts})"),
        )?;
        check(
            since.released("PermissionRequest").unwrap_or(&Value::Null)["hookSpecificOutput"]
                ["decision"]["behavior"]
                == "allow",
            "the hook printed helm's allow",
        )
    }

    fn queued_prompt(&mut self) -> Result<(), String> {
        let mark = self.prompt("Write a 300-word story about a lighthouse keeper. Use no tools.");
        self.wait_for_hook(mark, "UserPromptSubmit")?;
        std::thread::sleep(Duration::from_secs(1));
        self.prompt("Then say plum");
        let since = self.wait(mark, TURN, |since| since.stops().count() >= 2);
        let prompts: Vec<&Value> = since
            .hooks()
            .filter(|input| input["hook_event_name"] == "UserPromptSubmit")
            .collect();
        check(
            prompts.len() == 2,
            &format!("one UserPromptSubmit per prompt ({})", prompts.len()),
        )?;
        check(
            prompts[0]["prompt_id"].is_string()
                && prompts[1]["prompt_id"] == prompts[0]["prompt_id"],
            "the queued prompt carries the running turn's prompt_id",
        )?;
        let turns: Vec<&Value> = since.stops().map(|stop| &stop["prompt_id"]).collect();
        check(
            turns.len() == 2 && turns[0] != turns[1],
            "the queue runs as a turn of its own",
        )?;
        let (last_prompt, queued) = self
            .conversations
            .read(PANE, |conversation| {
                let feed = &conversation.feed;
                let last = feed.entries().iter().rev().find_map(Entry::prompt);
                (last.map(Cow::into_owned), feed.queued().len())
            })
            .ok_or("no conversation")?;
        check(
            last_prompt.as_deref() == Some("Then say plum") && queued == 0,
            &format!("the feed shows it once its turn opens ({last_prompt:?}, {queued} queued)"),
        )
    }

    fn answered_in_terminal(&mut self) -> Result<(), String> {
        let mark = self.prompt("Run the bash command: date > again.txt");
        self.wait_for_hook(mark, "PermissionRequest")?;
        std::thread::sleep(Duration::from_secs(1));
        tmux(&["send-keys", "-t", TMUX_SESSION, "Enter"]);
        let since = self.wait(mark, TURN, |since| {
            since.hook("Stop").is_some() && since.released_at("PermissionRequest").is_some()
        });
        let post = since.hook_at("PostToolUse").ok_or("no PostToolUse")?;
        let released = since
            .released_at("PermissionRequest")
            .ok_or("the hook was never released")?;
        check(
            post < released,
            "PostToolUse arrives while the hook still waits",
        )?;
        check(
            since.released("PermissionRequest") == Some(&Value::Null),
            "released with no output",
        )
    }

    fn escaped(&mut self) -> Result<(), String> {
        let mark = self.prompt("Run the bash command: date > esc.txt");
        self.wait_for_hook(mark, "PermissionRequest")?;
        std::thread::sleep(Duration::from_secs(1));
        tmux(&["send-keys", "-t", TMUX_SESSION, "Escape"]);
        let dropped = wait_until(Duration::from_secs(10), || {
            self.conversations
                .read(PANE, |conversation| conversation.wait().is_none())
                .unwrap_or(false)
        });
        let since = self.since(mark);
        check(
            since.released_at("PermissionRequest").is_none(),
            "the hook process is killed (no release)",
        )?;
        check(since.hook("PostToolUse").is_none(), "the call did not run")?;
        check(dropped, "helm dropped the wait when the hook went away")?;
        std::thread::sleep(Duration::from_secs(2));
        Ok(())
    }

    fn denied_with_note(&mut self) -> Result<(), String> {
        let mark = self.prompt(&format!(
            "Run the bash command: date > denied.txt. If it is refused, reply with the exact reason you were given (it contains a code like {})",
            "ABCD-1234"
        ));
        self.wait_for_hook(mark, "PermissionRequest")?;
        self.answer(Button::DenyWithNote, None, Some(NOTE))?;
        let since = self.wait(mark, TURN, |since| since.hook("Stop").is_some());
        check(
            since.hook("PostToolUse").is_none(),
            "the call ends declined",
        )?;
        let replied = since.hooks().any(|input| {
            input["hook_event_name"] == "MessageDisplay"
                && input["delta"].as_str().unwrap_or("").contains(NOTE)
        });
        check(replied, "the message reaches Claude")
    }

    fn questions(&mut self) -> Result<(), String> {
        let mark = self.prompt(
            "Use the AskUserQuestion tool once with two questions: 1) header Color, question 'Which color do you prefer?', options Red and Blue; 2) header Pets, question 'Which pets do you like?', multiSelect true, options Cat, Dog and Fish. Then repeat my answers.",
        );
        let request = self.wait_for_hook(mark, "PermissionRequest")?;
        let questions = request["tool_input"]["questions"]
            .as_array()
            .ok_or("tool_input.questions")?
            .clone();
        let text = |i: usize| questions[i]["question"].as_str().unwrap_or("").to_owned();
        check(
            questions.len() == 2 && questions[1]["multiSelect"] == true,
            "two questions, the second multiSelect",
        )?;
        let mut answers = Map::new();
        answers.insert(text(0), json!("Teal, honestly"));
        answers.insert(text(1), json!(["Cat", "Fish"]));
        self.answer(Button::Submit, Some(&answers), None)?;
        let since = self.wait(mark, TURN, |since| since.hook("Stop").is_some());
        let post = since.hook("PostToolUse").ok_or("no PostToolUse")?;
        check(
            post["tool_response"]["answers"]
                == json!({text(0): "Teal, honestly", text(1): "Cat, Fish"}),
            &format!("answers {}", post["tool_response"]["answers"]),
        )
    }

    fn plan(&mut self) -> Result<(), String> {
        tmux(&["send-keys", "-t", TMUX_SESSION, "BTab"]);
        std::thread::sleep(Duration::from_millis(500));
        tmux(&["send-keys", "-t", TMUX_SESSION, "BTab"]);
        std::thread::sleep(Duration::from_millis(500));
        let mark = self.prompt(
            "Plan creating a file hello.txt containing the word hi. Keep the plan to 3 lines, then ask for approval.",
        );
        let request = self.wait_for_hook(mark, "PermissionRequest")?;
        check(request["tool_name"] == "ExitPlanMode", "ExitPlanMode asked")?;
        check(
            request["tool_input"]["plan"]
                .as_str()
                .is_some_and(|plan| !plan.is_empty()),
            "tool_input.plan",
        )?;
        self.answer(Button::ApproveReviewEdits, None, None)?;
        let edit = self.wait(mark, TURN, |since| {
            since
                .hooks()
                .filter(|input| input["hook_event_name"] == "PermissionRequest")
                .count()
                >= 2
        });
        let asked = edit
            .hooks()
            .filter(|input| input["hook_event_name"] == "PermissionRequest")
            .nth(1)
            .map(|input| input["tool_name"].clone());
        check(
            asked == Some(json!("Write")),
            &format!("the next edit asks permission (default mode): {asked:?}"),
        )?;
        self.answer(Button::Allow, None, None)?;
        self.wait(mark, TURN, |since| since.hook("Stop").is_some());
        Ok(())
    }

    /// The Agent tool runs its subagent in the background whatever it is asked.
    fn agent(&mut self) -> Result<(), String> {
        let mark = self.prompt(
            "Use the Agent tool once with subagent_type general-purpose, to read the file now.txt and report its content. Then say Started.",
        );
        let since = self.wait_allowing(mark, |since| {
            since.tool_hook("PostToolUse", AGENT_TOOL).is_some() && since.hook("Stop").is_some()
        });
        let start = since.hook("SubagentStart").ok_or("no SubagentStart")?;
        let agent = start["agent_id"]
            .as_str()
            .ok_or("SubagentStart.agent_id")?
            .to_owned();
        let launch = since
            .tool_hook_at("PreToolUse", AGENT_TOOL)
            .ok_or("no PreToolUse of Agent")?;
        check(
            Some(launch) < since.hook_at("SubagentStart"),
            "SubagentStart after the Agent's PreToolUse",
        )?;
        check(
            since.0[launch]["input"]["agent_id"].is_null(),
            "the main thread's call carries no agent_id",
        )?;
        let result = &since
            .tool_hook("PostToolUse", AGENT_TOOL)
            .ok_or("no PostToolUse of Agent")?["tool_response"];
        println!(
            "      Agent result: status {}, totalToolUseCount {}",
            result["status"], result["totalToolUseCount"]
        );
        check(
            result["agentId"] == agent.as_str(),
            &format!("tool_response.agentId {}", result["agentId"]),
        )?;
        check(
            result["status"] == "async_launched" || result["totalToolUseCount"].is_u64(),
            "launched in the background, or over with its call count",
        )?;
        if let Some(listed) = since.stops().find_map(|stop| background_task(stop, &agent)) {
            println!("      background_tasks entry: {listed}");
        }
        let since = self.wait_allowing(mark, |since| {
            since
                .notification_at(&agent)
                .is_some_and(|at| since.stop_after(at).is_some())
        });
        let notice = since
            .notification(&agent)
            .ok_or("no <task-notification> with the agentId as task-id")?;
        println!("      notification: {}", notice.replace('\n', " "));
        let inner = since.subagent_calls();
        check(
            !inner.is_empty()
                && inner
                    .iter()
                    .all(|input| input["agent_id"] == agent.as_str()),
            &format!("the subagent's calls carry its agent_id ({})", inner.len()),
        )
    }

    fn background_bash(&mut self) -> Result<(), String> {
        let mark = self.prompt(
            "Run the bash command `sleep 12; date > later.txt` with run_in_background set to true. Do not wait for it: say Started and end your turn.",
        );
        let since = self.wait_allowing(mark, |since| since.hook("Stop").is_some());
        let post = since
            .tool_hook("PostToolUse", "Bash")
            .ok_or("no PostToolUse of Bash")?;
        let task = post["tool_response"]["backgroundTaskId"]
            .as_str()
            .ok_or("tool_response.backgroundTaskId")?
            .to_owned();
        let call = post["tool_use_id"].as_str().unwrap_or_default().to_owned();
        let listed = since
            .stops()
            .find_map(|stop| background_task(stop, &task))
            .ok_or("Stop.background_tasks lists the task")?;
        println!("      background_tasks entry: {listed}");
        let since = self.wait_allowing(mark, |since| {
            since
                .notification_at(&task)
                .is_some_and(|at| since.stop_after(at).is_some())
        });
        let notice = since
            .notification(&task)
            .ok_or("no <task-notification> with the task-id")?;
        println!("      notification: {}", notice.replace('\n', " "));
        check(
            notice.contains(&format!("<tool-use-id>{call}</tool-use-id>")),
            "the notification names the call's tool-use-id",
        )?;
        check(notice.contains("<status>"), "the notification has a status")?;
        let after = since
            .notification_at(&task)
            .and_then(|at| since.stop_after(at))
            .ok_or("no Stop after the notification")?;
        check(
            background_task(after, &task).is_none(),
            "the Stop after it no longer lists the task",
        )
    }

    fn scheduled_prompt(&mut self) -> Result<(), String> {
        let mark = self.prompt("/loop 30m say hi");
        let scheduled = |since: &Since| {
            since
                .stops()
                .find_map(|stop| stop["session_crons"].as_array()?.first().cloned())
        };
        let since = self.wait_allowing(mark, |since| scheduled(since).is_some());
        let cron = scheduled(&since).ok_or("no Stop with a session_crons entry")?;
        println!("      session_crons entry: {cron}");
        check(
            cron["schedule"].is_string() && cron["prompt"].is_string(),
            "the entry has a schedule and a prompt",
        )
    }

    fn clear_and_resume(&mut self) -> Result<(), String> {
        let first = self.first_session.clone().ok_or("no first session")?;
        let mark = self.prompt("/clear");
        let since = self.wait(mark, TURN, |since| since.hook("SessionStart").is_some());
        let end = since.hook("SessionEnd").ok_or("no SessionEnd")?;
        let start = since.hook("SessionStart").unwrap();
        check(start["source"] == "clear", "source: clear")?;
        check(end["session_id"] != start["session_id"], "a new id")?;
        self.prompt("/exit");
        std::thread::sleep(Duration::from_secs(3));
        tmux(&["kill-session", "-t", TMUX_SESSION]);
        let command = format!("{} --resume {first}", self.command);
        let mark = self.mark();
        self.open_tmux(&command);
        let since = self.wait(mark, TURN, |since| since.hook("SessionStart").is_some());
        let start = since
            .hook("SessionStart")
            .ok_or("no SessionStart on resume")?;
        check(start["source"] == "resume", "source: resume")?;
        check(start["session_id"] == first.as_str(), "the same id")?;
        let replayed = self
            .conversations
            .read(PANE, |conversation| conversation.feed.entries().len())
            .unwrap_or(0);
        check(
            replayed > 1,
            &format!("helm replays its journal ({replayed} entries)"),
        )
    }

    fn open_tmux(&self, command: &str) {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned());
        let quoted = format!("'{}'", command.replace('\'', r"'\''"));
        tmux(&[
            "new-session",
            "-d",
            "-s",
            TMUX_SESSION,
            "-x",
            "160",
            "-y",
            "50",
            "-c",
            &self.dir.path().join("repo").display().to_string(),
            "-e",
            &format!("{PANE_ENV}={PANE}"),
            "-e",
            &format!("{SOCKET_ENV}={}", self.socket.display()),
            "-e",
            &format!("{LOG_ENV}={}", self.log.display()),
            "-e",
            &format!(
                "{PLUGIN_DIRS_ENV}={}",
                self.dir.path().join("plugin").display()
            ),
            &format!("{shell} -ilc {quoted}"),
        ]);
        // A new folder asks to be trusted first; its default is to exit.
        wait_until(Duration::from_secs(30), || {
            let screen = tmux(&["capture-pane", "-p", "-t", TMUX_SESSION]);
            if screen.contains(TRUSTED) {
                tmux(&["send-keys", "-t", TMUX_SESSION, "Enter"]);
                std::thread::sleep(Duration::from_secs(1));
            } else if screen.contains(TRUST) {
                std::thread::sleep(Duration::from_secs(1));
                tmux(&["send-keys", "-t", TMUX_SESSION, "Down"]);
                std::thread::sleep(Duration::from_millis(500));
            }
            self.mark() > 0 && !screen.contains(TRUST)
        });
    }

    fn prompt(&self, text: &str) -> usize {
        let mark = self.mark();
        tmux(&["send-keys", "-t", TMUX_SESSION, "-l", text]);
        std::thread::sleep(Duration::from_millis(300));
        tmux(&["send-keys", "-t", TMUX_SESSION, "Enter"]);
        mark
    }

    fn answer(
        &self,
        button: Button,
        answers: Option<&Map<String, Value>>,
        message: Option<&str>,
    ) -> Result<(), String> {
        let request = self
            .conversations
            .read(PANE, |conversation| {
                conversation.wait().map(|wait| wait.request)
            })
            .flatten()
            .ok_or("helm holds no wait")?;
        self.conversations
            .answer(PANE, request, button, answers, message)
            .map_err(|refused| format!("helm refused the answer: {refused:?}"))
    }

    fn mark(&self) -> usize {
        self.lines().len()
    }

    fn lines(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    fn since(&self, mark: usize) -> Since {
        Since(self.lines().split_off(mark.min(self.mark())))
    }

    fn wait(&self, mark: usize, timeout: Duration, done: impl Fn(&Since) -> bool) -> Since {
        wait_until(timeout, || done(&self.since(mark)));
        self.since(mark)
    }

    fn wait_allowing(&self, mark: usize, done: impl Fn(&Since) -> bool) -> Since {
        self.wait(mark, TURN, |since| {
            let _ = self.answer(Button::Allow, None, None);
            done(since)
        })
    }

    fn wait_for_hook(&self, mark: usize, event: &str) -> Result<Value, String> {
        self.wait(mark, TURN, |since| since.hook(event).is_some())
            .hook(event)
            .cloned()
            .ok_or_else(|| format!("no {event}"))
    }
}

fn background_task(stop: &Value, task: &str) -> Option<Value> {
    stop["background_tasks"]
        .as_array()?
        .iter()
        .find(|listed| listed["id"] == task)
        .cloned()
}

fn check(holds: bool, what: &str) -> Result<(), String> {
    if holds {
        Ok(())
    } else {
        Err(what.to_owned())
    }
}

fn wait_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

/// tmux on its own server, with none of this session's `CLAUDE*` variables.
fn tmux(args: &[&str]) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned());
    let output = Command::new("env")
        .args([
            "-i",
            &format!("HOME={home}"),
            &format!("USER={}", std::env::var("USER").unwrap_or_default()),
            "LANG=en_US.UTF-8",
            "TERM=xterm-256color",
            &format!("SHELL={shell}"),
            "PATH=/usr/bin:/bin:/opt/homebrew/bin",
            "tmux",
            "-L",
            TMUX_SOCKET,
        ])
        .args(args)
        .output();
    output
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}
