//! A project followed on both sides over the link (specs/hosts.md §5): its first trip,
//! rounds, what an older session left there, the files git does not carry.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use helm::git::cli;
use helm::host::checkpoint::Shared;
use helm::host::copy;
use helm::host::exchange::{Exchange, Side};
use helm::host::ignored::entries;
use helm::host::wire::{Reply, Request};

use crate::agent_watch_e2e::wait_until;
use crate::two_macs::TwoMacs;

pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
    let output = cli::run(dir, args).unwrap();
    assert!(output.success(), "git {args:?}: {}", output.stderr);
    output.stdout
}

pub(crate) fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

pub(crate) fn read(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap()
}

pub(crate) fn commit_all(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", message]);
}

/// `~/my project`, one commit, a branch `other`.
pub(crate) fn project(macs: &TwoMacs) -> PathBuf {
    let root = macs.here.join("my project");
    fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    for (key, value) in [("user.name", "Test"), ("user.email", "test@example.com")] {
        git(&root, &["config", key, value]);
    }
    write(&root, "lib.rs", "one\ntwo\nthree\n");
    write(&root, ".gitignore", "out/\nnode_modules/\n*.key\n");
    commit_all(&root, "first");
    git(&root, &["branch", "other"]);
    root
}

fn state(root: &Path) -> String {
    let status = git(root, &["status", "--porcelain", "-uall", "--branch"]);
    let log = git(root, &["log", "--oneline", "-3"]);
    format!("{status}{log}{}", git(root, &["diff", "--cached"]))
}

#[test]
fn a_linked_worktree_reaches_a_blank_mac_and_rounds_keep_both_the_same() {
    let macs = TwoMacs::served();
    let main = project(&macs);
    // As if this Mac's files were of another kind than the host's.
    git(&main, &["config", "core.ignorecase", "false"]);
    let here = macs.here.join("my project.worktrees/feat");
    let there = macs.there.join("my project.worktrees/feat");
    git(
        &main,
        &["worktree", "add", "-qb", "feat", here.to_str().unwrap()],
    );
    write(&here, "lib.rs", "one\nstaged\nthree\n");
    git(&here, &["add", "."]);
    write(&here, "new.rs", "new\n");

    let (mut exchange, set_aside) = Exchange::begin(&macs.host(), &here).unwrap();

    assert_eq!(set_aside, []);
    assert_eq!(state(&there), state(&here));
    assert_eq!(git(&there, &["branch", "--list", "other"]), "  other\n");
    assert_eq!(git(&there, &["config", "user.name"]), "Test\n");
    assert_eq!(git(&there, &["config", "core.ignorecase"]), "true\n");

    commit_all(&there, "the agent's");
    write(&there, "agent.rs", "agent\n");
    write(&here, "new.rs", "new\nmine\n");
    exchange.round().unwrap();

    assert_eq!(read(&here, "agent.rs"), "agent\n");
    assert_eq!(read(&there, "new.rs"), "new\nmine\n");
    assert_eq!(state(&there), state(&here));
    assert!(state(&here).contains("the agent's"));
}

#[test]
fn what_an_older_session_left_there_comes_back_before_anything_is_sent() {
    let macs = TwoMacs::served();
    let here = project(&macs);
    let there = macs.there.join("my project");
    drop(Exchange::begin(&macs.host(), &here).unwrap());
    commit_all_with(&there, "left.rs", "left there");
    git(&here, &["switch", "-qc", "later"]);
    write(&here, "later.rs", "later\n");

    let (_, set_aside) = Exchange::begin(&macs.host(), &here).unwrap();

    // Commits there, a new branch here: the branch of the session there prevails, this
    // Mac's stays where it was made.
    assert_eq!(state(&there), state(&here));
    assert_eq!(read(&here, "left.rs"), "left there\n");
    assert_eq!(read(&here, "later.rs"), "later\n");
    assert!(set_aside[0].left_out.commits);
    assert_eq!(git(&here, &["branch", "--list", "later"]), "  later\n");
}

fn commit_all_with(dir: &Path, name: &str, message: &str) {
    write(dir, name, &format!("{message}\n"));
    commit_all(dir, message);
}

#[test]
fn a_folder_without_git_travels_and_gets_none() {
    let macs = TwoMacs::served();
    let (here, there) = (macs.here.join("notes"), macs.there.join("notes"));
    write(&here, "a/plan.txt", "plan\n");

    let (mut exchange, _) = Exchange::begin(&macs.host(), &here).unwrap();
    assert_eq!(read(&there, "a/plan.txt"), "plan\n");
    write(&there, "answer.txt", "answer\n");
    exchange.round().unwrap();

    assert_eq!(read(&here, "answer.txt"), "answer\n");
    assert!(!here.join(".git").exists() && !there.join(".git").exists());
}

