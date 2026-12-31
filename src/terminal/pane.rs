use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use alacritty_terminal::term::{Term, TermMode};
use anyhow::Result;
use portable_pty::{Child, CommandBuilder, PtySize};

use crate::agents::PROMPT_ENV;
use crate::conversation::codex::report::{PaneReports, ReportedThread};
use crate::conversation::codex::RESUME_TOKEN_ENV;
use crate::conversation::opencode::plugin::{
    cli_config_content, dir as opencode_plugin_dir, user_cli_config, CLI_CONFIG_ENV,
};
use crate::remote::access::Token;
use crate::terminal::activity::{now_ms, PaneActivity};
use crate::terminal::emu::{
    lock_writer, Emulator, PtyWriter, ReplyListener, SharedTerm, TitleSlot,
};
use crate::terminal::palette::TermPalette;
use crate::terminal::pty::{login_shell_command, shell_program, PgidProbe, Pty};
use crate::terminal::sizing::{GridSize, PaneSizing};

/// A command typed into a login shell in `cwd`, as the user would: the shell's
/// profile (PATH, aliases) applies, and quitting the command leaves the shell
/// rather than a dead pane. `prompt` reaches the command through `$HELM_PROMPT`.
#[derive(Clone, Copy)]
pub struct TypedCommand<'a> {
    pub cwd: &'a Path,
    pub line: &'a str,
    pub prompt: Option<&'a str>,
}

