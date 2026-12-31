//! The agents of this Mac (specs/onboarding.md §4, §6): the ones that can read a project,
//! and what the agents table lacks to run each Claude account.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::histories::{config_dir_of, Account, CLAUDE_DIR};
use super::projects::FoundProject;
use crate::agents::{Agent, Preset, ShellAliases};
use crate::child_session::CONFIG_DIR_ENV;
use crate::git::cli::{is_executable, locate_program};
use crate::terminal::pty::shell_single_quote;

/// An installed agent, on one of its accounts, able to read a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reader {
    pub name: String,
    pub account: Account,
    /// Claude Code on `~/.claude`, the account it takes unless told another.
    pub is_default_claude: bool,
    /// The program itself: an alias may add options that lift its restrictions.
    pub program: PathBuf,
}

/// Where the user's shell finds its programs and its Claude accounts.
pub struct Shell<'a> {
    pub home: &'a Path,
    pub search_path: Option<OsString>,
    pub aliases: &'a ShellAliases,
}

impl Shell<'_> {
    /// `None` when the agent is not installed.
    fn program(&self, preset: Preset) -> Option<PathBuf> {
        locate_program(preset.program(), self.search_path.clone()).or_else(|| {
            let aliased = PathBuf::from(self.aliases.program_of(preset.program())?);
            (aliased.is_absolute() && is_executable(&aliased)).then_some(aliased)
        })
    }

    fn config_dir(&self, command: &str) -> PathBuf {
        config_dir_of(command, self.home, self.aliases).unwrap_or_else(|| self.default_config_dir())
    }

    fn default_config_dir(&self) -> PathBuf {
        let dir = self.home.join(CLAUDE_DIR);
        dir.canonicalize().unwrap_or(dir)
    }

    fn runs_claude(&self, command: &str) -> bool {
        self.aliases
            .program_of(command)
            .is_some_and(|program| program.rsplit('/').next() == Some(Preset::ClaudeCode.program()))
    }

    /// The shortest alias that runs Claude Code on `config_dir`.
    fn alias_of(&self, config_dir: &Path) -> Option<String> {
        self.aliases
            .names()
            .into_iter()
            .filter(|alias| self.runs_claude(alias) && self.config_dir(alias) == config_dir)
            .min_by_key(String::len)
    }
}

/// The installed agents, Claude Code once per account.
pub fn readers(shell: &Shell<'_>, config_dirs: &[PathBuf]) -> Vec<Reader> {
    let default_dir = shell.default_config_dir();
    let mut claude_dirs = config_dirs.to_vec();
    if claude_dirs.is_empty() {
        claude_dirs.push(default_dir.clone());
    }
    let claudes = claude_dirs.into_iter().map(|config_dir| {
        let name = match config_dir == default_dir {
            true => Preset::ClaudeCode.name().to_owned(),
            false => account_name(&config_dir),
        };
        (name, Account::Claude { config_dir })
    });
    let others = [Account::Codex, Account::Opencode]
        .map(|account| (account.preset().name().to_owned(), account));
    claudes
        .chain(others)
        .filter_map(|(name, account)| {
            let program = shell.program(account.preset())?;
            Some(Reader {
                name,
                is_default_claude: matches!(
                    &account,
                    Account::Claude { config_dir } if *config_dir == default_dir
                ),
                account,
                program,
            })
        })
        .collect()
}

/// The reader proposed for a project, by index: the account that last worked there, else
/// the one last used on this Mac, else the first.
pub fn reader_of(accounts: &[Account], projects: &[FoundProject], readers: &[Reader]) -> usize {
    accounts
        .iter()
        .chain(projects.iter().flat_map(|project| &project.accounts))
        .find_map(|account| readers.iter().position(|it| it.account == *account))
        .unwrap_or_default()
}

/// What the review offers to change in the agents table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableChanges {
    pub added: Vec<Agent>,
    /// Names of presets whose program is not installed, on a table never edited.
    pub removed: Vec<String>,
}

pub fn table_changes(table: &[Agent], shell: &Shell<'_>, config_dirs: &[PathBuf]) -> TableChanges {
    let covered: Vec<PathBuf> = table
        .iter()
        .filter(|agent| shell.runs_claude(&agent.command))
        .map(|agent| shell.config_dir(&agent.command))
        .collect();
    let default_dir = shell.default_config_dir();
    let added = match shell.program(Preset::ClaudeCode) {
        Some(_) => config_dirs
            .iter()
            .filter(|dir| **dir != default_dir && !covered.contains(dir))
            .map(|dir| claude_agent(dir, shell))
            .collect(),
        None => Vec::new(),
    };
    let removed = match table == Agent::defaults() {
        true => Preset::ALL
            .into_iter()
            .filter(|preset| shell.program(*preset).is_none())
            .map(|preset| preset.name().to_owned())
            .collect(),
        false => Vec::new(),
    };
    TableChanges { added, removed }
}

fn claude_agent(config_dir: &Path, shell: &Shell<'_>) -> Agent {
    let invocation = shell.alias_of(config_dir).unwrap_or_else(|| {
        format!(
            "{CONFIG_DIR_ENV}={} {}",
            shell_single_quote(&config_dir.to_string_lossy()),
            Preset::ClaudeCode.program()
        )
    });
    Preset::ClaudeCode.agent_run_as(&account_name(config_dir), &invocation)
}

