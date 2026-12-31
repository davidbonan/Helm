//! The SSH connection to a host (specs/hosts.md §4): one, shared by every command, git and
//! rsync included.

use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::wire::{read_line, write_line, Reply, Request};
use crate::terminal::pty::shell_single_quote;

const PROGRAM: &str = "ssh";
/// `ssh`'s own failures, whatever the remote command returns.
const LINK_FAILED: i32 = 255;
const OPTIONS: [&str; 4] = [
    // Never a prompt: no terminal is there to answer it.
    "BatchMode=yes",
    "ConnectTimeout=8",
    // A host asleep or gone is noticed within 15 s.
    "ServerAliveInterval=5",
    "ServerAliveCountMax=3",
];
const SHARED: [&str; 3] = [
    "ControlMaster=auto",
    "ControlPersist=120",
    // Those of the user's config are for their own connections.
    "ClearAllForwardings=yes",
];
const ALONE: [&str; 4] = [
    "ControlMaster=no",
    "ControlPath=none",
    // The user's config may have forwards of its own, already up elsewhere.
    "ExitOnForwardFailure=no",
    "ForwardAgent=no",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// The host cannot be reached, in a few words.
    OutOfReach(String),
    /// It answers, and the two do not know each other's key.
    Refused(String),
    /// It answered, and could not do it.
    Failed(String),
}

impl LinkError {
    /// From what git or rsync printed when `ssh` may have failed under them.
    pub fn told(said: &str) -> Self {
        known(said).unwrap_or_else(|| Self::Failed(last_line(said)))
    }
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OutOfReach(why) | Self::Refused(why) | Self::Failed(why) => f.write_str(why),
        }
    }
}

impl From<io::Error> for LinkError {
    fn from(err: io::Error) -> Self {
        Self::Failed(err.to_string())
    }
}

