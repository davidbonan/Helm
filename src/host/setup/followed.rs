//! The files of this Mac's home a session needs there: Claude's settings and what they
//! name, the shell's, git's.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::login_shell::LoginShell;
use super::{state, AgentSetup};
use crate::agent_watch::claude_session::project_dir_name;
use crate::host::ignored::measure_up_to;
use crate::support_dir::bundle_path_from;

/// What Claude Code writes for the Mac it runs on, in a config dir.
const MACHINE_WRITTEN: [&str; 47] = [
    ".claude.json",
    ".credentials.json",
    ".git",
    ".last-cleanup",
    ".last-update-result.json",
    ".skill-usage-state",
    "ai-telemetry.key",
    "backups",
    "cache",
    "child-logs",
    "chrome",
    "daemon",
    "daemon-auth-cooldown",
    "daemon-auth-status.json",
    "debug",
    "dev-mods",
    "downloads",
    "feedback",
    "feedback-bundles",
    "file-history",
    "history.jsonl",
    "ide",
    "image-cache",
    "jobs",
    "logs",
    "mcp-needs-auth-cache.json",
    "paste-cache",
    "plans",
    "policy-limits.json",
    "projects",
    "remote-settings.json",
    "rm-guard",
    "scheduled-tasks",
    "seed-admin",
    "session-env",
    "sessions",
    "shell-snapshots",
    "spares",
    "state",
    "stats-cache.json",
    "statsig",
    "tasks",
    "teams",
    "telemetry",
    "todos",
    "uploads",
    "usage-data",
];
/// What the user and their agents write there, for every machine.
const AUTHORED: [&str; 14] = [
    "CLAUDE.md",
    "agent-memory",
    "agents",
    "commands",
    "hooks",
    "keybindings.json",
    "output-styles",
    "rules",
    "scripts",
    "settings.json",
    "settings.local.json",
    "skills",
    "themes",
    "workflows",
];
const SHELL_FILES: [&str; 4] = [".zshenv", ".zprofile", ".zshrc", ".zlogin"];
const TOOL_FILES: [&str; 5] = [
    ".gitconfig",
    ".gitignore_global",
    ".npmrc",
    ".config/git",
    ".config/gh",
];
/// The account's own there, a link in the home helm makes: never written through.
const LIBRARY: &str = "Library";
const INSTRUCTIONS: &str = "CLAUDE.md";
const PROJECTS: &str = "projects";
const MEMORY: &str = "memory";
/// Rules name folders a session may touch, not ones it needs.
const PERMISSIONS: &str = "permissions";
const CLAUDE: &str = ".claude";
const SETTINGS: [&str; 2] = ["settings.json", "settings.local.json"];
/// A repository named by a setting goes whole up to this size, else the file alone.
const SMALL_BYTES: u64 = 200 * 1024 * 1024;
/// `skills/<name>`, `plugins/<marketplace>/<plugin>`.
const LINK_DEPTH: usize = 3;
const VERSIONS: &str = "versions";
/// How a program of a Mac starts, built for one processor or for several.
const MACH_O: [[u8; 4]; 2] = [[0xcf, 0xfa, 0xed, 0xfe], [0xca, 0xfe, 0xba, 0xbe]];

/// What a session needs on any host, relative to the home folder, folders whole.
pub fn portable(setup: &AgentSetup, home: &Path) -> BTreeSet<PathBuf> {
    let mut paths = Followed::on_any_host(setup, home).paths;
    paths.retain(|path| !is_mac_program(&home.join(path)));
    paths
}

/// [`portable`], and what only a machine like this one runs: Claude Code, the shell's
/// files, the tools of its `PATH`.
pub fn followed(setup: &AgentSetup, shell: &LoginShell) -> BTreeSet<PathBuf> {
    let home = shell.home.as_path();
    let mut found = Followed::on_any_host(setup, home);
    if let Some(program) = &setup.program {
        found.add(program);
        let resolved = program.canonicalize();
        found.add(&installation_of(resolved.as_deref().unwrap_or(program)));
    }
    for folder in shell.path() {
        if is_tool_folder(home, &folder) && is_small(&folder) {
            found.add(&folder);
        }
    }
    let files = SHELL_FILES.map(|name| home.join(name));
    for path in files.iter().chain(&shell.sourced) {
        found.add_with_target(path);
    }
    found.paths
}

