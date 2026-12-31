//! The command line that takes a Claude Code session up again where it stopped
//! (specs/hosts.md §9.2).

use std::path::Path;

use serde_json::Value;

const RESUME: &str = "--resume";
const SKIP_PERMISSIONS: &str = "--dangerously-skip-permissions";
const ALLOW_SKIPPING: &str = "--allow-dangerously-skip-permissions";
const PERMISSION_MODE: &str = "--permission-mode";
/// The one mode Claude Code does not bring back by itself.
const BYPASS: &str = "bypassPermissions";

/// What a flag of Claude Code takes after it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Takes {
    Nothing,
    One,
    /// One, or none.
    Perhaps,
    /// Every word up to the next flag.
    Many,
}

/// Those that say which session to open, or how a new one starts: the session is known, its
/// model comes back with it, its worktree is made.
const DROPPED: [(&str, Takes); 12] = [
    (RESUME, Takes::Perhaps),
    ("-r", Takes::Perhaps),
    ("--continue", Takes::Nothing),
    ("-c", Takes::Nothing),
    ("--session-id", Takes::One),
    ("--fork-session", Takes::Nothing),
    ("--from-pr", Takes::Perhaps),
    ("--teleport", Takes::Perhaps),
    ("--model", Takes::One),
    ("--worktree", Takes::Perhaps),
    ("-w", Takes::Perhaps),
    ("--tmux", Takes::Nothing),
];

const KEPT: [(&str, Takes); 24] = [
    ("--add-dir", Takes::Many),
    ("--allow-account-switch", Takes::Nothing),
    (ALLOW_SKIPPING, Takes::Nothing),
    ("--allowedTools", Takes::Many),
    ("--allowed-tools", Takes::Many),
    ("--ax-screen-reader", Takes::Nothing),
    ("--bare", Takes::Nothing),
    ("--betas", Takes::Many),
    ("--brief", Takes::Nothing),
    ("--chrome", Takes::Nothing),
    (SKIP_PERMISSIONS, Takes::Nothing),
    ("--debug", Takes::Perhaps),
    ("-d", Takes::Perhaps),
    ("--disable-slash-commands", Takes::Nothing),
    ("--disallowedTools", Takes::Many),
    ("--disallowed-tools", Takes::Many),
    ("--file", Takes::Many),
    ("--ide", Takes::Nothing),
    ("--mcp-config", Takes::Many),
    ("--no-chrome", Takes::Nothing),
    ("--safe-mode", Takes::Nothing),
    ("--strict-mcp-config", Takes::Nothing),
    ("--tools", Takes::Many),
    ("--verbose", Takes::Nothing),
];

/// `argv` with the session `session` to go on with, in the mode `mode` it is in: without
/// what chose the session it began with, nor its first prompt.
pub fn resumed(argv: &[String], (session, mode): (&str, Option<&str>)) -> Vec<String> {
    let mut words = argv.iter().map(String::as_str).peekable();
    let mut kept: Vec<&str> = words.next().into_iter().collect();
    // Once the user left the mode it began in, it is not to come back to it.
    let left_mode = mode.is_some_and(|mode| mode != BYPASS);
    while let Some(word) = words.next() {
        if word == "--" {
            break;
        }
        if !word.starts_with('-') {
            continue;
        }
        let name = word.split('=').next().unwrap_or(word);
        let has_value = name.len() < word.len();
        let is_dropped = |(dropped, _): &&(&str, Takes)| *dropped == name;
        let is_left_out =
            DROPPED.iter().any(|flag| is_dropped(&flag)) || (left_mode && name == PERMISSION_MODE);
        let takes = match DROPPED.iter().chain(&KEPT).find(is_dropped) {
            _ if has_value => Takes::Nothing,
            Some((_, takes)) => *takes,
            None => Takes::One,
        };
        if !is_left_out {
            let is_replaced = left_mode && name == SKIP_PERMISSIONS;
            kept.push(if is_replaced { ALLOW_SKIPPING } else { word });
        }
        let most = match takes {
            Takes::Nothing => 0,
            Takes::One | Takes::Perhaps => 1,
            Takes::Many => usize::MAX,
        };
        for _ in 0..most {
            let is_value = |next: &&str| takes == Takes::One || !next.starts_with('-');
            let Some(value) = words.next_if(is_value) else {
                break;
            };
            if !is_left_out {
                kept.push(value);
            }
        }
    }
    kept.extend([RESUME, session]);
    kept.into_iter().map(str::to_owned).collect()
}

/// The permission mode the session whose transcript is at `transcript` is in.
pub fn permission_mode(transcript: &Path) -> Option<String> {
    let lines = std::fs::read_to_string(transcript).ok()?;
    let mut modes = lines
        .lines()
        .rev()
        .filter(|line| line.contains("permission-mode"));
    modes.find_map(|line| {
        let line: Value = serde_json::from_str(line).ok()?;
        let mode = line.get("permissionMode")?.as_str()?;
        (line.get("type")? == "permission-mode").then(|| mode.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn again(line: &str, mode: Option<&str>) -> String {
        let argv: Vec<_> = line.split(' ').map(str::to_owned).collect();
        resumed(&argv, ("s1", mode)).join(" ")
    }

    #[test]
    fn a_session_goes_on_with_its_flags_without_its_first_prompt() {
        for (line, expected) in [
            ("claude", "claude --resume s1"),
            ("claude fix-it", "claude --resume s1"),
            ("claude --resume old go", "claude --resume s1"),
            ("claude -c --verbose go", "claude --verbose --resume s1"),
            ("claude --model opus go", "claude --resume s1"),
            ("claude --session-id=x -- go", "claude --resume s1"),
            ("claude -w feature --tmux", "claude --resume s1"),
            (
                "claude --add-dir /a /b --effort high go",
                "claude --add-dir /a /b --effort high --resume s1",
            ),
            (
                "claude --append-system-prompt --terse go",
                "claude --append-system-prompt --terse --resume s1",
            ),
        ] {
            assert_eq!(again(line, None), expected, "{line}");
        }
    }

    #[test]
    fn a_session_does_not_come_back_to_the_mode_the_user_left() {
        let skipping = "claude --dangerously-skip-permissions";
        assert_eq!(
            again(skipping, Some(BYPASS)),
            format!("{skipping} --resume s1")
        );
        assert_eq!(
            again(skipping, Some("plan")),
            "claude --allow-dangerously-skip-permissions --resume s1"
        );
        assert_eq!(
            again("claude --permission-mode plan", Some("acceptEdits")),
            "claude --resume s1"
        );
    }

    #[test]
    fn the_mode_of_a_session_is_the_last_its_transcript_tells() {
        let folder = tempfile::tempdir().unwrap();
        let transcript = folder.path().join("s1.jsonl");
        let lines = [
            r#"{"type":"permission-mode","permissionMode":"plan"}"#,
            r#"{"type":"permission-mode","permissionMode":"auto"}"#,
            r#"{"type":"user","message":"which permission-mode?"}"#,
        ];
        std::fs::write(&transcript, lines.join("\n")).unwrap();

        assert_eq!(permission_mode(&transcript).as_deref(), Some("auto"));
    }
}
