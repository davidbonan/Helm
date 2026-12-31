//! What a host needs to run sessions, and the user's part in it (specs/hosts.md §10).

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

use super::platform::{Platform, System};
use super::setup::login_shell::LoginShell;
use super::ssh::LinkError;
use super::Host;
use crate::terminal::pty::shell_single_quote;

/// Something missing there that helm cannot settle by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gap {
    /// No folder at this Mac's home path, or not its account's.
    Home {
        account: String,
    },
    /// What helm runs there, and the package manager that has it.
    Programs {
        missing: Vec<String>,
        manager: Option<Manager>,
    },
    /// Nobody opened a session on the screen of a Mac: no Keychain.
    Session,
    DeveloperTools,
    OnBattery,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manager {
    name: String,
    /// The account is not the one that may install.
    needs_sudo: bool,
}

impl Manager {
    fn install(&self, programs: &[String]) -> Option<String> {
        let sudo = if self.needs_sudo { "sudo " } else { "" };
        let programs = programs.join(" ");
        Some(match self.name.as_str() {
            "apt-get" => {
                format!("{sudo}apt-get update && {sudo}apt-get install -y {programs}")
            }
            manager @ ("dnf" | "yum" | "zypper") => {
                format!("{sudo}{manager} install -y {programs}")
            }
            "apk" => format!("{sudo}apk add {programs}"),
            "pacman" => format!("{sudo}pacman -Sy --noconfirm {programs}"),
            _ => return None,
        })
    }
}

impl Gap {
    pub fn is_blocking(&self) -> bool {
        *self != Self::OnBattery
    }

    pub fn told(&self, host: &Host) -> String {
        match self {
            Self::Home { account } => {
                let home = host.home.display();
                format!("it has no {home} folder {account} can write in")
            }
            Self::Programs { missing, .. } => {
                format!("it needs {}, not installed there", missing.join(" and "))
            }
            Self::Session => "nobody opened a session on its screen".to_owned(),
            Self::DeveloperTools => "Apple's command line tools are not there".to_owned(),
            Self::OnBattery => "it runs on battery".to_owned(),
        }
    }

    /// Why it matters, or what to do about it.
    fn advice(&self) -> &'static str {
        match self {
            Self::Home { .. } => {
                "Sessions run in the same home folder as here, so every path holds."
            }
            Self::Programs { .. } => "helm copies and follows your project with it.",
            Self::Session => "Sign in once on its screen: Claude's login stays locked until then.",
            Self::DeveloperTools => "They bring git.",
            Self::OnBattery => "Sessions run, until it falls asleep. Better plugged in.",
        }
    }

    fn repair(&self, host: &Host) -> Repair {
        Repair {
            told: self.told(host),
            advice: self.advice(),
            command: self.command(host).map(|command| there(host, &command)),
            urgency: match self.is_blocking() {
                true => Urgency::Required,
                false => Urgency::Recommended,
            },
        }
    }

    /// What the user runs once in a terminal there.
    pub fn command(&self, host: &Host) -> Option<String> {
        match self {
            Self::Home { account } => {
                let home = shell_single_quote(&host.home.to_string_lossy());
                Some(format!(
                    "sudo mkdir -p {home} && sudo chown {account} {home} && sudo chmod 700 {home}"
                ))
            }
            Self::Programs { missing, manager } => manager.as_ref()?.install(missing),
            Self::DeveloperTools => Some("xcode-select --install".to_owned()),
            _ => None,
        }
    }
}

/// What a host is, and lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    pub platform: Platform,
    pub gaps: Vec<Gap>,
}

impl Condition {
    /// Its platform, once nothing keeps sessions from running there.
    pub fn fit(self, host: &Host) -> Result<Platform, LinkError> {
        match self.gaps.iter().find(|gap| gap.is_blocking()) {
            Some(gap) => Err(LinkError::Failed(gap.told(host))),
            None => Ok(self.platform),
        }
    }
}

/// A home folder helm can make by itself is no gap: see [`make_home`].
const SCRIPT: &str = r#"
uname -sm
if [ -d "$home" ]; then
  [ -w "$home" ] || echo "home $(id -un)"
