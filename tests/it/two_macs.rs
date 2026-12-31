//! This Mac and another one, both on this machine: two home folders, a fake `ssh`
//! that runs its command in the other home, and helm's service there.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, Once, OnceLock};
use std::time::Duration;

use helm::host::hosted::HostedPanes;
use helm::host::service::socket;
use helm::host::ssh::Ssh;
use helm::host::wire::{Opening, Reply, Request};
use helm::host::{Host, HOST_ENV};
use helm::ipc::Request as Told;
use helm::terminal::pane::Pane;
use helm::terminal::sizing::GridSize;
use portable_pty::CommandBuilder;
use serde_json::{json, Value};

use crate::agent_watch_e2e::{compile_agent, wait_until_within};

/// Paths of here become the host's in what the command is asked, not in what it
/// answers. A `cut` file ends every link and refuses new ones.
const SSH: &str = r#"#!/bin/sh
set -m
exec 3<&0
root=ROOT
there() { sed "s#$root/here#$root/there#g"; }
while [ "$1" = -o ]; do shift 2; done
shift
if [ -e "$root/cut" ]; then
  echo "ssh: connect to host m1 port 22: Operation timed out" >&2
  exit 255
fi
command=$(printf %s "$*" | there)
export HOME="$root/there"
export PATH="$root/system:$PATH"
unset HELM_PANE HELM_SOCKET CLAUDE_CONFIG_DIR
case $command in
  *"host connect'") {
      while IFS= read -r line; do
        printf '%s\n' "$line" | there
        case $line in *'"op":"attach"'*) exec cat ;; esac
      done
    } <&3 | sh -c "$command" 3<&- & ;;
  *) sh -c "$command" <&3 3<&- & ;;
esac
command=$!
while kill -0 $command 2>/dev/null; do
  if [ -e "$root/cut" ]; then
    kill -9 %1
    exit 255
  fi
  sleep 0.02
done
kill -9 %1 2>/dev/null
wait $command
"#;

/// The host's launchd, for the one agent helm gives it: started again whenever it
/// ends, until booted out.
const LAUNCHCTL: &str = r#"#!/bin/sh
set -m
loaded=ROOT/loaded
case $1 in
  print) [ ! -e ROOT/closed ] ;;
  bootout)
    [ -e $loaded ] || exit 3
    rm $loaded
    pkill -f "ROOT/there/.*host serve"
    ;;
  bootstrap)
    [ -e $loaded ] && { echo "Bootstrap failed: 5: Input/output error" >&2; exit 5; }
    touch $loaded
    program=$(plutil -extract ProgramArguments.0 raw "$3")
    home=$(plutil -extract EnvironmentVariables.HOME raw "$3")
    while [ -e $loaded ]; do
      HOME=$home SHELL=/bin/zsh "$program" host serve
      sleep 0.1
    done </dev/null >/dev/null 2>&1 &
    ;;
esac
"#;

/// `claude` under its own name, doing what `~/agent.sh` says; `claude auth` what
/// `~/auth.sh` does, the user signed in without one.
const AGENT: &str = r#"#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
int main(int argc, char **argv) {
  char script[1024];
  int is_auth = argc > 1 && !strcmp(argv[1], "auth");
  snprintf(script, sizeof script, "%s/%s.sh", getenv("HOME"), is_auth ? "auth" : "agent");
  if (is_auth && access(script, F_OK)) return 0;
  pid_t pid = fork();
  if (pid == 0) {
    argv[0] = script;
    char *shell[64] = {"/bin/sh"};
    for (int i = 0; i < argc && i < 62; i++) shell[i + 1] = argv[i];
    execv("/bin/sh", shell);
    _exit(126);
  }
  int status;
  waitpid(pid, &status, 0);
  return WIFEXITED(status) ? WEXITSTATUS(status) : 1;
}
"#;

/// macOS checks each program the first time it runs, for seconds when many do: one
/// serves every test, already run.
fn agent_program() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let kept = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hosted_agent");
        let source = |folder: &Path| fs::read_to_string(folder.join("agent.c")).ok();
        if source(&kept).as_deref() != Some(AGENT) {
            let built = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
            compile_agent(built.path(), "claude", AGENT);
            let mut claude = Command::new(built.path().join("claude"));
            let _ = claude.env("HOME", built.path()).output();
            let _ = fs::remove_dir_all(&kept);
            let _ = fs::rename(built.keep(), &kept);
        }
        kept.join("claude")
    })
}

/// The same, for this helm.
fn checked_helm() -> &'static str {
    static CHECKED: Once = Once::new();
    let helm = env!("CARGO_BIN_EXE_helm");
    CHECKED.call_once(|| {
        let _ = Command::new(helm).arg("--version").output();
    });
    helm
}

