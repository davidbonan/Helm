//! The thread a Codex TUI reports to its terminal (specs/conversation-agents.md
//! §4.1): OSC 7577 sequences picked out of the pane's output, signed with the
//! pane's token, from a process of the pane's.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sha2::{Digest, Sha256};

use super::launch::runs_thread_itself;
use crate::remote::access::{constant_time_eq, Token};

const OPENING: &[u8] = b"\x1b]7577;";
const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
/// Codex never writes a longer report: a longer sequence is not one.
const MAX_REPORT: usize = 2048;
/// A `clear=1` the same TUI's next report follows within this (its permissions
/// changed, `/resume`) does not unbind the pane.
pub const UNBIND_DELAY: Duration = Duration::from_secs(1);
const RESUME: &str = "resume";

/// What a Codex TUI's title says while it asks the user something.
const ASKS: &str = "Action Required";

pub fn asks_the_user(title: &str) -> bool {
    title.contains(ASKS)
}

/// `title` without the `[ ! ] Action Required | ` it opens on meanwhile.
pub fn title_proper(title: &str) -> &str {
    match title.split_once(ASKS) {
        Some((_, proper)) => proper.trim_start_matches([' ', '|']),
        None => title,
    }
}

/// A thread a Codex TUI of the pane reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedThread {
    pub thread_id: String,
    /// The TUI that reported it.
    pub pid: i32,
    /// Run in the TUI's own process: no daemon to follow it on.
    pub in_process: bool,
    pub cwd: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Report {
    Thread(ReportedThread),
    Clear,
}

/// One pane's reports: its output read as it comes, the thread it shows kept.
pub struct PaneReports {
    token: Token,
    /// The process the pane runs: a report's `pid` must descend from it.
    shell: Option<i32>,
    opening: usize,
    body: Option<Vec<u8>>,
    after_esc: bool,
    thread: Option<ReportedThread>,
    cleared_at: Option<Instant>,
}

impl PaneReports {
    pub fn new(token: Token, shell: Option<i32>) -> Self {
        Self {
            token,
            shell,
            opening: 0,
            body: None,
            after_esc: false,
            thread: None,
            cleared_at: None,
        }
    }

    /// The pane's output: its reports, a sequence split across reads included.
    pub fn read(&mut self, output: &[u8], now: Instant) {
        for &byte in output {
            let Some(body) = self.next_body(byte) else {
                continue;
            };
            let Some(report) = self.verified(&body) else {
                continue;
            };
            match report {
                Report::Thread(thread) => {
                    self.thread = Some(thread);
                    self.cleared_at = None;
                }
                Report::Clear => {
                    self.cleared_at.get_or_insert(now);
                }
            }
        }
    }

    /// The thread the pane shows, once a `clear` has had [`UNBIND_DELAY`] to be
    /// followed by a report.
    pub fn thread(&self, now: Instant) -> Option<&ReportedThread> {
        let unbound = self
            .cleared_at
            .is_some_and(|cleared| now.duration_since(cleared) >= UNBIND_DELAY);
        self.thread.as_ref().filter(|_| !unbound)
    }

    /// The body of the sequence `byte` ends, if it ends one.
    fn next_body(&mut self, byte: u8) -> Option<Vec<u8>> {
        let Some(body) = self.body.as_mut() else {
            self.match_opening(byte);
            return None;
        };
        let after_esc = std::mem::replace(&mut self.after_esc, false);
        match byte {
            b'\\' if after_esc => self.body.take(),
            BEL => self.body.take(),
            ESC => {
                self.after_esc = true;
                None
            }
            _ if after_esc => {
                self.body = None;
                self.opening = 1;
                self.match_opening(byte);
                None
            }
            _ if body.len() == MAX_REPORT => {
                self.body = None;
                self.match_opening(byte);
                None
            }
            _ => {
                body.push(byte);
                None
            }
        }
    }

    fn match_opening(&mut self, byte: u8) {
        self.opening = match byte {
            _ if byte == OPENING[self.opening] => self.opening + 1,
            ESC => 1,
            _ => 0,
        };
        if self.opening == OPENING.len() {
            self.opening = 0;
            self.body = Some(Vec::new());
        }
    }

    /// The report `body` makes when signed with the pane's token by one of its
    /// processes.
    fn verified(&self, body: &[u8]) -> Option<Report> {
        let body = std::str::from_utf8(body).ok()?;
        let (signed, mac) = body.rsplit_once(":mac=")?;
        if !constant_time_eq(&signature(signed, &self.token), mac) {
            return None;
        }
        let pid = field(signed, "pid")?.parse().ok()?;
        let in_pane = self
            .shell
            .is_some_and(|shell| crate::agent_watch::probe::descends_from(pid, shell));
        in_pane.then(|| parse(signed, pid))?
    }
}

/// `pid=…:time=…:argv=<b64>,<b64>…[:cwd=<b64>]` or `pid=…:time=…:clear=1`.
fn parse(signed: &str, pid: i32) -> Option<Report> {
    if field(signed, "clear") == Some("1") {
        return Some(Report::Clear);
    }
    let argv: Vec<String> = field(signed, "argv")?
        .split(',')
        .map(decoded)
        .collect::<Option<_>>()?;
    let resumed = argv.iter().position(|arg| arg == RESUME)?;
    Some(Report::Thread(ReportedThread {
        thread_id: argv.get(resumed + 1)?.clone(),
        pid,
        in_process: runs_thread_itself(&argv),
        cwd: field(signed, "cwd").and_then(decoded).map(PathBuf::from),
    }))
}