/// What comes back from a host: Claude's settings and skills, for any of its accounts,
/// the files they name, and what it learns of the project at `root`. Never the shell's
/// files, nor another tool's.
pub fn returning(root: &Path, home: &Path) -> BTreeSet<PathBuf> {
    let mut found = Followed::nothing_of(home);
    let mut authored = Vec::new();
    for config in configs(home) {
        found.follow_config(&config, |name| AUTHORED.contains(&name));
        let config = in_home(&config, home);
        authored.extend(AUTHORED.map(|name| config.join(name)));
        authored.push(memory(&config, root));
    }
    // A session may be the first to write one.
    let authored = authored
        .iter()
        .filter_map(|path| path.strip_prefix(home).ok());
    found.paths.extend(authored.map(Path::to_owned));
    found.paths
}

/// Where Claude keeps what it learns of the project at `root`: one folder for a
/// repository, whichever of its worktrees it is learned in.
fn memory(config: &Path, root: &Path) -> PathBuf {
    let repository = git2::Repository::open(root).ok();
    let main = repository.and_then(|repository| {
        let common = repository.commondir();
        let main = common.parent().filter(|_| common.ends_with(".git"));
        main.map(Path::to_owned)
    });
    let project = project_dir_name(main.as_deref().unwrap_or(root));
    config.join(PROJECTS).join(project).join(MEMORY)
}

pub fn is_memory(file: &Path) -> bool {
    let folders: Vec<_> = file.iter().collect();
    let mut nested = folders.windows(3);
    nested.any(|nested| nested[0] == PROJECTS && nested[2] == MEMORY)
}

/// The programs the hooks, the status line and the MCP servers of Claude Code call by
/// name, for any of its accounts.
pub fn programs(home: &Path) -> BTreeSet<String> {
    let mut programs = BTreeSet::new();
    for config in configs(home) {
        let state = state::file(&config, home);
        let files = SETTINGS.map(|name| config.join(name));
        for file in files.iter().chain([&state]) {
            let settings = std::fs::read_to_string(file).unwrap_or_default();
            if let Ok(settings) = serde_json::from_str(&settings) {
                add_programs(&settings, &mut programs);
            }
        }
    }
    programs
}

/// `~/.claude`, and those `CLAUDE_CONFIG_DIR` may name beside it.
fn configs(home: &Path) -> impl Iterator<Item = PathBuf> {
    let entries = std::fs::read_dir(home).into_iter().flatten().flatten();
    let named = entries.filter(|entry| entry.file_name().to_string_lossy().starts_with(CLAUDE));
    let configs = named.map(|entry| entry.path());
    configs.filter(|config| config.is_dir())
}

fn add_programs(settings: &Value, programs: &mut BTreeSet<String>) {
    match settings {
        Value::Object(fields) => {
            let command = fields.get("command").and_then(Value::as_str);
            programs.extend(command.and_then(program_of).map(str::to_owned));
            for value in fields.values() {
                add_programs(value, programs);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| add_programs(item, programs)),
        _ => {}
    }
}

/// `node` of `(node "/hooks/x.js" &)`; `None` when a path names it.
fn program_of(command: &str) -> Option<&str> {
    let first = command.trim_start_matches(|c: char| c.is_whitespace() || c == '(');
    let first = first.split_whitespace().next()?;
    let is_name = |c: char| c.is_ascii_alphanumeric() || "-_.+".contains(c);
    first.chars().all(is_name).then_some(first)
}

struct Followed<'a> {
    home: &'a Path,
    paths: BTreeSet<PathBuf>,
}

fn is_machine_written(name: &str) -> bool {
    let mut written = MACHINE_WRITTEN.iter();
    written.any(|written| name == *written || is_sidecar(name, written))
}

impl<'a> Followed<'a> {
    fn nothing_of(home: &'a Path) -> Self {
        Self {
            home,
            paths: BTreeSet::new(),
        }
    }