impl TypedCommand<'_> {
    fn shell_with(&self, env: &BTreeMap<String, String>) -> CommandBuilder {
        let mut shell = login_shell_command(shell_program(), self.cwd);
        for (name, value) in env {
            shell.env(name, value);
        }
        if let Some(prompt) = self.prompt {
            shell.env(PROMPT_ENV, prompt);
        }
        shell
    }

    fn keys(&self) -> Vec<u8> {
        format!("{}\n", self.line).into_bytes()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CursorPos {
    pub line: i32,
    pub col: usize,
}

type OnChange = Arc<dyn Fn() + Send + Sync>;

/// Exported in every pane: a hook of the Claude Code it runs names its pane by it
/// (conversation.md §3).
pub const PANE_ENV: &str = "HELM_PANE";

/// Variables of a terminal multiplexer, inherited from the shell that started helm:
/// helm is the pane's terminal, and Codex keeps its OSC 7577 to itself under one.
const MULTIPLEXER_VARS: [&str; 3] = ["TMUX", "TMUX_PANE", "STY"];
const ZELLIJ_VARS: &str = "ZELLIJ";

/// The pane and the app it belongs to, for the agents it runs to report to
/// (conversation.md §3, conversation-agents.md §3): `token` signs a Codex's reports.
fn set_helm_env(cmd: &mut CommandBuilder, uid: PaneUid, token: &str) {
    cmd.env(PANE_ENV, uid.get().to_string());
    if let Some(socket) = crate::ipc::socket_path() {
        cmd.env(crate::ipc::SOCKET_ENV, socket);
    }
    let inherited = std::env::var_os(crate::claude_plugin::PLUGIN_DIRS_ENV);
    cmd.env(
        crate::claude_plugin::PLUGIN_DIRS_ENV,
        crate::claude_plugin::plugin_dirs(inherited.as_deref(), &crate::claude_plugin::dir()),
    );
    cmd.env(RESUME_TOKEN_ENV, token);
    let inherited = std::env::var(CLI_CONFIG_ENV).ok();
    cmd.env(
        CLI_CONFIG_ENV,
        cli_config_content(
            inherited.as_deref(),
            user_cli_config().as_deref(),
            &opencode_plugin_dir(),
        ),
    );
    let zellij: Vec<String> = cmd
        .iter_full_env_as_str()
        .map(|(key, _)| key)
        .filter(|key| key.starts_with(ZELLIJ_VARS))
        .map(str::to_owned)
        .collect();
    for key in MULTIPLEXER_VARS
        .into_iter()
        .map(str::to_owned)
        .chain(zellij)
    {
        cmd.env_remove(key);
    }
}

/// Process-wide identity of a pane, stable across the moves that re-key the app's
/// maps (worktree rename, tab reorder): what the agent watcher tracks.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PaneUid(u64);

impl PaneUid {
    /// The opaque value a remote client addresses the pane by.
    pub fn get(self) -> u64 {
        self.0
    }

    fn mint() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

pub struct Pane {
    uid: PaneUid,
    pty: Pty,
    pgid_probe: Arc<PgidProbe>,
    emu: Emulator,
    writer: PtyWriter,
    cwd: PathBuf,
    on_change: OnChange,
    /// Pane I/O timestamps (agent detection, specs/agents.md): input stamped by
    /// `feed`, output by the reader callback.
    activity: Arc<PaneActivity>,
    /// Set per frame from the paint site: true only while this pane is actually
    /// on screen. Gates the reader's repaint wakeup so a pane in a background
    /// repo/tab updates its grid in memory without pacing the whole event loop.
    visible: Arc<AtomicBool>,
    sizing: Arc<PaneSizing>,
    reply_palette: TermPalette,
    /// Exit code, kept from the reaping `try_wait` that first saw it.
    exit_code: Option<u32>,
    /// What a Codex TUI it runs reports (conversation-agents.md §4.1).
    reports: Arc<Mutex<PaneReports>>,
}

/// A pane's command running, with helm's env, and the reports signed with the
/// token it was given.
struct Launched {
    pty: Pty,
    reports: Arc<Mutex<PaneReports>>,
}

impl Launched {
    fn spawn(mut cmd: CommandBuilder, uid: PaneUid, size: GridSize) -> Result<Self> {
        let token = Token::mint();
        set_helm_env(&mut cmd, uid, token.as_str());
        let pty = Pty::spawn(cmd, pty_size(size.rows, size.cols))?;
        let shell = pty.process_id().and_then(|pid| i32::try_from(pid).ok());
        Ok(Self {
            pty,
            reports: Arc::new(Mutex::new(PaneReports::new(token, shell))),
        })
    }
}

impl Pane {
    pub fn open(
        cwd: &Path,
        rows: u16,
        cols: u16,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::from_command(
            login_shell_command(shell_program(), cwd),
            rows,
            cols,
            on_change,
        )
    }

    /// The command runs with [`PANE_ENV`] set to the pane's uid.
    pub fn from_command(
        cmd: CommandBuilder,
        rows: u16,
        cols: u16,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        let cwd = cmd
            .get_cwd()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        let uid = PaneUid::mint();
        let launched = Launched::spawn(cmd, uid, GridSize { rows, cols })?;
        Self::from_pty(
            launched,
            uid,
            &cwd,
            GridSize { rows, cols },
            Arc::new(on_change),
        )
    }

    pub fn typing(
        command: &TypedCommand<'_>,
        size: GridSize,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::typing_with(command, (&BTreeMap::new(), size), on_change)
    }

    /// A pane typing `command`, its shell given `env`.
    pub fn typing_with(
        command: &TypedCommand<'_>,
        (env, size): (&BTreeMap<String, String>, GridSize),
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        let shell = command.shell_with(env);
        let pane = Self::from_command(shell, size.rows, size.cols, on_change)?;
        pane.feed(&command.keys())?;
        Ok(pane)
    }

    /// A pane typing `command`, made to take this one's place: same identity, size and
    /// wakeups. Both report under that identity until one is dropped.
    pub fn successor(
        &self,
        command: &TypedCommand<'_>,
        env: &BTreeMap<String, String>,
    ) -> Result<Self> {
        let size = self.sizing.size();
        let launched = Launched::spawn(command.shell_with(env), self.uid, size)?;
        let on_change = Arc::clone(&self.on_change);
        let mut pane = Self::from_pty(launched, self.uid, command.cwd, size, on_change)?;
        pane.set_reply_palette(self.reply_palette);
        pane.feed(&command.keys())?;
        Ok(pane)
    }

    /// The program in it takes a pasted text whole.
    pub fn takes_pastes(&self) -> bool {
        let term = self.emu.term().lock();
        term.mode().contains(TermMode::BRACKETED_PASTE)
    }

    pub fn size(&self) -> GridSize {
        self.sizing.size()
    }

    fn from_pty(
        Launched { pty, reports }: Launched,
        uid: PaneUid,
        cwd: &Path,
        GridSize { rows, cols }: GridSize,
        on_change: OnChange,
    ) -> Result<Self> {
        // Writer shared with the emulator: the `ReplyListener` writes there the
        // replies to the program's queries (kitty `CSI ? u`, DA, DSR, OSC colors).
        let writer: PtyWriter = Arc::new(Mutex::new(pty.take_writer()?));
        let activity = Arc::new(PaneActivity::default());
        let visible = Arc::new(AtomicBool::new(false));
        let reply_palette = TermPalette::dark();
        let emu = Emulator::spawn(
            pty.reader()?,
            rows,
            cols,
            Arc::clone(&writer),
            sniffing(&reports, callback(&on_change, &activity, &visible)),
        );
        let sizing = PaneSizing::new(
            GridSize { rows, cols },
            pty.resizer()?,
            Arc::clone(emu.term()),
            Arc::clone(&activity),
        );
        Ok(Self {
            uid,
            pgid_probe: Arc::new(pty.pgid_probe()?),
            pty,
            emu,
            writer,
            cwd: cwd.to_path_buf(),
            on_change,
            activity,
            visible,
            sizing: Arc::new(sizing),
            reply_palette,
            exit_code: None,
            reports,
        })
    }

    /// Marks whether this pane is painted in the current frame (driven by the
    /// render path). The reader's repaint wakeup is gated on it.
    pub fn set_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::Relaxed);
    }

    pub fn feed(&self, bytes: &[u8]) -> Result<()> {
        write_input(&self.writer, &self.activity, bytes)
    }

    pub fn input(&self, bytes: &[u8]) -> Result<()> {
        self.feed(bytes)
    }

    pub fn paste(&self, text: &str) -> Result<()> {
        paste_input(self.emu.term(), &self.writer, &self.activity, text)
    }

    pub fn handle(&self) -> PaneHandle {
        PaneHandle {
            term: Arc::clone(self.emu.term()),
            title: self.emu.title().clone(),
            writer: Arc::clone(&self.writer),
            activity: Arc::clone(&self.activity),
            sizing: Arc::clone(&self.sizing),
            shell_pid: self.shell_pid(),
        }
    }

    pub fn grid(&self) -> &SharedTerm {
        self.emu.term()
    }

    pub fn clear(&self) {
        crate::terminal::emu::clear(self.emu.term());
    }

    pub fn scroll(&self, kind: crate::terminal::emu::ScrollKind) {
        crate::terminal::emu::scroll(self.emu.term(), kind);
    }

    pub fn cursor(&self) -> CursorPos {
        cursor_pos(&self.emu.term().lock())
    }

    pub fn set_reply_palette(&mut self, palette: TermPalette) {
        if self.reply_palette == palette {
            return;
        }
        self.reply_palette = palette;
        self.emu.set_reply_palette(palette);
    }

    /// The widget's measured size, applied unless a phone holds the turn.
    pub fn fit_desktop(&self, size: GridSize) -> Result<()> {
        self.sizing.fit_desktop(size)
    }

    pub fn is_sized_by_phone(&self) -> bool {
        self.sizing.is_sized_by_phone()
    }

    /// The user acted on this pane on the Mac: the PTY goes back to the widget's size.
    pub fn claim_desktop(&self) -> Result<()> {
        self.sizing.claim_desktop()
    }

    pub fn activity(&self) -> &PaneActivity {
        &self.activity
    }

    pub fn uid(&self) -> PaneUid {
        self.uid
    }

    pub fn shared_activity(&self) -> Arc<PaneActivity> {
        Arc::clone(&self.activity)
    }

    pub fn shared_title(&self) -> TitleSlot {
        self.emu.title().clone()
    }

    pub fn shared_reports(&self) -> Arc<Mutex<PaneReports>> {
        Arc::clone(&self.reports)
    }

    pub fn shared_pgid_probe(&self) -> Arc<PgidProbe> {
        Arc::clone(&self.pgid_probe)
    }

    /// The shell process id (PTY child), used to read its live cwd (terminal.md §12).
    pub fn shell_pid(&self) -> Option<u32> {
        self.pty.process_id()
    }

    /// The cwd the pane's shell was spawned in — the fallback when the live cwd
    /// is unavailable (terminal.md §12).
    pub fn spawn_cwd(&self) -> &Path {
        &self.cwd
    }

    /// Last OSC 0/1/2 title set by the program (tab auto-naming, terminal.md §4);
    /// `None` if it never set one.
    pub fn osc_title(&self) -> Option<String> {
        self.emu.title().get()
    }

    /// PTY's foreground process group (layer A of agent detection); `None` if the
    /// terminal no longer has a controlling process.
    pub fn foreground_pgid(&self) -> Option<i32> {
        self.pty.foreground_pgid()
    }

    pub fn child(&mut self) -> &mut (dyn Child + Send + Sync) {
        self.pty.child()
    }

    pub fn has_exited(&mut self) -> bool {
        self.exit_code().is_some()
    }

    /// Code the process returned, `None` while it runs. Cached on the first
    /// observation: `try_wait` reaps, and the status is only reported once.
    pub fn exit_code(&mut self) -> Option<u32> {
        if self.exit_code.is_none() {
            if let Ok(Some(status)) = self.pty.child().try_wait() {
                self.exit_code = Some(status.exit_code());
            }
        }
        self.exit_code
    }

    pub fn relaunch(&mut self) -> Result<()> {
        let size = self.sizing.size();
        let cmd = login_shell_command(shell_program(), &self.cwd);
        let Launched { pty, reports } = Launched::spawn(cmd, self.uid, size)?;
        let resizer = pty.resizer()?;
        let writer: PtyWriter = Arc::new(Mutex::new(pty.take_writer()?));
        let emu = Emulator::spawn_with_palette(
            pty.reader()?,
            size.rows,
            size.cols,
            Arc::clone(&writer),
            self.reply_palette,
            sniffing(
                &reports,
                callback(&self.on_change, &self.activity, &self.visible),
            ),
        );
        // The old emulator is **not** joined: its reader only returns on PTY EOF,
        // and a detached survivor (setsid, disowned job) still holding the slave
        // would block the UI thread indefinitely. Once replaced, the thread shuts
        // itself down on EOF (same tradeoff as dropping a pane, emu.rs).
        self.sizing = Arc::new(PaneSizing::new(
            size,
            resizer,
            Arc::clone(emu.term()),
            Arc::clone(&self.activity),
        ));
        self.pty = pty;
        self.emu = emu;
        self.writer = writer;
        self.exit_code = None;
        self.reports = reports;
        (self.on_change)();
        Ok(())
    }

    pub fn join(&mut self) {
        self.emu.join();
    }

    /// The Codex thread the pane shows, as its TUI reported it.
    pub fn codex_thread(&self) -> Option<ReportedThread> {
        let reports = self.reports.lock().ok()?;
        reports.thread(Instant::now()).cloned()
    }
}