/// The host's refusal, or an answer to something else.
impl From<Reply> for LinkError {
    fn from(reply: Reply) -> Self {
        Self::Failed(match reply {
            Reply::Refused { why } => why,
            Reply::Unserved => "helm's service does not run there".to_owned(),
            reply => format!("unexpected answer: {reply:?}"),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ssh {
    program: PathBuf,
    address: String,
    lends_keys: bool,
}

impl Ssh {
    pub fn to(address: &str) -> Self {
        Self::through(PROGRAM, address)
    }

    /// With another program than the user's `ssh` (tests).
    pub fn through(program: impl Into<PathBuf>, address: &str) -> Self {
        Self {
            program: program.into(),
            address: address.trim().to_owned(),
            lends_keys: false,
        }
    }

    /// What runs there signs with this Mac's SSH keys as long as a link is up, and so can
    /// whoever is root there.
    pub fn lending_keys(self, lends_keys: bool) -> Self {
        Self { lends_keys, ..self }
    }

    pub fn lends_keys(&self) -> bool {
        self.lends_keys
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    /// Runs `script` there; the account's own shell may be of any kind.
    pub fn command(&self, script: &str) -> Command {
        let mut command = Command::new(&self.program);
        command.args(self.options()).arg(&self.address);
        command.arg(format!("exec sh -c {}", shell_single_quote(script)));
        command
    }

    /// While it runs, `localhost:port` there is this Mac's; it does until its input ends.
    pub fn forwarding(&self, port: u16) -> Command {
        let forward = format!("RemoteForward={port} localhost:{port}");
        let options = ALONE.into_iter().chain(OPTIONS).chain([forward.as_str()]);
        let mut command = Command::new(&self.program);
        command.args(options.flat_map(|option| ["-o", option]));
        command.args([&self.address, "cat"]);
        command
    }

    /// The whole of `script`'s output.
    pub fn output(&self, script: &str) -> Result<String, LinkError> {
        let output = self.command(script).stdin(Stdio::null()).output()?;
        let said = String::from_utf8_lossy(&output.stderr);
        match output.status.code() {
            Some(0) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
            Some(LINK_FAILED) => Err(out_of_reach(&said)),
            _ => Err(LinkError::Failed(last_line(&said))),
        }
    }

    /// `ssh` and its options, for git and rsync to add the address to: no word of it
    /// holds a space.
    pub fn transport(&self) -> String {
        let mut words = vec![self.program.to_string_lossy().into_owned()];
        words.extend(self.options());
        words.join(" ")
    }

    /// `path` there, as git and rsync take it.
    pub fn at(&self, path: &Path) -> String {
        format!("{}:{}", self.address, path.display())
    }

    fn options(&self) -> Vec<String> {
        let control = format!("ControlPath={}", self.control_socket().display());
        let forward = if self.lends_keys { "yes" } else { "no" };
        let own = [control, format!("ForwardAgent={forward}")];
        let options = OPTIONS.into_iter().chain(SHARED);
        let options = options.map(str::to_owned).chain(own);
        options
            .flat_map(|option| ["-o".to_owned(), option])
            .collect()
    }

    /// Names the host in a file's name, a ref's.
    pub fn key(&self) -> String {
        let digest = Sha256::digest(self.address.as_bytes());
        let bytes = digest[..4].iter().map(|byte| format!("{byte:02x}"));
        bytes.collect()
    }

    /// In this user's own temporary folder: a socket's path is short, and `rsync -e`
    /// splits at spaces. A connection opened without the keys cannot lend them later.
    fn control_socket(&self) -> PathBuf {
        let lent = if self.lends_keys { "-keys" } else { "" };
        std::env::temp_dir().join(format!("helm-ssh-{}{lent}", self.key()))
    }
}

/// The machines a config of `ssh` names: no pattern, no git server.
pub fn named_hosts(config: &str) -> Vec<String> {
    let mut blocks: Vec<(Vec<&str>, bool)> = Vec::new();
    for line in config.lines() {
        let mut words = line.split_whitespace();
        let keyword = words.next().unwrap_or_default().to_ascii_lowercase();
        match (keyword.as_str(), blocks.last_mut()) {
            ("host" | "match", _) => blocks.push((words.collect(), keyword == "match")),
            ("user", Some((_, is_left_out))) => *is_left_out |= words.next() == Some(GIT_USER),
            _ => {}
        }
    }
    let machines = blocks.into_iter().filter(|(_, is_left_out)| !is_left_out);
    let names = machines.flat_map(|(names, _)| names);
    let is_machine = |name: &&str| {
        let is_git_server = GIT_SERVERS.iter().any(|server| name.starts_with(server));
        !is_git_server && !name.contains(['*', '?', '!'])
    };
    names.filter(is_machine).map(str::to_owned).collect()
}

/// The host service, asked one thing at a time.
pub struct ServiceLink {
    ssh: Child,
    requests: ChildStdin,
    replies: BufReader<ChildStdout>,
}

impl ServiceLink {
    pub fn open(mut connect: Command) -> Result<Self, LinkError> {
        let mut child = connect
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (Some(requests), Some(replies)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(LinkError::Failed("ssh has no pipes".to_owned()));
        };
        Ok(Self {
            ssh: child,
            requests,
            replies: BufReader::new(replies),
        })
    }

    pub fn ask(&mut self, request: &Request) -> Result<Reply, LinkError> {
        // A failed write says less than what ssh prints as it ends.
        let _ = write_line(&mut self.requests, request);
        match read_line(&mut self.replies) {
            Ok(Some(reply)) => Ok(reply),
            Ok(None) => Err(self.why_it_ended()),
            Err(err) => Err(err.into()),
        }
    }

    /// The channel once an `attach` made it a terminal.
    pub fn into_channel(self) -> (Child, ChildStdin, BufReader<ChildStdout>) {
        (self.ssh, self.requests, self.replies)
    }

    fn why_it_ended(&mut self) -> LinkError {
        let mut said = String::new();
        if let Some(mut stderr) = self.ssh.stderr.take() {
            let _ = stderr.read_to_string(&mut said);
        }
        match self.ssh.wait().ok().and_then(|status| status.code()) {
            Some(LINK_FAILED) | None => out_of_reach(&said),
            Some(_) if said.trim().is_empty() => {
                LinkError::Failed("helm's service there ended".to_owned())
            }
            Some(_) => LinkError::Failed(last_line(&said)),
        }
    }
}

const GIT_USER: &str = "git";
const GIT_SERVERS: [&str; 3] = ["github.com", "gitlab.com", "bitbucket.org"];

type Known = (&'static str, fn(String) -> LinkError, &'static str);
/// `ssh`'s own words, and those the user can act on.
const KNOWN: [Known; 5] = [
    (
        "Permission denied",
        LinkError::Refused,
        "it refuses this Mac's SSH key",
    ),
    (
        "Host key verification failed",
        LinkError::Refused,
        "its SSH key is not known here, or changed",
    ),
    (
        "Could not resolve hostname",
        LinkError::OutOfReach,
        "no machine answers to that address",
    ),
    (
        "Connection refused",
        LinkError::OutOfReach,
        "it takes no SSH connection: on a Mac, Remote Login is off",
    ),
    (
        "timed out",
        LinkError::OutOfReach,
        "it does not answer: asleep, or off the network",
    ),
];

fn known(said: &str) -> Option<LinkError> {
    let (_, error, why) = KNOWN.iter().find(|(words, ..)| said.contains(words))?;
    Some(error((*why).to_owned()))
}

fn out_of_reach(said: &str) -> LinkError {
    known(said).unwrap_or_else(|| {
        LinkError::OutOfReach(match said.trim() {
            "" => "the link to it was cut".to_owned(),
            said => last_line(said),
        })
    })
}

fn last_line(said: &str) -> String {
    let last = said.lines().map(str::trim).rfind(|line| !line.is_empty());
    last.unwrap_or("it gave no reason").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_config_offers_its_machines_without_patterns_nor_git_servers() {
        let config = "Host *\n  ServerAliveInterval 5\nHost ovh vps\n  User ubuntu\n\
                      Host github.com\n  IdentityFile ~/.ssh/id\nHost work\n  User git\n\
                      Match host x\n  User me\nHost web-? m1\n";

        assert_eq!(named_hosts(config), ["ovh", "vps", "m1"]);
    }

    #[test]
    fn a_failed_link_is_told_in_words_the_user_can_act_on() {
        let refused = "me@m1.home: Permission denied (publickey,password).\n";
        assert_eq!(
            out_of_reach(refused).to_string(),
            "it refuses this Mac's SSH key"
        );
        let unknown = "banner\nkex_exchange_identification: read: reset\n\n";
        assert_eq!(
            out_of_reach(unknown).to_string(),
            "kex_exchange_identification: read: reset"
        );
    }
}
