//! Claude typed by hand in a pane (conversation.md §3): with *Chat with Claude
//! typed in terminals* on, helm's hooks join the user settings of each Claude
//! config dir its sessions can run with.

use std::io;
use std::path::{Path, PathBuf};

use super::*;
use crate::claude_hooks;

impl HelmApp {
    /// Where helm's hooks go: `~/.claude`, the dirs aliases and agents set, those of
    /// the Claude sessions seen running, and those hooked before.
    pub(super) fn claude_config_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = match &self.home {
            Some(home) => {
                let commands = self.agent_commands();
                let commands: Vec<&str> = commands.iter().map(String::as_str).collect();
                self.shell_aliases.claude_config_dirs(&commands, home)
            }
            None => Vec::new(),
        };
        let mut seen: Vec<&PathBuf> = self.agent_readings.claude_configs.iter().collect();
        seen.sort();
        for dir in seen.into_iter().chain(&self.hooked_claude_configs) {
            if !dirs.contains(dir) {
                dirs.push(dir.clone());
            }
        }
        dirs
    }

    /// What the agents table types: where a `CLAUDE_CONFIG_DIR=…` can be set.
    fn agent_commands(&self) -> Vec<String> {
        self.agents
            .iter()
            .flat_map(|agent| [agent.command.clone(), agent.prompt_command.clone()])
            .collect()
    }

    /// With the toggle on, each existing dir not checked yet this run gets helm's
    /// hooks: on the agent poll, so an alias listed late or a Claude seen running
    /// is covered — its next session has the chat.
    pub(super) fn hook_claude_configs(&mut self, now: f64) {
        if !self.chat_with_typed_claude {
            return;
        }
        let fresh: Vec<PathBuf> = self
            .claude_config_dirs()
            .into_iter()
            .filter(|dir| dir.is_dir() && !self.claude_hooks_synced.contains(dir))
            .collect();
        if fresh.is_empty() {
            return;
        }
        self.claude_hooks_synced.extend(fresh.iter().cloned());
        let helm_exe = match std::env::current_exe() {
            Ok(helm_exe) => helm_exe,
            Err(err) => {
                self.toasts
                    .error(format!("Cannot find helm's own binary: {err}"), now);
                return;
            }
        };
        let hooked_before = self.hooked_claude_configs.len();
        for dir in fresh {
            match claude_hooks::add_to_config(&dir, &helm_exe) {
                Ok(_) if !self.hooked_claude_configs.contains(&dir) => {
                    self.hooked_claude_configs.push(dir);
                }
                Ok(_) => {}
                Err(err) => self
                    .toasts
                    .error(refused(&dir, "add helm's hooks to", &err), now),
            }
        }
        if self.hooked_claude_configs.len() != hooked_before {
            self.persist_hooked_claude_configs();
        }
    }

    /// The toggle flipped: persisted; on, the hooks go in at once; off, they come
    /// out of every dir they went into.
    pub(super) fn apply_chat_with_typed_claude(&mut self, now: f64) {
        let chat_with_typed_claude = self.chat_with_typed_claude;
        self.persist(move |prefs| Prefs {
            chat_with_typed_claude,
            ..prefs
        });
        self.claude_hooks_synced.clear();
        if chat_with_typed_claude {
            self.hook_claude_configs(now);
            return;
        }
        let helm_exe = std::env::current_exe().unwrap_or_default();
        for dir in self.claude_config_dirs() {
            if let Err(err) = claude_hooks::remove_from_config(&dir, &helm_exe) {
                let message = refused(&dir, "take helm's hooks out of", &err);
                self.toasts.error(message, now);
            }
        }
        self.hooked_claude_configs.clear();
        self.persist_hooked_claude_configs();
    }

    fn persist_hooked_claude_configs(&mut self) {
        let hooked_claude_configs = self.hooked_claude_configs.clone();
        self.persist(move |prefs| Prefs {
            hooked_claude_configs,
            ..prefs
        });
    }
}

fn refused(dir: &Path, change: &str, err: &io::Error) -> String {
    format!(
        "Cannot {change} {}/settings.json: {err}",
        super::command_palette::home_relative(dir)
    )
}
