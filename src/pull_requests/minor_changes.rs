//! The minor changes of a pull request (pull-requests.md §11): the files and the
//! hunks an agent judges to need no review, which **Hide minor changes** puts away.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::agents::{MinorChangesRequest, NO_MINOR_CHANGE};
use crate::ai::{headless_reply, HeadlessCall};
use crate::git::diff::FilePatch;
use crate::git::status::ChangeKind;
use crate::pull_requests::changed_path::{is_generated_path, is_test_path};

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
    /// Why part of the pull request was not judged, when it was not.
    pub shortfall: Option<String>,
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

/// Past this an agent skims: a large pull request is read in several briefings. The
/// prompt also travels twice, in the environment and as an argument, and macOS bounds
/// both together at 1 MB.
const MAX_BRIEFING_BYTES: usize = 90_000;
/// Bounds what one click may spend.
const MAX_BRIEFINGS: usize = 20;
const PARALLEL_BRIEFINGS: usize = 5;

/// What git alone tells is put away unread, tests are left to their own filter, and the
/// agent reads the rest.
pub fn find_minor_changes(shell: &Path, job: &MinorChangesJob) -> Result<JudgedMinor, String> {
    let patches = git2::Repository::open(&job.root)
        .and_then(|repo| crate::git::diff::pr_patches(&repo, job.base, job.head))
        .map_err(|err| err.message().to_owned())?;
    let (unread, others): (Vec<_>, Vec<_>) = patches.iter().partition(|patch| is_mechanical(patch));
    let to_read: Vec<_> = others
        .into_iter()
        .filter(|patch| !is_test_path(&patch.path))
        .collect();
    let mut briefings = Briefing::split(&to_read, MAX_BRIEFING_BYTES);
    let total = briefings.len();
    briefings.truncate(MAX_BRIEFINGS);

    let answers = in_parallel(&briefings, |briefing| {
        let call = HeadlessCall {
            command: &job.request.command,
            prompt: job.request.prompt_for(&briefing.text),
        };
        let reply = headless_reply(shell, &job.root, call)?;
        briefing
            .judged_by(&reply)
            .ok_or_else(|| "the reply names none of the changes".to_owned())
    });
    let answered = answers.iter().filter(|answer| answer.is_ok()).count();
    let reason = answers.iter().find_map(|answer| answer.as_ref().err());
    if let (0, Some(reason)) = (answered, reason) {
        return Err(reason.clone());
    }
    let shortfall = (answered < total).then(|| {
        let reason = reason.map_or("the pull request is too large", String::as_str);
        format!("{answered} of {total} parts read, the others stay shown: {reason}")
    });

    let mut judged = JudgedMinor {
        files: unread.iter().map(|patch| patch.path.clone()).collect(),
        shortfall,
        ..JudgedMinor::default()
    };
    for (path, hunk) in answers.into_iter().flatten().flatten() {
        judged
            .hunks
            .entry(path.to_owned())
            .or_default()
            .insert(hunk);
    }
    for patch in to_read {
        let minor = judged.hunks.get(&patch.path).map_or(0, BTreeSet::len);
        if minor > 0 && minor == patch.hunks.len() {
            judged.hunks.remove(&patch.path);
            judged.files.insert(patch.path.clone());
        }
    }
    Ok(judged)
}

/// Nothing to read in it: a deleted file, a move without an edit, a tool's output.
fn is_mechanical(patch: &FilePatch) -> bool {
    match patch.kind {
        ChangeKind::Deleted => true,
        ChangeKind::Renamed if patch.header.contains("similarity index 100%") => true,
        _ => is_generated_path(&patch.path),
    }
}

/// `run` over every item, [`PARALLEL_BRIEFINGS`] at a time, the results in item order.
fn in_parallel<T: Sync, R: Send>(items: &[T], run: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let work = || {
        std::iter::from_fn(|| {
            let index = next.fetch_add(1, Ordering::Relaxed);
            items.get(index).map(|item| (index, run(item)))
        })
        .collect::<Vec<_>>()
    };
    let mut results = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..PARALLEL_BRIEFINGS.min(items.len()))
            .map(|_| scope.spawn(work))
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect::<Vec<_>>()
    });
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// What the agent reads at once, and what each label it may answer with stands for.
#[derive(Default)]
struct Briefing<'a> {
    text: String,
    hunks: HashMap<String, (&'a str, usize)>,
}