/// A pane's grid and input for another thread (the phone server, specs/remote.md
/// §4): the Mac keyboard's write path, so a reply stamps the activity alike.
#[derive(Clone)]
pub struct PaneHandle {
    term: SharedTerm,
    title: TitleSlot,
    writer: PtyWriter,
    activity: Arc<PaneActivity>,
    sizing: Arc<PaneSizing>,
    shell_pid: Option<u32>,
}

impl PaneHandle {
    pub fn grid(&self) -> &SharedTerm {
        &self.term
    }

    /// Last OSC 0/1/2 title set by the program; `None` if it never set one.
    pub fn osc_title(&self) -> Option<String> {
        self.title.get()
    }

    /// Where the pane's shell is now, for paths it printed relative to it
    /// (terminal.md §12); `None` once it is gone.
    pub fn live_cwd(&self) -> Option<PathBuf> {
        self.shell_pid.and_then(crate::terminal::cwd::live_cwd)
    }

    pub fn feed(&self, bytes: &[u8]) -> Result<()> {
        write_input(&self.writer, &self.activity, bytes)
    }

    pub fn paste(&self, text: &str) -> Result<()> {
        paste_input(&self.term, &self.writer, &self.activity, text)
    }

    /// The phone drives the agent: the PTY takes the phone's screen size.
    pub fn claim_phone(&self, size: GridSize) -> Result<()> {
        self.sizing.claim_phone(size)
    }

