//! What the user has read, and by whom (specs/onboarding.md §4).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::agents::{reader_of, readers, table_changes, Reader, Shell, TableChanges};
use super::histories::{claude_config_dirs, sessions};
use super::projects::{found, picked, scratch_dirs, ticked_at_first, FoundProject};
use super::runner::Analysis;
use crate::agents::{Agent, ShellAliases};

/// What this Mac tells before any agent runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Discovery {
    pub projects: Vec<FoundProject>,
    pub readers: Vec<Reader>,
    pub table_changes: TableChanges,
}

/// Reads the histories, hundreds of files: off the UI thread.
pub fn discover(
    home: &Path,
    search_path: Option<OsString>,
    aliases: &ShellAliases,
    table: &[Agent],
) -> Discovery {
    let shell = Shell {
        home,
        search_path,
        aliases,
    };
    let config_dirs = claude_config_dirs(home, aliases);
    Discovery {
        projects: found(sessions(home, aliases), home, &scratch_dirs()),
        readers: readers(&shell, &config_dirs),
        table_changes: table_changes(table, &shell, &config_dirs),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub project: FoundProject,
    /// Open in helm already.
    pub is_known: bool,
    pub is_ticked: bool,
    /// Among the first shown: ticked at first, or added by hand.
    pub is_shown_first: bool,
    /// Index in [`Choice::readers`].
    pub reader: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choice {
    pub readers: Vec<Reader>,
    /// The new projects, then the known ones; in each, the last used first.
    pub candidates: Vec<Candidate>,
    /// The one reader of every project; `None` leaves each its last.
    pub reader_of_all: Option<usize>,
    /// A project has another reader than [`Self::reader_of_all`] gives it.
    pub is_mixed: bool,
    /// The other new projects show too.
    pub shows_all: bool,
}

impl Choice {
    pub fn new(discovery: &Discovery, known_roots: &[PathBuf], now: SystemTime) -> Self {
        let (known, new): (Vec<_>, Vec<_>) = discovery
            .projects
            .iter()
            .cloned()
            .partition(|project| known_roots.contains(&project.root));
        let ticked = ticked_at_first(&new, now);
        let candidate = |project: FoundProject, is_known: bool| Candidate {
            is_known,
            is_ticked: ticked.contains(&project.root),
            is_shown_first: ticked.contains(&project.root),
            reader: reader_of(&project.accounts, &discovery.projects, &discovery.readers),
            project,
        };
        Self {
            candidates: new
                .into_iter()
                .map(|project| candidate(project, false))
                .chain(known.into_iter().map(|project| candidate(project, true)))
                .collect(),
            readers: discovery.readers.clone(),
            // Nothing recent to show first: the list would look empty.
            shows_all: ticked.is_empty(),
            reader_of_all: None,
            is_mixed: false,
        }
    }

    pub fn ticked(&self) -> impl Iterator<Item = (&FoundProject, &Reader)> {
        self.candidates
            .iter()
            .filter(|candidate| candidate.is_ticked)
            .filter_map(|it| Some((&it.project, self.readers.get(it.reader)?)))
    }

    pub fn read_all_with(&mut self, reader: Option<usize>) {
        self.reader_of_all = reader;
        self.is_mixed = false;
        let common = self.common_readers();
        for (candidate, reader) in self.candidates.iter_mut().zip(common) {
            candidate.reader = reader;
        }
    }

    /// Has one project read by another agent than the others.
    pub fn read_with(&mut self, root: &Path, reader: usize) {
        for candidate in &mut self.candidates {
            if candidate.project.root == root {
                candidate.reader = reader;
            }
        }
        let common = self.common_readers();
        self.is_mixed = self.candidates.iter().map(|it| it.reader).ne(common);
    }

    /// The reader [`Self::reader_of_all`] gives each candidate.
    fn common_readers(&self) -> Vec<usize> {
        let projects = self.projects();
        projects
            .iter()
            .map(|project| {
                self.reader_of_all
                    .unwrap_or_else(|| reader_of(&project.accounts, &projects, &self.readers))
            })
            .collect()
    }

    fn projects(&self) -> Vec<FoundProject> {
        self.candidates
            .iter()
            .map(|it| it.project.clone())
            .collect()
    }

    pub fn is_known(&self, root: &Path) -> bool {
        self.candidates
            .iter()
            .any(|it| it.is_known && it.project.root == root)
    }

    /// Projects ticked that `analyses` do not cover yet.
    pub fn left_to_read(&self, analyses: &[Analysis]) -> usize {
        self.ticked()
            .filter(|(project, reader)| !analyses.iter().any(|it| it.covers(&project.root, reader)))
            .count()
    }

    /// Ticks the project of `folder`, listed first when no agent worked there yet. `false`
    /// when the folder cannot be opened.
    pub fn add_folder(&mut self, folder: &Path) -> bool {
        let Some(project) = picked(folder) else {
            return false;
        };
        if let Some(listed) = self
            .candidates
            .iter_mut()
            .find(|it| it.project.root == project.root)
        {
            listed.is_ticked = true;
            listed.is_shown_first = true;
            return true;
        }
        let reader = self
            .reader_of_all
            .unwrap_or_else(|| reader_of(&[], &self.projects(), &self.readers));
        self.candidates.insert(
            0,
            Candidate {
                project,
                is_known: false,
                is_ticked: true,
                is_shown_first: true,
                reader,
            },
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::histories::Account;
    use super::*;

    fn project(root: &str, account: Account) -> FoundProject {
        FoundProject {
            root: root.into(),
            is_repository: true,
            last_used: SystemTime::now(),
            sessions: 1,
            accounts: vec![account],
        }
    }

    fn reader(account: Account) -> Reader {
        Reader {
            name: account.preset().name().to_owned(),
            account,
            is_default_claude: false,
            program: "/bin/agent".into(),
        }
    }

    fn choice(known_roots: &[PathBuf]) -> Choice {
        let discovery = Discovery {
            projects: vec![
                project("/dev/known", Account::Opencode),
                project("/dev/api", Account::Codex),
                project("/dev/web", Account::Opencode),
            ],
            readers: vec![reader(Account::Codex), reader(Account::Opencode)],
            ..Discovery::default()
        };
        Choice::new(&discovery, known_roots, SystemTime::now())
    }

    fn ticked(choice: &Choice) -> Vec<(&str, &str)> {
        choice
            .ticked()
            .map(|(project, reader)| (project.root.to_str().unwrap(), reader.name.as_str()))
            .collect()
    }

    #[test]
    fn a_project_already_in_helm_comes_last_and_unticked() {
        let choice = choice(&["/dev/known".into()]);
        assert_eq!(
            ticked(&choice),
            [("/dev/api", "Codex"), ("/dev/web", "opencode")]
        );
        assert!(choice.candidates[2].is_known);
    }

    #[test]
    fn one_reader_takes_every_project_and_gives_them_back() {
        let mut choice = choice(&["/dev/known".into()]);
        choice.read_all_with(Some(1));
        assert_eq!(
            ticked(&choice),
            [("/dev/api", "opencode"), ("/dev/web", "opencode")]
        );
        choice.read_all_with(None);
        assert_eq!(
            ticked(&choice),
            [("/dev/api", "Codex"), ("/dev/web", "opencode")]
        );
    }

    #[test]
    fn a_folder_added_by_hand_is_ticked_once() {
        let folder = tempfile::tempdir().unwrap();
        let mut choice = choice(&[]);
        assert!(choice.add_folder(folder.path()));
        assert!(choice.add_folder(folder.path()));
        assert_eq!(choice.candidates.len(), 4);
        assert!(choice.candidates[0].is_ticked);
        assert_eq!(choice.candidates[0].reader, 1, "the agent last used here");
        assert!(!choice.add_folder(Path::new("/nonexistent")));
    }

    #[test]
    fn a_project_with_its_own_reader_makes_the_choice_mixed() {
        let mut choice = choice(&[]);
        choice.read_with(Path::new("/dev/api"), 1);
        assert!(choice.is_mixed);
        choice.read_with(Path::new("/dev/api"), 0);
        assert!(!choice.is_mixed);
    }
}
