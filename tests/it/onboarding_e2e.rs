//! Projects found in the agents' histories (specs/onboarding.md §4), on a home folder
//! laid out as each agent does it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use helm::agents::ShellAliases;
use helm::onboarding::histories::{self, Account};
use helm::onboarding::projects::{self, FoundProject};

struct Home {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        Self { _dir: dir, path }
    }

    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.path.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn repository(&self, name: &str) -> PathBuf {
        let root = self.folder(name);
        let repo = git2::Repository::init(&root).unwrap();
        let author = git2::Signature::now("t", "t@t").unwrap();
        let tree = repo
            .find_tree(repo.index().unwrap().write_tree().unwrap())
            .unwrap();
        repo.commit(Some("HEAD"), &author, &author, "init", &tree, &[])
            .unwrap();
        root
    }

    fn claude_session(&self, config: &str, name: &str, cwd: &Path, days_ago: u32) {
        let cwd = serde_json::json!({ "type": "user", "cwd": cwd });
        self.history(
            &format!("{config}/projects/-some-folder/{name}.jsonl"),
            &format!("{{\"type\":\"summary\"}}\nnot json\n{cwd}\n"),
            days_ago,
        );
    }

    fn codex_session(&self, name: &str, by: &str, cwd: &Path, days_ago: u32) {
        let payload = serde_json::json!({ "id": name, "thread_source": by, "cwd": cwd });
        self.history(
            &format!(".codex/sessions/2026/12/31/rollout-{name}.jsonl"),
            &format!("{}\n", serde_json::json!({ "payload": payload })),
            days_ago,
        );
    }

    fn opencode_table(&self, table: &str, sessions: &[(&str, Option<&str>, &Path)]) {
        let folder = self.folder(".local/share/opencode");
        let database = rusqlite::Connection::open(folder.join("opencode.db")).unwrap();
        database
            .execute_batch(&format!(
                "CREATE TABLE {table} (id TEXT, parent_id TEXT, directory TEXT, time_updated INTEGER)"
            ))
            .unwrap();
        for (id, parent, directory) in sessions {
            database
                .execute(
                    &format!("INSERT INTO {table} VALUES (?1, ?2, ?3, 1798735470037)"),
                    (id, parent, directory.to_str().unwrap()),
                )
                .unwrap();
        }
    }

    fn history(&self, path: &str, content: &str, days_ago: u32) {
        let path = self.path.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        let used = SystemTime::now() - Duration::from_secs(24 * 60 * 60) * days_ago;
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(used).unwrap();
    }

    fn claude(&self, config: &str) -> Account {
        Account::Claude {
            config_dir: self.path.join(config),
        }
    }

    fn projects(&self) -> Vec<FoundProject> {
        self.projects_with(&ShellAliases::default(), &[])
    }

    fn projects_with(&self, aliases: &ShellAliases, scratch: &[PathBuf]) -> Vec<FoundProject> {
        projects::found(
            histories::sessions(&self.path, aliases),
            &self.path,
            scratch,
        )
    }
}

fn roots(projects: &[FoundProject]) -> Vec<&Path> {
    projects
        .iter()
        .map(|project| project.root.as_path())
        .collect()
}

#[test]
fn the_three_agents_count_for_the_same_project_the_last_used_first() {
    let home = Home::new();
    let api = home.repository("dev/api");
    home.claude_session(".claude", "a", &api, 9);
    home.claude_session(".claude-perso", "b", &api, 2);
    home.codex_session("c", "user", &api, 5);
    home.opencode_table("session_v2", &[("d", None, &api)]);

    let projects = home.projects();

    assert_eq!(roots(&projects), [api.as_path()]);
    assert_eq!(projects[0].sessions, 4);
    let mut claude_and_codex = projects[0].accounts.clone();
    claude_and_codex.retain(|account| *account != Account::Opencode);
    assert_eq!(
        claude_and_codex,
        [
            home.claude(".claude-perso"),
            Account::Codex,
            home.claude(".claude")
        ]
    );
    assert!(projects[0].accounts.contains(&Account::Opencode));
}

#[test]
fn a_subfolder_and_a_worktree_count_for_their_root() {
    let home = Home::new();
    let api = home.repository("dev/api");
    let worktree = home.path.join("dev/api.worktrees-feature");
    git2::Repository::open(&api)
        .unwrap()
        .worktree("feature", &worktree, None)
        .unwrap();
    home.claude_session(".claude", "a", &home.folder("dev/api/src"), 1);
    home.claude_session(".claude", "b", &worktree, 2);

    let projects = home.projects();

    assert_eq!(roots(&projects), [api.as_path()]);
    assert_eq!(projects[0].sessions, 2);
}

#[test]
fn an_unversioned_folder_is_a_project() {
    let home = Home::new();
    let notes = home.folder("notes");
    home.claude_session(".claude", "a", &notes, 1);
    let projects = home.projects();
    assert_eq!(roots(&projects), [notes.as_path()]);
    assert!(!projects[0].is_repository);
}

#[test]
fn a_plain_folder_holding_a_project_is_left_out() {
    let home = Home::new();
    let api = home.repository("dev/api");
    home.claude_session(".claude", "a", &api, 2);
    home.claude_session(".claude", "b", &home.folder("dev"), 1);
    assert_eq!(roots(&home.projects()), [api.as_path()]);
}

#[test]
fn a_missing_folder_the_home_its_library_and_scratch_folders_are_left_out() {
    let home = Home::new();
    let scratch = home.folder("scratch");
    home.claude_session(".claude", "a", &home.path.join("gone"), 1);
    home.claude_session(".claude", "b", &home.path, 1);
    home.claude_session(".claude", "c", &home.folder("scratch/try"), 1);
    home.claude_session(".claude", "d", &home.folder("Library/App/work"), 1);
    assert_eq!(home.projects_with(&ShellAliases::default(), &[scratch]), []);
}

#[test]
fn sessions_of_subagents_are_not_the_user_s() {
    let home = Home::new();
    let api = home.repository("api");
    home.claude_session(".claude", "agent-1", &api, 1);
    home.codex_session("c", "subagent", &api, 1);
    home.opencode_table("session_v2", &[("d", Some("parent"), &api)]);
    assert_eq!(home.projects(), []);
}

#[test]
fn an_opencode_session_copied_to_the_new_table_counts_once() {
    let home = Home::new();
    let api = home.repository("api");
    home.opencode_table("session", &[("a", None, &api)]);
    home.opencode_table("session_v2", &[("a", None, &api), ("b", None, &api)]);
    assert_eq!(home.projects()[0].sessions, 2);
}

#[test]
fn a_config_dir_named_by_an_alias_is_read() {
    let home = Home::new();
    let api = home.repository("api");
    home.claude_session("accounts/work", "a", &api, 1);
    let aliases = ShellAliases::from_listing("ccw='CLAUDE_CONFIG_DIR=~/accounts/work claude'\n");
    assert_eq!(home.projects(), []);
    assert_eq!(
        home.projects_with(&aliases, &[])[0].accounts,
        [home.claude("accounts/work")]
    );
}
