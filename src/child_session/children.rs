//! The children helm reads the reports of, shared by the app, which opens and
//! closes their tabs, and the threads their parents wait on.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::ChildRef;

#[derive(Clone, Default)]
pub struct Children(Arc<Mutex<HashMap<u64, Child>>>);

struct Child {
    parent: u64,
    /// The prompts its parent gave it, the task first.
    prompts: usize,
}

impl Children {
    /// Pane `child` was opened on a task by pane `pane`.
    pub fn add(&self, ChildRef { pane, child }: ChildRef) {
        self.lock().insert(
            child,
            Child {
                parent: pane,
                prompts: 1,
            },
        );
    }

    /// The prompt that will make `prompts` was sent to pane `child`.
    pub fn expect_prompts(&self, child: u64, prompts: usize) {
        if let Some(child) = self.lock().get_mut(&child) {
            child.prompts = prompts;
        }
    }

    /// How many prompts the child is to answer; `None` for another pane's child, or
    /// one whose tab was closed.
    pub fn prompts_of(&self, ChildRef { pane, child }: ChildRef) -> Option<usize> {
        let children = self.lock();
        let child = children.get(&child)?;
        (child.parent == pane).then_some(child.prompts)
    }

    /// Forgets the children whose pane is not in `live`.
    pub fn retain(&self, live: &HashSet<u64>) {
        self.lock().retain(|child, _| live.contains(child));
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<u64, Child>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
