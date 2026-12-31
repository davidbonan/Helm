//! A worktree's state exchanged between two folders (specs/hosts.md §5), on real repositories.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use git2::{Oid, Repository};
use helm::git::cli;
use helm::host::checkpoint::{
    Arrival, CheckpointError, Landed, Prevailing, Shared, Worktree, ARRIVED, LARGE_FILE_BYTES,
    TAKEN,
};

const HOST: &str = "m1";

/// The same project on this Mac and on the host.
struct Copies {
    _tmp: tempfile::TempDir,
    here: PathBuf,
    there: PathBuf,
    folders: PathBuf,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = cli::run(dir, args).unwrap();
    assert!(output.success(), "git {args:?}: {}", output.stderr);
    output.stdout
}

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap()
}

fn with_identity(dir: &Path) {
    let mut config = Repository::open(dir).unwrap().config().unwrap();
    config.set_str("user.name", "Test").unwrap();
    config.set_str("user.email", "test@example.com").unwrap();
    config.set_bool("commit.gpgsign", false).unwrap();
}

fn commit_all(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", message]);
}

const TEN_LINES: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";

impl Copies {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let copies = Self {
            here: root.join("here/project"),
            there: root.join("there/project"),
            folders: root.join("folders"),
            _tmp: tmp,
        };
        fs::create_dir_all(&copies.here).unwrap();
        fs::create_dir_all(&copies.there).unwrap();
        copies
    }

    /// One commit here, received there: both sides share it.
    fn shared() -> (Self, Oid) {
        let copies = Self::new();
        for dir in [&copies.here, &copies.there] {
            git(dir, &["init", "-q", "-b", "main"]);
            with_identity(dir);
        }
        write(&copies.here, "lib.rs", TEN_LINES);
        write(&copies.here, "gone.rs", "gone\n");
        write(&copies.here, ".gitignore", ".env\ntarget/\n");
        commit_all(&copies.here, "first");
        let shared = copies.send_first();
        (copies, shared)
    }

    fn here(&self) -> Worktree {
        Worktree::open(&Shared::with(HOST, &self.here), &self.folders).unwrap()
    }

    fn there(&self) -> Worktree {
        Worktree::open(&Shared::with(HOST, &self.there), &self.folders).unwrap()
    }

    /// Takes the state of `from`, to land in `to`.
    fn carry(&self, [from, to]: [&Path; 2]) -> Oid {
        let open = |root| Worktree::open(&Shared::with(HOST, root), &self.folders).unwrap();
        let taken = open(from).take().unwrap().id;
        let source = open(from).git_dir().to_string_lossy().into_owned();
        let refs = [
            Shared::with(HOST, from).reference(TAKEN),
            Shared::with(HOST, to).reference(ARRIVED),
        ];
        let refs = format!("+{}", refs.join(":"));
        git(
            open(to).git_dir(),
            &["fetch", "-q", "--no-tags", &source, &refs],
        );
        taken
    }

    fn send_first(&self) -> Oid {
        let there = self.there();
        let theirs = self.carry([&self.here, &self.there]);
        let arrival = Arrival {
            base: None,
            theirs,
            prevailing: Prevailing::Theirs,
        };
        assert_eq!(there.land(&arrival).unwrap().checkpoint.id, theirs);
        theirs
    }

    /// The host's state lands here, the host's version staying on the same lines.
    fn bring(&self, base: Oid) -> (Oid, Landed) {
        let here = self.here();
        let theirs = self.carry([&self.there, &self.here]);
        let arrival = Arrival {
            base: Some(base),
            theirs,
            prevailing: Prevailing::Theirs,
        };
        (theirs, here.land(&arrival).unwrap())
    }

    /// This Mac's state lands there, the host's version staying on the same lines.
    fn send(&self, base: Oid) -> Landed {
        let there = self.there();
        let theirs = self.carry([&self.here, &self.there]);
        let arrival = Arrival {
            base: Some(base),
            theirs,
            prevailing: Prevailing::Ours,
        };
        there.land(&arrival).unwrap()
    }
}

fn status(dir: &Path) -> String {
    git(dir, &["status", "--porcelain", "-uall"])
}

fn head(dir: &Path) -> String {
    git(dir, &["log", "-1", "--format=%H %s %D"])
}