pub(crate) struct TwoMacs {
    dir: tempfile::TempDir,
    pub(crate) here: PathBuf,
    pub(crate) there: PathBuf,
    service: Option<Child>,
}

impl TwoMacs {
    pub(crate) fn new() -> Self {
        // Short: a socket's path holds 104 bytes at most.
        let dir = tempfile::Builder::new()
            .prefix("h")
            .tempdir_in("/private/tmp")
            .unwrap();
        let macs = Self {
            here: dir.path().join("here"),
            there: dir.path().join("there"),
            dir,
            service: None,
        };
        for home in [&macs.here, &macs.there] {
            fs::create_dir_all(home.join(".local/bin")).unwrap();
            fs::write(
                home.join(".zshrc"),
                "PATH=\"$HOME/.local/bin:$PATH\"\nPROMPT='$ '\n",
            )
            .unwrap();
        }
        macs.program_here("ssh", SSH);
        macs.program_there("launchctl", LAUNCHCTL);
        macs
    }

    /// Both, helm's service up on the other.
    pub(crate) fn served() -> Self {
        let mut macs = Self::new();
        macs.serve();
        macs
    }

    /// The other has nothing of its own yet.
    pub(crate) fn empty_there(&self) {
        fs::remove_file(self.there.join(".zshrc")).unwrap();
        fs::remove_dir_all(self.there.join(".local")).unwrap();
    }

    pub(crate) fn host(&self) -> Host {
        Host {
            name: "M1".to_owned(),
            ssh: Ssh::through(self.dir.path().join("bin/ssh"), "m1"),
            home: self.here.clone(),
            folder: self.folder(&self.here),
            program: checked_helm().into(),
        }
    }

    /// The other machine has `script` as one of its own programs.
    pub(crate) fn program_there(&self, name: &str, script: &str) {
        self.program(&format!("system/{name}"), script);
    }

    /// The same, for the panes attached on this Mac.
    pub(crate) fn program_here(&self, name: &str, script: &str) {
        self.program(&format!("bin/{name}"), script);
    }