elif [ "$(id -u)" != 0 ] && ! sudo -n true 2>/dev/null; then
  echo "home $(id -un)"
fi
if [ "$(uname -s)" = Darwin ]; then
  launchctl print "gui/$(id -u)" >/dev/null 2>&1 || echo session
  xcode-select -p >/dev/null 2>&1 || echo developer-tools
  pmset -g batt | grep -q "AC Power" || echo battery
else
  for program in git rsync curl bash; do
    command -v $program >/dev/null || echo "missing $program"
  done
  for manager in apt-get dnf yum zypper apk pacman; do
    command -v $manager >/dev/null && echo "manager $manager $(id -u)" && break
  done
fi
true
"#;
const ROOT: &str = "0";

pub fn condition(host: &Host) -> Result<Condition, LinkError> {
    let told = host.ssh.output(&with_home(host, SCRIPT))?;
    let mut lines = told.lines();
    let uname = lines.next().unwrap_or_default();
    let unknown = || LinkError::Failed(format!("helm does not run on it ({uname})"));
    let platform = Platform::told(uname).ok_or_else(unknown)?;
    let (mut gaps, mut missing, mut manager) = (Vec::new(), Vec::new(), None);
    for line in lines {
        match line.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["home", account] => gaps.push(Gap::Home {
                account: (*account).to_owned(),
            }),
            ["session"] => gaps.push(Gap::Session),
            ["developer-tools"] => gaps.push(Gap::DeveloperTools),
            ["battery"] => gaps.push(Gap::OnBattery),
            ["missing", program] => missing.push((*program).to_owned()),
            ["manager", name, account] => {
                manager = Some(Manager {
                    name: (*name).to_owned(),
                    needs_sudo: *account != ROOT,
                });
            }
            _ => {}
        }
    }
    if !missing.is_empty() {
        gaps.push(Gap::Programs { missing, manager });
    }
    Ok(Condition { platform, gaps })
}

/// On a Mac its `Library` is the account's: the Keychain and helm's folder are found
/// through it.
const MAKE_HOME: &str = r#"
if ! [ -d "$home" ]; then
  mkdir -p "$home" 2>/dev/null ||
    { sudo -n mkdir -p "$home" && sudo -n chown "$(id -u)" "$home"; } || exit 1
  chmod 700 "$home"
fi
[ "$(uname -s)" != Darwin ] || [ "$HOME" = "$home" ] || [ -e "$home/Library" ] ||
  ln -s "$HOME/Library" "$home/Library"
"#;

/// Gives a host the folder at this Mac's home path, where sessions have every path as
/// it is here, for its account alone: keys and tokens go there.
pub fn make_home(host: &Host) -> Result<(), LinkError> {
    host.ssh.output(&with_home(host, MAKE_HOME)).map(drop)
}

fn with_home(host: &Host, script: &str) -> String {
    let home = shell_single_quote(&host.home.to_string_lossy());
    format!("home={home}; {script}")
}

/// Something for the user to settle, so that sessions run there, or run as they do here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repair {
    pub told: String,
    pub advice: &'static str,
    /// For a terminal of this Mac.
    pub command: Option<String>,
    pub urgency: Urgency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    /// Sessions run without it.
    Recommended,
    /// No session runs there until then.
    Required,
    /// helm does not get in: nothing else is known.
    NoAccess,
}

/// `command` on the host, from a terminal of this Mac.
fn there(host: &Host, command: &str) -> String {
    let address = host.ssh.address();
    format!("ssh -t {address} {}", shell_single_quote(command))
}

/// None once sessions run there as they do here; `programs` are those Claude's settings
/// call by name, `shell` this Mac's.
pub fn repairs(host: &Host, programs: &BTreeSet<String>, shell: &LoginShell) -> Vec<Repair> {
    let condition = match condition(host) {
        Ok(condition) => condition,
        Err(why) => return vec![no_access(host, &why)],
    };
    let gaps = condition.gaps.iter().map(|gap| gap.repair(host));
    let missing = missing_programs(host, programs, shell).unwrap_or_default();
    let called = (!missing.is_empty()).then(|| {
        let install = match condition.platform.system {
            System::Mac => brew_install(&missing, shell),
            System::Linux => None,
        };
        Repair {
            told: format!(
                "your Claude settings call {}, not installed there",
                few_of(&missing)
            ),
            advice: "Sessions run; the hooks and servers that call it fail.",
            command: install.map(|install| there(host, &install)),
            urgency: Urgency::Recommended,
        }
    });
    let mut repairs: Vec<Repair> = gaps.chain(called).collect();
    repairs.sort_by_key(|repair| std::cmp::Reverse(repair.urgency));
    repairs
}

