//! Canary (specs/conversation.md §9): drives the installed Claude Code with Haiku in
//! a detached tmux session on a scratch git repo, scenario by scenario, and checks
//! that the `conversation` readers still recognize what it writes and draws.
//! `cargo run --example claude_canary -- [--dir <scratch>] [--size 46x40] [<scenario>...]`
//! By hand after each Claude Code update, not in CI: a few cents of Haiku. A FAIL
//! keeps its screen and transcript tail under `<scratch>/run-<time>/`.

use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use helm::agent_watch::claude_session::{config_dir, session_paths, SessionPaths};
use helm::conversation::prompt::{next_step, prompt, Keystroke, Prompt, PromptKind, Step};
use helm::conversation::render::{Renderer, Scope};
use helm::conversation::screen::{read_screen, Menu, ScreenState};
use helm::conversation::tier::Tier;
use helm::conversation::transcript::{Entry, ImageSource, ToolCall, ToolStatus, Transcript};

const MODEL: &str = "haiku";
const POLL: Duration = Duration::from_millis(200);
const CURSOR_TIMEOUT: Duration = Duration::from_secs(1);
const MENU_TIMEOUT: Duration = Duration::from_secs(10);
const START_TIMEOUT: Duration = Duration::from_secs(30);
const TURN_TIMEOUT: Duration = Duration::from_secs(90);
const TYPING_PAUSE: Duration = Duration::from_millis(500);
const TRANSCRIPT_TAIL: usize = 40;
/// Pane id the links are rendered for.
const PANE: u64 = 1;
const IMAGE: &[u8] = include_bytes!("../assets/brand/icons/icon-64.png");
/// The multi-question menu's last tab, once every question is answered.
const SUBMIT_ANSWERS: &str = "Submit answers";

/// Attempts of a scenario whose menu showed before Claude Code wrote its call.
const ATTEMPTS: usize = 3;

type Check<T> = Result<T, String>;

/// Why a scenario stopped.
enum Failure {
    /// The menu shows but its call is not in the transcript: Claude Code sometimes
    /// writes the call only with its result. The scenario is played again.
    UnwrittenCall(String),
    Broken(String),
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Failure::Broken(reason)
    }
}

impl From<&str> for Failure {
    fn from(reason: &str) -> Self {
        Failure::Broken(reason.to_owned())
    }
}

/// A scenario's note on PASS.
type Played = Result<String, Failure>;

struct Scenario {
    name: &'static str,
    permission_mode: &'static str,
    play: fn(&Agent) -> Played,
}

const SCENARIOS: [Scenario; 8] = [
    Scenario {
        name: "permission",
        permission_mode: "default",
        play: permission,
    },
    Scenario {
        name: "question",
        permission_mode: "default",
        play: question,
    },
    Scenario {
        name: "multi",
        permission_mode: "default",
        play: multi_question,
    },
    Scenario {
        name: "plan",
        permission_mode: "plan",
        play: plan,
    },
    Scenario {
        name: "model",
        permission_mode: "default",
        play: model_menu,
    },
    Scenario {
        name: "interrupted",
        permission_mode: "default",
        play: interrupted,
    },
    Scenario {
        name: "image",
        permission_mode: "default",
        play: image_read,
    },
    Scenario {
        name: "links",
        permission_mode: "default",
        play: links,
    },
];

/// One canary run: the scratch repo every scenario works in, where evidence goes.
struct Run {
    repo: PathBuf,
    evidence: PathBuf,
    home: PathBuf,
    config: PathBuf,
    cols: usize,
    rows: usize,
    socket: String,
}

/// A `claude` running in its own tmux session for one scenario.
struct Agent<'a> {
    run: &'a Run,
    session: String,
}