    fn on_any_host(setup: &AgentSetup, home: &'a Path) -> Self {
        let mut found = Self::nothing_of(home);
        let default = home.join(CLAUDE);
        for config in BTreeSet::from([&default, &setup.config]) {
            found.follow_config(config, |name| !is_machine_written(name));
        }
        found.add(&memory(&in_home(&setup.config, home), &setup.root));
        let state = state::file(&setup.config, home);
        if let Some(state) = state::shared(&state, &setup.root) {
            found.follow_commands(&state);
        }
        let files = TOOL_FILES.map(|name| home.join(name));
        for path in files.iter().chain(&setup.extra_paths) {
            found.add_with_target(path);
        }
        found
    }

    /// `true` for a path of this home that was not in it yet.
    fn add(&mut self, path: &Path) -> bool {
        let Ok(relative) = path.strip_prefix(self.home) else {
            return false;
        };
        let is_covered = relative
            .ancestors()
            .any(|ancestor| self.paths.contains(ancestor));
        let is_carried = path.exists() && !relative.as_os_str().is_empty();
        if is_covered || !is_carried || relative.starts_with(LIBRARY) {
            return false;
        }
        self.paths.retain(|path| !path.starts_with(relative));
        self.paths.insert(relative.to_owned())
    }

    /// `path`, and the file it leads to when it, or a folder on its way, is a link: dotfiles
    /// kept elsewhere.
    fn add_with_target(&mut self, path: &Path) {
        self.add(path);
        self.add(&in_home(path, self.home));
    }

    /// The entries of `config` whose name `is_followed`, and all that it names.
    fn follow_config(&mut self, config: &Path, is_followed: fn(&str) -> bool) {
        if config.is_symlink() {
            self.add(config);
        }
        let config = &in_home(config, self.home);
        for entry in entries(config) {
            let name = entry.file_name().unwrap_or_default().to_string_lossy();
            if is_followed(&name) {
                self.add(&entry);
                self.follow_links(&entry, LINK_DEPTH);
            }
        }
        self.follow_imports(&config.join(INSTRUCTIONS));
        for settings in SETTINGS {
            let settings = std::fs::read_to_string(config.join(settings)).unwrap_or_default();
            if let Ok(settings) = serde_json::from_str(&settings) {
                self.follow_commands(&settings);
            }
        }
    }

    /// What `path` and the entries under it link to.
    fn follow_links(&mut self, path: &Path, depth: usize) {
        if path.is_symlink() {
            if let Ok(target) = path.canonicalize() {
                self.follow(&target);
            }
            return;
        }
        if depth > 0 {
            for entry in entries(path) {
                self.follow_links(&entry, depth - 1);
            }
        }
    }

    /// `path` named by a setting: its repository with it, when that one is small.
    fn follow(&mut self, path: &Path) {
        let repository = git2::Repository::discover(path).ok();
        let repository =
            repository.and_then(|repository| repository.workdir()?.canonicalize().ok());
        let repository = repository.filter(|root| root != self.home && is_small(root));
        self.add(repository.as_deref().unwrap_or(path));
    }

    /// The files `instructions` import, `@~/notes.md`, and those they import.
    fn follow_imports(&mut self, instructions: &Path) {
        let Ok(text) = std::fs::read_to_string(instructions) else {
            return;
        };
        let written_at = instructions.canonicalize();
        let written_at = written_at.unwrap_or_else(|_| instructions.to_owned());
        let folder = written_at.parent().unwrap_or(self.home);
        let imports = text
            .split_whitespace()
            .filter_map(|word| word.strip_prefix('@'));
        for import in imports {
            let import = match import.strip_prefix("~/") {
                Some(relative) => self.home.join(relative),
                None => folder.join(import),
            };
            if !import.is_file() {
                continue;
            }
            let import = import.canonicalize().unwrap_or(import);
            let paths = self.paths.len();
            self.follow(&import);
            if self.paths.len() != paths {
                self.follow_imports(&import);
            }
        }
    }

    /// Every path of this home the hooks, the status line and the MCP servers run.
    fn follow_commands(&mut self, settings: &Value) {
        match settings {
            Value::Object(fields) => fields
                .iter()
                .filter(|(key, _)| *key != PERMISSIONS)
                .for_each(|(_, value)| self.follow_commands(value)),
            Value::Array(items) => items.iter().for_each(|item| self.follow_commands(item)),
            Value::String(text) => {
                for path in paths_in(text, self.home) {
                    self.follow(&path);
                }
            }
            _ => {}
        }
    }
}

