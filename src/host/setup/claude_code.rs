//! Claude Code on a host (specs/hosts.md §6): where this Mac's own does not run, the same
//! version from Anthropic's own releases; and the user's sign-in, which no copy of theirs replaces.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::host::ssh::LinkError;
use crate::host::Host;
use crate::terminal::pty::shell_single_quote;

const VERSIONS: &str = "versions";
const SIGN_IN: [&str; 2] = ["auth", "login"];
const IS_SIGNED_IN: [&str; 2] = ["auth", "status"];
const NOT_SIGNED_IN: i32 = 1;
/// By IPv4 too: Anthropic's servers refuse the IPv6 of some hosting companies, which their
/// installer always takes. A version nothing runs any more is only 340 MB: this host never
/// updates by itself.
const SCRIPT: &str = r#"
export HOME="$home"
versions="$HOME/.local/share/claude/versions"
release="https://downloads.claude.ai/claude-code-releases/$version"
fetch() {
  curl -fsSL --connect-timeout 10 -o "$2" "$1" 2>/dev/null ||
    curl -4 -fsSL --connect-timeout 10 -o "$2" "$1"
}
fail() {
  echo "Claude Code $version $1" >&2
  rm -rf "$coming"
  exit 1
}
if ! [ -x "$versions/$version" ]; then
  case $(uname -m) in
    x86_64 | amd64) platform=linux-x64 ;;
    *) platform=linux-arm64 ;;
  esac
  ls /lib/libc.musl-* >/dev/null 2>&1 && platform="$platform-musl"
  rm -rf "$versions"/.coming.*
  mkdir -p "$versions" && coming=$(mktemp -d "$versions/.coming.XXXXXX") || exit 1
  why=$(fetch "$release/manifest.json" "$coming/manifest" 2>&1) ||
    fail "cannot be downloaded there: $why"
  sum=$(tr -d ' \n' <"$coming/manifest" |
    sed -n "s/.*\"$platform\":{[^}]*\"checksum\":\"\([0-9a-f]*\)\".*/\1/p")
  why=$(fetch "$release/$platform/claude" "$coming/claude" 2>&1) ||
    fail "cannot be downloaded there: $why"
  [ "$(sha256sum "$coming/claude" | cut -d' ' -f1)" = "$sum" ] ||
    fail "came there damaged: try again"
  chmod 755 "$coming/claude" && mv "$coming/claude" "$versions/$version" ||
    fail "cannot be written there"
  rm -rf "$coming"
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use super::*;
    use crate::host::ssh::Ssh;

    /// A Linux host whose IPv6 is refused; the release it finds is `claude`, told as `sum`.
    fn host(tmp: &Path, sum: &str) -> Host {
        let bin = tmp.join("bin");
        fs::create_dir(&bin).unwrap();
        let program = |name: &str, script: &str| {
            fs::write(bin.join(name), format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        };
        program("uname", "echo x86_64");
        program(
            "curl",
            &format!(
                r#"case "$*" in *-4*) ;; *) exit 22 ;; esac
while [ "$1" != -o ]; do shift; done
case "$3" in
  */2.1.0/manifest.json) printf '{{"platforms": {{\n "linux-arm64": {{"checksum": "0"}},\n "linux-x64": {{"binary": "claude", "checksum": "{sum}"}}}}}}' >"$2" ;;
  */2.1.0/linux-x64/claude) printf claude >"$2" ;;
  *) exit 22 ;;
esac"#
            ),
        );
        let path = format!("PATH=\"{}:$PATH\"", bin.display());
        program(
            "ssh",
            &format!("export {path}; for last; do :; done; eval \"$last\""),
        );
        Host {
            name: "VPS".to_owned(),
            ssh: Ssh::through(bin.join("ssh"), "vps"),
            home: tmp.join("home"),
            folder: tmp.join("host"),
            program: PathBuf::new(),
        }
    }

    fn of_version(tmp: &Path) -> PathBuf {
        let program = tmp.join("versions/2.1.0");
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, "").unwrap();
        program
    }

    #[test]
    fn a_host_whose_ipv6_is_refused_gets_the_release_by_ipv4() {
        let tmp = tempfile::tempdir().unwrap();
        let sum = "c857d09db23e6822e3600bc06ad8d58f92ed62bc8efd81c753f77048662cb97d";
        let host = host(tmp.path(), sum);

        install(&host, Some(&of_version(tmp.path()))).unwrap();

        let claude = fs::read(host.home.join(".local/bin/claude")).unwrap();
        assert_eq!(claude, b"claude");
    }

    #[test]
    fn a_release_that_is_not_the_one_announced_is_not_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let host = host(tmp.path(), "another");

        let refused = install(&host, Some(&of_version(tmp.path()))).unwrap_err();

        assert!(refused.to_string().contains("damaged"), "{refused}");
        assert!(!host.home.join(".local/bin/claude").exists());
    }
}
