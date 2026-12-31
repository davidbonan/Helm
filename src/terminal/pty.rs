use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

use crate::terminal::sizing::GridSize;

const DEFAULT_SHELL: &str = "/bin/zsh";
const TERM: &str = "xterm-256color";
const COLORTERM: &str = "truecolor";
const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(5);

pub fn shell_program() -> OsString {
    shell_or_default(std::env::var_os("SHELL"))
}

fn shell_or_default(shell: Option<OsString>) -> OsString {
    shell.unwrap_or_else(|| OsString::from(DEFAULT_SHELL))
}

pub fn login_shell_command(program: impl Into<OsString>, cwd: &Path) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(program.into());
    cmd.arg("-l");
    cmd.cwd(cwd);
    cmd.env("TERM", TERM);
    cmd.env("COLORTERM", COLORTERM);
    cmd
}

/// Login shell running a single command then exiting (`$SHELL -lc <command>`), for
/// the per-project Run terminal (git.md §3): `-l` loads the user's profile so the
/// toolchain on `PATH` (node, cargo…) is found, like an interactive launch.
pub fn run_command(program: impl Into<OsString>, cwd: &Path, command: &str) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(program.into());
    cmd.arg("-l");
    cmd.arg("-c");
    cmd.arg(command);
    cmd.cwd(cwd);
    cmd.env("TERM", TERM);
    cmd.env("COLORTERM", COLORTERM);
    cmd
}

/// What `script` prints when run by the user's login shell, interactive (`-ilc`) so
/// it sources their profile and rc — their `PATH`, their aliases. Fenced by a
/// marker to drop rc-file noise; bounded so a slow or hanging rc returns `None`.
pub fn login_shell_output(script: &str) -> Option<String> {
    const MARKER: &str = "__helm_out__";
    let fenced = format!("printf %s {MARKER}; {script}; printf %s {MARKER}");
    let output = crate::git::cli::run_program_with_timeout(
        Path::new(&shell_program()),
        Path::new("/"),
        &["-ilc", &fenced],
        LOGIN_SHELL_TIMEOUT,
        &[],
    )
    .ok()?;
    if !output.success() {
        return None;
    }
    fenced_output(&output.stdout, MARKER).map(str::to_owned)
}

/// What `output` holds between two `marker`s.
pub fn fenced_output<'a>(output: &'a str, marker: &str) -> Option<&'a str> {
    let after = output.split_once(marker)?.1;
    Some(after.split_once(marker)?.0)
}

/// `'…'` with embedded single quotes escaped (`'\''`): the value crosses one
/// shell evaluation — a path with spaces or a prompt with quotes must not split
/// the command.
pub fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// `tcgetpgrp` on a duplicate of a PTY master fd (agent watcher thread).
pub struct PgidProbe {
    fd: OwnedFd,
}

impl PgidProbe {
    pub fn foreground_pgid(&self) -> Option<i32> {
        match unsafe { libc::tcgetpgrp(self.fd.as_raw_fd()) } {
            pgid if pgid > 0 => Some(pgid),
            _ => None,
        }
    }
}

/// `TIOCSWINSZ` on a duplicate of a PTY master fd: the phone server resizes a pane
/// from its own thread (specs/remote.md §7). The kernel sends the SIGWINCH.
pub struct PtyResizer {
    fd: OwnedFd,
}

impl PtyResizer {
    pub fn resize(&self, size: GridSize) -> Result<()> {
        let winsize = libc::winsize {
            ws_row: size.rows,
            ws_col: size.cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        if unsafe { libc::ioctl(self.fd.as_raw_fd(), libc::TIOCSWINSZ, &winsize) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
    }
}

pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
}

impl Pty {
    pub fn spawn(cmd: CommandBuilder, size: PtySize) -> Result<Self> {
        let pair = native_pty_system().openpty(size)?;
        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);
        Ok(Self {
            master: pair.master,
            child,
        })
    }

    pub fn take_writer(&self) -> Result<Box<dyn Write + Send>> {
        self.master.take_writer()
    }

    pub fn reader(&self) -> Result<Box<dyn Read + Send>> {
        self.master.try_clone_reader()
    }

    /// Pgid of the terminal's foreground group (`tcgetpgrp` on the master fd): the
    /// job the shell brought to the foreground, or the shell itself at the prompt.
    pub fn foreground_pgid(&self) -> Option<i32> {
        self.master.process_group_leader()
    }

    /// Foreground-group probe for another thread: its own `dup` of the master fd,
    /// independent of the `Pty`'s lifetime.
    pub fn pgid_probe(&self) -> Result<PgidProbe> {
        Ok(PgidProbe {
            fd: self.dup_master()?,
        })
    }