/// Where `path` leads once its links are followed, `path` itself when that is outside of
/// `home`.
fn in_home(path: &Path, home: &Path) -> PathBuf {
    let target = path.canonicalize().ok();
    let target = target.filter(|target| target.starts_with(home));
    target.unwrap_or_else(|| path.to_owned())
}

fn is_mac_program(path: &Path) -> bool {
    let mut magic = [0; 4];
    let read = File::open(path).and_then(|mut file| file.read_exact(&mut magic));
    read.is_ok() && MACH_O.contains(&magic)
}

/// `policy-limits.json.stamp.json` of `policy-limits.json`.
fn is_sidecar(name: &str, written: &str) -> bool {
    name.strip_prefix(written)
        .is_some_and(|rest| rest.starts_with('.'))
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    if folder.is_symlink() {
        return Vec::new();
    }
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).collect()
}

fn is_small(folder: &Path) -> bool {
    let (bytes, is_cut_short) = measure_up_to(SMALL_BYTES, folder);
    bytes < SMALL_BYTES && !is_cut_short
}

/// The existing files and folders of `home` a command names, quoted or not.
fn paths_in(command: &str, home: &Path) -> Vec<PathBuf> {
    let words = command.split(|c: char| c.is_whitespace() || "\"'();|&<>=,".contains(c));
    let paths = words.filter_map(|word| match word.strip_prefix("~/") {
        Some(relative) => Some(home.join(relative)),
        None => word.starts_with('/').then(|| PathBuf::from(word)),
    });
    let is_inside = |path: &PathBuf| path.starts_with(home) && path != home && path.exists();
    paths.filter(is_inside).collect()
}

/// What `program` runs from: the folder of Claude's versions, which drops the old ones
/// itself; the app a signed binary is of; else its file.
fn installation_of(program: &Path) -> PathBuf {
    let versions = program
        .ancestors()
        .find(|folder| folder.ends_with(VERSIONS));
    let whole = versions.map(Path::to_owned);
    let whole = whole.or_else(|| bundle_path_from(program));
    whole.unwrap_or_else(|| program.to_owned())
}

