//! helm's own service on a host (specs/hosts.md §4), kept by launchd in the open session
//! of a Mac, by itself elsewhere.

use std::io;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::check;
use super::platform::Platform;
use super::service::ask_here;
use super::ssh::LinkError;
use super::wire::{Hello, Reply, Request, PROTOCOL};
use super::{copy, Host};
use crate::support_dir::{bundle_path_from, support_dir_name, support_file, write_changed};
use crate::terminal::pty::shell_single_quote;

const PROGRAM: &str = "helm";
/// Each helm sent has a folder of its own: macOS keeps the files of an app it has run
/// from being changed.
const BUILDS: &str = "builds";
/// The helms of the other platforms, in an app's resources, else beside its binary.
const OTHER_PLATFORMS: &str = "hosts";
const LOG: &str = "host.log";
const START_TIME: Duration = Duration::from_secs(20);
const RETRY: Duration = Duration::from_millis(300);

/// Where helm keeps itself on a host, a path both sides share.
pub fn folder() -> Option<PathBuf> {
    support_file("host")
}

/// The one of the helm running there as `helm_exe`, its link followed or not.
pub fn folder_of(helm_exe: &Path) -> Option<&Path> {
    let builds = helm_exe.ancestors().find(|folder| folder.ends_with(BUILDS));
    builds.unwrap_or(helm_exe).parent()
}

/// A link to the helm in use there.
pub fn executable(folder: &Path) -> PathBuf {
    folder.join(PROGRAM)
}

pub fn folders(folder: &Path) -> PathBuf {
    folder.join("folders")
}

/// What the host had in the place of this Mac's settings.
pub fn kept_aside(folder: &Path) -> PathBuf {
    folder.join("replaced")
}

/// The place in [`kept_aside`] of what is replaced now.
pub fn kept_aside_now(folder: &Path) -> PathBuf {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    kept_aside(folder).join(now.unwrap_or_default().as_secs().to_string())
}

/// Names the helm at `exe` alike on both sides: `rsync` keeps its date.
pub fn build_of(exe: &Path) -> io::Result<String> {
    let exe = std::fs::metadata(exe)?;
    Ok(format!("{}-{}", exe.len(), exe.mtime()))
}

/// The service of a host, running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub platform: Platform,
    pub sessions: Vec<String>,
}

/// Has the host run this helm's service. While it has sessions, the one that started them
/// stays, as long as both understand each other.
pub fn bring_up(host: &Host) -> Result<Running, LinkError> {
    match hello(host) {
        Ok(hello) => {
            let build = Build::on(hello.platform, &host.program)?;
            let is_current = hello.build == build.name;
            let is_understood = !hello.sessions.is_empty() && hello.protocol == PROTOCOL;
            if is_current || is_understood {
                return Ok(Running {
                    platform: hello.platform,
                    sessions: hello.sessions,
                });
            }
            if !hello.sessions.is_empty() {
                let why = "a session an older helm started still runs there: close it first";
                return Err(LinkError::Failed(why.to_owned()));
            }
        }
        Err(LinkError::Failed(_)) => {}
        Err(unreachable) => return Err(unreachable),
    }
    let platform = check::condition(host)?.fit(host)?;
    let build = Build::on(platform, &host.program)?;
    check::make_home(host)?;
    build.send(host)?;
    host.ssh.output(&build.install(host))?;
    Ok(Running {
        platform,
        sessions: Vec::new(),
    })
}

/// What a host is, once it can run sessions.
pub fn platform_of(host: &Host) -> Result<Platform, LinkError> {
    match hello(host) {
        Ok(hello) => Ok(hello.platform),
        Err(LinkError::Failed(_)) => check::condition(host)?.fit(host),
        Err(unreachable) => Err(unreachable),
    }
}

pub fn hello(host: &Host) -> Result<Hello, LinkError> {
    match host.service()?.ask(&Request::Hello)? {
        Reply::Hello(hello) => Ok(hello),
        reply => Err(reply.into()),
    }
}

/// A helm to run there.
struct Build {
    name: String,
    /// The whole app when it is one: macOS refuses its binary alone.
    source: PathBuf,
    /// Its binary, relative to the folder `source` is in.
    program: PathBuf,
}

impl Build {
    /// The one of the helm at `exe` that runs on `platform`.
    fn on(platform: Platform, exe: &Path) -> Result<Self, LinkError> {
        let exe = exe.canonicalize()?;
        if platform == Platform::OWN {
            let source = bundle_path_from(&exe).unwrap_or_else(|| exe.clone());
            return Ok(Self::of(&exe, source)?);
        }
        let resources = match bundle_path_from(&exe) {
            Some(app) => app.join("Contents/Resources"),
            None => exe.with_file_name(""),
        };
        let program = [OTHER_PLATFORMS, platform.name(), PROGRAM];
        let program = program
            .iter()
            .fold(resources, |folder, name| folder.join(name));
        Self::of(&program, program.clone()).map_err(|_| {
            let name = platform.name();
            LinkError::Failed(format!(
                "this helm comes without the one a {name} host runs"
            ))
        })
    }

    fn of(exe: &Path, source: PathBuf) -> io::Result<Self> {
        let program = source.parent().and_then(|root| exe.strip_prefix(root).ok());
        Ok(Self {
            name: build_of(exe)?,
            program: program.ok_or(io::ErrorKind::NotFound)?.to_owned(),
            source,
        })
    }