fn no_access(host: &Host, why: &LinkError) -> Repair {
    let is_refused = matches!(why, LinkError::Refused(_));
    let (advice, command) = match is_refused {
        true => (
            "Give it your key once: it may ask for your password there.",
            Some(format!("ssh-copy-id {}", host.ssh.address())),
        ),
        false => (
            "Check that it is on and on the network, then its address under Advanced.",
            None,
        ),
    };
    Repair {
        told: why.to_string(),
        advice,
        command,
        urgency: Urgency::NoAccess,
    }
}

const LISTED: usize = 4;

/// `a, b, c, d and 3 more`
pub fn few_of(names: &[String]) -> String {
    let shown = names.iter().take(LISTED).cloned();
    let shown = shown.collect::<Vec<_>>().join(", ");
    match names.len().saturating_sub(LISTED) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// Those of `programs` found neither by its account's shell nor in the folders of
/// `shell`, whose files a session there reads.
fn missing_programs(
    host: &Host,
    programs: &BTreeSet<String>,
    shell: &LoginShell,
) -> Result<Vec<String>, LinkError> {
    if programs.is_empty() {
        return Ok(Vec::new());
    }
    let programs = programs.iter().map(|program| shell_single_quote(program));
    let programs = programs.collect::<Vec<_>>().join(" ");
    let folders = std::env::join_paths(shell.path()).unwrap_or_default();
    let folders = shell_single_quote(&folders.to_string_lossy());
    let find = format!(
        "PATH=\"$PATH\":{folders}; for program in {programs}; do \
         command -v \"$program\" >/dev/null || echo \"$program\"; done"
    );
    let find = format!("exec sh -c {}", shell_single_quote(&find));
    let find = format!(
        "$SHELL -lic {} 2>/dev/null; true",
        shell_single_quote(&find)
    );
    let missing = host.ssh.output(&find)?;
    Ok(missing.lines().map(str::to_owned).collect())
}

/// On Apple silicon.
const BREW: &str = "/opt/homebrew/bin/brew";
const CELLAR: &str = "Cellar";
const CORE_TAP: &str = "homebrew/core";

/// Installs on another Mac those of `programs` this one has from Homebrew.
fn brew_install(programs: &[String], shell: &LoginShell) -> Option<String> {
    let formulas = programs.iter().filter_map(|program| {
        let mut places = shell.path().into_iter().map(|folder| folder.join(program));
        formula(&places.find(|place| place.is_file())?)
    });
    let formulas: BTreeSet<String> = formulas.collect();
    let formulas: Vec<_> = formulas.into_iter().collect();
    (!formulas.is_empty()).then(|| format!("{BREW} install {}", formulas.join(" ")))
}

/// What `brew install` calls the one `program` comes from:
/// `…/Cellar/<name>/<version>/bin/<program>` once its links are followed.
fn formula(program: &Path) -> Option<String> {
    let program = program.canonicalize().ok()?;
    let is_version = |folder: &&Path| {
        let cellar = folder.parent().and_then(Path::parent);
        cellar.is_some_and(|cellar| cellar.ends_with(CELLAR))
    };
    let version = program.ancestors().find(is_version)?;
    let name = version.parent()?.file_name()?.to_str()?;
    let receipt = std::fs::read(version.join("INSTALL_RECEIPT.json")).unwrap_or_default();
    let receipt: Value = serde_json::from_slice(&receipt).unwrap_or_default();
    Some(match receipt["source"]["tap"].as_str() {
        None | Some(CORE_TAP) => name.to_owned(),
        Some(tap) => format!("{tap}/{name}"),
    })
}
