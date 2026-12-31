//! The variables an agent has there as it has here (specs/hosts.md §3). They go through a
//! pipe, never a file nor a command line.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use super::claude_code;
use super::login_shell::LoginShell;
use crate::agent_watch::watched_agent;

/// Carries an [`Environment`] to `helm host run`.
pub const AGENT_ENV: &str = "HELM_AGENT_ENV";
/// What a machine, a terminal or helm sets for itself.
const LOCAL: [&str; 21] = [
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "PATH",
    "PWD",
    "OLDPWD",
    "SHLVL",
    "_",
    "TMPDIR",
    "SSH_AUTH_SOCK",
    "SSH_AGENT_LAUNCHER",
    "COMMAND_MODE",
    "DISPLAY",
    "LaunchInstanceID",
    "SECURITYSESSIONID",
    "OSLogRateLimit",
    crate::claude_plugin::PLUGIN_DIRS_ENV,
    crate::conversation::codex::RESUME_TOKEN_ENV,
    crate::conversation::opencode::plugin::CLI_CONFIG_ENV,
    crate::agents::PROMPT_ENV,
];
const LOCAL_PREFIXES: [&str; 8] = [
    "TERM",
    "COLORTERM",
    "HELM_",
    "XPC_",
    "__CF",
    "Malloc",
    "TMUX",
    "ZELLIJ",
];

/// Of this Mac alone, on a host of another system.
const MAC_PREFIXES: [&str; 4] = ["HOMEBREW_", "LC_", "LANG", "Apple"];
/// The home's folder no host of another system has.
const LIBRARY: &str = "Library";
/// Where a host has Claude Code.
const PROGRAMS: &str = ".local/bin";
const ZONES: &str = "zoneinfo/";
/// Set there only for the agent: the shell has files of its own, in its account's home.
pub const HOME: &str = "HOME";
const CLAUDE: &str = "claude";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    pub variables: BTreeMap<String, String>,
    /// Before the login shell's own `PATH`.
    pub path: Vec<PathBuf>,
}

impl Environment {
    /// For a host whose login shell reads the same files: what an agent whose variables
    /// are `own` has beyond them, an `export` typed in its pane, an alias's own.
    pub fn beyond(shell: &LoginShell, own: &BTreeMap<String, String>) -> Self {
        let variables = own
            .iter()
            .filter(|(name, value)| !is_local(name) && shell.variables.get(*name) != Some(*value));
        let known = shell.path();
        let path = own.get("PATH").map(std::env::split_paths);
        let added = path
            .into_iter()
            .flatten()
            .filter(|folder| !known.contains(folder));
        Self {
            variables: variables
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
            path: added.collect(),
        }
    }

    /// For a host of another system, which has its own login shell: all that the one here
    /// and the agent set, but for what names a place of this Mac.
    pub fn portable(shell: &LoginShell, own: &BTreeMap<String, String>) -> Self {
        let home = shell.home.as_path();
        let mut variables: BTreeMap<_, _> = shell.variables.iter().chain(own).collect();
        variables.retain(|name, value| !is_local(name) && !is_of_this_mac(name, value, home));
        let mut variables: BTreeMap<String, String> = variables
            .into_iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        variables.insert(HOME.to_owned(), home.to_string_lossy().into_owned());
        if let Some(zone) = time_zone() {
            variables.entry("TZ".to_owned()).or_insert(zone);
        }
        let mut path = vec![home.join(PROGRAMS)];
        let folders = own.get("PATH").into_iter().flat_map(std::env::split_paths);
        for folder in folders.chain(shell.path()) {
            if is_carried(&folder, home) && !path.contains(&folder) {
                path.push(folder);
            }
        }
        Self { variables, path }
    }

    fn command(&self, program: &str, args: &[impl AsRef<OsStr>]) -> Command {
        let own = std::env::var_os("PATH").unwrap_or_default();
        let folders = self.path.iter().cloned();
        let path = std::env::join_paths(folders.chain(std::env::split_paths(&own)));
        let mut command = Command::new(program);
        command.args(args).envs(&self.variables);
        command
            .env("PATH", path.unwrap_or(own))
            .env_remove(AGENT_ENV);
        command
    }
}

