//! Business E2E for agent detection (specs/agents.md): process probe on a real
//! PTY (layer A) and activity stamps of a real `Pane` (layer B). The agent is
//! simulated by a binary compiled on the fly under a watchlist name — copying
//! `/bin/cat` does not work (AMFI kills copies of arm64e platform binaries) and
//! a shebang script takes the comm of its interpreter.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use helm::agent_watch::probe;
use helm::agent_watch::watcher::{
    AgentAlert, AgentWatcher, AlertKind, PaneOrigin, PaneReading, Track, WatchedPane,
};
use helm::agent_watch::AgentBadge;
use helm::conversation::agent::Agent;
use helm::conversation::capabilities::Capabilities;
use helm::conversation::codex::client::CodexPane;
use helm::conversation::event::FeedEvent;
use helm::conversation::link::AgentLink;
use helm::conversation::message::Message;
use helm::conversation::store::{Asked, Conversations, Opened};
use helm::conversation::wait::Asker;
use helm::terminal::pane::Pane;
use portable_pty::CommandBuilder;

pub(crate) fn wait_until<F: FnMut() -> bool>(predicate: F) -> bool {
    wait_until_within(Duration::from_secs(5), predicate)
}

pub(crate) fn wait_until_within<F: FnMut() -> bool>(timeout: Duration, mut predicate: F) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if predicate() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    predicate()
}

pub(crate) fn teardown(mut pane: Pane) {
    pane.child().kill().unwrap();
    pane.child().wait().unwrap();
    pane.join();
}

fn fake_agent_named(dir: &Path, name: &str) -> PathBuf {
    compile_agent(
        dir,
        name,
        "#include <unistd.h>\nint main(void){pause();return 0;}\n",
    )
}

/// A binary named `name` compiled from the C `source`.
pub(crate) fn compile_agent(dir: &Path, name: &str, source: &str) -> PathBuf {
    let src = dir.join("agent.c");
    std::fs::write(&src, source).unwrap();
    let bin = dir.join(name);
    let status = std::process::Command::new("cc")
        .arg("-o")
        .arg(&bin)
        .arg(&src)
        .status()
        .expect("cc is present on any machine able to build the project");
    assert!(status.success(), "fake agent compilation failed");
    bin
}

fn fake_agent(dir: &Path) -> PathBuf {
    fake_agent_named(dir, "claude")
}

#[test]
fn a_fake_agent_is_detected_in_the_foreground_group() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = fake_agent(tmp.path());
    let pane = Pane::from_command(CommandBuilder::new(&bin), 24, 80, || {}).unwrap();

    let detected = wait_until(|| pane.foreground_pgid().is_some_and(probe::agent_in_group));

    teardown(pane);
    assert!(
        detected,
        "a foreground process named after a watchlist agent should be detected"
    );
}

#[test]
fn foreground_agent_returns_the_watchlist_name() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = fake_agent_named(tmp.path(), "codex");
    let pane = Pane::from_command(CommandBuilder::new(&bin), 24, 80, || {}).unwrap();

    let mut name = None;
    let found = wait_until(|| {
        name = pane.foreground_pgid().and_then(probe::foreground_agent);
        name.is_some()
    });

    teardown(pane);
    assert!(found, "the named agent should be classified");
    assert_eq!(
        name,
        Some("codex"),
        "the dashboard/notification needs the watchlist name, not just presence"
    );
}

#[test]
fn a_versioned_agent_behind_a_symlink_is_detected() {
    // Native Claude Code installer: `~/.local/bin/claude` is a symlink to
    // `versions/<x.y.z>` (file named after the version) ⇒ the kernel derives
    // p_comm from the resolved binary ("2.1.162", off the watchlist). The
    // invoked name only survives in argv[0].
    let tmp = tempfile::tempdir().unwrap();
    let versions = tmp.path().join("versions");
    std::fs::create_dir_all(&versions).unwrap();
    let real = fake_agent_named(&versions, "2.1.162");
    let bin_dir = tmp.path().join("bin");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let link = bin_dir.join("claude");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let pane = Pane::from_command(CommandBuilder::new(&link), 24, 80, || {}).unwrap();

    let detected = wait_until(|| pane.foreground_pgid().is_some_and(probe::agent_in_group));

    teardown(pane);
    assert!(
        detected,
        "a versioned binary invoked through a `claude` symlink should be detected"
    );
}

#[test]
fn a_plain_process_is_not_an_agent() {
    let pane = Pane::from_command(CommandBuilder::new("cat"), 24, 80, || {}).unwrap();

    let has_foreground = wait_until(|| pane.foreground_pgid().is_some());
    assert!(has_foreground, "the PTY should have a foreground group");
    let agent = probe::agent_in_group(pane.foreground_pgid().unwrap());

    teardown(pane);
    assert!(!agent, "`cat` is not on the watchlist");
}