    fn program(&self, path: &str, script: &str) {
        let program = self.dir.path().join(path);
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        let root = self.dir.path().to_string_lossy();
        fs::write(&program, script.replace("ROOT", &root)).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Nobody has a session open on the host's screen.
    pub(crate) fn close_session(&self) {
        fs::write(self.dir.path().join("closed"), "").unwrap();
    }

    pub(crate) fn folder(&self, home: &Path) -> PathBuf {
        home.join("Library/Application Support/helm-dev/host")
    }

    pub(crate) fn serve(&mut self) {
        let folder = self.folder(&self.there);
        fs::create_dir_all(&folder).unwrap();
        let helm = folder.join("helm");
        let _ = fs::remove_file(&helm);
        // A copy would be a program macOS has yet to check: seconds, at each test.
        fs::hard_link(checked_helm(), &helm).unwrap();
        let _ = fs::remove_file(socket(&folder));
        // As Debian's accounts have it.
        let service = Command::new("/bin/sh")
            .args(["-c", "umask 002; exec \"$0\" host serve"])
            .arg(&helm)
            .env("HOME", &self.there)
            .env("SHELL", "/bin/zsh")
            .env_remove("CLAUDE_CONFIG_DIR")
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        self.service = Some(service);
        assert!(wait_until_within(Duration::from_secs(20), || {
            UnixStream::connect(socket(&folder)).is_ok()
        }));
    }

    pub(crate) fn stop_service(&mut self) {
        if let Some(mut service) = self.service.take() {
            let _ = service.kill();
            let _ = service.wait();
        }
    }

    /// Every link ends, none can start.
    pub(crate) fn cut(&self) {
        fs::write(self.dir.path().join("cut"), "").unwrap();
    }

    pub(crate) fn mend(&self) {
        fs::remove_file(self.dir.path().join("cut")).unwrap();
    }

    /// `claude` does `script` in that home.
    pub(crate) fn agent(&self, home: &Path, script: &str) {
        fs::write(home.join("agent.sh"), script).unwrap();
        let claude = home.join(".local/bin/claude");
        if !claude.exists() {
            fs::hard_link(agent_program(), claude).unwrap();
        }
    }

    pub(crate) fn ask(&self, request: &Request) -> Reply {
        self.host().service().unwrap().ask(request).unwrap()
    }

    pub(crate) fn stop(&self, session: &str) {
        let session = session.to_owned();
        assert_eq!(self.ask(&Request::Stop { session }), Reply::Done);
    }

    /// Runs `claude <args>` in the home there.
    pub(crate) fn open(&self, session: &str, args: &[&str]) {
        self.open_in(&self.there, session, args);
    }

    pub(crate) fn open_in(&self, cwd: &Path, session: &str, args: &[&str]) {
        let argv = std::iter::once("claude").chain(args.iter().copied());
        let opening = Opening {
            session: session.to_owned(),
            cwd: cwd.to_owned(),
            argv: argv.map(str::to_owned).collect(),
            environment: Default::default(),
            size: GridSize { rows: 24, cols: 80 },
            departure: None,
        };
        assert_eq!(self.ask(&Request::Open(opening)), Reply::Done);
    }

    /// `claude <args>` run by this Mac in `cwd`, as a pane of helm does.
    pub(crate) fn run_here(&self, cwd: &Path, env: &[(&str, &str)], args: &[&str]) -> Pane {
        let mut claude = CommandBuilder::new(self.here.join(".local/bin/claude"));
        claude.args(args);
        claude.cwd(cwd);
        claude.env("HOME", &self.here);
        let path = self.here.join(".local/bin");
        claude.env("PATH", format!("{}:/usr/bin:/bin", path.display()));
        for (name, value) in env {
            claude.env(name, value);
        }
        Pane::from_command(claude, 24, 80, || {}).unwrap()
    }

    /// A pane of this Mac on the session, `helm` its app.
    pub(crate) fn attach(&self, session: &str, helm: &FakeHelm) -> Pane {
        let mut attach = CommandBuilder::new("/usr/bin/env");
        let host = serde_json::to_string(&self.host()).unwrap();
        attach.args([
            format!("HOME={}", self.here.display()),
            format!("PATH={}/bin:/usr/bin:/bin", self.dir.path().display()),
            format!("HELM_SOCKET={}", helm.socket.display()),
            format!("{HOST_ENV}={host}"),
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            // Of the files a program may have open, fewer than a long session has asks.
            "ulimit -n 64; exec \"$0\" \"$@\"".to_owned(),
            env!("CARGO_BIN_EXE_helm").to_owned(),
            "host".to_owned(),
            "attach".to_owned(),
            session.to_owned(),
        ]);
        attach.cwd(&self.here);
        Pane::from_command(attach, 24, 80, || {}).unwrap()
    }

    /// The app of this Mac, whose shells know it.
    pub(crate) fn helm(&self) -> FakeHelm {
        let socket = self.dir.path().join("helm.sock");
        let zshrc = self.here.join(".zshrc");
        let settings = fs::read_to_string(&zshrc).unwrap();
        let known = format!("{settings}export HELM_SOCKET={}\n", socket.display());
        fs::write(zshrc, known).unwrap();
        FakeHelm::listening(&socket)
    }
}

impl Drop for TwoMacs {
    fn drop(&mut self) {
        self.stop_service();
        let launchctl = self.dir.path().join("system/launchctl");
        let _ = Command::new(launchctl).arg("bootout").status();
    }
}

/// This Mac's app: takes every request, answering as told.
pub(crate) struct FakeHelm {
    socket: PathBuf,
    pub(crate) requests: Arc<Mutex<Vec<Value>>>,
    pub(crate) hosted: HostedPanes,
}

impl FakeHelm {
    /// Answers nothing any more.
    pub(crate) fn quit(self) {
        fs::remove_file(self.socket).unwrap();
    }

    fn listening(socket: &Path) -> Self {
        let _ = fs::remove_file(socket);
        let listener = UnixListener::bind(socket).unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let taken = Arc::clone(&requests);
        let hosted = HostedPanes::default();
        let hearing = hosted.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut line = String::new();
                let _ = BufReader::new(&stream).read_line(&mut line);
                let Ok(request) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if let Ok(Told::Hosted { pane, news }) = serde_json::from_value(request.clone()) {
                    hearing.hear(pane, news);
                }
                let _ = writeln!(&stream, "{}", answer_to(&request));
                taken.lock().unwrap().push(request);
            }
        });
        Self {
            socket: socket.to_owned(),
            requests,
            hosted,
        }
    }

    /// The hooks it was told, by name, in order.
    pub(crate) fn hooks(&self) -> Vec<String> {
        let requests = self.requests.lock().unwrap();
        let names = requests
            .iter()
            .map(|request| &request["input"]["hook_event_name"]);
        names.filter_map(Value::as_str).map(str::to_owned).collect()
    }
}

fn answer_to(request: &Value) -> Value {
    let allowed = json!({ "result": "decision", "output": { "allowed": "from this Mac" } });
    match request["input"]["hook_event_name"].as_str() {
        Some("PermissionRequest") => allowed,
        _ => json!({ "result": "accepted" }),
    }
}

/// Who may read, write and run `path`.
pub(crate) fn permissions(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// The text of the pane's screen, its history included.
pub(crate) fn shown(pane: &Pane) -> String {
    let term = pane.grid().lock();
    helm::terminal::emu::tail_text(&term, 200).join("\n")
}