    pub fn release_phone(&self) -> Result<()> {
        self.sizing.release_phone()
    }
}

fn write_input(writer: &PtyWriter, activity: &PaneActivity, bytes: &[u8]) -> Result<()> {
    activity.stamp_input(now_ms());
    let mut writer = lock_writer(writer);
    writer.write_all(bytes)?;
    writer.flush()?;
    Ok(())
}

fn paste_input(
    term: &SharedTerm,
    writer: &PtyWriter,
    activity: &PaneActivity,
    text: &str,
) -> Result<()> {
    let text = without_controls(text);
    if bracketed_paste(&term.lock()) {
        write_input(writer, activity, b"\x1b[200~")?;
        write_input(writer, activity, text.as_bytes())?;
        write_input(writer, activity, b"\x1b[201~")
    } else {
        write_input(writer, activity, text.as_bytes())
    }
}

/// Pasted text types characters, never keys: an escape in it would close the bracketed
/// paste, and what follows would run.
fn without_controls(text: &str) -> String {
    text.chars()
        .filter(|&c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .collect()
}

fn bracketed_paste(term: &Term<ReplyListener>) -> bool {
    term.mode().contains(TermMode::BRACKETED_PASTE)
}

fn cursor_pos(term: &Term<ReplyListener>) -> CursorPos {
    let point = term.grid().cursor.point;
    CursorPos {
        line: point.line.0,
        col: point.column.0,
    }
}

fn pty_size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Coalesce the reader's repaint wakeups: a streaming TUI agent emits a chunk —
/// and would wake the UI — hundreds of times per second. At ~16 ms apart per pane
/// the terminal still redraws near the display refresh, but the background thread
/// stops pacing the whole event loop; without it, scrolling stutters while an
/// agent streams (measured: frames pinned to the wakeup cadence, not the display).
const REDRAW_THROTTLE_MS: u64 = 16;

/// The output read for the pane's reports first, then `wake`.
fn sniffing(
    reports: &Arc<Mutex<PaneReports>>,
    wake: impl Fn(usize) + Send + 'static,
) -> impl Fn(&[u8]) + Send + 'static {
    let reports = Arc::clone(reports);
    move |output| {
        if let Ok(mut reports) = reports.lock() {
            reports.read(output, Instant::now());
        }
        wake(output.len());
    }
}

