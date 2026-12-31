//! What every session needs of this Mac's home, whatever its project (specs/hosts.md
//! §6): found by reading Claude's settings and the shell's, not listed by hand.

pub mod claude_code;
pub mod environment;
mod followed;
pub mod login_shell;
pub mod state;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub use followed::{followed, is_memory, programs};
use serde::{Deserialize, Serialize};

use self::login_shell::LoginShell;
use super::platform::Platform;
use super::ssh::{LinkError, ServiceLink};
use super::wire::{Reply, Request, SharedSetup};
use super::{copy, Host};
use crate::terminal::pty::shell_single_quote;

/// The Claude Code a session runs, and the settings it runs with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSetup {
    /// `CLAUDE_CONFIG_DIR`, `~/.claude` without it.
    pub config: PathBuf,
    /// The program as its `PATH` finds it.
    pub program: Option<PathBuf>,
    /// The worktree it runs in.
    pub root: PathBuf,
    /// Of the host's preferences.
    pub extra_paths: Vec<PathBuf>,
}

/// A session's setup on its way to a host.
pub struct Sending<'a> {
    pub host: &'a Host,
    pub platform: Platform,
    pub shell: &'a LoginShell,
    /// The worktrees followed there: their files travel by themselves.
    pub worktrees: Vec<PathBuf>,
}

/// What sending a setup changed besides the host's copy of it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Sent {
    /// The files its sessions had written, now here.
    pub brought: Vec<PathBuf>,
    /// What it had of its own in their place, kept there in
    /// [`install::kept_aside`](super::install::kept_aside).
    pub kept_aside: Vec<PathBuf>,
}

impl Sending<'_> {
    /// Brings the host's copy of this home up to date for a session. One like this Mac
    /// gets its Claude Code and its shell's files; any other its own Claude Code, the same
    /// version.
    pub fn run(&self, setup: &AgentSetup) -> Result<Sent, LinkError> {
        let host = self.host;
        let mut service = host.service()?;
        let (mut brought, since) = brought_back((host, &mut service), &setup.root)?;
        let is_like_here = self.platform == Platform::OWN;
        let paths = if is_like_here {
            followed(setup, self.shell)
        } else {
            followed::portable(setup, &host.home)
        };
        let shared = SharedSetup {
            sent: self.outside_worktrees(&paths),
            returning: followed::returning(&setup.root, &host.home),
            since,
        };
        let kept_aside = match service.ask(&Request::ShareSetup(shared))? {
            Reply::Files { files } => files,
            reply => return Err(reply.into()),
        };
        copy::mirror((host, &host.home), &paths, &self.left_out(&paths))?;
        // From here on, what is written there is its sessions' work.
        brought.extend(bring_back((host, &mut service), &setup.root)?);
        if !is_like_here {
            claude_code::install(host, setup.program.as_deref())?;
        }
        send_apart(host, &setup.extra_paths)?;
        if host.ssh.lends_keys() {
            send_ssh_settings(host)?;
        }
        send_state((host, &mut service), setup)?;
        Ok(Sent {
            brought,
            kept_aside,
        })
    }

    /// Those of `paths` neither in a followed worktree nor around one.
    fn outside_worktrees(&self, paths: &BTreeSet<PathBuf>) -> BTreeSet<PathBuf> {
        let is_outside = |path: &&PathBuf| {
            let path = self.host.home.join(path);
            let mut worktrees = self.worktrees.iter();
            !worktrees.any(|root| path.starts_with(root) || root.starts_with(&path))
        };
        paths.iter().filter(is_outside).cloned().collect()
    }

    /// The history of a repository its settings name stays here: a commit made there
    /// would be lost with the next copy.
    fn left_out(&self, paths: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
        let home = self.host.home.as_path();
        let worktrees = self.worktrees.iter();
        let worktrees = worktrees.filter_map(|root| root.strip_prefix(home).ok());
        let histories = paths.iter().map(|path| path.join(".git"));
        let histories = histories.filter(|history| home.join(history).exists());
        worktrees.map(Path::to_owned).chain(histories).collect()
    }
}

/// Brings here what the host's sessions wrote in Claude's settings and skills, and in its
/// memory of the project at `root`; returns those files, relative to the home folder.
pub fn bring_back(link: (&Host, &mut ServiceLink), root: &Path) -> Result<Vec<PathBuf>, LinkError> {
    brought_back(link, root).map(|(files, _)| files)
}