fn is_of_this_mac(name: &str, value: &str, home: &Path) -> bool {
    let names_a_place = |item: &str| {
        let path = Path::new(item);
        let is_outside = path.is_absolute() && !path.starts_with(home);
        path.starts_with(home.join(LIBRARY)) || (is_outside && path.exists())
    };
    MAC_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
        || value.split(':').any(names_a_place)
}

fn is_carried(path: &Path, home: &Path) -> bool {
    path.starts_with(home) && !path.starts_with(home.join(LIBRARY))
}

/// `Europe/Paris`: hours read there as they do here.
fn time_zone() -> Option<String> {
    let zone = std::fs::read_link("/etc/localtime").ok()?;
    let (_, name) = zone.to_str()?.split_once(ZONES)?;
    Some(name.to_owned())
}

fn is_local(name: &str) -> bool {
    LOCAL.contains(&name) || LOCAL_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// `helm host run <program> …`: becomes the program, in the login shell's place, once the
/// user signed in to Claude Code. Returns only when it cannot.
pub fn run(argv: &[String]) -> std::io::Error {
    let Some((program, args)) = argv.split_first() else {
        return ErrorKind::InvalidInput.into();
    };
    let given = std::env::var(AGENT_ENV).unwrap_or_default();
    let given: Environment = serde_json::from_str(&given).unwrap_or_default();
    if watched_agent(program) == Some(CLAUDE) {
        claude_code::sign_in(|args| given.command(program, args));
    }
    let failure = given.command(program, args).exec();
    match failure.kind() {
        ErrorKind::NotFound => {
            std::io::Error::new(ErrorKind::NotFound, format!("command not found: {program}"))
        }
        _ => failure,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variables(of: &[(&str, &str)]) -> BTreeMap<String, String> {
        let owned = of
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
        owned.collect()
    }

    #[test]
    fn only_what_the_shell_does_not_set_again_goes_along() {
        let shell = LoginShell {
            variables: variables(&[("LANG", "fr"), ("API", "old"), ("PATH", "/usr/bin:/own")]),
            ..LoginShell::default()
        };
        let own = variables(&[
            ("LANG", "fr"),
            ("API", "new"),
            ("CLAUDE_CONFIG_DIR", "/h/.claude-perso"),
            ("TERM", "xterm"),
            ("HELM_PANE", "3"),
            ("HOME", "/h"),
            ("PATH", "/added:/usr/bin:/own"),
        ]);

        let beyond = Environment::beyond(&shell, &own);

        let expected = variables(&[("API", "new"), ("CLAUDE_CONFIG_DIR", "/h/.claude-perso")]);
        assert_eq!(beyond.variables, expected);
        assert_eq!(beyond.path, [PathBuf::from("/added")]);
    }

    #[test]
    fn another_system_gets_every_variable_but_those_naming_a_place_of_this_mac() {
        let shell = LoginShell {
            home: PathBuf::from("/h"),
            variables: variables(&[
                ("API", "https://api"),
                ("LANG", "fr_FR.UTF-8"),
                ("HOMEBREW_NO_ENV_HINTS", "1"),
                ("SDK", "/h/Library/sdk"),
                ("TOOLS", "/usr/bin:/elsewhere"),
                ("NOTES", "/h/notes"),
                ("ROUTE", "/no-such-place"),
                ("PATH", "/h/.bun/bin:/usr/bin:/h/Library/pnpm"),
            ]),
            ..LoginShell::default()
        };
        let own = variables(&[("TZ", "UTC"), ("API", "https://own"), ("SHELL", "/bin/zsh")]);

        let portable = Environment::portable(&shell, &own);

        let expected = variables(&[
            ("API", "https://own"),
            ("HOME", "/h"),
            ("NOTES", "/h/notes"),
            ("ROUTE", "/no-such-place"),
            ("TZ", "UTC"),
        ]);
        assert_eq!(portable.variables, expected);
        let path = ["/h/.local/bin", "/h/.bun/bin"].map(PathBuf::from);
        assert_eq!(portable.path, path);
    }
}
