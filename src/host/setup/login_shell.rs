//! What the user's login shell reads and sets as it starts: the host's does the
//! same from the same files.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::git::cli::run_program_with_timeout;
use crate::terminal::pty::{fenced_output, shell_program};

const PATIENCE: Duration = Duration::from_secs(10);
const MARKER: &str = "__helm_env__";
const SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
const TRACE: [&str; 2] = ["-o", "SOURCE_TRACE"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoginShell {
    pub home: PathBuf,
    pub variables: BTreeMap<String, String>,
    /// The files it reads, `~/.cargo/env` among them. zsh only.
    pub sourced: Vec<PathBuf>,
}

impl LoginShell {
    /// Started from nothing, as launchd does: what this helm inherited is not its doing.
    pub fn read(home: &Path) -> Self {
        let shell = shell_program();
        let user = std::env::var("USER").unwrap_or_default();
        let start = [
            format!("HOME={}", home.display()),
            format!("USER={user}"),
            format!("LOGNAME={user}"),
            format!("SHELL={}", shell.to_string_lossy()),
            format!("PATH={SYSTEM_PATH}"),
        ];
        let shell = shell.to_string_lossy();
        let script = format!("printf %s {MARKER}; /usr/bin/env -0; printf %s {MARKER}");
        let mut args = vec!["-i"];
        args.extend(start.iter().map(String::as_str));
        args.push(&shell);
        if Path::new(&*shell).file_name() == Some(OsStr::new("zsh")) {
            args.extend(TRACE);
        }
        args.extend(["-lic", &script]);
        let env = Path::new("/usr/bin/env");
        let Ok(output) = run_program_with_timeout(env, Path::new("/"), &args, PATIENCE, &[]) else {
            return Self {
                home: home.to_owned(),
                ..Self::default()
            };
        };
        Self {
            home: home.to_owned(),
            variables: variables_in(fenced_output(&output.stdout, MARKER).unwrap_or_default()),
            sourced: output.stderr.lines().filter_map(sourced_file).collect(),
        }
    }

    /// The folders of its `PATH`.
    pub fn path(&self) -> Vec<PathBuf> {
        let path = self.variables.get("PATH").into_iter();
        path.flat_map(std::env::split_paths).collect()
    }
}

fn variables_in(output: &str) -> BTreeMap<String, String> {
    let variables = output.split('\0').filter_map(|line| line.split_once('='));
    let owned = variables.map(|(name, value)| (name.to_owned(), value.to_owned()));
    owned.collect()
}

/// `+/Users/me/.zshenv:1> <sourcetrace>`
fn sourced_file(line: &str) -> Option<PathBuf> {
    let (file, _) = line.strip_prefix('+')?.split_once(":1> <sourcetrace>")?;
    Some(PathBuf::from(file))
}