/// `~/.cargo/bin`, not a project's own folder that happens to be in the `PATH`.
fn is_tool_folder(home: &Path, folder: &Path) -> bool {
    let relative = folder.strip_prefix(home).ok();
    let first = relative.and_then(|relative| relative.components().next());
    first.is_some_and(|first| first.as_os_str().as_encoded_bytes().starts_with(b"."))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(tempfile::TempDir);

    impl Home {
        fn with(files: &[(&str, &str)]) -> Self {
            let home = Self(tempfile::tempdir().unwrap());
            for (name, text) in files {
                let path = home.path(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text.replace("HOME", &home.root().to_string_lossy())).unwrap();
            }
            home
        }

        fn root(&self) -> PathBuf {
            self.0.path().canonicalize().unwrap()
        }

        fn path(&self, name: &str) -> PathBuf {
            self.root().join(name)
        }

        fn path_variable(&self) -> String {
            let folders = [".cargo/bin", "dev/scripts"].map(|folder| self.path(folder));
            let folders = std::env::join_paths(folders).unwrap();
            folders.into_string().unwrap()
        }

        fn followed(&self) -> Vec<String> {
            let setup = AgentSetup {
                config: self.path(".claude-work"),
                program: Some(self.path(".local/bin/claude")),
                root: self.path("dev/app"),
                extra_paths: vec![self.path("tools"), "/etc/hosts".into()],
            };
            let shell = LoginShell {
                home: self.root(),
                variables: [("PATH".to_owned(), self.path_variable())].into(),
                sourced: vec![self.path(".toolrc"), "/etc/zshrc".into()],
            };
            let followed = followed(&setup, &shell);
            let paths = followed
                .iter()
                .map(|path| path.to_string_lossy().into_owned());
            paths.collect()
        }
    }

    #[test]
    fn settings_go_along_without_what_claude_writes_for_the_machine() {
        let home = Home::with(&[
            (".claude/settings.json", "{}"),
            (".claude/skills/a/SKILL.md", ""),
            (".claude/projects/x/s.jsonl", ""),
            (".claude/policy-limits.json.stamp.json", ""),
            (".claude-work/CLAUDE.md", ""),
            (".claude-work/.credentials.json", ""),
            (".gitconfig", ""),
            ("tools/run.sh", ""),
            ("unrelated", ""),
        ]);

        assert_eq!(
            home.followed(),
            [
                ".claude/settings.json",
                ".claude/skills",
                ".claude-work/CLAUDE.md",
                ".gitconfig",
                "tools"
            ]
        );
    }

    #[test]
    fn claudes_settings_and_memory_come_back_and_no_other_tools_files() {
        let home = Home::with(&[
            (".claude/CLAUDE.md", "@~/notes/rules.md"),
            (".claude/plugins/known.json", ""),
            (".claude-work/settings.json", "{}"),
            (".gitconfig", ""),
            (".zshrc", ""),
            ("notes/rules.md", ""),
        ]);
        let main = home.path("dev/app");
        let repository = git2::Repository::init(&main).unwrap();
        let author = git2::Signature::now("Test", "test@example.com").unwrap();
        let tree = repository.treebuilder(None).unwrap().write().unwrap();
        let tree = repository.find_tree(tree).unwrap();
        let commit = repository.commit(Some("HEAD"), &author, &author, "first", &tree, &[]);
        commit.unwrap();
        let worktree = home.path("dev/app.feat");
        repository.worktree("feat", &worktree, None).unwrap();

        let returning = returning(&worktree, &home.root());

        let learned = format!("projects/{}/memory", project_dir_name(&main));
        let learned = format!(".claude-work/{learned}/MEMORY.md");
        let comes_back = |file: &&str| {
            let mut returning = returning.iter();
            returning.any(|path| Path::new(file).starts_with(path))
        };
        let files = [
            ".claude/CLAUDE.md",
            ".claude/commands/new.md",
            &learned,
            "notes/rules.md",
            ".claude/plugins/known.json",
            ".claude/projects/x/s1.jsonl",
            ".gitconfig",
            ".zshrc",
        ];
        let (back, stay) = files.split_at(4);
        assert!(back.iter().all(comes_back), "{returning:?}");
        assert!(!stay.iter().any(comes_back), "{returning:?}");
        assert!(is_memory(Path::new(&learned)));
    }

    #[test]
    fn claude_goes_along_with_its_versions_and_the_users_tools_of_the_path() {
        let home = Home::with(&[
            (".local/share/claude/versions/2.1.1", ""),
            (".local/share/claude/versions/2.1.0", ""),
            (".local/bin/other", ""),
            (".cargo/bin/rustup", ""),
            ("dev/scripts/mine", ""),
        ]);
        let installed = home.path(".local/share/claude/versions/2.1.1");
        std::os::unix::fs::symlink(installed, home.path(".local/bin/claude")).unwrap();

        assert_eq!(
            home.followed(),
            [
                ".cargo/bin",
                ".local/bin/claude",
                ".local/share/claude/versions"
            ]
        );
    }

    #[test]
    fn what_the_settings_name_goes_along_with_its_small_repository() {
        let home = Home::with(&[
            (
                ".claude/CLAUDE.md",
                "@~/notes/rules.md\nmail me@example.com",
            ),
            ("notes/rules.md", "@more.md"),
            ("notes/more.md", ""),
            (
                ".claude/settings.json",
                r#"{"permissions":{"allow":["Read(HOME/unrelated)"]},"hooks":{"Stop":[{"hooks":[{"command":"(node \"HOME/conf/hooks/track.js\" >/dev/null &)"}]}]}}"#,
            ),
            ("unrelated", ""),
            ("conf/hooks/track.js", ""),
            ("conf/skills/mine/SKILL.md", ""),
            (".toolrc", ""),
            (".claude/skills/other/SKILL.md", ""),
        ]);
        git2::Repository::init(home.path("conf")).unwrap();
        let link = home.path(".claude/skills/mine");
        std::os::unix::fs::symlink(home.path("conf/skills/mine"), link).unwrap();

        assert_eq!(
            home.followed(),
            [
                ".claude/CLAUDE.md",
                ".claude/settings.json",
                ".claude/skills",
                ".toolrc",
                "conf",
                "notes/more.md",
                "notes/rules.md"
            ]
        );
    }
}