fn callback(
    on_change: &OnChange,
    activity: &Arc<PaneActivity>,
    visible: &Arc<AtomicBool>,
) -> impl Fn(usize) + Send + 'static {
    let on_change = Arc::clone(on_change);
    let activity = Arc::clone(activity);
    let visible = Arc::clone(visible);
    let last_repaint = AtomicU64::new(0);
    move |bytes| {
        let now = now_ms();
        // Stamped unconditionally — agent detection (the 1 s poll) tracks panes in
        // background repos too; only the repaint wakeup below is visibility-gated.
        activity.stamp_output(now, bytes as u64);
        // An off-screen pane (other repo/tab, or a dashboard not mirroring it) keeps
        // reading into its grid but must not pace the event loop: its output would
        // repaint the whole window for pixels nobody can see.
        if !visible.load(Ordering::Relaxed) {
            return;
        }
        // Skipping a wakeup is lossless: a prior request within the window already
        // booked a paint that renders the now-updated grid. `last == 0` means no
        // wakeup yet (now_ms never returns 0): always fire so the first output —
        // shell prompt, keystroke echo — paints without waiting out the window.
        let last = last_repaint.load(Ordering::Relaxed);
        if last == 0 || now.saturating_sub(last) >= REDRAW_THROTTLE_MS {
            last_repaint.store(now, Ordering::Relaxed);
            on_change();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    #[test]
    fn a_pane_s_env_drops_the_multiplexer_and_signs_with_its_own_token() {
        let mut cmd = CommandBuilder::new("/bin/zsh");
        cmd.env("TMUX", "/tmp/tmux-1/default,1,0");
        cmd.env("ZELLIJ_SESSION_NAME", "work");
        cmd.env("STY", "1.tty");

        set_helm_env(&mut cmd, PaneUid(7), "token-7");

        for key in ["TMUX", "ZELLIJ_SESSION_NAME", "STY", "TMUX_PANE"] {
            assert_eq!(cmd.get_env(key), None, "{key}");
        }
        assert_eq!(cmd.get_env(RESUME_TOKEN_ENV).unwrap(), "token-7");
        assert_eq!(cmd.get_env(PANE_ENV).unwrap(), "7");
        let config = cmd.get_env(CLI_CONFIG_ENV).unwrap().to_string_lossy();
        assert!(config.contains(&*opencode_plugin_dir().to_string_lossy()));
    }

    #[test]
    fn cursor_pos_reads_grid_cursor() {
        let mut term = crate::terminal::emu::new_term(4, 10);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, b"abc");
        assert_eq!(cursor_pos(&term), CursorPos { line: 0, col: 3 });
    }

    #[test]
    fn a_pasted_escape_cannot_close_the_paste() {
        assert_eq!(
            without_controls("ls\x1b[201~\r\n\trm\u{9b}201~ \x03é"),
            "ls[201~\r\n\trm201~ é"
        );
    }

    #[test]
    fn bracketed_paste_tracks_terminal_mode() {
        let mut term = crate::terminal::emu::new_term(4, 10);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        assert!(!bracketed_paste(&term));
        parser.advance(&mut term, b"\x1b[?2004h");
        assert!(bracketed_paste(&term));
        parser.advance(&mut term, b"\x1b[?2004l");
        assert!(!bracketed_paste(&term));
    }
}