#[test]
fn probe_reads_comm_and_argv_of_the_foreground_group() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = fake_agent(tmp.path());
    let mut cmd = CommandBuilder::new(&bin);
    cmd.arg("--marker");
    let pane = Pane::from_command(cmd, 24, 80, || {}).unwrap();

    let mut member = None;
    let found = wait_until(|| {
        let pgid = match pane.foreground_pgid() {
            Some(p) => p,
            None => return false,
        };
        member = probe::group_comms(pgid)
            .into_iter()
            .find(|(_, comm)| comm == "claude");
        member.is_some()
    });
    assert!(found, "the fake agent should appear in its group's comms");

    let (pid, _) = member.unwrap();
    let argv = probe::argv(pid);
    teardown(pane);

    assert!(
        argv.first().is_some_and(|a| a.ends_with("claude")),
        "argv[0] should be the fake agent path (got {argv:?})"
    );
    assert_eq!(
        argv.get(1).map(String::as_str),
        Some("--marker"),
        "arguments should be readable for our own children"
    );
}

#[test]
fn feed_stamps_input_and_its_echo_is_not_spontaneous_output() {
    let outputs = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&outputs);
    let pane = Pane::from_command(CommandBuilder::new("cat"), 24, 80, move || {
        counter.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    // on_change only fires for on-screen panes; the render path sets this in the app.
    pane.set_visible(true);
    assert_eq!(pane.activity().snapshot().last_input_ms, 0);

    pane.input(b"x").unwrap();
    let stamped = pane.activity().snapshot().last_input_ms;
    assert!(stamped > 0, "feed should stamp last_input");

    // The output callback fires right after `stamp_output` (pane::callback), so a
    // fired callback means `cat`'s echo has been classified. Inside the echo
    // window it must not count as spontaneous output.
    let processed = wait_until(|| outputs.load(Ordering::SeqCst) >= 1);
    let snapshot = pane.activity().snapshot();
    teardown(pane);
    assert!(
        processed,
        "cat should echo the keystroke back through the emulator"
    );
    assert_eq!(
        snapshot.last_spont_output_ms, 0,
        "the echo of a keystroke is not spontaneous output"
    );
}

#[test]
fn output_without_recent_input_is_stamped_as_spontaneous() {
    let mut cmd = CommandBuilder::new("/bin/sh");
    cmd.arg("-c");
    // The initial sleep ensures no echo window is in play, and that the
    // "nothing before" assertion is observable.
    cmd.arg("sleep 0.5; echo agent-output; sleep 30");
    let pane = Pane::from_command(cmd, 24, 80, || {}).unwrap();
    assert_eq!(pane.activity().snapshot().last_spont_output_ms, 0);

    let stamped = wait_until(|| pane.activity().snapshot().last_spont_output_ms > 0);

    teardown(pane);
    assert!(stamped, "output with no input around is spontaneous");
}

fn reading_of(watcher: &AgentWatcher, pane: &Pane) -> Option<PaneReading> {
    watcher.changed_since(0)?.panes.get(&pane.uid()).copied()
}

#[test]
fn the_watcher_reads_an_agent_without_any_ui_frame() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = fake_agent(tmp.path());
    let pane = Pane::from_command(CommandBuilder::new(&bin), 24, 80, || {}).unwrap();
    let watcher = AgentWatcher::spawn(|| {}, |_| {});
    watcher.track(Track::new(vec![WatchedPane::of(
        &pane,
        PaneOrigin::default(),
    )]));

    let read = wait_until(|| {
        reading_of(&watcher, &pane).is_some_and(|reading| {
            (reading.agent, reading.badge) == (Some("claude"), AgentBadge::Idle)
                && reading.agent_started.is_some()
        })
    });

    drop(watcher);
    teardown(pane);
    assert!(
        read,
        "the watcher thread alone should probe and tick the pane (specs/remote.md §4)"
    );
}

/// A Codex TUI whose report comes from a process of its own: the shell script
/// `argv[1]`, run by a child, while it waits.
const CODEX_REPORTING: &str = r#"#include <unistd.h>
int main(int argc, char **argv) {
  if (fork() == 0) {
    execl("/bin/sh", "sh", "-c", argv[1], (char *)0);
    _exit(1);
  }
  for (;;) pause();
}
"#;

