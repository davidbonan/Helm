//! Business E2E for the minor changes of a pull request: real repo → patches → prompt
//! → agent subprocess → paths, with a **fake agent** (shell script).

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use helm::agents::MinorChangesSettings;
use helm::git::diff::DiffLine;
use helm::pull_requests::minor_changes::{find_minor_changes, JudgedMinor, MinorChangesJob};

/// A pull request changing `src/billing.ts` and `src/types.ts`, and an agent running
/// `script`, `$PROMPT` being where it may leave the prompt it got.
struct Fixture {
    dir: tempfile::TempDir,
    job: MinorChangesJob,
}

impl Fixture {
    fn with_agent(script: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        let repo = git2::Repository::init(&root).unwrap();
        fs::create_dir(root.join("src")).unwrap();
        let base = commit(&repo, "1");
        let head = commit(&repo, "2");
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

/// `src/types.ts` changes in one place, `src/billing.ts` in two far enough apart to
/// be two hunks.
fn commit(repo: &git2::Repository, version: &str) -> git2::Oid {
    let untouched = "// untouched\n".repeat(20);
    let mut index = repo.index().unwrap();
    for (path, content) in [
        ("src/types.ts", format!("export type V = {version};\n")),
        (
            "src/billing.ts",
            format!("export const rate = {version};\n{untouched}import v{version};\n"),
        ),
    ] {
        fs::write(repo.workdir().unwrap().join(path), content).unwrap();
        index.add_path(Path::new(path)).unwrap();
    }
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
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