#[test]
fn a_worktree_lands_with_its_index_its_branch_and_every_kind_of_change() {
    let (copies, shared) = Copies::shared();
    git(&copies.here, &["switch", "-qc", "feat/x"]);
    write(&copies.here, "lib.rs", &format!("{TEN_LINES}staged\n"));
    git(&copies.here, &["add", "lib.rs"]);
    write(
        &copies.here,
        "lib.rs",
        &format!("{TEN_LINES}staged\nunstaged\n"),
    );
    write(&copies.here, "new/file.txt", "untracked\n");
    write(&copies.here, "run.sh", "#!/bin/sh\n");
    fs::set_permissions(
        copies.here.join("run.sh"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    std::os::unix::fs::symlink("lib.rs", copies.here.join("link.rs")).unwrap();
    fs::remove_file(copies.here.join("gone.rs")).unwrap();

    let landed = copies.send(shared);

    assert_eq!(landed.loss, None);
    assert_eq!(
        copies.there().take().unwrap().id,
        copies.here().take().unwrap().id
    );
    assert_eq!(status(&copies.there), status(&copies.here));
    assert_eq!(
        git(&copies.there, &["diff", "--cached"]),
        git(&copies.here, &["diff", "--cached"])
    );
    assert_eq!(head(&copies.there), head(&copies.here));
    let mode = fs::metadata(copies.there.join("run.sh"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111);
    assert_eq!(
        fs::read_link(copies.there.join("link.rs")).unwrap(),
        Path::new("lib.rs")
    );
    assert!(!copies.there.join("gone.rs").exists());
}

#[test]
fn the_same_state_gives_the_same_id_and_leaves_the_users_index_alone() {
    let (copies, _) = Copies::shared();
    write(&copies.here, "new.txt", "untracked\n");
    let index = copies.here.join(".git/index");
    let before = fs::read(&index).unwrap();

    let first = copies.here().take().unwrap().id;
    let second = copies.here().take().unwrap().id;

    assert_eq!(first, second);
    assert_eq!(fs::read(&index).unwrap(), before);
    assert_eq!(status(&copies.here), "?? new.txt\n");
}

#[test]
fn the_agents_commit_arrives_under_the_edit_the_user_made_meanwhile() {
    let (copies, shared) = Copies::shared();
    write(&copies.there, "lib.rs", &TEN_LINES.replace("10\n", "ten\n"));
    commit_all(&copies.there, "the agent's");
    write(&copies.here, "lib.rs", &TEN_LINES.replace("1\n2", "one\n2"));

    let (theirs, landed) = copies.bring(shared);

    assert_eq!(landed.loss, None);
    assert_eq!(head(&copies.here), head(&copies.there));
    assert_eq!(
        read(&copies.here, "lib.rs"),
        TEN_LINES.replace("1\n2", "one\n2").replace("10\n", "ten\n")
    );
    let uncommitted = git(&copies.here, &["diff", "-U0"]);
    assert!(
        uncommitted.contains("+one") && !uncommitted.contains("ten"),
        "{uncommitted}"
    );

    copies.send(theirs);
    assert_eq!(
        copies.there().take().unwrap().id,
        copies.here().take().unwrap().id
    );
}

#[test]
fn on_the_same_line_the_hosts_version_stays_and_the_users_is_set_aside() {
    let (copies, shared) = Copies::shared();
    write(
        &copies.there,
        "lib.rs",
        &TEN_LINES.replace("5\n", "agent\n"),
    );
    write(&copies.there, "other.rs", "agent\n");
    write(&copies.here, "lib.rs", &TEN_LINES.replace("5\n", "user\n"));
    let mine = copies.here().take().unwrap().id;

    let (_, landed) = copies.bring(shared);

    let loss = landed.loss.unwrap();
    assert_eq!(loss.lost, mine);
    assert_eq!(loss.left_out.files, ["lib.rs"]);
    assert!(!loss.left_out.commits);
    assert!(read(&copies.here, "lib.rs").contains("agent\n"));
    assert_eq!(read(&copies.here, "other.rs"), "agent\n");
    let aside = copies.here().set_aside(&loss).unwrap();
    assert_eq!(aside.branch, None);
    let kept = git(
        &copies.here,
        &["show", &format!("{}:lib.rs", aside.reference)],
    );
    assert_eq!(kept, TEN_LINES.replace("5\n", "user\n"));
}

#[test]
fn commits_on_both_sides_keep_the_hosts_and_leave_the_users_on_a_branch() {
    let (copies, shared) = Copies::shared();
    write(&copies.there, "agent.rs", "agent\n");
    commit_all(&copies.there, "the agent's");
    write(&copies.here, "user.rs", "user\n");
    commit_all(&copies.here, "the user's");

    let (_, landed) = copies.bring(shared);

    let loss = landed.loss.unwrap();
    assert!(loss.left_out.commits && loss.left_out.files.is_empty());
    assert_eq!(head(&copies.here), head(&copies.there));
    assert_eq!(read(&copies.here, "user.rs"), "user\n");
    let branch = copies.here().set_aside(&loss).unwrap().branch.unwrap();
    assert!(branch.starts_with("main-aside-"));
    let kept = git(&copies.here, &["log", "-1", "--format=%s", &branch]);
    assert_eq!(kept, "the user's\n");
}

#[test]
fn a_branch_the_agent_starts_is_followed_and_nothing_else_moves() {
    let (copies, shared) = Copies::shared();
    git(&copies.there, &["switch", "-qc", "feat/agent"]);
    write(&copies.there, "agent.rs", "agent\n");
    commit_all(&copies.there, "the agent's");
    let main = git(&copies.here, &["rev-parse", "main"]);

    copies.bring(shared);

    assert_eq!(
        git(&copies.here, &["branch", "--show-current"]),
        "feat/agent\n"
    );
    assert_eq!(git(&copies.here, &["rev-parse", "main"]), main);
    assert_eq!(status(&copies.here), "");
}

#[test]
fn a_reset_by_the_agent_is_followed_without_a_loss() {
    let (copies, _) = Copies::shared();
    write(&copies.here, "lib.rs", "second\n");
    commit_all(&copies.here, "second");
    let shared = copies.send(copies.there().take().unwrap().id).checkpoint.id;
    git(&copies.there, &["reset", "-q", "--hard", "HEAD~1"]);

    let (_, landed) = copies.bring(shared);

    assert_eq!(landed.loss, None);
    assert_eq!(head(&copies.here), head(&copies.there));
    assert_eq!(read(&copies.here, "lib.rs"), TEN_LINES);
}

#[test]
fn nothing_is_taken_in_the_middle_of_a_merge() {
    let (copies, _) = Copies::shared();
    git(&copies.here, &["switch", "-qc", "other"]);
    write(&copies.here, "lib.rs", "other\n");
    commit_all(&copies.here, "other");
    git(&copies.here, &["switch", "-q", "main"]);
    write(&copies.here, "lib.rs", "main\n");
    commit_all(&copies.here, "main");
    assert!(!cli::run(&copies.here, &["merge", "other"])
        .unwrap()
        .success());

    assert_eq!(copies.here().take(), Err(CheckpointError::Unsettled));
}

#[test]
fn ignored_and_large_untracked_files_stay_out_of_the_repository() {
    let (copies, shared) = Copies::shared();
    write(&copies.here, ".env", "SECRET=1\n");
    write(&copies.here, "small.bin", "small\n");
    let large = fs::File::create(copies.here.join("large.bin")).unwrap();
    large.set_len(LARGE_FILE_BYTES + 1).unwrap();

    copies.send(shared);

    assert!(copies.there.join("small.bin").exists());
    assert!(!copies.there.join(".env").exists());
    assert!(!copies.there.join("large.bin").exists());
    assert!(copies.here.join("large.bin").exists());
}

#[test]
fn a_repository_without_a_commit_lands_too() {
    let copies = Copies::new();
    for dir in [&copies.here, &copies.there] {
        git(dir, &["init", "-q", "-b", "main"]);
    }
    write(&copies.here, "a.txt", "a\n");
    git(&copies.here, &["add", "a.txt"]);

    copies.send_first();

    assert_eq!(status(&copies.there), "A  a.txt\n");
}

#[test]
fn a_folder_without_git_is_copied_and_gets_none() {
    let copies = Copies::new();
    write(&copies.here, "notes/a.txt", "a\n");

    let shared = copies.send_first();
    write(&copies.there, "notes/b.txt", "b\n");
    copies.bring(shared);

    assert_eq!(read(&copies.here, "notes/b.txt"), "b\n");
    assert!(!copies.here.join(".git").exists());
    assert!(!copies.there.join(".git").exists());
}

#[test]
fn work_already_on_the_host_is_told_as_lost_when_this_macs_replaces_it() {
    let (copies, _) = Copies::shared();
    write(&copies.there, "own.rs", "left on the host\n");
    write(&copies.here, "lib.rs", "newer\n");
    let theirs = copies.carry([&copies.here, &copies.there]);

    let landed = copies
        .there()
        .land(&Arrival {
            base: None,
            theirs,
            prevailing: Prevailing::Theirs,
        })
        .unwrap();

    assert_eq!(landed.checkpoint.id, theirs);
    let loss = landed.loss.unwrap();
    let aside = copies.there().set_aside(&loss).unwrap();
    let kept = git(
        &copies.there,
        &["show", &format!("{}:own.rs", aside.reference)],
    );
    assert_eq!(kept, "left on the host\n");
}

#[test]
fn a_linked_worktree_keeps_its_own_state() {
    let (copies, _) = Copies::shared();
    let linked = copies.here.with_file_name("linked");
    git(
        &copies.here,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "side",
            linked.to_str().unwrap(),
        ],
    );
    write(&linked, "side.rs", "side\n");

    let worktree = Worktree::open(&Shared::with(HOST, &linked), &copies.folders).unwrap();

    assert_ne!(
        worktree.take().unwrap().id,
        copies.here().take().unwrap().id
    );
    assert_eq!(status(&copies.here), "");
}

#[test]
fn a_push_by_the_agent_shows_here_without_a_fetch() {
    let (copies, shared) = Copies::shared();
    let forge = copies.here.with_file_name("forge.git");
    git(
        &copies.here,
        &["init", "-q", "--bare", forge.to_str().unwrap()],
    );
    for dir in [&copies.here, &copies.there] {
        git(dir, &["remote", "add", "origin", forge.to_str().unwrap()]);
    }
    git(&copies.there, &["switch", "-qc", "feat/pushed"]);
    write(&copies.there, "agent.rs", "agent\n");
    commit_all(&copies.there, "the agent's");
    git(&copies.there, &["push", "-qu", "origin", "feat/pushed"]);

    copies.bring(shared);

    assert_eq!(
        git(&copies.here, &["status", "-sb"]),
        "## feat/pushed...origin/feat/pushed\n"
    );
}

/// Two files no checkpoint holds: one too large, one git ignores.
fn uncarried_in(dir: &Path, env: &str) {
    let large = fs::File::create(dir.join("data.db")).unwrap();
    large.set_len(LARGE_FILE_BYTES + 1).unwrap();
    write(dir, ".env", env);
}

#[test]
fn files_no_checkpoint_held_do_not_stop_the_commit_that_takes_them_in() {
    let (copies, shared) = Copies::shared();
    uncarried_in(&copies.here, "mine\n");
    uncarried_in(&copies.there, "the agent's\n");
    git(&copies.there, &["add", "-f", ".env"]);
    commit_all(&copies.there, "data");

    let (_, landed) = copies.bring(shared);

    assert_eq!(git(&copies.here, &["log", "-1", "--format=%s"]), "data\n");
    assert_eq!(read(&copies.here, ".env"), "the agent's\n");
    assert_eq!(status(&copies.here), "");
    let loss = landed.loss.unwrap();
    assert_eq!(loss.left_out.files, [".env"]);
    let aside = copies.here().set_aside(&loss).unwrap();
    let kept = format!("{}:.env", aside.reference);
    assert_eq!(git(&copies.here, &["show", &kept]), "mine\n");
}

/// As the disk spells them, whatever the case one asks for.
fn names(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).unwrap().flatten();
    let names = entries.map(|entry| entry.file_name().into_string().unwrap());
    let mut names: Vec<_> = names.filter(|name| name != ".git").collect();
    names.sort();
    names
}

fn rename_by_case(dir: &Path) {
    git(dir, &["mv", "lib.rs", "Lib.rs"]);
    git(dir, &["mv", "docs/a.md", "docs/A.md"]);
}

fn with_docs() -> (Copies, Oid) {
    let (copies, _) = Copies::shared();
    write(&copies.here, "docs/a.md", "a");
    commit_all(&copies.here, "docs");
    let base = copies.send_first();
    (copies, base)
}

fn is_renamed_by_case(dir: &Path) {
    assert_eq!(names(dir), [".gitignore", "Lib.rs", "docs", "gone.rs"]);
    assert_eq!(names(&dir.join("docs")), ["A.md"]);
    assert_eq!(read(dir, "Lib.rs"), TEN_LINES);
    let status = status(dir);
    let mut renamed: Vec<_> = status.lines().collect();
    renamed.sort_unstable();
    assert_eq!(
        renamed,
        ["R  docs/a.md -> docs/A.md", "R  lib.rs -> Lib.rs"]
    );
}

#[test]
fn a_rename_by_case_alone_on_the_host_is_followed_here() {
    let (copies, base) = with_docs();
    rename_by_case(&copies.there);
    // As on a disk that tells the case, where helm's index follows the new name.
    fs::remove_file(copies.there.join(".git/helm-index-m1")).unwrap();

    let (theirs, landed) = copies.bring(base);

    assert_eq!((landed.loss, landed.checkpoint.id), (None, theirs));
    is_renamed_by_case(&copies.here);
    assert_eq!(copies.here().take().unwrap().id, theirs, "it stays so");
}

#[test]
fn a_rename_by_case_alone_here_is_followed_on_the_host() {
    let (copies, base) = with_docs();
    rename_by_case(&copies.here);

    assert_eq!(copies.send(base).loss, None);

    is_renamed_by_case(&copies.there);
}
