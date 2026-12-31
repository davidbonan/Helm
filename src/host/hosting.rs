//! What this helm has a host run (specs/hosts.md §5.4, §9): its sessions, and the worktrees
//! they work in, each followed once however many of them share it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::exchange::{Exchange, ExchangeError, SetAside};
use super::following::{FollowNews, Followed, Following};
use super::ssh::LinkError;
use super::Host;
use crate::remote::access::Token;

type Telling = Arc<dyn Fn(&Path, FollowNews) + Send + Sync>;

/// Random bytes of a session's name: it is typed in the pane.
const SESSION_NAME_BYTES: usize = 4;

/// One per host, held for the time of a move: one at a time goes through.
pub struct Hosting {
    sessions: HashSet<String>,
    worktrees: HashMap<PathBuf, Followed>,
    /// The sessions that went on on this Mac without their host, and their worktree.
    behind: Vec<(String, PathBuf)>,
    telling: Telling,
}

impl Hosting {
    /// `tell` hears what becomes of each followed worktree.
    pub fn new(tell: impl Fn(&Path, FollowNews) + Send + Sync + 'static) -> Self {
        Self {
            sessions: HashSet::new(),
            worktrees: HashMap::new(),
            behind: Vec::new(),
            telling: Arc::new(tell),
        }
    }

    pub fn started(&mut self, session: String) {
        self.sessions.insert(session);
    }

    /// Those of `running` a helm of this Mac, `owner`, ended without stopping; another
    /// Mac's are its own to stop.
    pub fn left_over(&self, running: Vec<String>, owner: &str) -> Vec<String> {
        let is_left_over =
            |session: &String| session.starts_with(owner) && !self.sessions.contains(session);
        running.into_iter().filter(is_left_over).collect()
    }

    /// For a session of the Mac `owner`: it tells whose it is.
    pub fn session_name(owner: &str) -> String {
        format!("{owner}-{}", Token::random(SESSION_NAME_BYTES).as_str())
    }

    pub fn left_behind(&mut self, session: String, root: PathBuf) {
        self.behind.push((session, root));
    }

    /// Stops them, what each did there since kept apart, unless another session of their
    /// worktree has it followed.
    pub fn settle_behind(&mut self, host: &Host) -> Result<(), LinkError> {
        while let Some((session, root)) = self.behind.last().cloned() {
            host.stop(&session)?;
            if self.following(&root).is_none() {
                match Exchange::leave_behind(host, &root) {
                    Ok(None) => {}
                    Ok(Some(aside)) => self.tell(&root, FollowNews::LeftBehind(Ok(aside))),
                    Err(ExchangeError::Link(why @ LinkError::OutOfReach(_))) => return Err(why),
                    Err(why) => {
                        let why = Err(why.to_string());
                        self.tell(&root, FollowNews::LeftBehind(why));
                    }
                }
            }
            self.behind.pop();
        }
        Ok(())
    }

    /// The one of the worktree at `root` while a session works there; a worktree no
    /// longer followed is left once its last files are back.
    pub fn following(&mut self, root: &Path) -> Option<Following> {
        let following = self.worktrees.get(root)?.following();
        if following.is_none() {
            self.worktrees.remove(root)?.wait();
        }
        following
    }

    /// The roots of the worktrees a session works in.
    pub fn followed(&self) -> Vec<PathBuf> {
        let worktrees = self.worktrees.iter();
        let followed = worktrees.filter(|(_, followed)| followed.following().is_some());
        followed.map(|(root, _)| root.clone()).collect()
    }

    /// Follows the worktree `exchange` just brought there, `set_aside` told first.
    pub fn follow(
        &mut self,
        host: &Host,
        (exchange, set_aside): (Exchange, Vec<SetAside>),
    ) -> Following {
        let root = exchange.worktree().root().to_owned();
        if !exchange.replaced().is_empty() {
            self.tell(
                &root,
                FollowNews::SetupKeptAside(exchange.replaced().to_vec()),
            );
        }
        for left_out in set_aside {
            self.tell(&root, FollowNews::SetAside(left_out));
        }
        let tell = self.teller(&root);
        let (following, followed) = Following::start(host.clone(), exchange, tell);
        self.worktrees.insert(root, followed);
        following
    }

    /// Goes on with the worktree at `root`, that a session the last helm left works in.
    pub fn follow_again(&mut self, host: &Host, root: &Path) -> Result<Following, ExchangeError> {
        if let Some(following) = self.following(root) {
            return Ok(following);
        }
        let (exchange, set_aside) = Exchange::resume(host, root)?;
        for left_out in set_aside {
            self.tell(root, FollowNews::SetAside(left_out));
        }
        let (following, followed) = Following::resume(host.clone(), exchange, self.teller(root));
        self.worktrees.insert(root.to_owned(), followed);
        Ok(following)
    }

    fn teller(&self, root: &Path) -> impl Fn(FollowNews) + Send + 'static {
        let (tell, of) = (Arc::clone(&self.telling), root.to_owned());
        move |news| tell(&of, news)
    }

    pub fn tell(&self, root: &Path, news: FollowNews) {
        (self.telling)(root, news);
    }

    /// Everything the sessions wrote came back.
    pub fn is_over(&self) -> bool {
        self.worktrees.values().all(Followed::is_over)
    }
}
