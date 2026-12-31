//! `helm host serve` (specs/hosts.md §4): the agent sessions this machine runs for a Mac,
//! reached through a socket only its owner opens.

mod called;
mod project;
mod relay;
pub mod session;
mod setup;

use std::collections::{BTreeSet, HashMap};
use std::io::{self, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use self::session::Session;
use self::setup::Setup;
use super::branches;
use super::checkpoint::{CheckpointError, Worktree};
use super::following::session_files;
use super::ignored::written_since;
use super::install::{build_of, executable, folders, forget_other_builds};
use super::platform::Platform;
use super::setup::state::merge;
use super::wire::{
    read_line, write_line, Attaching, Frame, Hello, Opening, Reply, Request, Signal, PROTOCOL,
};
use crate::terminal::pane::PANE_ENV;

const SOCKET: &str = "host.sock";
const RELAYS: &str = "relay";
const PLUGIN: &str = "claude-plugin";
const AGENT_SOCKET: &str = "ssh-agent.sock";
const CLOSED_CHECK: Duration = Duration::from_secs(1);
/// A session no helm came back to for that long is stopped.
const FORGOTTEN: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const FORGOTTEN_CHECK: Duration = Duration::from_secs(60 * 60);
/// The pane is the Mac's to name.
const SOME_PANE: &str = "0";

pub fn socket(folder: &Path) -> PathBuf {
    folder.join(SOCKET)
}

/// The SSH agent of the Mac the sessions come from, as long as a link to it is up.
pub fn agent_socket(folder: &Path) -> PathBuf {
    folder.join(AGENT_SOCKET)
}

/// `helm host connect`: joins this process's stdio, `sshd`'s, to the service.
pub fn connect(folder: &Path) -> io::Result<()> {
    lend_agent(folder);
    let mut service = match UnixStream::connect(socket(folder)) {
        Ok(service) => service,
        Err(_) => return write_line(&mut io::stdout(), &Reply::Unserved),
    };
    let mut asked = service.try_clone()?;
    std::thread::spawn(move || {
        let _ = pump(&mut io::stdin(), &mut asked);
        let _ = asked.shutdown(Shutdown::Write);
    });
    pump(&mut service, &mut io::stdout())
}

/// Asks the service of this machine one thing.
pub fn ask_here(folder: &Path, request: &Request) -> io::Result<Reply> {
    let mut service = UnixStream::connect(socket(folder))?;
    write_line(&mut service, request)?;
    let reply = read_line(&mut BufReader::new(service))?;
    reply.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
}

fn pump(from: &mut impl Read, to: &mut impl Write) -> io::Result<()> {
    let mut chunk = vec![0; 64 * 1024];
    while let read @ 1.. = from.read(&mut chunk)? {
        to.write_all(&chunk[..read])?;
        to.flush()?;
    }
    Ok(())
}

/// Has the sessions use the SSH agent this connection forwards.
fn lend_agent(folder: &Path) {
    let Some(forwarded) = std::env::var_os("SSH_AUTH_SOCK") else {
        return;
    };
    let link = agent_socket(folder);
    let next = link.with_extension(std::process::id().to_string());
    let linked = std::os::unix::fs::symlink(forwarded, &next);
    if linked.and_then(|()| std::fs::rename(&next, &link)).is_err() {
        let _ = std::fs::remove_file(&next);
    }
}

struct Service {
    folder: PathBuf,
    build: String,
    setup: Arc<Setup>,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}

/// Serves until told to retire; `folder` holds the socket.
pub fn serve(folder: &Path, helm_exe: &Path) -> io::Result<()> {
    let home = std::env::var_os("HOME").ok_or(io::ErrorKind::NotFound)?;
    // macOS's own, not the machine's: what is written here comes back.
    unsafe { libc::umask(0o022) };
    crate::claude_plugin::install(&folder.join(PLUGIN), helm_exe)?;
    let relays = folder.join(RELAYS);
    let _ = std::fs::remove_dir_all(&relays);
    std::fs::create_dir_all(&relays)?;
    let listener = listen(&socket(folder))?;
    forget_other_builds(folder, helm_exe);
    hold_awake("-s", std::process::id());
    let service = Arc::new(Service {
        folder: folder.to_owned(),
        build: build_of(helm_exe)?,
        setup: Arc::new(Setup::open(home.into(), folder)),
        sessions: Mutex::default(),
    });
    let watched = Arc::clone(&service);
    std::thread::spawn(move || loop {
        std::thread::sleep(FORGOTTEN_CHECK);
        watched.stop_forgotten(FORGOTTEN);
    });
    for stream in listener.incoming().flatten() {
        let service = Arc::clone(&service);
        std::thread::spawn(move || service.converse(stream));
    }
    Ok(())
}

/// A socket file outlives the process that bound it.
fn listen(path: &Path) -> io::Result<UnixListener> {
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// A Mac, as long as `pid` lives: `-s` on mains power, `-i` on battery too.
fn hold_awake(manner: &str, pid: u32) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let caffeinate = Command::new("/usr/bin/caffeinate")
        .args([manner, "-w", &pid.to_string()])
        .spawn();
    if let Ok(mut caffeinate) = caffeinate {
        std::thread::spawn(move || caffeinate.wait());
    }
}

fn refusal(why: impl ToString) -> Reply {
    Reply::Refused {
        why: why.to_string(),
    }
}

impl Service {
    fn converse(&self, stream: UnixStream) -> io::Result<()> {
        let mut writer = stream.try_clone()?;
        let mut requests = BufReader::new(stream);
        while let Some(request) = read_line::<Request>(&mut requests)? {
            let reply = match request {
                Request::Attach(attaching) => return self.attach(&attaching, requests),
                Request::Hello => Reply::Hello(Hello {
                    protocol: PROTOCOL,
                    platform: Platform::OWN,
                    build: self.build.clone(),
                    sessions: self.running(),
                }),
                Request::Open(opening) => self.open(&opening),
                Request::Stop { session } => self.stop(&session),
                Request::Recall { session } => self.recall(&session),
                Request::Retire if self.running().is_empty() => {
                    write_line(&mut writer, &Reply::Done)?;
                    std::process::exit(0);
                }
                Request::Retire => Reply::Refused {
                    why: "a session still runs there".to_owned(),
                },
                Request::ShareSetup(more) => {
                    let kept_aside = self.setup.share(more);
                    kept_aside.map_or_else(refusal, |files| Reply::Files { files })
                }
                Request::SetupWritten { returning } => Reply::Written {
                    until: SystemTime::now(),
                    written: self.setup.written(&returning),
                },
                Request::MergeState { file, state } => {
                    merge(&file, state).map_or_else(refusal, |()| Reply::Done)
                }
                Request::SessionFiles { config, session } => Reply::Files {
                    files: session_files(&config, &session),
                },
                request => self.tend(request).unwrap_or_else(Reply::from),
            };
            write_line(&mut writer, &reply)?;
        }
        Ok(())
    }

    /// What is asked about a worktree.
    fn tend(&self, request: Request) -> Result<Reply, CheckpointError> {
        let folders = folders(&self.folder);
        match request {
            Request::Prepare(project) => {
                project::prepare(&project, &self.folder).map(Reply::Prepared)
            }
            Request::Adapt { repository } => project::adapt(&repository),
            Request::Take { worktree, shared } => {
                project::take(&worktree, shared.as_deref(), &folders)
            }
            Request::Land(landing) => project::land(&landing, &folders),
            Request::Branches { repository } => Ok(Reply::Branches {
                tips: branches::of(&repository)?.tips,
                busy: self.busy_branches(&repository),
            }),
            Request::Written { worktree, since } => {
                let until = SystemTime::now();
                let worktree = Worktree::open(&worktree, &folders)?;
                let written = since.map(|since| written_since(&worktree, since));
                Ok(Reply::Written {
                    written: written.transpose()?.unwrap_or_default(),
                    until,
                })
            }
            request => Err(CheckpointError::Failed(format!(
                "not about a worktree: {request:?}"
            ))),
        }
    }

    fn busy_branches(&self, repository: &Path) -> BTreeSet<String> {
        let sessions = self.sessions();
        let running = sessions.values().filter(|session| session.is_running());
        let branches = running.filter_map(|session| {
            let worktree = git2::Repository::discover(session.cwd()).ok()?;
            let is_of_it = worktree
                .commondir()
                .components()
                .eq(repository.components());
            branches::current(&worktree).filter(|_| is_of_it)
        });
        branches.collect()
    }

    fn running(&self) -> Vec<String> {
        let sessions = self.sessions();
        let running = sessions.iter().filter(|(_, session)| session.is_running());
        running.map(|(id, _)| id.clone()).collect()
    }

    fn open(&self, opening: &Opening) -> Reply {
        match self.start(opening) {
            Ok(session) => {
                self.sessions().insert(opening.session.clone(), session);
                Reply::Done
            }
            Err(err) => refusal(err),
        }
    }

    fn start(&self, opening: &Opening) -> anyhow::Result<Arc<Session>> {
        let relay = self.relay_of(&opening.session);
        let listener = listen(&relay)?;
        let plugins = crate::claude_plugin::plugin_dirs(None, &self.folder.join(PLUGIN));
        let env = [
            (PANE_ENV, PathBuf::from(SOME_PANE)),
            (crate::ipc::SOCKET_ENV, relay),
            (crate::claude_plugin::PLUGIN_DIRS_ENV, plugins.into()),
            ("SSH_AUTH_SOCK", agent_socket(&self.folder)),
            // The Mac says which version runs.
            ("DISABLE_AUTOUPDATER", PathBuf::from("1")),
        ];
        let session = Session::start(opening, &executable(&self.folder), &env)?;
        if let Some(pid) = session.process_id() {
            hold_awake("-i", pid);
        }
        relay::serve(listener, (Arc::clone(&session), Arc::clone(&self.setup)));
        Ok(session)
    }

    fn stop(&self, id: &str) -> Reply {
        match self.forget(id) {
            Some(session) => {
                session.stop();
                Reply::Done
            }
            None => Reply::Unknown,
        }
    }

    fn stop_forgotten(&self, since: Duration) {
        let sessions = self.sessions();
        let forgotten = sessions
            .iter()
            .filter(|(_, session)| session.unattended().is_some_and(|time| time >= since));
        let forgotten: Vec<_> = forgotten.map(|(id, _)| id.clone()).collect();
        drop(sessions);
        for id in forgotten {
            self.stop(&id);
        }
    }

    fn recall(&self, id: &str) -> Reply {
        let sessions = self.sessions();
        sessions
            .get(id)
            .map_or(Reply::Unknown, |session| Reply::Recalled {
                departure: session.departure().cloned().map(Box::new),
            })
    }

    fn forget(&self, id: &str) -> Option<Arc<Session>> {
        let _ = std::fs::remove_file(self.relay_of(id));
        self.sessions().remove(id)
    }

    fn relay_of(&self, id: &str) -> PathBuf {
        self.folder.join(RELAYS).join(format!("{id}.sock"))
    }

    /// The channel is the session's terminal until either end closes it.
    fn attach(&self, attaching: &Attaching, mut keys: BufReader<UnixStream>) -> io::Result<()> {
        let mut screen = keys.get_ref().try_clone()?;
        let found = self.sessions().get(&attaching.session).cloned();
        let Some(session) = found else {
            return write_line(&mut screen, &Reply::Unknown);
        };
        let _attendance = session.attend();
        let (attached, mut cursor) = session.attach(attaching.shown);
        let missed_some = attached.from > attaching.shown.unwrap_or(0);
        write_line(&mut screen, &Reply::Attached(attached))?;
        let is_open = AtomicBool::new(true);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while is_open.load(Ordering::Relaxed) {
                    for frame in session.next(&mut cursor, CLOSED_CHECK) {
                        let exited = matches!(frame, Frame::Signal(Signal::Exited { .. }));
                        if frame.write_to(&mut screen).is_err() {
                            return;
                        }
                        if exited {
                            self.forget(&attaching.session);
                            let _ = screen.shutdown(Shutdown::Both);
                            return;
                        }
                    }
                }
            });
            session.resize(attaching.size);
            if missed_some {
                session.repaint(attaching.size);
            }
            while let Ok(Some(frame)) = Frame::read_from(&mut keys) {
                match frame {
                    Frame::Bytes(typed) => session.type_in(&typed),
                    Frame::Signal(Signal::Resize { size }) => session.resize(size),
                    Frame::Signal(Signal::Answer(answer)) => session.answer(answer),
                    Frame::Signal(_) => {}
                }
            }
            is_open.store(false, Ordering::Relaxed);
        });
        Ok(())
    }

    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Arc<Session>>> {
        self.sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
