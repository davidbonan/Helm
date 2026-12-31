//! A command of the user's to settle something on a host: run in this Mac's own terminal
//! app, where they see it and answer what it asks (specs/hosts.md §10).

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use super::install;
use crate::terminal::pty::shell_single_quote;

/// The app macOS opens such a file with is the user's terminal: Terminal, unless they
/// chose another.
const SCRIPT_NAME: &str = "helm-host.command";

/// Runs `command`, which is for `host`, in the user's terminal app.
pub fn run(host: &str, command: &str) -> io::Result<()> {
    let folder = install::folder().ok_or(io::ErrorKind::NotFound)?;
    run_with(Path::new("/usr/bin/open"), &folder, (host, command))
}

/// Seam: an `open` and a folder of the caller's.
pub fn run_with(open: &Path, folder: &Path, (host, command): (&str, &str)) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let path = folder.join(SCRIPT_NAME);
    let _ = std::fs::remove_file(&path);
    std::fs::write(&path, script(host, command))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    let status = Command::new(open).arg(&path).status()?;
    if status.success() {
        return Ok(());
    }
    Err(io::Error::other("macOS found no app to open it"))
}

/// It removes itself: the shell already holds it.
fn script(host: &str, command: &str) -> String {
    let say = |text: &str| format!("printf '%s\\n' {}", shell_single_quote(text));
    let shown = say(&format!("$ {command}"));
    let done = say(&format!("Done. Go back to helm: it checks {host} again."));
    let failed = say("That did not work: see above.");
    format!(
        "#!/bin/sh\nrm -f \"$0\"\nclear\n{shown}\n\
         if {command}; then echo; {done}; else echo; {failed}; fi\n"
    )
}