    pub fn resizer(&self) -> Result<PtyResizer> {
        Ok(PtyResizer {
            fd: self.dup_master()?,
        })
    }

    fn dup_master(&self) -> Result<OwnedFd> {
        let fd = self
            .master
            .as_raw_fd()
            .ok_or_else(|| anyhow::anyhow!("PTY master has no fd"))?;
        // A child that inherited it would keep the terminal open past this process.
        let dup = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
        if dup < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(unsafe { OwnedFd::from_raw_fd(dup) })
    }

    pub fn child(&mut self) -> &mut (dyn Child + Send + Sync) {
        &mut *self.child
    }

    pub fn process_id(&self) -> Option<u32> {
        self.child.process_id()
    }

    /// Kills the terminal's process tree: SIGHUP to the foreground group (terminal-
    /// close semantics), SIGKILL of the shell, then SIGKILL of the group —
    /// `child.kill()` only signals zsh, not its jobs, and an agent that ignores
    /// SIGHUP (e.g. Claude Code) would otherwise survive.
    ///
    /// Shell already exited (`exit` at the prompt, relaunch): nothing left to signal —
    /// `tcgetpgrp` still returns the **dead** shell's pgid (stale read, verified on
    /// macOS) and a recycled pid would make us signal a third-party process;
    /// `child.kill()` would likewise send a SIGHUP to that recyclable pid. A
    /// **distinct** job left in the foreground is, however, always signaled.
    pub fn shutdown(&mut self) {
        let reaped = matches!(self.child.try_wait(), Ok(Some(_)));
        let shell_pgid = self.child.process_id().map(|pid| pid as i32);
        let foreground = self
            .foreground_pgid()
            .filter(|pgid| !reaped || Some(*pgid) != shell_pgid);
        if let Some(pgid) = foreground {
            unsafe { libc::killpg(pgid, libc::SIGHUP) };
        }
        if !reaped {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(pgid) = foreground {
            unsafe { libc::killpg(pgid, libc::SIGKILL) };
        }
    }
}

/// Single safety net: all close paths (tab, repo, group sync, relaunch, and CMD+Q —
/// `helm_window` drops the app on `LoopExiting`) go through this drop.
impl Drop for Pty {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_single_quote_survives_embedded_quotes_and_spaces() {
        assert_eq!(shell_single_quote("/tmp/plain"), "'/tmp/plain'");
        assert_eq!(shell_single_quote("/tmp/with space"), "'/tmp/with space'");
        assert_eq!(shell_single_quote("/tmp/o'brien"), r"'/tmp/o'\''brien'");
    }

    #[test]
    fn the_fence_drops_rc_noise_and_needs_both_markers() {
        let output = "rc banner\n__m__/opt/homebrew/bin:/usr/bin__m__\nbye";
        assert_eq!(
            fenced_output(output, "__m__"),
            Some("/opt/homebrew/bin:/usr/bin")
        );
        assert_eq!(fenced_output("no markers here", "__m__"), None);
        assert_eq!(fenced_output("__m__ unclosed", "__m__"), None);
    }

    #[test]
    fn shell_program_uses_env_then_falls_back_to_zsh() {
        assert_eq!(shell_or_default(None), OsString::from(DEFAULT_SHELL));
        assert_eq!(
            shell_or_default(Some(OsString::from("/bin/bash"))),
            OsString::from("/bin/bash")
        );
    }

    #[test]
    fn login_command_sets_login_flag_cwd_and_color_env() {
        let cmd = login_shell_command("/bin/zsh", Path::new("/tmp"));
        let argv = cmd.get_argv();
        assert_eq!(argv[0], OsString::from("/bin/zsh"));
        assert_eq!(argv[1], OsString::from("-l"));
        assert_eq!(cmd.get_cwd(), Some(&OsString::from("/tmp")));
        assert_eq!(cmd.get_env("TERM"), Some(std::ffi::OsStr::new(TERM)));
        assert_eq!(
            cmd.get_env("COLORTERM"),
            Some(std::ffi::OsStr::new(COLORTERM))
        );
    }

    #[test]
    fn run_command_passes_command_to_login_shell() {
        let cmd = run_command("/bin/zsh", Path::new("/tmp"), "cargo run");
        let argv = cmd.get_argv();
        assert_eq!(argv[0], OsString::from("/bin/zsh"));
        assert_eq!(argv[1], OsString::from("-l"));
        assert_eq!(argv[2], OsString::from("-c"));
        assert_eq!(argv[3], OsString::from("cargo run"));
        assert_eq!(cmd.get_cwd(), Some(&OsString::from("/tmp")));
        assert_eq!(cmd.get_env("TERM"), Some(std::ffi::OsStr::new(TERM)));
    }
}