fn main() -> ExitCode {
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(usage) => {
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
    };
    let version = claude_version();
    let run = match Run::prepare(&options) {
        Ok(run) => run,
        Err(reason) => {
            eprintln!("canary setup failed: {reason}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "Claude Code canary — {version}, model {MODEL}, {}×{}, repo {}",
        run.cols,
        run.rows,
        run.repo.display()
    );
    let selected: Vec<&Scenario> = SCENARIOS
        .iter()
        .filter(|scenario| {
            options.only.is_empty() || options.only.iter().any(|n| n == scenario.name)
        })
        .collect();
    let mut passed = 0;
    for scenario in &selected {
        let started = Instant::now();
        match run.play(scenario) {
            Ok(note) => {
                passed += 1;
                println!(
                    "PASS {:<12} {:>3}s  {note}",
                    scenario.name,
                    started.elapsed().as_secs()
                );
            }
            Err(reason) => println!(
                "FAIL {:<12} {:>3}s  {reason}",
                scenario.name,
                started.elapsed().as_secs()
            ),
        }
    }
    run.stop_tmux();
    println!("{passed}/{} PASS — {version}", selected.len());
    if passed == selected.len() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

struct Options {
    dir: PathBuf,
    cols: usize,
    rows: usize,
    only: Vec<String>,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let usage = "usage: claude_canary [--dir <scratch>] [--size <cols>x<rows>] [<scenario>...]";
        let mut options = Options {
            dir: std::env::temp_dir().join("helm-canary"),
            cols: 46,
            rows: 40,
            only: Vec::new(),
        };
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--dir" => options.dir = PathBuf::from(args.next().ok_or(usage)?),
                "--size" => {
                    let size = args.next().ok_or(usage)?;
                    let (cols, rows) = size.split_once('x').ok_or(usage)?;
                    options.cols = cols.parse().map_err(|_| usage)?;
                    options.rows = rows.parse().map_err(|_| usage)?;
                }
                name if SCENARIOS.iter().any(|scenario| scenario.name == name) => {
                    options.only.push(arg)
                }
                _ => return Err(usage.to_owned()),
            }
        }
        Ok(options)
    }
}

impl Run {
    /// A fresh repo at a fixed path (the folder trust Claude remembers stays valid
    /// across runs) and an evidence folder of its own.
    fn prepare(options: &Options) -> Check<Self> {
        let home = PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set")?);
        let config = config_dir(std::env::var("CLAUDE_CONFIG_DIR").ok(), &home);
        std::fs::create_dir_all(&options.dir).map_err(|e| e.to_string())?;
        let dir = options.dir.canonicalize().map_err(|e| e.to_string())?;
        let repo = dir.join("repo");
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(repo.join("shots")).map_err(|e| e.to_string())?;
        std::fs::write(repo.join("notes.md"), "# Notes\nThe canary sings.\n")
            .map_err(|e| e.to_string())?;
        std::fs::write(repo.join("shots/plan.png"), IMAGE).map_err(|e| e.to_string())?;
        run_command(Command::new("git").args(["init", "-q"]).current_dir(&repo))?;
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        let evidence = dir.join(format!("run-{seconds}"));
        std::fs::create_dir_all(&evidence).map_err(|e| e.to_string())?;
        std::fs::write(
            evidence.join("tmux.conf"),
            "set -g status off\nset -g focus-events on\n",
        )
        .map_err(|e| e.to_string())?;
        Ok(Run {
            repo,
            evidence,
            home,
            config,
            cols: options.cols,
            rows: options.rows,
            socket: format!("helm-canary-{}", std::process::id()),
        })
    }

    fn play(&self, scenario: &Scenario) -> Check<String> {
        let mut unwritten = 0;
        loop {
            match self.attempt(scenario) {
                Ok(note) if unwritten == 0 => return Ok(note),
                Ok(note) => {
                    return Ok(format!(
                        "{note} — attempt {}, before: menu shown, call not in the transcript",
                        unwritten + 1
                    ))
                }
                Err(Failure::UnwrittenCall(_)) if unwritten + 1 < ATTEMPTS => unwritten += 1,
                Err(Failure::UnwrittenCall(reason)) => {
                    return Err(format!("{reason} ({ATTEMPTS} attempts)"))
                }
                Err(Failure::Broken(reason)) => return Err(reason),
            }
        }
    }

