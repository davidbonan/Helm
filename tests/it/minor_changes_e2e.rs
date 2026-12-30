//! Business E2E for the minor changes of a pull request: real repo → patches → prompt
//! → agent subprocess → paths, with a **fake agent** (shell script).

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use helm::agents::MinorChangesSettings;
use helm::git::diff::DiffLine;
use helm::pull_requests::minor_changes::{find_minor_changes, JudgedMinor, MinorChangesJob};

/// The files of a commit: path and content.
type Tree = Vec<(&'static str, String)>;

/// A pull request and an agent running `script`, `$PROMPT` being where it may leave the
/// prompt it got.
struct Fixture {
    dir: tempfile::TempDir,
    job: MinorChangesJob,
}

impl Fixture {
    /// `src/types.ts` changes in one place, `src/billing.ts` in two far enough apart to
    /// be two hunks.
    fn with_agent(script: &str) -> Self {
        Self::changing(types_and_billing(1), types_and_billing(2), script)
    }

    fn changing(before: Tree, after: Tree, script: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        let repo = git2::Repository::init(&root).unwrap();
        let base = commit(&repo, &before);
        let head = commit(&repo, &after);
        let agent = dir.path().join("agent");
        let prompt = dir.path().join("prompt.txt");
        fs::write(
            &agent,
            format!("#!/bin/sh\nPROMPT='{}'\n{script}\n", prompt.display()),
        )
        .unwrap();
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
        let request = MinorChangesSettings::default()
            .request_running(&format!("'{}' \"$HELM_PROMPT\"", agent.display()));
        Self {
            job: MinorChangesJob {
                root,
                base,
                head,
                request,
            },
            dir,
        }
    }

    fn found(&self) -> Result<JudgedMinor, String> {
        find_minor_changes(Path::new("/bin/sh"), &self.job)
    }
}

fn types_and_billing(version: u32) -> Tree {
    let untouched = "// untouched\n".repeat(20);
    vec![
        ("src/types.ts", format!("export type V = {version};\n")),
        (
            "src/billing.ts",
            format!("export const rate = {version};\n{untouched}import v{version};\n"),
        ),
    ]
}

fn commit(repo: &git2::Repository, tree: &Tree) -> git2::Oid {
    let mut builder = git2::build::TreeUpdateBuilder::new();
    for (path, content) in tree {
        let blob = repo.blob(content.as_bytes()).unwrap();
        builder.upsert(*path, blob, git2::FileMode::Blob);
    }
    let empty = repo.treebuilder(None).unwrap().write().unwrap();
    let empty = repo.find_tree(empty).unwrap();
    let tree = builder.create_updated(repo, &empty).unwrap();
    let tree = repo.find_tree(tree).unwrap();
    let author = git2::Signature::now("t", "t@t").unwrap();
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    let parents: Vec<&git2::Commit> = parent.iter().collect();
    repo.commit(Some("HEAD"), &author, &author, "c", &tree, &parents)
        .unwrap()
}

#[test]
fn the_agent_judges_every_patch_and_its_answer_names_the_minor_changes() {
    let fixture = Fixture::with_agent(
        "printf '%s' \"$1\" > \"$PROMPT\"\nprintf 'src/types.ts\\nsrc/billing.ts#2\\n'",
    );

    let judged = fixture.found().unwrap();

    assert_eq!(judged.files, HashSet::from(["src/types.ts".to_owned()]));
    let prompt = fs::read_to_string(fixture.dir.path().join("prompt.txt")).unwrap();
    for expected in [
        "File: src/types.ts\n",
        "+export type V = 2;",
        "+export const rate = 2;",
        "Change: src/billing.ts#2\n@@ ",
    ] {
        assert!(
            prompt.contains(expected),
            "{expected} is missing:\n{prompt}"
        );
    }
}

/// The label the agent read and the hunk the diff view folds must be the same change.
#[test]
fn a_judged_hunk_is_the_one_the_diff_numbers() {
    let fixture = Fixture::with_agent("echo 'src/billing.ts#2'");
    let judged = fixture.found().unwrap();
    let MinorChangesJob {
        root, base, head, ..
    } = &fixture.job;
    let repo = git2::Repository::open(root).unwrap();
    let diff = helm::git::diff::pr_file_diff(&repo, *base, *head, "src/billing.ts").unwrap();

    let [hunk] = judged.hunks["src/billing.ts"]
        .iter()
        .copied()
        .collect::<Vec<_>>()[..]
    else {
        panic!("one hunk was named: {judged:?}");
    };
    let is_import = |line: &DiffLine| line.content.starts_with("import v2");
    assert!(diff.hunks[hunk].lines.iter().any(is_import));
}

#[test]
fn an_agent_that_fails_or_answers_beside_the_point_is_an_error() {
    let failing = Fixture::with_agent("echo 'quota exceeded' >&2\nexit 1");
    assert_eq!(failing.found(), Err("quota exceeded".to_owned()));

    let chatty = Fixture::with_agent("echo 'Happy to help!'");
    assert!(chatty.found().is_err());
}

fn paths<const N: usize>(paths: [&str; N]) -> HashSet<String> {
    HashSet::from(paths.map(str::to_owned))
}

#[test]
fn what_git_alone_tells_is_put_away_unread_and_tests_are_left_out() {
    let moved = "export const moved = true;\n".repeat(5);
    let fixture = Fixture::changing(
        vec![
            ("src/legacy.ts", "export const legacy = 1;\n".to_owned()),
            ("src/old.ts", moved.clone()),
            ("pnpm-lock.yaml", "version: 1\n".to_owned()),
            (
                "src/__mocks__/user.ts",
                "export const user = 1;\n".to_owned(),
            ),
            ("src/rate.ts", "export const rate = 1;\n".to_owned()),
        ],
        vec![
            ("src/new.ts", moved),
            ("pnpm-lock.yaml", "version: 2\n".to_owned()),
            (
                "src/__mocks__/user.ts",
                "export const user = 2;\n".to_owned(),
            ),
            ("src/rate.ts", "export const rate = 2;\n".to_owned()),
        ],
        "printf '%s' \"$1\" > \"$PROMPT\"\necho NONE",
    );

    let judged = fixture.found().unwrap();

    assert_eq!(
        judged.files,
        paths(["src/legacy.ts", "src/new.ts", "pnpm-lock.yaml"])
    );
    let prompt = fs::read_to_string(fixture.dir.path().join("prompt.txt")).unwrap();
    let sent: Vec<&str> = prompt
        .lines()
        .filter_map(|line| line.strip_prefix("File: "))
        .collect();
    assert_eq!(sent, ["src/rate.ts"]);
}

#[test]
fn nothing_left_to_read_asks_no_agent() {
    let fixture = Fixture::changing(
        vec![("a.ts", "a\n".to_owned()), ("b.ts", "b\n".to_owned())],
        vec![("a.ts", "a\n".to_owned())],
        "exit 1",
    );
    assert_eq!(fixture.found().unwrap().files, paths(["b.ts"]));
}

/// Two files too long to be read together, one of which the agent fails on.
#[test]
fn a_part_the_agent_fails_on_stays_shown_and_is_reported() {
    let long = |version: u32| format!("export const v{version} = 1;\n").repeat(1_500);
    let tree = |version| vec![("src/a.ts", long(version)), ("src/b.ts", long(version))];
    let fixture = Fixture::changing(
        tree(1),
        tree(2),
        "case \"$1\" in\n*'File: src/b.ts'*) echo 'quota exceeded' >&2; exit 1;;\nesac\n\
         echo src/a.ts",
    );

    let judged = fixture.found().unwrap();

    assert_eq!(judged.files, paths(["src/a.ts"]));
    assert_eq!(
        judged.shortfall.as_deref(),
        Some("1 of 2 parts read, the others stay shown: quota exceeded")
    );
}
