//! One project read by an agent (specs/onboarding.md §5): the command helm runs, on fake
//! `claude`, `codex` and `opencode` — never a real agent.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use helm::onboarding::agents::Reader;
use helm::onboarding::analysis::{analyze, Desk, SCHEMA};
use helm::onboarding::histories::Account;
use helm::onboarding::runner::{AnalysisRunner, Progress};
use helm::onboarding::setup::RunSetup;

const ANSWER: &str = r#"{"run_command":"pnpm dev --port $PORT","port":5173,"post_create":"pnpm install","evidence":["package.json:4"],"note":null}"#;

struct Bench {
    dir: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        let bench = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(bench.project()).unwrap();
        fs::write(bench.path("schema.json"), SCHEMA).unwrap();
        bench
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn project(&self) -> PathBuf {
        self.path("my project")
    }

    /// An agent that notes how it was called, then runs `script`.
    fn agent(&self, account: Account, script: &str) -> Reader {
        let program = self.path("fake agent");
        let called = self.path("called");
        fs::write(
            &program,
            format!(
                "#!/bin/sh\n{{ pwd; env; printf '%s\\n' \"$@\"; }} > '{}'\n{script}\n",
                called.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        Reader {
            name: "Fake".to_owned(),
            account,
            is_default_claude: false,
            program,
        }
    }

    /// An agent that prints `reply`.
    fn answering(&self, account: Account, reply: &str) -> Reader {
        fs::write(self.path("reply"), reply).unwrap();
        let script = format!("cat '{}'", self.path("reply").display());
        self.agent(account, &script)
    }

    fn called(&self) -> String {
        fs::read_to_string(self.path("called")).unwrap()
    }

    fn analyze(&self, reader: &Reader) -> Result<Option<RunSetup>, String> {
        self.analyze_until(reader, Duration::from_secs(20), &|| false)
    }

    fn analyze_until(
        &self,
        reader: &Reader,
        timeout: Duration,
        is_cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<RunSetup>, String> {
        let desk = Desk {
            shell: Path::new("/bin/zsh"),
            schema_file: &self.path("schema.json"),
            timeout,
        };
        analyze(&self.project(), reader, &desk, is_cancelled)
    }
}

fn claude() -> Account {
    Account::Claude {
        config_dir: "/accounts/perso".into(),
    }
}

fn claude_result(answer: &str) -> String {
    format!(r#"{{"type":"result","is_error":false,"structured_output":{answer}}}"#)
}

fn assert_read(setup: Result<Option<RunSetup>, String>) {
    let setup = setup.unwrap().unwrap();
    assert_eq!(setup.run_command.as_deref(), Some("pnpm dev --port $PORT"));
    assert_eq!(setup.base_port, Some(5173));
    assert_eq!(setup.post_create.as_deref(), Some("pnpm install"));
}

#[test]
fn claude_code_reads_the_project_on_its_account_without_a_shell() {
    let bench = Bench::new();
    assert_read(bench.analyze(&bench.answering(claude(), &claude_result(ANSWER))));
    let called = bench.called();
    assert!(called.lines().next().unwrap().ends_with("/my project"));
    assert!(called.contains("CLAUDE_CONFIG_DIR=/accounts/perso\n"));
    assert!(called.contains("--restricted\n--strict-mcp-config\n"));
    assert!(called.contains("--tools\nRead,Glob,Grep\n"));
}

#[test]
fn the_default_account_is_not_named() {
    let bench = Bench::new();
    let reader = Reader {
        is_default_claude: true,
        ..bench.answering(claude(), &claude_result(ANSWER))
    };
    assert_read(bench.analyze(&reader));
    assert!(!bench.called().contains("CLAUDE_CONFIG_DIR"));
}

#[test]
fn codex_reads_the_project_in_its_read_only_sandbox() {
    let bench = Bench::new();
    assert_read(bench.analyze(&bench.answering(Account::Codex, ANSWER)));
    let called = bench.called();
    assert!(called.contains("exec\n--sandbox\nread-only\n"));
    assert!(called.contains(&format!(
        "--output-schema\n{}\n",
        bench.path("schema.json").display()
    )));
}

#[test]
fn opencode_reads_the_project_without_its_plugins() {
    let bench = Bench::new();
    let text = serde_json::json!({ "type": "text", "part": { "text": format!("```json\n{ANSWER}\n```") } });
    let events = format!("{{\"type\":\"step_start\"}}\n{text}\n{{\"type\":\"step_finish\"}}\n");
    assert_read(bench.analyze(&bench.answering(Account::Opencode, &events)));
    let called = bench.called();
    assert!(called.contains("OPENCODE_DISABLE_PROJECT_CONFIG=1\n"));
    assert!(called.contains(r#"OPENCODE_CONFIG_CONTENT={"permission":{"*":"deny","#));
    assert!(called.contains("run\n--standalone\n"));
}

#[test]
fn a_failure_tells_the_agent_s_own_reason() {
    let bench = Bench::new();
    let limit = r#"{"type":"result","is_error":true,"result":"Usage limit reached"}"#;
    let script = format!("echo '{limit}'; exit 1");
    assert_eq!(
        bench.analyze(&bench.agent(claude(), &script)),
        Err("Usage limit reached".to_owned())
    );
    assert_eq!(
        bench.analyze(&bench.agent(Account::Codex, "echo 'not logged in' >&2; exit 1")),
        Err("not logged in".to_owned())
    );
    let error = r#"{"type":"error","error":{"data":{"message":"no provider"}}}"#;
    assert_eq!(
        bench.analyze(&bench.answering(Account::Opencode, error)),
        Err("no provider".to_owned())
    );
}

#[test]
fn an_answer_that_is_not_one_is_refused() {
    let bench = Bench::new();
    assert!(bench
        .analyze(&bench.answering(Account::Codex, "It runs with pnpm dev."))
        .is_err());
    assert!(bench
        .analyze(&bench.answering(claude(), r#"{"is_error":false,"result":"done"}"#))
        .is_err());
}

#[test]
fn a_cancelled_or_late_analysis_leaves_no_process() {
    let bench = Bench::new();
    let late = bench.path("late");
    let slow = bench.agent(
        Account::Codex,
        &format!("(sleep 2; touch '{}') & sleep 2", late.display()),
    );
    let start = Instant::now();
    let is_cancelled = || start.elapsed() > Duration::from_millis(500);
    assert_eq!(
        bench.analyze_until(&slow, Duration::from_secs(20), &is_cancelled),
        Ok(None)
    );
    assert!(bench
        .analyze_until(&slow, Duration::from_millis(500), &|| false)
        .is_err());
    std::thread::sleep(Duration::from_millis(2200));
    assert!(!late.exists(), "what the agent started outlived it");
}

fn runner(bench: &Bench) -> AnalysisRunner {
    let desk = Desk {
        shell: Path::new("/bin/zsh"),
        schema_file: &bench.path("schema.json"),
        timeout: Duration::from_secs(20),
    };
    AnalysisRunner::new(&desk, || {})
}

fn wait_until(runner: &mut AnalysisRunner, is_reached: impl Fn(&AnalysisRunner) -> bool) {
    let start = Instant::now();
    while !is_reached(runner) {
        assert!(start.elapsed() < Duration::from_secs(20), "never reached");
        std::thread::sleep(Duration::from_millis(10));
        runner.poll();
    }
}

fn count(runner: &AnalysisRunner, progress: &Progress) -> usize {
    let analyses = runner.analyses().iter();
    analyses.filter(|it| it.progress == *progress).count()
}

#[test]
fn three_projects_are_read_at_once_and_one_failure_stops_no_other() {
    let bench = Bench::new();
    let go = bench.path("go");
    let script = format!(
        "while [ ! -e '{}' ]; do sleep 0.02; done\ncase \"$PWD\" in */p2) exit 3;; esac\necho '{ANSWER}'",
        go.display()
    );
    let reader = bench.agent(Account::Codex, &script);
    let mut runner = runner(&bench);
    for index in 0..5 {
        let root = bench.path(&format!("p{index}"));
        fs::create_dir(&root).unwrap();
        runner.request(root, reader.clone());
    }
    assert_eq!(count(&runner, &Progress::Reading), 3);
    assert_eq!(count(&runner, &Progress::Waiting), 2);

    fs::write(&go, "").unwrap();
    wait_until(&mut runner, AnalysisRunner::is_settled);

    let failed: Vec<_> = runner
        .analyses()
        .iter()
        .filter(|it| matches!(it.progress, Progress::Failed(_)))
        .map(|it| it.root.clone())
        .collect();
    assert_eq!(failed, [bench.path("p2")]);
}

#[test]
fn a_failed_project_is_read_again_by_another_agent() {
    let bench = Bench::new();
    let mut runner = runner(&bench);
    runner.request(bench.project(), bench.agent(Account::Codex, "exit 1"));
    wait_until(&mut runner, AnalysisRunner::is_settled);
    assert!(matches!(runner.analyses()[0].progress, Progress::Failed(_)));

    let claude = bench.answering(claude(), &claude_result(ANSWER));
    runner.request(bench.project(), claude);
    wait_until(&mut runner, AnalysisRunner::is_settled);
    assert_eq!(runner.analyses().len(), 1);
    assert!(matches!(runner.analyses()[0].progress, Progress::Done(_)));
}

#[test]
fn a_dropped_runner_has_killed_its_agents() {
    let bench = Bench::new();
    let pid_file = bench.path("pid");
    let script = format!("echo $$ > '{}'; sleep 30", pid_file.display());
    let mut runner = runner(&bench);
    runner.request(bench.project(), bench.agent(Account::Codex, &script));
    wait_until(&mut runner, |_| {
        fs::read_to_string(&pid_file).is_ok_and(|pid| pid.ends_with('\n'))
    });
    drop(runner);
    let pid = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1, "the agent still runs");
}

#[test]
fn a_project_no_longer_wanted_stops_and_frees_its_place() {
    let bench = Bench::new();
    let slow = bench.agent(Account::Codex, "sleep 30");
    let quick = bench.answering(claude(), &claude_result(ANSWER));
    let roots = [0, 1, 2].map(|index| bench.path(&format!("p{index}")));
    for root in &roots {
        fs::create_dir(root).unwrap();
    }
    let mut runner = runner(&bench);
    runner.read(roots.iter().map(|root| (root.clone(), slow.clone())));
    assert_eq!(count(&runner, &Progress::Reading), 3);

    runner.read([(roots[2].clone(), quick)]);
    wait_until(&mut runner, AnalysisRunner::is_settled);
    assert_eq!(runner.analyses().len(), 1);
    assert!(matches!(runner.analyses()[0].progress, Progress::Done(_)));
}