    fn attempt(&self, scenario: &Scenario) -> Played {
        let agent = Agent::launch(self, scenario)?;
        let outcome = agent
            .wait_ready()
            .map_err(Failure::from)
            .and_then(|()| (scenario.play)(&agent));
        outcome.map_err(|failure| match failure {
            Failure::UnwrittenCall(reason) => {
                Failure::UnwrittenCall(agent.keep_failure(scenario.name, &reason))
            }
            Failure::Broken(reason) => Failure::Broken(agent.keep_failure(scenario.name, &reason)),
        })
    }

    /// tmux on a socket of its own, its server started without the variables of
    /// the Claude Code session the canary may run in: they must not reach the child.
    fn tmux(&self, args: &[&str]) -> Check<String> {
        let mut command = Command::new("tmux");
        command
            .args(["-L", &self.socket, "-f"])
            .arg(self.evidence.join("tmux.conf"))
            .args(args);
        without_session_env(&mut command);
        run_command(&mut command)
    }

    fn stop_tmux(&self) {
        let _ = self.tmux(&["kill-server"]);
    }
}

impl<'a> Agent<'a> {
    fn launch(run: &'a Run, scenario: &Scenario) -> Check<Self> {
        let (cols, rows) = (run.cols.to_string(), run.rows.to_string());
        let repo = run.repo.to_string_lossy();
        run.tmux(&[
            "new-session",
            "-d",
            "-s",
            scenario.name,
            "-x",
            &cols,
            "-y",
            &rows,
            "-c",
            &repo,
            "claude",
            "--model",
            MODEL,
            "--permission-mode",
            scenario.permission_mode,
        ])?;
        Ok(Agent {
            run,
            session: scenario.name.to_owned(),
        })
    }

    /// Claude's input box shows; the trust dialog of a new folder answered on the way.
    fn wait_ready(&self) -> Check<()> {
        self.wait("the prompt input box", START_TIMEOUT, |agent| {
            let rows = agent.rows();
            if rows.iter().any(|row| row.contains("trust this folder")) {
                agent.trust_folder().ok()?;
            }
            shows_input_box(&rows).then_some(())
        })
    }

    /// Not a scenario: `Yes, I trust this folder` sits under `No, exit`.
    fn trust_folder(&self) -> Check<()> {
        self.press("Down")?;
        self.wait("the trust cursor", CURSOR_TIMEOUT, |agent| {
            agent
                .rows()
                .iter()
                .any(|row| row.trim_start().starts_with("❯ Yes, I trust"))
                .then_some(())
        })?;
        self.press("Enter")?;
        self.wait("the trust dialog to close", MENU_TIMEOUT, |agent| {
            (!agent
                .rows()
                .iter()
                .any(|row| row.contains("trust this folder")))
            .then_some(())
        })
    }

    /// tmux `command` on this agent's session; flags go before the keys sent.
    fn tmux(&self, command: &str, args: &[&str]) -> Check<String> {
        let mut targeted = vec![command, "-t", &self.session];
        targeted.extend(args);
        self.run.tmux(&targeted)
    }

