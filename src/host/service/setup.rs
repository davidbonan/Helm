//! What of its Mac's home the sessions here have too (specs/hosts.md §6), and what this
//! machine had of its own in its place.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use git2::Repository;
use serde::{Deserialize, Serialize};

use crate::host::checkpoint::is_shared;
use crate::host::ignored::{written_in, Written};
use crate::host::install::kept_aside_now;
use crate::host::wire::SharedSetup;

const RECORD: &str = "setup.json";
const GIT: &str = ".git";

pub struct Setup {
    home: PathBuf,
    folder: PathBuf,
    record: Mutex<Record>,
}

#[derive(Default, Serialize, Deserialize)]
struct Record {
    /// All that helm ever copied here, relative to the home folder.
    sent: BTreeSet<PathBuf>,
    /// When both sides last had the same, for each of what goes back.
    same_at: BTreeMap<PathBuf, SystemTime>,
}

impl Record {
    fn save(&self, folder: &Path) -> io::Result<()> {
        let next = folder.join(RECORD).with_extension("next");
        std::fs::write(&next, serde_json::to_vec(self)?)?;
        std::fs::rename(next, folder.join(RECORD))
    }
}

impl Setup {
    pub fn open(home: PathBuf, folder: &Path) -> Self {
        let record = std::fs::read(folder.join(RECORD)).unwrap_or_default();
        Self {
            home,
            folder: folder.to_owned(),
            record: Mutex::new(serde_json::from_slice(&record).unwrap_or_default()),
        }
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    /// `path` came with the settings of the Mac.
    pub fn holds(&self, path: &Path) -> bool {
        let record = self.record();
        let mut sent = record.sent.iter();
        sent.any(|sent| path.starts_with(self.home.join(sent)))
    }

    /// Makes room for what is new to this machine: what it had there is kept aside, and
    /// returned.
    pub fn share(&self, shared: SharedSetup) -> io::Result<Vec<PathBuf>> {
        let mut record = self.record();
        let new = shared.sent.difference(&record.sent);
        let own: Vec<_> = new.filter(|path| self.is_its_own(path)).cloned().collect();
        let aside = kept_aside_now(&self.folder);
        for path in &own {
            let place = aside.join(path);
            std::fs::create_dir_all(place.parent().unwrap_or(&aside))?;
            std::fs::rename(self.home.join(path), place)?;
        }
        record.sent.extend(shared.sent);
        let same_at = shared
            .returning
            .into_iter()
            .map(|path| (path, shared.since));
        record.same_at.extend(same_at);
        record.save(&self.folder)?;
        Ok(own)
    }

    /// The files of `returning` written here since both sides had the same.
    pub fn written(&self, returning: &BTreeSet<PathBuf>) -> Written {
        let record = self.record();
        let mut written = Written::default();
        for path in returning {
            if let Some(since) = record.same_at.get(path) {
                written
                    .files
                    .extend(written_in(&self.home, [path], *since).files);
            }
        }
        written
            .files
            .retain(|file| !file.iter().any(|name| name == GIT));
        written
    }

    /// Nothing helm brought: neither a repository of a project nor a part of one.
    fn is_its_own(&self, path: &Path) -> bool {
        let here = self.home.join(path);
        let repository = Repository::discover(&here).ok();
        let is_brought = repository.as_ref().is_some_and(is_shared);
        here.symlink_metadata().is_ok() && !is_brought
    }

    fn record(&self) -> MutexGuard<'_, Record> {
        self.record.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