#[test]
fn a_branch_another_session_commits_on_there_is_not_moved_back() {
    let macs = TwoMacs::served();
    let main = project(&macs);
    let feat = macs.here.join("feat");
    git(
        &main,
        &["worktree", "add", "-qb", "feat", feat.to_str().unwrap()],
    );
    drop(Exchange::begin(&macs.host(), &feat).unwrap());
    let feat_there = macs.there.join("feat");
    macs.agent(&macs.there, "echo ready; read -r _");
    macs.open_in(&feat_there, "s1", &[]);
    commit_all_with(&feat_there, "agent.rs", "the agent's");
    git(&main, &["branch", "-f", "other", "HEAD"]);

    Exchange::begin(&macs.host(), &main).unwrap();

    let log = git(&feat_there, &["log", "-1", "--format=%s"]);
    assert_eq!(log, "the agent's\n");
    assert_eq!(git(&feat_there, &["status", "--porcelain"]), "");
}

#[test]
fn a_branch_the_agent_made_comes_back_and_none_is_moved_back_after_a_cut() {
    let macs = TwoMacs::served();
    let here = project(&macs);
    let there = macs.there.join("my project");
    let (mut exchange, _) = Exchange::begin(&macs.host(), &here).unwrap();
    git(&there, &["switch", "-qc", "side"]);
    commit_all_with(&there, "side.rs", "side");
    git(&there, &["switch", "-q", "other"]);
    commit_all_with(&there, "other.rs", "more");
    git(&there, &["switch", "-q", "main"]);

    let (mut resumed, _) = Exchange::resume(&macs.host(), &here).unwrap();
    assert_eq!(tip(&there, "other"), "more\n");
    resumed.settle_branches().unwrap();
    assert_eq!(
        (tip(&here, "side"), tip(&here, "other")),
        ("side\n".into(), "more\n".into())
    );

    // Rewritten here since both had it: it goes there; written on both sides, each stays.
    git(&here, &["branch", "-f", "side", "main"]);
    let apart = ["commit-tree", "main^{tree}", "-p", "main", "-m", "there"];
    git(
        &there,
        &["branch", "-f", "other", git(&there, &apart).trim()],
    );
    git(&here, &["branch", "-f", "other", "side@{1}"]);
    exchange.settle_branches().unwrap();
    assert_eq!(tip(&there, "side"), "first\n");
    assert_eq!(
        (tip(&here, "other"), tip(&there, "other")),
        ("side\n".into(), "there\n".into())
    );
}

fn tip(dir: &Path, branch: &str) -> String {
    git(dir, &["log", "-1", "--format=%s", branch])
}

#[test]
fn ignored_files_go_along_and_only_what_the_session_wrote_comes_back() {
    let macs = TwoMacs::served();
    let here = project(&macs);
    let there = macs.there.join("my project");
    write(&here, "secret.key", "key\n");
    write(&here, "out/old render.png", "old\n");
    write(&here, "node_modules/dep/index.js", "dep\n");
    let host = macs.host();
    let (mut exchange, _) = Exchange::begin(&host, &here).unwrap();
    let found = entries(exchange.worktree()).unwrap();
    let mut paths: Vec<_> = found.iter().map(|entry| entry.path.clone()).collect();
    paths.sort();
    let expected = ["node_modules", "out", "secret.key"].map(PathBuf::from);
    assert_eq!(paths, expected);
    paths.push("gone since".into());

    copy::send_newer((&host, &here), &paths, &|_| true).unwrap();

    assert_eq!(read(&there, "secret.key"), "key\n");
    assert_eq!(read(&there, "node_modules/dep/index.js"), "dep\n");
    let since = SystemTime::now();
    write(&there, "out/new render.png", "new\n");
    write(&there, "node_modules/dep/built.js", "built\n");
    let reply = exchange.service().ask(&Request::Written {
        worktree: Shared::with(&host.ssh.key(), &here),
        since: Some(since),
    });
    let Ok(Reply::Written { written, .. }) = reply else {
        panic!("{reply:?}");
    };
    let rendered = vec![PathBuf::from("out/new render.png")];
    assert_eq!(written.files, rendered);
    let brought = copy::bring_newer(&host, &here, &written.files).unwrap();
    assert_eq!((brought.files, brought.is_whole), (rendered, true));
    assert_eq!(read(&here, "out/new render.png"), "new\n");
    assert!(!here.join("node_modules/dep/built.js").exists());
}

