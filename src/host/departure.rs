//! An agent session of this Mac as a host is to run it, read from its process
//! (specs/hosts.md §9.1): an alias keeps its account, an exported variable its value.

use std::path::{Path, PathBuf};

use super::platform::Platform;
use super::setup::environment::Environment;
use super::setup::login_shell::LoginShell;
use super::setup::AgentSetup;
use crate::agent_watch::claude_session::config_dir;
use crate::agent_watch::probe;

const CLAUDE: &str = "claude";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Departure {
    pub cwd: PathBuf,
    /// As it started here.
    pub argv: Vec<String>,
    /// Beyond this Mac's login shell.
    pub environment: Environment,
    /// For a host of another system.
    portable: Environment,
    pub setup: AgentSetup,
}

impl Departure {
    /// The Claude Code running as `pid` in the worktree at `root`; `None` once it exited.
    pub fn of(pid: i32, root: &Path, shell: &LoginShell) -> Option<Self> {
        let argv = probe::argv(pid);
        let invoked = argv.first()?;
        let own = probe::environment(pid);
        let path = own.get("PATH").into_iter();
        let program = path
            .flat_map(std::env::split_paths)
            .map(|folder| folder.join(invoked))
            .find(|program| program.is_file());
        Some(Self {
            cwd: crate::terminal::cwd::live_cwd(u32::try_from(pid).ok()?)?,
            environment: Environment::beyond(shell, &own),
            portable: Environment::portable(shell, &own),
            setup: AgentSetup {
                config: config_dir(own.get("CLAUDE_CONFIG_DIR").cloned(), &shell.home),
                program,
                root: root.to_owned(),
                extra_paths: Vec::new(),
            },
            argv,
        })
    }

    pub fn environment_on(&self, platform: Platform) -> &Environment {
        if platform == Platform::OWN {
            &self.environment
        } else {
            &self.portable
        }
    }

    /// Its program is where this Mac has it only on a host like it.
    pub fn argv_on(&self, platform: Platform) -> Vec<String> {
        let mut argv = self.argv.clone();
        if let Some(program) = argv.first_mut().filter(|_| platform != Platform::OWN) {
            *program = CLAUDE.to_owned();
        }
        argv
    }
}