/// `sha256(<signed> ":" <token>)`, hex.
fn signature(signed: &str, token: &Token) -> String {
    Sha256::new_with_prefix(signed)
        .chain_update(b":")
        .chain_update(token.as_str())
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn field<'a>(signed: &'a str, key: &str) -> Option<&'a str> {
    signed
        .split(':')
        .find_map(|pair| pair.split_once('=').filter(|(name, _)| *name == key))
        .map(|(_, value)| value)
}

fn decoded(encoded: &str) -> Option<String> {
    String::from_utf8(STANDARD.decode(encoded).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREAD: &str = "01a298c8-ee2e-7c31-9f55-2b6c0d1e4f70";

    fn me() -> i32 {
        std::process::id() as i32
    }

    fn reports() -> (PaneReports, Token) {
        let token = Token::mint();
        let reports = PaneReports::new(token.clone(), Some(me()));
        (reports, token)
    }

    fn sequence(token: &Token, pid: i32, rest: &str) -> Vec<u8> {
        let body = format!("pid={pid}:time=1797857331:{rest}");
        let mac = signature(&body, token);
        format!("\x1b]7577;{body}:mac={mac}\x1b\\").into_bytes()
    }

    fn argv(args: &[&str]) -> String {
        let encoded: Vec<String> = args.iter().map(|arg| STANDARD.encode(arg)).collect();
        format!("argv={}", encoded.join(","))
    }

    fn resumed(token: &Token, thread: &str) -> Vec<u8> {
        let cwd = STANDARD.encode("/repo");
        let rest = format!("{}:cwd={cwd}", argv(&["/opt/codex", "resume", thread]));
        sequence(token, me(), &rest)
    }

    fn cleared(token: &Token) -> Vec<u8> {
        sequence(token, me(), "clear=1")
    }

    #[test]
    fn a_signed_report_amid_other_output_binds_its_thread() {
        let (mut reports, token) = reports();
        let now = Instant::now();
        let output = [
            b"\x1b]0;codex\x07\x1b[1mhi".as_slice(),
            &resumed(&token, THREAD),
            b"\x1b]7501;state=idle\x1b\\",
        ]
        .concat();

        reports.read(&output, now);

        assert_eq!(
            reports.thread(now),
            Some(&ReportedThread {
                thread_id: THREAD.to_owned(),
                pid: me(),
                in_process: false,
                cwd: Some(PathBuf::from("/repo")),
            })
        );
    }

    #[test]
    fn a_report_split_across_reads_binds_once_whole() {
        let (mut reports, token) = reports();
        let now = Instant::now();
        let sequence = resumed(&token, THREAD);

        for piece in sequence.chunks(5) {
            reports.read(piece, now);
        }

        assert_eq!(reports.thread(now).unwrap().thread_id, THREAD);
    }

    #[test]
    fn a_report_signed_with_another_pane_s_token_is_ignored() {
        let (mut reports, _) = reports();
        let now = Instant::now();

        reports.read(&resumed(&Token::mint(), THREAD), now);

        assert_eq!(reports.thread(now), None);
    }

    #[test]
    fn a_report_from_a_process_outside_the_pane_is_ignored() {
        let (mut reports, token) = reports();
        let now = Instant::now();
        let rest = argv(&["/opt/codex", "resume", THREAD]);

        reports.read(&sequence(&token, 1, &rest), now);

        assert_eq!(reports.thread(now), None);
    }

    #[test]
    fn a_thread_run_without_the_daemon_says_so() {
        let (mut reports, token) = reports();
        let now = Instant::now();
        let rest = argv(&["/opt/codex", "resume", THREAD, "--no-daemon"]);

        reports.read(&sequence(&token, me(), &rest), now);

        assert!(reports.thread(now).unwrap().in_process);
    }

    #[test]
    fn a_clear_unbinds_once_no_report_followed_it_in_time() {
        let (mut reports, token) = reports();
        let start = Instant::now();
        reports.read(&resumed(&token, THREAD), start);

        reports.read(&cleared(&token), start);

        assert!(reports.thread(start).is_some(), "not yet");
        assert_eq!(reports.thread(start + UNBIND_DELAY), None);
    }

    #[test]
    fn a_report_after_a_clear_keeps_the_pane_bound() {
        let (mut reports, token) = reports();
        let start = Instant::now();
        reports.read(&resumed(&token, THREAD), start);

        reports.read(&cleared(&token), start);
        reports.read(&resumed(&token, "02b3"), start);

        assert_eq!(
            reports.thread(start + UNBIND_DELAY).unwrap().thread_id,
            "02b3"
        );
    }

    #[test]
    fn an_unterminated_sequence_gives_up_at_its_cap() {
        let (mut reports, token) = reports();
        let now = Instant::now();
        let runaway = [b"\x1b]7577;".as_slice(), &[b'x'; MAX_REPORT + 1]].concat();

        reports.read(&runaway, now);
        reports.read(&resumed(&token, THREAD), now);

        assert_eq!(reports.thread(now).unwrap().thread_id, THREAD);
    }
}
