//! Agent sessions run on another machine over SSH (specs/hosts.md).

pub mod attach;
pub mod branches;
pub mod check;
pub mod checkpoint;
pub mod copy;
pub mod departure;
pub mod exchange;
pub mod following;
pub mod forwards;
pub mod given;
pub mod hosted;
pub mod hosting;
pub mod ignored;
pub mod install;
pub mod kept;
pub mod last_words;
pub mod moving;
pub mod platform;
pub mod post_create;
pub mod resumed;
pub mod service;
pub mod setup;
pub mod ssh;
pub mod switches;
pub mod user_terminal;
pub mod wire;

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use self::departure::Departure;
use self::ssh::{LinkError, ServiceLink, Ssh};
use self::wire::{Opening, Reply, Request};
use crate::remote::access::Token;
use crate::terminal::pty::shell_single_quote;

/// A machine sessions may run on, as Preferences › Hosts set it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteHost {
    /// What helm calls it; its address names it otherwise.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// As `ssh` takes it: `user@host`, or a host of its config.
    pub address: String,
    pub lends_keys: bool,
    /// Files and folders sessions need there, besides what helm finds by itself.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extra_paths: Vec<PathBuf>,
}

impl RemoteHost {
    pub fn is_set(&self) -> bool {
        !self.address.trim().is_empty()
    }

    /// `M1`, else the host of its address.
    pub fn label(&self) -> &str {
        let address = self.address.trim();
        match self.name.trim() {
            "" => address.rsplit('@').next().unwrap_or(address),
            name => name,
        }
    }
}

const OWNER: &str = "owner";
/// A session's name starts with it, and its socket's path has little room.
const OWNER_BYTES: usize = 3;

/// Tells the pane of a hosted session which [`Host`] runs it, whatever Preferences say
/// since.
pub const HOST_ENV: &str = "HELM_HOST";

/// A host as helm reaches it: what it runs there has this Mac's home folder, so every
/// path is the same on both sides.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Host {
    /// What the user calls it.
    pub name: String,
    pub ssh: Ssh,
    pub home: PathBuf,
    /// helm's own folder there.
    pub folder: PathBuf,
    /// This helm.
    pub program: PathBuf,
}

impl Host {
    pub fn of(remote: &RemoteHost) -> Option<Self> {
        if !remote.is_set() {
            return None;
        }
        Some(Self {
            name: remote.label().to_owned(),
            ssh: Ssh::to(&remote.address).lending_keys(remote.lends_keys),
            home: std::env::var_os("HOME")?.into(),
            folder: install::folder()?,
            program: std::env::current_exe().ok()?,
        })
    }

    /// Of the pane this process runs in.
    pub fn of_this_pane() -> Option<Self> {
        serde_json::from_str(&std::env::var(HOST_ENV).ok()?).ok()
    }

    /// Shows `session` in a pane whose shell has [`HOST_ENV`].
    pub fn attach_line(&self, session: &str) -> String {
        let helm = shell_single_quote(&self.program.to_string_lossy());
        format!("{helm} host attach {session}")
    }

    /// Runs `argv` again in a pane of this Mac, whose shell has its variables in
    /// [`setup::environment::AGENT_ENV`].
    pub fn run_line(&self, argv: &[String]) -> String {
        let words =
            [self.program.to_string_lossy().as_ref(), "host", "run"].map(shell_single_quote);
        let argv = argv.iter().map(|word| shell_single_quote(word));
        words.into_iter().chain(argv).collect::<Vec<_>>().join(" ")
    }

    /// Names this Mac to its hosts, the same from one helm to the next.
    pub fn owner(&self) -> io::Result<String> {
        let kept = self.folder.join(OWNER);
        if let Ok(owner) = std::fs::read_to_string(&kept) {
            return Ok(owner);
        }
        std::fs::create_dir_all(&self.folder)?;
        let made = kept.with_extension(Token::random(OWNER_BYTES).as_str());
        std::fs::write(&made, Token::random(OWNER_BYTES).as_str())?;
        // Never over the one another move just made.
        let _ = std::fs::hard_link(&made, &kept);
        std::fs::remove_file(&made)?;
        std::fs::read_to_string(&kept)
    }

    /// The repositories of the folders without git, on either side.
    pub fn folders(&self) -> PathBuf {
        install::folders(&self.folder)
    }

    pub fn service(&self) -> Result<ServiceLink, LinkError> {
        ServiceLink::open(self.ssh.command(&self.helm("connect")))
    }

    /// Starts a session there; what it prints waits for an `attach`.
    pub fn open(&self, opening: Opening) -> Result<(), LinkError> {
        match self.service()?.ask(&Request::Open(opening))? {
            Reply::Done => Ok(()),
            reply => Err(reply.into()),
        }
    }

    /// How `session` left this Mac; `None` once the host does not know it.
    pub fn recall(&self, session: &str) -> Result<Option<Departure>, LinkError> {
        let session = session.to_owned();
        match self.service()?.ask(&Request::Recall { session })? {
            Reply::Recalled { departure } => Ok(departure.map(|departure| *departure)),
            Reply::Unknown | Reply::Unserved => Ok(None),
            reply => Err(reply.into()),
        }
    }

    /// Ends `session` there, when it still runs.
    pub fn stop(&self, session: &str) -> Result<(), LinkError> {
        let session = session.to_owned();
        self.service()?.ask(&Request::Stop { session }).map(drop)
    }

    /// `helm host <operation>`, for a shell there.
    fn helm(&self, operation: &str) -> String {
        let quoted = |path: &Path| shell_single_quote(&path.to_string_lossy());
        format!(
            "HOME={} exec {} host {operation}",
            quoted(&self.home),
            quoted(&install::executable(&self.folder))
        )
    }
}
