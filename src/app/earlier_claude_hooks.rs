//! Earlier builds' hooks in the user settings of Claude config dirs
//! (conversation.md §3), cleared once now that helm's plugin carries them.

use std::path::PathBuf;

use super::*;

impl HelmApp {
    /// Each dir that refuses is a toast; none is tried again.
    pub(super) fn clear_earlier_claude_hooks(&mut self, dirs: &[PathBuf]) {
        if dirs.is_empty() {
            return;
        }
        let helm_exe = std::env::current_exe().unwrap_or_default();
        for (dir, err) in crate::claude_hooks::clear_earlier_hooks(dirs, &helm_exe) {
            let message = format!(
                "Cannot take helm's earlier hooks out of {}/settings.json: {err}",
                super::command_palette::home_relative(&dir)
            );
            self.toasts.error(message, 0.0);
        }
    }
}
