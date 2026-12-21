//! How a Codex TUI was launched (specs/conversation-agents.md §4.5): some of its
//! options make it run its thread in its own process, off the daemon helm follows.

/// The options after which the TUI runs its thread itself.
const IN_PROCESS: [&str; 6] = [
    "-c",
    "--config",
    "-p",
    "--profile",
    "--no-daemon",
    "--strict-config",
];
/// What follows is the prompt, not options.
const END_OF_OPTIONS: &str = "--";

/// The TUI launched with `argv` runs its thread itself.
pub fn runs_thread_itself(argv: &[String]) -> bool {
    argv.iter()
        .take_while(|arg| *arg != END_OF_OPTIONS)
        .any(|arg| {
            let option = arg
                .split_once('=')
                .map_or(arg.as_str(), |(option, _)| option);
            IN_PROCESS.contains(&option)
        })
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
    }

    #[test]
    fn other_options_and_the_prompt_keep_the_thread_on_the_daemon() {
        assert!(!launched(&[]));
        assert!(!launched(&["-m", "gpt-6-luna", "-s", "workspace-write"]));
        assert!(!launched(&["resume", "01a2"]));
        assert!(!launched(&["fix the -c flag"]));
        assert!(!launched(&["--", "-c"]));
    }
}