impl<'a> Briefing<'a> {
    /// A file stays in one briefing when it fits. A hunk too long for any is left out:
    /// what was not read whole cannot be called minor.
    fn split(patches: &[&'a FilePatch], budget: usize) -> Vec<Self> {
        let mut briefings = vec![Self::default()];
        for patch in patches {
            let mut is_open = false;
            for (index, hunk) in patch.hunks.iter().enumerate() {
                if hunk.len() > budget {
                    continue;
                }
                let needed = if is_open {
                    hunk.len()
                } else {
                    patch.byte_len().min(budget)
                };
                let is_full = |briefing: &Self| briefing.text.len() + needed > budget;
                if briefings.last().is_none_or(is_full) {
                    briefings.push(Self::default());
                    is_open = false;
                }
                if let Some(briefing) = briefings.last_mut() {
                    if !is_open {
                        briefing.open(patch);
                        is_open = true;
                    }
                    briefing.add(patch, index, hunk);
                }
            }
        }
        briefings.retain(|briefing| !briefing.hunks.is_empty());
        briefings
    }

    fn open(&mut self, patch: &FilePatch) {
        self.text
            .push_str(&format!("File: {}\n{}", patch.path, patch.header));
    }

    fn add(&mut self, patch: &'a FilePatch, index: usize, hunk: &str) {
        let label = format!("{}#{}", patch.path, index + 1);
        self.text.push_str(&format!("Change: {label}\n{hunk}"));
        self.hunks.insert(label, (&patch.path, index));
    }

    /// The minor hunks, a file named as a whole standing for those this briefing holds.
    /// `None` when the reply is not an answer: no known label, no [`NO_MINOR_CHANGE`].
    fn judged_by(&self, reply: &str) -> Option<Vec<(&'a str, usize)>> {
        let mut minor = Vec::new();
        let mut is_answer = false;
        for answer in reply.lines().map(without_markup) {
            let known = minor.len();
            match self.hunks.get(answer) {
                Some(hunk) => minor.push(*hunk),
                None => minor.extend(self.hunks.values().filter(|(path, _)| *path == answer)),
            }
            is_answer |= minor.len() > known || answer == NO_MINOR_CHANGE;
        }
        is_answer.then_some(minor)
    }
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
            kind: ChangeKind::Modified,
            header: "+++\n".to_owned(),
            hunks: hunks.iter().map(|hunk| (*hunk).to_owned()).collect(),
        }
    }

    /// The labels of each briefing, sorted.
    fn labels(patches: &[FilePatch], budget: usize) -> Vec<Vec<String>> {
        Briefing::split(&patches.iter().collect::<Vec<_>>(), budget)
            .into_iter()
            .map(|briefing| {
                let mut labels: Vec<String> = briefing.hunks.into_keys().collect();
                labels.sort();
                labels
            })
            .collect()
    }

    fn judged(reply: &str) -> Option<Vec<(String, usize)>> {
        let patches = [
            patch("src/types.ts", &["@@ 1\n", "@@ 2\n"]),
            patch("src/billing.ts", &["@@ 1\n", "@@ 2\n", "@@ 3\n"]),
        ];
        let briefings = Briefing::split(&patches.iter().collect::<Vec<_>>(), 1_000);
        let mut minor: Vec<_> = briefings[0]
            .judged_by(reply)?
            .into_iter()
            .map(|(path, hunk)| (path.to_owned(), hunk))
            .collect();
        minor.sort();
        Some(minor)
    }

    #[test]
    fn a_reply_names_whole_files_and_hunks_of_the_others() {
        let reply = "Here they are:\n- `src/types.ts`\nChange: src/billing.ts#1\n\
                     src/billing.ts#3\nsrc/billing.ts#9\nsrc/unknown.ts\n";
        let minor = [
            ("src/billing.ts", 0),
            ("src/billing.ts", 2),
            ("src/types.ts", 0),
            ("src/types.ts", 1),
        ];
        assert_eq!(
            judged(reply),
            Some(minor.map(|(path, hunk)| (path.to_owned(), hunk)).to_vec())
        );
    }

    #[test]
    fn no_minor_change_is_an_answer_but_a_refusal_is_not() {
        assert_eq!(judged("NONE\n"), Some(Vec::new()));
        assert_eq!(judged("I cannot help with that."), None);
        assert_eq!(judged(""), None);
    }

    #[test]
    fn a_file_moves_whole_to_the_next_briefing_rather_than_being_cut() {
        let hunk = "x".repeat(60);
        let patches = [patch("a.ts", &[&hunk]), patch("b.ts", &[&hunk, &hunk])];
        assert_eq!(
            labels(&patches, 200),
            [vec!["a.ts#1"], vec!["b.ts#1", "b.ts#2"]]
        );
    }

    #[test]
    fn a_file_too_long_for_one_briefing_spans_several_without_its_oversize_hunk() {
        let (hunk, oversize) = ("x".repeat(60), "x".repeat(500));
        let patches = [patch("a.ts", &[&hunk, &oversize, &hunk])];
        assert_eq!(labels(&patches, 100), [["a.ts#1"], ["a.ts#3"]]);
    }
}
