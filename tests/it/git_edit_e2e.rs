use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use helm::git::edit::{self, EditError, EditRequest, Landing, MAX_EDIT_BYTES};
use helm::git::worker::{GitCommand, GitResult, GitWorker};

fn repo_with(name: &str, content: &[u8]) -> (tempfile::TempDir, git2::Repository, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(tmp.path()).unwrap();
    let full = tmp.path().join(name);
    fs::write(&full, content).unwrap();
    (tmp, repo, full)
}

fn owned(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|l| (*l).to_owned()).collect()
}

/// One editor write, as the UI hands it over: the anchor read when the caret appeared
/// plus the buffer typed into it.
fn request(
    path: &str,
    range: std::ops::Range<usize>,
    original: &[&str],
    buffer: &str,
) -> EditRequest {
    EditRequest {
        path: path.to_owned(),
        range,
        original: owned(original),
        replacement: buffer.to_owned(),
        stage_after: false,
        whole_file: false,
        force: false,
    }
}

fn stage_path(repo: &git2::Repository, path: &str) {
    helm::git::stage::stage(repo, path).unwrap();
}

/// The blob the index holds for `path` — read fresh: `flush` staged through another
/// handle of the same index.
fn staged_text(repo: &git2::Repository, path: &str) -> String {
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    let entry = index.get_path(std::path::Path::new(path), 0).unwrap();
    let blob = repo.find_blob(entry.id).unwrap();
    String::from_utf8(blob.content().to_vec()).unwrap()
}

fn index_is_empty(repo: &git2::Repository) -> bool {
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    index.is_empty()
}

#[test]
fn write_range_replaces_the_anchored_lines_and_leaves_no_temporary_behind() {
    let (tmp, _repo, full) = repo_with("a.txt", b"one\ntwo\nthree\n");

    edit::write_range(tmp.path(), &request("a.txt", 1..2, &["two"], "TWO\nextra")).unwrap();

    assert_eq!(
        fs::read_to_string(&full).unwrap(),
        "one\nTWO\nextra\nthree\n"
    );
    let left: Vec<String> = fs::read_dir(tmp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name != ".git")
        .collect();
    assert_eq!(left, vec!["a.txt".to_owned()]);
}

#[test]
fn write_range_keeps_crlf_and_a_missing_final_newline() {
    let (tmp, _repo, full) = repo_with("crlf.txt", b"one\r\ntwo\r\nthree");

    edit::write_range(tmp.path(), &request("crlf.txt", 1..2, &["two"], "TWO")).unwrap();

    assert_eq!(fs::read(&full).unwrap(), b"one\r\nTWO\r\nthree");
}

#[test]
fn write_range_refuses_when_the_lines_moved_on_disk() {
    let (tmp, _repo, full) = repo_with("a.txt", b"one\ntwo\nthree\n");
    fs::write(&full, "one\nCHANGED\nthree\n").unwrap();

    let err = edit::write_range(tmp.path(), &request("a.txt", 1..2, &["two"], "TWO")).unwrap_err();

    assert_eq!(err, EditError::Diverged);
    assert_eq!(fs::read_to_string(&full).unwrap(), "one\nCHANGED\nthree\n");
}

#[test]
fn write_range_refuses_a_range_past_the_end_of_the_file() {
    let (tmp, _repo, _full) = repo_with("a.txt", b"one\ntwo\n");

    let err = edit::write_range(tmp.path(), &request("a.txt", 5..7, &["x", "y"], "z")).unwrap_err();

    assert_eq!(err, EditError::Diverged);
}

#[test]
fn write_range_refuses_a_symlink_without_following_it() {
    let (tmp, _repo, target) = repo_with("target.txt", b"secret\n");
    let link = tmp.path().join("link.txt");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let err = edit::write_range(
        tmp.path(),
        &request("link.txt", 0..1, &["secret"], "SPILLED"),
    )
    .unwrap_err();

    assert_eq!(err, EditError::NotRegular);
    assert_eq!(fs::read_to_string(&target).unwrap(), "secret\n");
}