/// `~/.claude-perso` → `Claude perso`, `~/work/.claude` → `Claude work`.
fn account_name(config_dir: &Path) -> String {
    let file_name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let folder = file_name(config_dir);
    let own = folder
        .strip_prefix(CLAUDE_DIR)
        .unwrap_or(&folder)
        .trim_matches(['-', '_', '.']);
    match own.is_empty() {
        true => format!(
            "Claude {}",
            config_dir.parent().map(file_name).unwrap_or_default()
        ),
        false => format!("Claude {own}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::SystemTime;

    /// A home whose `bin` holds the programs named.
    struct Mac {
        dir: tempfile::TempDir,
        aliases: ShellAliases,
    }

    impl Mac {
        fn with(programs: &[&str], aliases: &str) -> Self {
            let mac = Self {
                dir: tempfile::tempdir().unwrap(),
                aliases: ShellAliases::from_listing(aliases),
            };
            std::fs::create_dir(mac.dir.path().join("bin")).unwrap();
            for program in programs {
                mac.install(&format!("bin/{program}"));
            }
            mac
        }

        fn install(&self, path: &str) -> PathBuf {
            let path = self.dir.path().join(path);
            std::fs::write(&path, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        }

        fn config_dir(&self, name: &str) -> PathBuf {
            let dir = self.dir.path().join(name);
            std::fs::create_dir_all(&dir).unwrap();
            dir.canonicalize().unwrap()
        }

        fn shell(&self) -> Shell<'_> {
            Shell {
                home: self.dir.path(),
                search_path: Some(self.dir.path().join("bin").into()),
                aliases: &self.aliases,
            }
        }
    }

    fn names(readers: &[Reader]) -> Vec<&str> {
        readers.iter().map(|reader| reader.name.as_str()).collect()
    }

    fn project_of(accounts: &[Account]) -> FoundProject {
        FoundProject {
            root: PathBuf::from("/dev/api"),
            is_repository: true,
            last_used: SystemTime::UNIX_EPOCH,
            sessions: 1,
            accounts: accounts.to_vec(),
        }
    }

    #[test]
    fn claude_code_reads_on_each_of_its_accounts() {
        let mac = Mac::with(&["claude", "codex"], "");
        let dirs = [mac.config_dir(".claude"), mac.config_dir(".claude-perso")];
        let readers = readers(&mac.shell(), &dirs);
        assert_eq!(names(&readers), ["Claude Code", "Claude perso", "Codex"]);
    }

    #[test]
    fn an_alias_s_options_are_dropped() {
        let mac = Mac::with(&["opencode"], "opencode='opencode --auto'\n");
        let readers = readers(&mac.shell(), &[]);
        assert_eq!(readers[0].program, mac.dir.path().join("bin/opencode"));
    }

    #[test]
    fn a_program_only_an_alias_reaches_is_installed() {
        let mut mac = Mac::with(&[], "");
        let program = mac.install("claude");
        mac.aliases = ShellAliases::from_listing(&format!("claude={} --x\n", program.display()));
        let readers = readers(&mac.shell(), &[]);
        assert_eq!(readers[0].program, program);
    }

    #[test]
    fn a_project_is_read_by_the_account_that_last_worked_there() {
        let mac = Mac::with(&["claude", "codex"], "");
        let dirs = [mac.config_dir(".claude"), mac.config_dir(".claude-perso")];
        let readers = readers(&mac.shell(), &dirs);
        let perso = Account::Claude {
            config_dir: dirs[1].clone(),
        };
        let name = |accounts: &[Account], projects: &[FoundProject]| {
            readers[reader_of(accounts, projects, &readers)]
                .name
                .clone()
        };
        let elsewhere = [project_of(&[Account::Opencode, Account::Codex])];

        assert_eq!(name(&[perso], &elsewhere), "Claude perso");
        assert_eq!(name(&[], &elsewhere), "Codex");
        assert_eq!(name(&[], &[]), "Claude Code");
    }

    #[test]
    fn an_account_the_table_lacks_is_added_under_its_alias() {
        let mac = Mac::with(
            &["claude", "codex", "opencode"],
            "ccp='CLAUDE_CONFIG_DIR=~/.claude-perso claude'\npersonal='ccp --verbose'\n",
        );
        let dirs = [mac.config_dir(".claude"), mac.config_dir(".claude-perso")];
        let changes = table_changes(&Agent::defaults(), &mac.shell(), &dirs);
        assert_eq!(changes.removed, [""; 0]);
        assert_eq!(changes.added.len(), 1);
        assert_eq!(changes.added[0].name, "Claude perso");
        assert_eq!(changes.added[0].command, "ccp");
        assert_eq!(
            changes.added[0].headless_command,
            "ccp --model haiku -p \"$HELM_PROMPT\""
        );
    }

    #[test]
    fn an_account_without_alias_names_its_config_dir() {
        let mac = Mac::with(&["claude"], "");
        let work = mac.config_dir("work/.claude");
        let changes = table_changes(&[], &mac.shell(), std::slice::from_ref(&work));
        assert_eq!(changes.added[0].name, "Claude work");
        assert_eq!(
            changes.added[0].command,
            format!("CLAUDE_CONFIG_DIR='{}' claude", work.display())
        );
    }

    #[test]
    fn an_account_the_table_already_runs_is_not_added() {
        let mac = Mac::with(
            &["claude"],
            "ccp='CLAUDE_CONFIG_DIR=~/.claude-perso claude'\n",
        );
        let dirs = [mac.config_dir(".claude-perso")];
        let table = [Agent::new("Mine", "ccp --model opus")];
        let changes = table_changes(&table, &mac.shell(), &dirs);
        assert_eq!(changes, TableChanges::default());
    }

    #[test]
    fn missing_programs_leave_a_table_never_edited_only() {
        let mac = Mac::with(&["claude"], "");
        let untouched = table_changes(&Agent::defaults(), &mac.shell(), &[]);
        assert_eq!(untouched.removed, ["Codex", "opencode"]);
        let edited = [Agent::new("Codex", "codex")];
        assert_eq!(
            table_changes(&edited, &mac.shell(), &[]),
            TableChanges::default()
        );
    }
}
