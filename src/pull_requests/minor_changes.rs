//! The minor changes of a pull request (pull-requests.md §11): the files and the
//! hunks an agent judges to need no review, which **Hide minor changes** puts away.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::agents::{MinorChangesRequest, NO_MINOR_CHANGE};
use crate::ai::{headless_reply, truncate_diff, HeadlessCall};
use crate::git::diff::FilePatch;

/// Where a pull request stands with its minor changes, judged over all its commits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum MinorChanges {
    #[default]
    Unsorted,
    Sorting,
    Sorted {
        judged: JudgedMinor,
        hidden: bool,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JudgedMinor {
    /// Files with nothing else to review.
    pub files: HashSet<String>,
    /// Hunks of the other files, by index in their diff.
    pub hunks: HashMap<String, BTreeSet<usize>>,
}

impl JudgedMinor {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.hunks.is_empty()
    }
}

impl MinorChanges {
    pub fn is_hiding(&self) -> bool {
        matches!(self, Self::Sorted { hidden: true, .. })
    }

    pub fn has_file(&self, path: &str) -> bool {
        self.judged()
            .is_some_and(|judged| judged.files.contains(path))
    }

    pub fn hunks_of(&self, path: &str) -> Option<&BTreeSet<usize>> {
        self.judged()?.hunks.get(path)
    }

    fn judged(&self) -> Option<&JudgedMinor> {
        match self {
            Self::Sorted { judged, .. } => Some(judged),
            Self::Unsorted | Self::Sorting => None,
        }
    }
}

/// The range to judge and the agent that does.
#[derive(Debug, Clone)]
pub struct MinorChangesJob {
    pub root: PathBuf,
    pub base: git2::Oid,
    pub head: git2::Oid,
    pub request: MinorChangesRequest,
}

/// The prompt travels in the environment and again as an argument, and macOS bounds
/// both together at 1 MB.
const MAX_PATCHES_BYTES: usize = 200_000;

pub fn find_minor_changes(shell: &Path, job: &MinorChangesJob) -> Result<JudgedMinor, String> {
    let patches = git2::Repository::open(&job.root)
        .and_then(|repo| crate::git::diff::pr_patches(&repo, job.base, job.head))
        .map_err(|err| err.message().to_owned())?;
    let briefing = Briefing::of(&patches, MAX_PATCHES_BYTES);
    let call = HeadlessCall {
        command: &job.request.command,
        prompt: job.request.prompt_for(&briefing.text),
    };
    let reply = headless_reply(shell, &job.root, call)?;
    briefing
        .judged_by(&reply)
        .ok_or_else(|| "the reply names none of the changes".to_owned())
}

/// What the agent reads, and what each label it may answer with stands for.
#[derive(Default)]
struct Briefing<'a> {
    text: String,
    /// Number of hunks of each file.
    files: HashMap<&'a str, usize>,
    hunks: HashMap<String, (&'a str, usize)>,
}

impl<'a> Briefing<'a> {
    fn of(patches: &'a [FilePatch], budget: usize) -> Self {
        let lengths = patches.iter().map(FilePatch::byte_len).collect();
        let longest = longest_fitting(lengths, budget);
        let mut briefing = Self::default();
        for patch in patches {
            briefing.add(patch, longest);
        }
        briefing
    }

    /// A hunk cut to fit gets no label: what was not read whole cannot be called minor.
    fn add(&mut self, patch: &'a FilePatch, longest: usize) {
        self.files.insert(&patch.path, patch.hunks.len());
        self.text
            .push_str(&format!("File: {}\n{}", patch.path, patch.header));
        let mut left = longest.saturating_sub(patch.header.len());
        for (index, hunk) in patch.hunks.iter().enumerate() {
            if hunk.len() > left {
                self.text.push_str(&truncate_diff(hunk, left));
                self.text.push('\n');
                return;
            }
            left -= hunk.len();
            let label = format!("{}#{}", patch.path, index + 1);
            self.text.push_str(&format!("Change: {label}\n{hunk}"));
            self.hunks.insert(label, (&patch.path, index));
        }
    }

