//! What the agent canaries share: a scratch git repo, PASS / FAIL per scenario.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

pub type Scenario<C> = fn(&mut C) -> Result<(), String>;

/// A temporary directory in `parent` holding an empty folder `repo`.
pub fn scratch_dir_in(parent: &Path) -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix(".canary")
        .tempdir_in(parent)
        .expect("a scratch directory");
    std::fs::create_dir_all(dir.path().join("repo")).unwrap();
    dir
}

/// A temporary directory in `parent` holding `repo`, a git repo with one empty
/// commit.
#[allow(dead_code, reason = "codex_canary works in a folder of a trusted repo")]
pub fn scratch_repo_in(parent: &Path) -> tempfile::TempDir {
    let dir = scratch_dir_in(parent);
    let repo = dir.path().join("repo");
    let commit = [
        "-c",
        "user.name=canary",
        "-c",
        "user.email=canary@localhost",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "start",
    ];
    for args in [&["init", "-q"][..], &commit] {
        Command::new("git")
            .args(args)
            .current_dir(&repo)
            .status()
            .unwrap();
    }
    dir
}

/// The installed program's `--version`, through the user's interactive shell:
/// the one a pane runs, whose rc may put another install first in `PATH`.
pub fn version(program: &str) -> String {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned());
    Command::new(shell)
        .args(["-ilc", &format!("command {program} --version")])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// Each scenario in turn, PASS / FAIL printed; `true` when all passed. Stops when the
/// first one, the launch, fails: Enter on an unexpected screen could accept anything.
pub fn run_all<C>(canary: &mut C, scenarios: &[(&str, Scenario<C>)]) -> bool {
    let mut passed = true;
    for (index, (name, scenario)) in scenarios.iter().enumerate() {
        match scenario(canary) {
            Ok(()) => println!("PASS  {name}"),
            Err(why) => {
                passed = false;
                println!("FAIL  {name}: {why}");
                if index == 0 {
                    break;
                }
            }
        }
    }
    passed
}

pub fn check(holds: bool, what: &str) -> Result<(), String> {
    if holds {
        Ok(())
    } else {
        Err(what.to_owned())
    }
}

pub fn wait_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}