    fn rows(&self) -> Vec<String> {
        self.tmux("capture-pane", &["-p"])
            .map(|capture| capture.lines().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    fn screen(&self) -> ScreenState {
        read_screen(&self.rows(), self.run.cols, &self.run.home)
    }

    /// The pane runs `claude` itself; its child when a wrapper sits in between.
    fn claude_pid(&self) -> Option<i32> {
        let pane = self.tmux("display-message", &["-p", "#{pane_pid}"]).ok()?;
        let children =
            run_command(Command::new("pgrep").args(["-P", pane.trim()])).unwrap_or_default();
        std::iter::once(pane.trim())
            .chain(children.lines())
            .filter_map(|pid| pid.trim().parse().ok())
            .find(|pid| {
                self.run
                    .config
                    .join("sessions")
                    .join(format!("{pid}.json"))
                    .is_file()
            })
    }

    fn session_paths(&self) -> Option<SessionPaths> {
        session_paths(&self.run.config, self.claude_pid()?)
    }

    fn transcript_lines(&self) -> Vec<String> {
        self.session_paths()
            .and_then(|paths| std::fs::read_to_string(paths.transcript).ok())
            .map(|text| text.lines().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    /// The whole transcript read again through the production reader.
    fn entries(&self) -> Vec<Entry> {
        let Some(paths) = self.session_paths() else {
            return Vec::new();
        };
        let mut transcript = Transcript::new(paths.cwd, self.run.home.clone());
        for line in self.transcript_lines() {
            transcript.ingest(&line);
        }
        transcript.entries().to_vec()
    }

    fn send(&self, text: &str) -> Check<()> {
        self.tmux("send-keys", &["-l", text])?;
        std::thread::sleep(TYPING_PAUSE);
        self.press("Enter")
    }

    fn press(&self, key: &str) -> Check<()> {
        self.tmux("send-keys", &[key]).map(drop)
    }

    fn wait<T>(
        &self,
        what: &str,
        timeout: Duration,
        mut probe: impl FnMut(&Self) -> Option<T>,
    ) -> Check<T> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(found) = probe(self) {
                return Ok(found);
            }
            if Instant::now() >= deadline {
                return Err(format!("timed out waiting for {what}"));
            }
            std::thread::sleep(POLL);
        }
    }

    /// The prompt the phone would get, once screen and transcript agree on `accepts`.
    /// Fails once a menu has shown `MENU_TIMEOUT` without agreeing, naming why.
    fn agreed_prompt(
        &self,
        what: &str,
        accepts: fn(PromptKind) -> bool,
    ) -> Result<Prompt, Failure> {
        let deadline = Instant::now() + TURN_TIMEOUT;
        let mut menu_since = None;
        loop {
            let entries = self.entries();
            if let Some(menu) = self.screen().menu {
                let shown = prompt(&entries, &menu, Tier::Chat);
                if accepts(shown.kind) {
                    return Ok(shown);
                }
                let since = *menu_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= MENU_TIMEOUT {
                    let reason = format!(
                        "no {what}: the menu {:?} shows, the transcript's last entry is {}",
                        option_labels(&menu),
                        entry_summary(entries.last())
                    );
                    return Err(match entries.last() {
                        Some(Entry::User { .. }) => Failure::UnwrittenCall(reason),
                        _ => Failure::Broken(reason),
                    });
                }
            }
            if Instant::now() >= deadline {
                return Err(format!("timed out waiting for {what}").into());
            }
            std::thread::sleep(POLL);
        }
    }

    /// Claude finished its turn with a message.
    fn wait_reply(&self) -> Check<String> {
        self.wait("Claude's reply", TURN_TIMEOUT, |agent| {
            if agent.screen().working {
                return None;
            }
            match agent.entries().pop()? {
                Entry::Assistant(text) => Some(text),
                _ => None,
            }
        })
    }

    /// Taps the offered option `label`, as the phone's button would.
    fn choose(&self, shown: &Prompt, label: &str) -> Check<()> {
        let target = shown
            .options
            .iter()
            .find(|option| option.label == label)
            .ok_or_else(|| format!("no option {label:?} offered"))?;
        self.answer(&shown.menu, target.index)
    }

    /// The closed loop of §5: each cursor move seen on screen before the next key.
    fn answer(&self, menu_key: &str, target: usize) -> Check<()> {
        let mut menu = self
            .screen()
            .showing(menu_key)
            .cloned()
            .ok_or("the menu changed before the answer")?;
        loop {
            match next_step(&menu, target).ok_or("the option is not in the menu")? {
                Step::Select(keystroke) => return self.press(tmux_key(keystroke)),
                Step::Move { keystroke, cursor } => {
                    self.press(tmux_key(keystroke))?;
                    menu = self.wait("the cursor to move", CURSOR_TIMEOUT, |agent| {
                        agent
                            .screen()
                            .showing(menu_key)
                            .filter(|menu| menu.cursor == cursor)
                            .cloned()
                    })?;
                }
            }
        }
    }

    fn keep_screen(&self, label: &str) -> Check<PathBuf> {
        let path = self.run.evidence.join(format!("{label}.screen.txt"));
        std::fs::write(&path, self.rows().join("\n") + "\n").map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// The reason, with the screen and transcript tail kept to look at.
    fn keep_failure(&self, scenario: &str, reason: &str) -> String {
        let screen = self.keep_screen(scenario);
        let lines = self.transcript_lines();
        let tail = &lines[lines.len().saturating_sub(TRANSCRIPT_TAIL)..];
        let transcript = self
            .run
            .evidence
            .join(format!("{scenario}.transcript.jsonl"));
        let kept = std::fs::write(&transcript, tail.join("\n") + "\n");
        match (screen, kept) {
            (Ok(screen), Ok(())) => format!(
                "{reason}\n     screen: {}\n     transcript: {}",
                screen.display(),
                transcript.display()
            ),
            _ => format!("{reason} (evidence not kept)"),
        }
    }
}

impl Drop for Agent<'_> {
    fn drop(&mut self) {
        let _ = self.tmux("kill-session", &[]);
    }
}

fn permission(agent: &Agent) -> Played {
    agent.send("Run exactly this bash command and nothing else: echo canary > canary.txt")?;
    let shown = agent.agreed_prompt("a permission prompt", |kind| {
        matches!(kind, PromptKind::Permission { .. })
    })?;
    ensure(
        last_tool(&agent.entries(), "Bash").is_some_and(|call| call.status == ToolStatus::Pending),
        "the pending call is not Bash",
    )?;
    agent.choose(&shown, "Yes")?;
    agent.wait("the Bash call done", TURN_TIMEOUT, |agent| {
        last_tool(&agent.entries(), "Bash").filter(|call| call.status == ToolStatus::Done)
    })?;
    ensure(
        agent.run.repo.join("canary.txt").is_file(),
        "canary.txt was not written",
    )?;
    Ok(format!(
        "{} options, Yes → Bash done, canary.txt written",
        shown.options.len()
    ))
}

fn question(agent: &Agent) -> Played {
    agent.send(
        "Use the AskUserQuestion tool once: header Color, question \"Which color do you prefer?\", options Red and Blue. Do nothing else.",
    )?;
    let shown = agent.agreed_prompt("the question", |kind| {
        matches!(kind, PromptKind::Question { question: 0, .. })
    })?;
    agent.choose(&shown, "Blue")?;
    let answers = agent.wait("the answer recorded", TURN_TIMEOUT, |agent| {
        answered(&agent.entries())
    })?;
    expect_answers(&answers, &["Blue"])?;
    Ok(format!("Blue → answers {answers:?}"))
}

fn multi_question(agent: &Agent) -> Played {
    agent.send(
        "Call AskUserQuestion once with two questions. Question 1: header Color, single choice, options Red and Blue. Question 2: header Pets, multiSelect true, options Cats, Dogs, Fish. Do nothing else.",
    )?;
    let first = agent.agreed_prompt("question 1", |kind| {
        matches!(kind, PromptKind::Question { question: 0, .. })
    })?;
    agent.choose(&first, "Blue")?;
    let second_question = |kind| matches!(kind, PromptKind::Question { question: 1, .. });
    for pet in ["Cats", "Fish"] {
        let second = agent.agreed_prompt("question 2", second_question)?;
        agent.choose(&second, pet)?;
        agent.wait(&format!("{pet} ticked"), CURSOR_TIMEOUT, |agent| {
            ticked(agent.screen().menu.as_ref()?, pet).then_some(())
        })?;
    }
    let second = agent.agreed_prompt("question 2", second_question)?;
    agent.choose(&second, "Submit")?;
    let review = agent.wait("the review tab", MENU_TIMEOUT, |agent| {
        agent
            .screen()
            .menu
            .filter(|menu| option_index(menu, SUBMIT_ANSWERS).is_some())
    })?;
    let capture = agent.keep_screen("multi_review")?;
    let review_kind = prompt(&agent.entries(), &review, Tier::Chat).kind;
    let submit = option_index(&review, SUBMIT_ANSWERS).ok_or("no Submit answers")?;
    agent.answer(&review.key(), submit)?;
    let answers = agent.wait("the answers recorded", TURN_TIMEOUT, |agent| {
        answered(&agent.entries())
    })?;
    expect_answers(&answers, &["Blue", "Cats, Fish"])?;
    Ok(format!(
        "answers {answers:?}; review tab {:?} → {review_kind:?} ({})",
        review.prompt,
        capture.display()
    ))
}

fn plan(agent: &Agent) -> Played {
    agent.send("Plan how to create a file hello.txt containing hi. Keep the plan to two lines.")?;
    let shown = agent.agreed_prompt("the plan approval", |kind| {
        matches!(kind, PromptKind::Plan { .. })
    })?;
    let approve = shown
        .options
        .iter()
        .find(|option| option.label.starts_with("Yes") && option.label.contains("manually"))
        .ok_or("no manual approval option")?
        .label
        .clone();
    agent.choose(&shown, &approve)?;
    agent.wait("the plan approved", TURN_TIMEOUT, |agent| {
        agent.entries().iter().rev().find_map(|entry| match entry {
            Entry::Plan {
                status: ToolStatus::Done,
                ..
            } => Some(()),
            _ => None,
        })
    })?;
    Ok(format!("{approve:?} → plan approved"))
}

fn model_menu(agent: &Agent) -> Played {
    agent.send("Reply with the single word ok. Do nothing else.")?;
    agent.wait_reply()?;
    agent.send("/model")?;
    let menu = agent.wait("the /model menu", MENU_TIMEOUT, |agent| {
        agent.screen().menu.filter(|menu| {
            menu.options
                .iter()
                .any(|option| option.label.contains("Haiku"))
        })
    })?;
    let shown = prompt(&agent.entries(), &menu, Tier::Chat);
    ensure(
        shown.kind == PromptKind::InTerminal && shown.options.is_empty(),
        &format!("/model offered buttons: {:?}", shown.kind),
    )?;
    agent.press("Escape")?;
    agent.wait("the menu closed", MENU_TIMEOUT, |agent| {
        agent.screen().menu.is_none().then_some(())
    })?;
    Ok(format!(
        "{} options → in terminal, no buttons",
        menu.options.len()
    ))
}

fn interrupted(agent: &Agent) -> Played {
    agent.send("Write a 3000-word essay about lighthouses. Do nothing else.")?;
    // Esc before the answer streams puts the prompt back in the input box, no line written.
    let mut activity = None;
    agent.wait("Claude answering", TURN_TIMEOUT, |agent| {
        let rows = agent.rows();
        let screen = read_screen(&rows, agent.run.cols, &agent.run.home);
        activity = screen.activity.or(activity.take());
        (screen.working && rows.iter().any(|row| row.starts_with("⏺ "))).then_some(())
    })?;
    agent.press("Escape")?;
    let activity = activity.ok_or("no activity line read while Claude worked")?;
    agent.wait("the interrupted entry", MENU_TIMEOUT, |agent| {
        matches!(agent.entries().last(), Some(Entry::Interrupted)).then_some(())
    })?;
    Ok(format!("activity {activity:?} → Esc → interrupted"))
}

fn image_read(agent: &Agent) -> Played {
    agent.send("Read shots/plan.png and describe it in one sentence. Do nothing else.")?;
    let call = agent.wait("the image read", TURN_TIMEOUT, |agent| {
        last_tool(&agent.entries(), "Read")
            .filter(|call| call.status == ToolStatus::Done && call.image.is_some())
    })?;
    let read = call.image.map(|image| image.source);
    ensure(
        matches!(&read, Some(ImageSource::File(path)) if path.ends_with("shots/plan.png")),
        &format!("the image is not the file read: {read:?}"),
    )?;
    Ok("Read done, thumbnail from shots/plan.png".to_owned())
}

fn links(agent: &Agent) -> Played {
    let image = agent.run.repo.join("shots/plan.png");
    agent.send(&format!(
        "Without using any tool, reply verbatim with these four items, one per line: [notes](notes.md) | `notes.md:2` | {} | [example](https://example.com)",
        image.display()
    ))?;
    let reply = agent.wait_reply()?;
    let cwd = agent
        .session_paths()
        .map_or_else(|| agent.run.repo.clone(), |paths| paths.cwd);
    let mut renderer = Renderer::new(Scope {
        pane: PANE,
        worktree: agent.run.repo.clone(),
        cwd,
        home: agent.run.home.clone(),
    });
    let html = renderer.entry(&Entry::Assistant(reply)).html;
    let expected = [
        "href='#/pane/1/file/notes.md'",
        "href='#/pane/1/file/notes.md?line=2'",
        "href='#/pane/1/file/shots/plan.png'",
        "href='https://example.com'",
    ];
    let missing: Vec<&str> = expected
        .into_iter()
        .filter(|href| !html.contains(href))
        .collect();
    ensure(
        missing.is_empty(),
        &format!("links missing {missing:?} in {html}"),
    )?;
    Ok("file, file:line, absolute image path, URL → links".to_owned())
}

fn last_tool(entries: &[Entry], name: &str) -> Option<ToolCall> {
    entries.iter().rev().find_map(|entry| match entry {
        Entry::Tool(call) if call.name == name => Some(call.clone()),
        _ => None,
    })
}

/// The answers of the last Questions entry, once its result closed it.
fn answered(entries: &[Entry]) -> Option<Vec<Option<String>>> {
    entries.iter().rev().find_map(|entry| match entry {
        Entry::Questions {
            questions,
            status: ToolStatus::Done,
        } => Some(questions.iter().map(|q| q.answer.clone()).collect()),
        _ => None,
    })
}

fn expect_answers(answers: &[Option<String>], expected: &[&str]) -> Check<()> {
    let matches = answers.len() == expected.len()
        && answers
            .iter()
            .zip(expected)
            .all(|(answer, expected)| answer.as_deref() == Some(*expected));
    ensure(
        matches,
        &format!("answers {answers:?}, expected {expected:?}"),
    )
}

fn option_labels(menu: &Menu) -> Vec<&str> {
    menu.options
        .iter()
        .map(|option| option.label.as_str())
        .collect()
}

fn entry_summary(entry: Option<&Entry>) -> String {
    match entry {
        None => "none".to_owned(),
        Some(Entry::User { .. }) => "the user's message".to_owned(),
        Some(Entry::Assistant(_)) => "Claude's message".to_owned(),
        Some(Entry::Tool(call)) => format!("{} {:?}", call.name, call.status),
        Some(Entry::Questions { status, .. }) => format!("AskUserQuestion {status:?}"),
        Some(Entry::Plan { status, .. }) => format!("ExitPlanMode {status:?}"),
        Some(other) => format!("{other:?}"),
    }
}

fn option_index(menu: &Menu, label: &str) -> Option<usize> {
    menu.options.iter().position(|option| option.label == label)
}

fn ticked(menu: &Menu, label: &str) -> bool {
    menu.options
        .iter()
        .any(|option| option.label == label && option.checked == Some(true))
}

fn ensure(holds: bool, failure: &str) -> Check<()> {
    if holds {
        Ok(())
    } else {
        Err(failure.to_owned())
    }
}

fn tmux_key(keystroke: Keystroke) -> &'static str {
    match keystroke {
        Keystroke::Up => "Up",
        Keystroke::Down => "Down",
        Keystroke::Enter => "Enter",
        Keystroke::Space => "Space",
    }
}

/// Claude's prompt input box: a `❯` row between two rules.
fn shows_input_box(rows: &[String]) -> bool {
    rows.windows(3).any(|three| {
        is_rule(&three[0]) && three[1].trim_start().starts_with('❯') && is_rule(&three[2])
    })
}

fn is_rule(row: &str) -> bool {
    let row = row.trim();
    row.chars().count() >= 8 && row.chars().all(|c| c == '─')
}

/// Everything the parent Claude Code session exports but its config dir.
fn without_session_env(command: &mut Command) {
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy();
        let leaks =
            (name.starts_with("CLAUDE") && name != "CLAUDE_CONFIG_DIR") || name == "AI_AGENT";
        if leaks {
            command.env_remove(name.as_ref());
        }
    }
}

fn claude_version() -> String {
    let mut command = Command::new("claude");
    command.arg("--version");
    without_session_env(&mut command);
    run_command(&mut command)
        .map(|version| format!("claude {}", version.trim()))
        .unwrap_or_else(|reason| format!("claude version unknown ({reason})"))
}

fn run_command(command: &mut Command) -> Check<String> {
    let output = command.output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "{command:?}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}