    /// `None` when the reply is not an answer: no known label, no [`NO_MINOR_CHANGE`].
    fn judged_by(&self, reply: &str) -> Option<JudgedMinor> {
        let mut judged = JudgedMinor::default();
        let mut is_answer = false;
        for answer in reply.lines().map(without_markup) {
            if let Some((path, hunk)) = self.hunks.get(answer) {
                let hunks = judged.hunks.entry((*path).to_owned()).or_default();
                hunks.insert(*hunk);
            } else if self.files.contains_key(answer) {
                judged.files.insert(answer.to_owned());
            } else if answer != NO_MINOR_CHANGE {
                continue;
            }
            is_answer = true;
        }
        for (path, hunks) in &judged.hunks {
            if self.files.get(path.as_str()) == Some(&hunks.len()) {
                judged.files.insert(path.clone());
            }
        }
        let JudgedMinor { files, hunks } = &mut judged;
        hunks.retain(|path, _| !files.contains(path));
        is_answer.then_some(judged)
    }
}

/// The length to cut patches at for all of them to fit in `budget`: the small ones
/// stay whole, the largest share what is left.
fn longest_fitting(mut lengths: Vec<usize>, budget: usize) -> usize {
    lengths.sort_unstable();
    let mut left = budget;
    for (rank, length) in lengths.iter().enumerate() {
        let share = left / (lengths.len() - rank);
        if *length > share {
            return share;
        }
        left -= length;
    }
    budget
}

/// The label of an answer, without the bullet, the backticks or the `File:` /
/// `Change:` an agent copies along.
fn without_markup(line: &str) -> &str {
    let mut label = line.trim();
    for prefix in ["- ", "* ", "`", "File: ", "Change: "] {
        label = label.strip_prefix(prefix).unwrap_or(label);
    }
    label.trim_matches('`')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(path: &str, hunks: &[&str]) -> FilePatch {
        FilePatch {
            path: path.to_owned(),
            header: "+++\n".to_owned(),
            hunks: hunks.iter().map(|hunk| (*hunk).to_owned()).collect(),
        }
    }

    fn judged(reply: &str) -> Option<JudgedMinor> {
        let patches = [
            patch("src/types.ts", &["@@ 1\n", "@@ 2\n"]),
            patch("src/billing.ts", &["@@ 1\n", "@@ 2\n", "@@ 3\n"]),
        ];
        Briefing::of(&patches, 1_000).judged_by(reply)
    }

    fn minor(files: &[&str], hunks: &[(&str, &[usize])]) -> JudgedMinor {
        JudgedMinor {
            files: files.iter().map(|path| (*path).to_owned()).collect(),
            hunks: hunks
                .iter()
                .map(|(path, hunks)| ((*path).to_owned(), hunks.iter().copied().collect()))
                .collect(),
        }
    }

    #[test]
    fn a_reply_names_whole_files_and_hunks_of_the_others() {
        let reply = "Here they are:\n- `src/types.ts`\nChange: src/billing.ts#1\n\
                     src/billing.ts#3\nsrc/billing.ts#9\nsrc/unknown.ts\n";
        assert_eq!(
            judged(reply),
            Some(minor(&["src/types.ts"], &[("src/billing.ts", &[0, 2])]))
        );
    }

    #[test]
    fn a_file_with_only_minor_hunks_is_minor_as_a_whole() {
        assert_eq!(
            judged("src/types.ts#1\nsrc/types.ts#2"),
            Some(minor(&["src/types.ts"], &[]))
        );
    }

    #[test]
    fn no_minor_change_is_an_answer_but_a_refusal_is_not() {
        assert_eq!(judged("NONE\n"), Some(JudgedMinor::default()));
        assert_eq!(judged("I cannot help with that."), None);
        assert_eq!(judged(""), None);
    }

    #[test]
    fn a_hunk_the_agent_did_not_read_whole_cannot_be_minor() {
        let patches = [patch(
            "src/billing.ts",
            &["@@ short\n", "@@ far too long\n"],
        )];
        let briefing = Briefing::of(&patches, 20);
        assert!(briefing.text.contains("[diff truncated]"));
        assert_eq!(
            briefing.judged_by("src/billing.ts#1\nsrc/billing.ts#2"),
            Some(minor(&[], &[("src/billing.ts", &[0])]))
        );
    }

    #[test]
    fn only_the_largest_patches_are_cut_to_fit() {
        assert_eq!(longest_fitting(vec![10, 20], 100), 100);
        assert_eq!(longest_fitting(vec![500, 10, 500], 110), 50);
    }
}
