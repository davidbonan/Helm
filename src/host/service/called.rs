//! The files a tool's call names outside its worktree (specs/hosts.md §7): the ones this
//! machine lacks come from the Mac before the call, the ones it wrote go back after.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::setup::Setup;
use crate::host::given::{named_path, words};

/// Where a tool's input names a file or a folder.
const PATH_FIELDS: [&str; 3] = ["file_path", "path", "notebook_path"];
const COMMAND_FIELD: &str = "command";
const WRITING_TOOLS: [&str; 4] = ["Write", "Edit", "MultiEdit", "NotebookEdit"];

/// Relative to the home folder, all in it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Called {
    pub missing: Vec<PathBuf>,
    pub written: Vec<PathBuf>,
}

impl Called {
    /// By the hook `request` tells of, of a session that works in `cwd`.
    pub fn by(request: &Value, (cwd, setup): (&Path, &Setup)) -> Self {
        let input = &request["input"];
        let mut called = Self::default();
        match input["hook_event_name"].as_str() {
            Some("PreToolUse") => {
                called.missing = named(&input["tool_input"], setup.home());
                called.missing.retain(|path| !path.exists());
            }
            Some("PostToolUse") if is_writing(&input["tool_name"]) => {
                called.written = in_fields(&input["tool_input"], setup.home());
                // The settings have a way back of their own, and some stay as made for here.
                called
                    .written
                    .retain(|path| path.is_file() && !setup.holds(path));
            }
            _ => {}
        }
        for files in [&mut called.missing, &mut called.written] {
            if !files.is_empty() {
                let worktree = worktree_of(cwd);
                files.retain(|path| !path.starts_with(&worktree));
            }
            let in_home = files
                .iter()
                .filter_map(|path| path.strip_prefix(setup.home()).ok());
            *files = in_home.map(Path::to_owned).collect();
        }
        called
    }
}

fn is_writing(tool: &Value) -> bool {
    tool.as_str()
        .is_some_and(|tool| WRITING_TOOLS.contains(&tool))
}

fn named(tool_input: &Value, home: &Path) -> Vec<PathBuf> {
    let command = tool_input[COMMAND_FIELD].as_str().unwrap_or_default();
    let in_command = words(command).filter_map(|word| named_path(word, home));
    let mut named = in_fields(tool_input, home);
    named.extend(in_command.filter(|path| path.starts_with(home)));
    named
}

fn in_fields(tool_input: &Value, home: &Path) -> Vec<PathBuf> {
    let fields = PATH_FIELDS.iter();
    let named = fields.filter_map(|field| named_path(tool_input[field].as_str()?, home));
    named.filter(|path| path.starts_with(home)).collect()
}

/// Kept the same on both sides already.
fn worktree_of(cwd: &Path) -> PathBuf {
    let repository = git2::Repository::discover(cwd).ok();
    let worktree = repository.as_ref().and_then(git2::Repository::workdir);
    worktree.unwrap_or(cwd).to_owned()
}