/// And when, by the host's clock.
fn brought_back(
    (host, service): (&Host, &mut ServiceLink),
    root: &Path,
) -> Result<(Vec<PathBuf>, SystemTime), LinkError> {
    let returning = followed::returning(root, &host.home);
    let asked = Request::SetupWritten {
        returning: returning.clone(),
    };
    let (written, since) = match service.ask(&asked)? {
        Reply::Written { written, until } => (written, until),
        reply => return Err(reply.into()),
    };
    let mut files = written.files;
    // This Mac says what comes back, whatever the host answers.
    files.retain(|file| returning.iter().any(|path| file.starts_with(path)));
    let brought = copy::bring_newer(host, &host.home, &files)?;
    if brought.is_whole && !files.is_empty() {
        let shared = SharedSetup {
            sent: BTreeSet::new(),
            returning,
            since,
        };
        service.ask(&Request::ShareSetup(shared))?;
    }
    Ok((brought.files, since))
}

/// What the user named outside of the home folder, an app as a rule.
fn send_apart(host: &Host, paths: &[PathBuf]) -> Result<(), LinkError> {
    let apart = paths.iter().filter(|path| !path.starts_with(&host.home));
    for path in apart.filter(|path| path.exists()) {
        if let (Some(folder), Some(name)) = (path.parent(), path.file_name()) {
            copy::send_to(host, (folder, folder), &[PathBuf::from(name)].into())?;
        }
    }
    Ok(())
}

/// Claude's own state file: merged there, each side keeping its identity.
fn send_state(
    (host, service): (&Host, &mut ServiceLink),
    setup: &AgentSetup,
) -> Result<(), LinkError> {
    let file = state::file(&setup.config, &host.home);
    let Some(state) = state::shared(&file, &setup.root) else {
        return Ok(());
    };
    match service.ask(&Request::MergeState { file, state })? {
        Reply::Done => Ok(()),
        reply => Err(reply.into()),
    }
}

const SSH_SETTINGS: [&str; 2] = ["config", "known_hosts"];

/// `ssh` reads the account's own folder whatever `HOME` is: this Mac's hosts are
/// included from there, one line added once. Its keys stay here, lent through the link's
/// agent; their public halves tell `ssh` which one a host wants. Apple's own options would
/// stop any other `ssh`.
fn send_ssh_settings(host: &Host) -> Result<(), LinkError> {
    let ssh = host.home.join(".ssh");
    let public_keys = std::fs::read_dir(&ssh).into_iter().flatten().flatten();
    let public_keys = public_keys
        .map(|entry| PathBuf::from(entry.file_name()))
        .filter(|name| name.extension().is_some_and(|kind| kind == "pub"));
    let files: BTreeSet<_> = SSH_SETTINGS
        .iter()
        .map(PathBuf::from)
        .filter(|name| ssh.join(name).is_file())
        .chain(public_keys)
        .collect();
    let there = host.folder.join("ssh");
    copy::send_to(host, (&ssh, &there), &files)?;
    host.ssh.output(&include_ssh_settings(&there)).map(drop)
}

/// For the account's own shell there.
fn include_ssh_settings(folder: &Path) -> String {
    let quoted = |path: &Path| shell_single_quote(&path.to_string_lossy());
    let included = folder.join("helm.config");
    let settings = format!(
        "IgnoreUnknown UseKeychain\nUserKnownHostsFile ~/.ssh/known_hosts \"{}\"\n\
         Include \"{}\"\n",
        folder.join("known_hosts").display(),
        folder.join("config").display()
    );
    let line = format!("Include \"{}\"", included.display());
    format!(
        "umask 077; mkdir -p ~/.ssh; cp -n {folder}/*.pub ~/.ssh/ 2>/dev/null; \
         printf %s {settings} > {included}; touch ~/.ssh/config; \
         grep -qxF {line} ~/.ssh/config || \
         {{ {{ echo {line}; cat ~/.ssh/config; }} > ~/.ssh/config.helm && \
         mv ~/.ssh/config.helm ~/.ssh/config; }}",
        folder = quoted(folder),
        settings = shell_single_quote(&settings),
        included = quoted(&included),
        line = shell_single_quote(&line),
    )
}