#[test]
fn the_watcher_reads_the_thread_a_codex_pane_reports() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cmd = CommandBuilder::new(compile_agent(tmp.path(), "codex", CODEX_REPORTING));
    cmd.arg(crate::term_pane_e2e::REPORTING_SHELL);
    let pane = Pane::from_command(cmd, 24, 80, || {}).unwrap();
    let watcher = AgentWatcher::spawn(|| {}, |_| {});
    watcher.track(Track::new(vec![WatchedPane::of(
        &pane,
        PaneOrigin::default(),
    )]));
    let link = watcher.link();

    let bound = wait_until(|| {
        let panes = link.codex_panes();
        let codex = panes.get(&pane.uid().get());
        let reported = codex.and_then(|codex| codex.reported.as_ref());
        reported.map(|thread| thread.thread_id.as_str()) == Some("01a298c8")
    });

    drop(watcher);
    teardown(pane);
    assert!(bound, "a codex pane's reported thread is followed");
}

#[test]
fn a_menu_that_takes_codexs_cursor_waits_on_the_terminal_until_it_closes() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cmd = CommandBuilder::new(compile_agent(tmp.path(), "codex", CODEX_REPORTING));
    cmd.arg(r"printf '\033[?25l'; read key; printf '\033[?25h'; read key");
    let pane = Pane::from_command(cmd, 24, 80, || {}).unwrap();
    let watcher = AgentWatcher::spawn(|| {}, |_| {});
    watcher.track(Track::new(vec![WatchedPane::of(
        &pane,
        PaneOrigin::default(),
    )]));
    let link = watcher.link();

    let opened = wait_until(|| link.shows_dialog(pane.uid()));
    pane.input(b"\r").unwrap();
    let closed = wait_until(|| !link.shows_dialog(pane.uid()));

    drop(watcher);
    teardown(pane);
    assert!(
        opened,
        "a menu open in the TUI sends the chat to the terminal"
    );
    assert!(closed, "the chat is back once the menu is answered");
}

#[test]
fn the_watcher_reads_a_codex_launched_to_run_its_thread_itself() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cmd = CommandBuilder::new(compile_agent(tmp.path(), "codex", CODEX_REPORTING));
    cmd.args(["true", "-c", "model=gpt-6"]);
    let pane = Pane::from_command(cmd, 24, 80, || {}).unwrap();
    let watcher = AgentWatcher::spawn(|| {}, |_| {});
    watcher.track(Track::new(vec![WatchedPane::of(
        &pane,
        PaneOrigin::default(),
    )]));
    let link = watcher.link();

    let in_process = wait_until(|| {
        link.codex_panes()
            .get(&pane.uid().get())
            .is_some_and(CodexPane::runs_thread_itself)
    });

    drop(watcher);
    teardown(pane);
    assert!(in_process, "its launch options are read");
}

#[test]
fn an_untracked_pane_leaves_the_readings() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = fake_agent(tmp.path());
    let pane = Pane::from_command(CommandBuilder::new(&bin), 24, 80, || {}).unwrap();
    let watcher = AgentWatcher::spawn(|| {}, |_| {});
    watcher.track(Track::new(vec![WatchedPane::of(
        &pane,
        PaneOrigin::default(),
    )]));
    assert!(wait_until(|| reading_of(&watcher, &pane).is_some()));

    watcher.track(Track::new(Vec::new()));
    let gone = wait_until(|| reading_of(&watcher, &pane).is_none());

    drop(watcher);
    teardown(pane);
    assert!(
        gone,
        "a pane the UI dropped must not linger in the readings"
    );
}

/// Works ~3 s, then waits silently for the next prompt: one finished turn.
const ONE_TURN_AGENT: &str = "#include <stdio.h>\n#include <unistd.h>\n\
int main(void){sleep(1);for(int i=0;i<30;i++){\
printf(\"working %02d ............................................................\\n\",i);\
fflush(stdout);usleep(100000);}for(;;)pause();}\n";

/// Work, then the silence that arms the green, then a tick.
const TURN: Duration = Duration::from_secs(20);

fn one_turn_pane(dir: &Path) -> Pane {
    let bin = compile_agent(dir, "claude", ONE_TURN_AGENT);
    Pane::from_command(CommandBuilder::new(&bin), 24, 80, || {}).unwrap()
}

fn reporting_watcher() -> (AgentWatcher, Arc<Mutex<Vec<AgentAlert>>>) {
    let reported = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&reported);
    let watcher = AgentWatcher::spawn(
        || {},
        move |alert: &AgentAlert| sink.lock().unwrap().push(alert.clone()),
    );
    (watcher, reported)
}

fn is_done(watcher: &AgentWatcher, pane: &Pane) -> bool {
    reading_of(watcher, pane).is_some_and(|reading| reading.badge == AgentBadge::Done)
}