    fn folder(&self, host: &Host) -> PathBuf {
        host.folder.join(BUILDS).join(&self.name)
    }

    fn send(&self, host: &Host) -> Result<(), LinkError> {
        let there = self.folder(host);
        let make = format!("mkdir -p {}", quoted(&there));
        host.ssh.output(&make)?;
        let (Some(here), Some(name)) = (self.source.parent(), self.source.file_name()) else {
            return Err(io::Error::from(io::ErrorKind::NotFound).into());
        };
        copy::send_to(host, (here, &there), &[PathBuf::from(name)].into())
    }

    fn install(&self, host: &Host) -> String {
        let program = self.folder(host).join(&self.program);
        format!(
            "HOME={} exec {} host install",
            quoted(&host.home),
            quoted(&program)
        )
    }
}

fn quoted(path: &Path) -> String {
    shell_single_quote(&path.to_string_lossy())
}

/// `helm host install`, by the helm just sent to its own folder there: takes the place
/// of the one before, once no session runs.
pub fn install(helm_exe: &Path) -> io::Result<()> {
    let folder = folder_of(helm_exe).ok_or(io::ErrorKind::NotFound)?;
    if let Ok(Reply::Refused { why }) = ask_here(folder, &Request::Retire) {
        return Err(io::Error::other(why));
    }
    point(&executable(folder), helm_exe)?;
    if cfg!(target_os = "macos") {
        LaunchAgent::of(folder)?.start()?;
    } else {
        start_apart(folder)?;
    }
    let build = build_of(helm_exe)?;
    let deadline = Instant::now() + START_TIME;
    while Instant::now() < deadline {
        match ask_here(folder, &Request::Hello) {
            Ok(Reply::Hello(hello)) if hello.build == build => return Ok(()),
            _ => std::thread::sleep(RETRY),
        }
    }
    let log = std::fs::read_to_string(folder.join(LOG)).unwrap_or_default();
    let said = log.lines().last().unwrap_or("it says nothing").to_owned();
    Err(io::Error::other(format!(
        "helm's service does not start: {said}"
    )))
}

/// Outlives the connection that starts it.
fn start_apart(folder: &Path) -> io::Result<()> {
    let mut serve = Command::new(executable(folder));
    serve
        .args(["host", "serve"])
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(folder.join(LOG))?);
    unsafe {
        serve.pre_exec(|| match libc::setsid() {
            -1 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
    serve.spawn().map(drop)
}

fn point(link: &Path, target: &Path) -> io::Result<()> {
    let next = link.with_extension("next");
    let _ = std::fs::remove_file(&next);
    std::os::unix::fs::symlink(target, &next)?;
    std::fs::rename(next, link)
}

/// Leaves only the helm at `helm_exe`, now that it serves.
pub fn forget_other_builds(folder: &Path, helm_exe: &Path) {
    let Ok(helm_exe) = helm_exe.canonicalize() else {
        return;
    };
    let builds = std::fs::read_dir(folder.join(BUILDS));
    for build in builds.into_iter().flatten().flatten() {
        let is_own = build
            .path()
            .canonicalize()
            .is_ok_and(|build| helm_exe.starts_with(build));
        if !is_own {
            let _ = std::fs::remove_dir_all(build.path());
        }
    }
}

struct LaunchAgent {
    label: String,
    plist: PathBuf,
    domain: String,
}

impl LaunchAgent {
    fn of(folder: &Path) -> io::Result<Self> {
        let home = std::env::var_os("HOME").ok_or(io::ErrorKind::NotFound)?;
        let label = format!("io.github.davidbonan.{}.host", support_dir_name());
        let plist = Path::new(&home).join(format!("Library/LaunchAgents/{label}.plist"));
        write_changed(&plist, &plist_of(&label, folder, Path::new(&home)))?;
        Ok(Self {
            label,
            plist,
            domain: format!("gui/{}", unsafe { libc::getuid() }),
        })
    }

    fn start(&self) -> io::Result<()> {
        let service = format!("{}/{}", self.domain, self.label);
        let _ = launchctl(&["bootout", &service]);
        let plist = self.plist.to_string_lossy();
        let deadline = Instant::now() + START_TIME;
        // Refused while the one before is still on its way out.
        loop {
            match launchctl(&["bootstrap", &self.domain, &plist]) {
                Ok(()) => return Ok(()),
                Err(_) if Instant::now() < deadline => std::thread::sleep(RETRY),
                Err(why) => return Err(why),
            }
        }
    }
}

fn launchctl(args: &[&str]) -> io::Result<()> {
    let output = Command::new("launchctl")
        .args(args)
        .stdin(Stdio::null())
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(io::Error::other(said))
}

fn plist_of(label: &str, folder: &Path, home: &Path) -> String {
    let escaped = |path: &Path| {
        let path = path.to_string_lossy();
        path.replace('&', "&amp;").replace('<', "&lt;")
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{label}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{program}</string>
		<string>host</string>
		<string>serve</string>
	</array>
	<key>EnvironmentVariables</key>
	<dict>
		<key>HOME</key>
		<string>{home}</string>
	</dict>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<true/>
	<key>LimitLoadToSessionType</key>
	<string>Aqua</string>
	<key>ProcessType</key>
	<string>Interactive</string>
	<key>StandardErrorPath</key>
	<string>{log}</string>
</dict>
</plist>
"#,
        program = escaped(&executable(folder)),
        home = escaped(home),
        log = escaped(&folder.join(LOG)),
    )
}