#[test]
fn a_cut_link_is_told_and_the_next_exchange_goes_on() {
    let macs = TwoMacs::served();
    let here = project(&macs);
    let (mut exchange, _) = Exchange::begin(&macs.host(), &here).unwrap();
    macs.cut();
    write(&here, "new.rs", "new\n");

    let error = exchange.round().unwrap_err().to_string();

    assert_eq!(error, "the link to it was cut");
    macs.mend();
    let there = macs.there.join("my project");
    assert!(wait_until(|| Exchange::begin(&macs.host(), &here).is_ok()));
    assert_eq!(read(&there, "new.rs"), "new\n");
}

#[test]
fn a_clone_the_host_had_by_itself_is_kept_aside_and_told() {
    let macs = TwoMacs::served();
    let here = project(&macs);
    let there = macs.there.join("my project");
    git(
        &macs.there,
        &["clone", "-q", here.to_str().unwrap(), "my project"],
    );
    for (key, value) in [("user.name", "Host"), ("user.email", "host@example.com")] {
        git(&there, &["config", key, value]);
    }
    commit_all_with(&there, "own.rs", "the host's");
    write(&there, "lib.rs", "the host's edit\n");

    let (exchange, set_aside) = Exchange::begin(&macs.host(), &here).unwrap();

    assert_eq!(state(&there), state(&here));
    let [told] = &set_aside[..] else {
        panic!("{set_aside:?}");
    };
    assert_eq!((told.of, told.left_out.commits), (Side::Host, true));
    let branch = told.aside.branch.as_ref().unwrap();
    assert_eq!(tip(&there, branch), "the host's\n");
    let edit = format!("{}:lib.rs", told.aside.reference);
    assert_eq!(git(&there, &["show", &edit]), "the host's edit\n");
    assert!(exchange.replaced().contains(&there.join(".git/config")));
    let replaced = macs.folder(&macs.there).join("replaced");
    let kept = fs::read_dir(replaced)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let place = there.strip_prefix("/").unwrap().join(".git/config");
    assert!(fs::read_to_string(kept.join(place))
        .unwrap()
        .contains("Host"));

    drop(exchange);
    let (again, set_aside) = Exchange::begin(&macs.host(), &here).unwrap();
    assert_eq!((again.replaced(), set_aside), (&[][..], Vec::new()));
}

#[test]
fn a_branch_deleted_here_stays_so_until_the_host_commits_on_it() {
    let macs = TwoMacs::served();
    let here = project(&macs);
    let there = macs.there.join("my project");
    let (mut exchange, _) = Exchange::begin(&macs.host(), &here).unwrap();
    let is_here = || !git(&here, &["branch", "--list", "other"]).is_empty();

    git(&here, &["branch", "-D", "other"]);
    for _ in 0..3 {
        exchange.settle_branches().unwrap();
        assert!(!is_here());
    }

    git(&there, &["switch", "-q", "other"]);
    commit_all_with(&there, "other.rs", "more");
    git(&there, &["switch", "-q", "main"]);
    exchange.settle_branches().unwrap();
    assert_eq!(tip(&here, "other"), "more\n");
}

#[test]
fn a_branch_checked_out_here_follows_the_hosts_once_it_is_free() {
    let macs = TwoMacs::served();
    let here = project(&macs);
    let there = macs.there.join("my project");
    let (mut exchange, _) = Exchange::begin(&macs.host(), &here).unwrap();
    let side = macs.here.join("side");
    let side = side.to_str().unwrap();
    git(&here, &["worktree", "add", "-q", side, "other"]);
    git(&there, &["switch", "-q", "other"]);
    commit_all_with(&there, "other.rs", "more");
    git(&there, &["switch", "-q", "main"]);

    exchange.settle_branches().unwrap();
    assert_eq!(tip(&here, "other"), "first\n");

    git(&here, &["worktree", "remove", side]);
    exchange.settle_branches().unwrap();
    assert_eq!(tip(&here, "other"), "more\n");
}

#[test]
fn a_clone_cut_short_travels_both_ways() {
    let macs = TwoMacs::served();
    let whole = project(&macs);
    commit_all_with(&whole, "second.rs", "second");
    let url = format!("file://{}", whole.display());
    git(&macs.here, &["clone", "-q", "--depth", "1", &url, "short"]);
    let (here, there) = (macs.here.join("short"), macs.there.join("short"));
    for (key, value) in [("user.name", "Test"), ("user.email", "test@example.com")] {
        git(&here, &["config", key, value]);
    }

    let (mut exchange, _) = Exchange::begin(&macs.host(), &here).unwrap();
    assert_eq!(state(&there), state(&here));
    commit_all_with(&there, "agent.rs", "the agent's");
    exchange.round().unwrap();
    exchange.settle_branches().unwrap();

    assert_eq!(state(&here), state(&there));
    assert_eq!(tip(&here, "main"), "the agent's\n");
}
