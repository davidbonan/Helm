//! Claude Code on a host (specs/hosts.md §6): where this Mac's own does not run, the same
//! version by its own installer; and the user's sign-in, which no copy of theirs replaces.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::host::ssh::LinkError;
use crate::host::Host;
use crate::terminal::pty::shell_single_quote;

const VERSIONS: &str = "versions";
const SIGN_IN: [&str; 2] = ["auth", "login"];
const IS_SIGNED_IN: [&str; 2] = ["auth", "status"];
const NOT_SIGNED_IN: i32 = 1;
/// One nothing runs any more is only 340 MB: this host never updates by itself.
const SCRIPT: &str = r#"
export HOME="$home"
versions="$HOME/.local/share/claude/versions"
if ! [ -x "$versions/$version" ]; then
  if ! installer=$(curl -fsSL https://claude.ai/install.sh 2>&1); then
    echo "Claude Code cannot be downloaded there: $installer" >&2
    exit 1
  fi
  said=$(printf '%s\n' "$installer" | bash -s -- "$version" 2>&1)
  if ! [ -x "$versions/$version" ]; then
    why=$(echo "$said" | grep -E 'ENO|rror|ailed|denied|not ' | head -n 1)
    echo "Claude Code $version did not install there: ${why:-its installer says nothing}" >&2
    exit 1
  fi
  for old in "$versions"/*; do
    [ "$old" = "$versions/$version" ] ||
      ls -l /proc/[0-9]*/exe 2>/dev/null | grep -qF "$old" || rm -rf "$old"
  done
fi
mkdir -p "$HOME/.local/bin" && ln -sfn "$versions/$version" "$HOME/.local/bin/claude"
"#;

pub fn install(host: &Host, program: Option<&Path>) -> Result<(), LinkError> {
    let version = program.and_then(version_of);
    let version = version.ok_or_else(|| {
        LinkError::Failed("the version of Claude Code here is not known".to_owned())
    })?;
    let home = shell_single_quote(&host.home.to_string_lossy());
    let version = shell_single_quote(&version);
    let script = format!("home={home}; version={version}; {SCRIPT}");
    host.ssh.output(&script).map(drop)
}

/// Has the user sign in, in this terminal, where Claude Code does not know them: by itself
/// it says so once it was sent a message. `claude` prepares a run of it.
pub fn sign_in(claude: impl Fn(&[&str]) -> Command) {
    let mut asked = claude(&IS_SIGNED_IN);
    let asked = asked.stdin(Stdio::null()).stdout(Stdio::null());
    let told = asked.stderr(Stdio::null()).status();
    if told.is_ok_and(|told| told.code() == Some(NOT_SIGNED_IN)) {
        println!("Claude Code does not know you on this host yet: sign in once.\n");
        let _ = claude(&SIGN_IN).status();
    }
}

pub fn is_sign_in(argv: &[String]) -> bool {
    argv.get(1..).is_some_and(|args| args == SIGN_IN)
}

/// The native build is a file named after it; any other tells it.
fn version_of(program: &Path) -> Option<String> {
    let installed = program.canonicalize().ok()?;
    let is_named_after_it = installed.parent()?.ends_with(VERSIONS);
    if is_named_after_it {
        return Some(installed.file_name()?.to_str()?.to_owned());
    }
    let told = Command::new(program).arg("--version").output().ok()?;
    let told = String::from_utf8(told.stdout).ok()?;
    Some(told.split_whitespace().next()?.to_owned())
}