#[test]
fn editable_refuses_a_file_holding_a_nul_byte() {
    let (tmp, _repo, _full) = repo_with("bin.dat", b"one\ntw\0o\n");

    assert_eq!(
        edit::editable(tmp.path(), "bin.dat", b"one\ntw\0o\n").unwrap_err(),
        EditError::Binary
    );
}

#[test]
fn editable_refuses_a_file_past_the_size_cap() {
    let (tmp, _repo, full) = repo_with("big.txt", b"");
    // Sparse: the cap is read off the metadata, before the content is ever read.
    fs::File::create(&full)
        .unwrap()
        .set_len(MAX_EDIT_BYTES + 1)
        .unwrap();

    assert_eq!(
        edit::editable(tmp.path(), "big.txt", b"").unwrap_err(),
        EditError::TooLarge
    );
}

#[test]
fn editable_refuses_a_file_without_a_write_bit() {
    let (tmp, _repo, full) = repo_with("ro.txt", b"one\n");
    fs::set_permissions(&full, fs::Permissions::from_mode(0o444)).unwrap();

    assert_eq!(
        edit::editable(tmp.path(), "ro.txt", b"one\n").unwrap_err(),
        EditError::ReadOnly
    );
}

#[test]
fn editable_refuses_a_path_escaping_the_working_tree() {
    // Containment is decided on the path alone, before any disk access: neither
    // target needs to exist for the refusal to be the right one.
    let (tmp, _repo, _full) = repo_with("a.txt", b"one\n");
    let outside = tmp.path().parent().unwrap().join("outside.txt");

    assert_eq!(
        edit::editable(tmp.path(), "../outside.txt", b"").unwrap_err(),
        EditError::OutsideWorkdir
    );
    assert_eq!(
        edit::editable(tmp.path(), outside.to_str().unwrap(), b"").unwrap_err(),
        EditError::OutsideWorkdir
    );
}

#[test]
fn write_range_keeps_the_executable_bit() {
    let (tmp, _repo, full) = repo_with("run.sh", b"#!/bin/sh\necho hi\n");
    fs::set_permissions(&full, fs::Permissions::from_mode(0o755)).unwrap();

    edit::write_range(
        tmp.path(),
        &request("run.sh", 1..2, &["echo hi"], "echo bye"),
    )
    .unwrap();

    assert_eq!(fs::read_to_string(&full).unwrap(), "#!/bin/sh\necho bye\n");
    let mode = fs::metadata(&full).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o755);
}

#[test]
fn write_range_leaves_the_rest_of_a_mixed_ending_file_alone() {
    // `LineEnding::detect` reads the first newline only: re-applying it to the whole
    // file would rewrite every line that ends differently, landing a one-line edit as a
    // whole-file diff.
    let (tmp, _repo, full) = repo_with("mixed.txt", b"a\r\nb\nc\r\n");

    edit::write_range(tmp.path(), &request("mixed.txt", 0..1, &["a"], "A")).unwrap();

    assert_eq!(fs::read_to_string(&full).unwrap(), "A\r\nb\nc\r\n");
}

#[test]
fn an_emptied_buffer_deletes_the_lines_it_replaced() {
    let (tmp, _repo, full) = repo_with("a.txt", b"one\ntwo\nthree\n");

    edit::write_range(tmp.path(), &request("a.txt", 1..2, &["two"], "")).unwrap();

    assert_eq!(fs::read_to_string(&full).unwrap(), "one\nthree\n");
}

#[test]
fn editable_judges_the_content_it_is_handed() {
    // The diff hands over the new side it has just read, so the check costs no second
    // read of the file — the same question is asked again on every poll.
    let (tmp, _repo, _full) = repo_with("a.txt", b"one\n");

    assert_eq!(
        edit::editable(tmp.path(), "a.txt", b"tw\0o").unwrap_err(),
        EditError::Binary
    );
}

#[test]
fn editable_accepts_a_plain_text_file() {
    let (tmp, _repo, _full) = repo_with("a.txt", b"one\ntwo\n");

    assert!(edit::editable(tmp.path(), "a.txt", b"one\ntwo\n").is_ok());
}