#[test]
fn the_watcher_reports_a_finished_turn_without_any_ui_frame() {
    let tmp = tempfile::tempdir().unwrap();
    let pane = one_turn_pane(tmp.path());
    let (watcher, reported) = reporting_watcher();
    let origin = PaneOrigin {
        repo: "helm".to_owned(),
        branch: Some("main".to_owned()),
    };
    watcher.track(Track {
        alerts: true,
        ..Track::new(vec![WatchedPane::of(&pane, origin.clone())])
    });

    let finished = wait_until_within(TURN, || !reported.lock().unwrap().is_empty());

    drop(watcher);
    teardown(pane);
    assert!(finished, "a backgrounded helm draws no frame to post it");
    assert_eq!(
        *reported.lock().unwrap(),
        vec![AgentAlert {
            kind: AlertKind::Finished,
            agent: "claude",
            origin
        }]
    );
}

/// Takes the answers and does nothing of them.
struct SilentLink;

impl AgentLink for SilentLink {
    fn answer(&self, _: serde_json::Value) -> bool {
        true
    }

    fn interrupt(&self, _: &str) {}

    fn send(&self, _: &str, _: Message) -> Option<Message> {
        None
    }
}

/// `pane`'s opencode, in a turn, its connection telling what it does.
fn told_running(pane: &Pane) -> Conversations {
    let conversations = Conversations::new(None, "/Users/me".into());
    conversations.open_session(
        pane.uid().get(),
        Opened {
            agent: Agent::Opencode,
            capabilities: Capabilities::OPENCODE,
            session_id: "ses_1".to_owned(),
            cwd: "/repo".into(),
            history: Some(Vec::new()),
            running: true,
            link: Arc::new(SilentLink),
        },
    );
    conversations
}

#[test]
fn a_silent_agent_s_request_then_its_turn_s_end_are_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = fake_agent_named(tmp.path(), "opencode");
    let pane = Pane::from_command(CommandBuilder::new(&bin), 24, 80, || {}).unwrap();
    let (watcher, reported) = reporting_watcher();
    let conversations = told_running(&pane);
    watcher.track(Track {
        alerts: true,
        conversations: Some(conversations.clone()),
        ..Track::new(vec![WatchedPane::of(&pane, PaneOrigin::default())])
    });
    let badge = || reading_of(&watcher, &pane).map(|reading| reading.badge);
    let working = wait_until(|| badge() == Some(AgentBadge::Working));

    conversations.ask(
        pane.uid().get(),
        "ses_1",
        Asked {
            tool_name: "Bash".to_owned(),
            tool_input: serde_json::json!({"command": "ls"}),
            asker: Asker::OpencodePermission {
                session: "ses_1".to_owned(),
                id: "per_1".to_owned(),
                action: "shell".to_owned(),
                save: Vec::new(),
            },
            tool_use_id: None,
        },
    );
    let waiting = wait_until(|| badge() == Some(AgentBadge::Waiting));
    conversations.close_wait(pane.uid().get(), |_| true);
    conversations.apply(pane.uid().get(), "ses_1", &FeedEvent::Stop);
    let done = wait_until(|| badge() == Some(AgentBadge::Done));

    drop(watcher);
    teardown(pane);
    assert!(working && waiting && done);
    let kinds: Vec<AlertKind> = reported.lock().unwrap().iter().map(|a| a.kind).collect();
    assert_eq!(kinds, [AlertKind::NeedsYou, AlertKind::Finished]);
}

#[test]
fn a_focus_reported_while_helm_is_not_frontmost_does_not_acknowledge() {
    // The test process is never the active app: like a helm hidden before it drew
    // the frame that would have cleared the focus it last reported.
    let tmp = tempfile::tempdir().unwrap();
    let pane = one_turn_pane(tmp.path());
    let (watcher, _) = reporting_watcher();
    watcher.track(Track {
        focused: Some(pane.uid()),
        ..Track::new(vec![WatchedPane::of(&pane, PaneOrigin::default())])
    });

    let done = wait_until_within(TURN, || is_done(&watcher, &pane));

    drop(watcher);
    teardown(pane);
    assert!(done, "nobody saw the turn: its green must arm");
}

#[test]
fn a_finished_turn_is_not_reported_when_alerts_are_off() {
    let tmp = tempfile::tempdir().unwrap();
    let pane = one_turn_pane(tmp.path());
    let (watcher, reported) = reporting_watcher();
    watcher.track(Track::new(vec![WatchedPane::of(
        &pane,
        PaneOrigin::default(),
    )]));

    let done = wait_until_within(TURN, || is_done(&watcher, &pane));

    drop(watcher);
    teardown(pane);
    assert!(done);
    assert!(reported.lock().unwrap().is_empty());
}
