//! How a Codex TUI was launched (specs/conversation-agents.md §4.5): some of its
//! options make it run its thread in its own process, off the daemon helm follows
//! (Codex's `tui/src/daemon_startup.rs`).

/// The options after which the TUI runs its thread itself.
const IN_PROCESS: [&str; 5] = [
    "-p",
    "--profile",
    "--no-daemon",
    "--strict-config",
    "--dangerously-bypass-hook-trust",
];
const CONFIG: [&str; 2] = ["-c", "--config"];
/// The `-c` keys a TUI keeps on the daemon, set to a boolean; `features.<name>` too.
const DAEMON_KEYS: [&str; 2] = [
    "tui.fullscreen_transcript",
    "suppress_unstable_features_warning",
];
const FEATURE: &str = "features.";
/// What follows is the prompt, not options.
const END_OF_OPTIONS: &str = "--";

/// The TUI launched with `argv` runs its thread itself.
pub fn runs_thread_itself(argv: &[String]) -> bool {
    let mut options = argv.iter().take_while(|arg| *arg != END_OF_OPTIONS);
    while let Some(arg) = options.next() {
        let (option, inline) = match arg.split_once('=') {
            Some((option, value)) => (option, Some(value)),
            None => (arg.as_str(), None),
        };
        if IN_PROCESS.contains(&option) {
            return true;
        }
        if !CONFIG.contains(&option) {
            continue;
        }
        let Some(setting) = inline.or_else(|| options.next().map(String::as_str)) else {
            return true;
        };
        if !keeps_the_daemon(setting) {
            return true;
        }
    }
    false
}

/// `-c <setting>` that Codex lets on the shared daemon: a boolean feature or display flag.
fn keeps_the_daemon(setting: &str) -> bool {
    let Some((key, value)) = setting.split_once('=') else {
        return false;
    };
    let feature = key
        .strip_prefix(FEATURE)
        .is_some_and(|name| !name.is_empty() && !name.contains('.'));
    (feature || DAEMON_KEYS.contains(&key)) && matches!(value.trim(), "true" | "false")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launched(args: &[&str]) -> bool {
        let argv: Vec<String> = std::iter::once("codex")
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect();
        runs_thread_itself(&argv)
    }

    #[test]
    fn a_config_override_or_a_profile_runs_the_thread_in_the_tui() {
        assert!(launched(&["-c", "model=gpt-6"]));
        assert!(launched(&["--config=model=gpt-6"]));
        assert!(launched(&["-p", "work"]));
        assert!(launched(&["--no-daemon"]));
        assert!(launched(&["--dangerously-bypass-hook-trust"]));
    }

    #[test]
    fn other_options_and_the_prompt_keep_the_thread_on_the_daemon() {
        assert!(!launched(&[]));
        assert!(!launched(&["-m", "gpt-6-luna", "-s", "workspace-write"]));
        assert!(!launched(&["resume", "01a2"]));
        assert!(!launched(&["fix the -c flag"]));
        assert!(!launched(&["--", "-c"]));
    }

    #[test]
    fn a_boolean_feature_or_display_override_keeps_the_daemon() {
        assert!(!launched(&["-c", "features.web_search=true"]));
        assert!(!launched(&["--config=tui.fullscreen_transcript=false"]));
        assert!(launched(&["-c", "features.web_search=1"]));
        assert!(launched(&["-c", "features.a.b=true"]));
    }
}