#[test]
fn flush_from_the_unstaged_section_touches_only_the_working_tree() {
    let (_tmp, repo, full) = repo_with("a.txt", b"one\ntwo\n");

    let landing = edit::flush(
        &repo,
        &EditRequest {
            stage_after: false,
            ..request("a.txt", 1..2, &["two"], "TWO")
        },
    )
    .unwrap();

    assert_eq!(landing, Landing::Unstaged);
    assert_eq!(fs::read_to_string(&full).unwrap(), "one\nTWO\n");
    assert!(index_is_empty(&repo));
}

#[test]
fn flush_from_the_staged_section_stages_the_file_it_wrote() {
    let (_tmp, repo, full) = repo_with("a.txt", b"one\ntwo\n");
    stage_path(&repo, "a.txt");

    let landing = edit::flush(
        &repo,
        &EditRequest {
            stage_after: true,
            ..request("a.txt", 1..2, &["two"], "TWO")
        },
    )
    .unwrap();

    assert_eq!(landing, Landing::Staged);
    assert_eq!(fs::read_to_string(&full).unwrap(), "one\nTWO\n");
    assert_eq!(staged_text(&repo, "a.txt"), "one\nTWO\n");
}

#[test]
fn flush_writes_unstaged_when_the_file_grew_an_unstaged_change() {
    let (_tmp, repo, full) = repo_with("a.txt", b"one\ntwo\n");
    stage_path(&repo, "a.txt");
    // The precondition the editor opened on is gone: index != working tree, so a
    // file-level stage would swallow the third line the user never saw.
    fs::write(&full, "one\ntwo\nthree\n").unwrap();

    let landing = edit::flush(
        &repo,
        &EditRequest {
            stage_after: true,
            ..request("a.txt", 1..2, &["two"], "TWO")
        },
    )
    .unwrap();

    assert_eq!(
        landing,
        Landing::NotStaged("the file also has unstaged changes".to_owned())
    );
    assert_eq!(fs::read_to_string(&full).unwrap(), "one\nTWO\nthree\n");
    assert_eq!(staged_text(&repo, "a.txt"), "one\ntwo\n");
}

#[test]
fn flush_stages_nothing_when_the_anchor_is_lost() {
    let (_tmp, repo, full) = repo_with("a.txt", b"one\ntwo\n");
    stage_path(&repo, "a.txt");
    fs::write(&full, "one\nCHANGED\n").unwrap();

    let err = edit::flush(
        &repo,
        &EditRequest {
            stage_after: true,
            ..request("a.txt", 1..2, &["two"], "TWO")
        },
    )
    .unwrap_err();

    assert_eq!(err, EditError::Diverged);
    assert_eq!(fs::read_to_string(&full).unwrap(), "one\nCHANGED\n");
    assert_eq!(staged_text(&repo, "a.txt"), "one\ntwo\n");
}

#[test]
fn worker_edit_file_replies_with_its_own_landing() {
    let (tmp, repo, full) = repo_with("a.txt", b"one\ntwo\n");
    stage_path(&repo, "a.txt");

    let worker = GitWorker::spawn(tmp.path(), || {});
    worker.send(GitCommand::EditFile(EditRequest {
        stage_after: true,
        ..request("a.txt", 1..2, &["two"], "TWO")
    }));

    match worker.recv() {
        Some((_, GitResult::Edit { request, result })) => {
            assert_eq!(request.path, "a.txt");
            assert_eq!(result.unwrap(), Landing::Staged);
        }
        other => panic!("expected an Edit reply, got {other:?}"),
    }
    assert_eq!(fs::read_to_string(&full).unwrap(), "one\nTWO\n");
    assert_eq!(staged_text(&repo, "a.txt"), "one\nTWO\n");
}

#[test]
fn worker_edit_file_reports_a_lost_anchor_without_writing() {
    let (tmp, _repo, full) = repo_with("a.txt", b"one\ntwo\n");

    let worker = GitWorker::spawn(tmp.path(), || {});
    worker.send(GitCommand::EditFile(request(
        "a.txt",
        1..2,
        &["gone"],
        "TWO",
    )));

    match worker.recv() {
        Some((_, GitResult::Edit { result, .. })) => {
            assert_eq!(result.unwrap_err(), EditError::Diverged);
        }
        other => panic!("expected an Edit reply, got {other:?}"),
    }
    assert_eq!(fs::read_to_string(&full).unwrap(), "one\ntwo\n");
}
