//! Business E2E for phone access (specs/remote.md): a real server on the loopback,
//! real panes, a real WebSocket client — and the one assertion only the system
//! can answer (the sleep assertion).

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use alacritty_terminal::grid::Dimensions;

use helm::agent_watch::watcher::{AgentWatcher, PaneOrigin, Track, WatchedPane};
use helm::agents::Agent;
use helm::remote::access::AccessAlert;
use helm::remote::awake::{KeepAwake, REASON};
use helm::remote::devices::PairedDevices;
use helm::remote::launch::{LaunchTarget, LaunchTargets, LaunchedPane, Launcher};
use helm::remote::registry::{ExposedPane, PhoneProject, Registry, VisibilityRequest};
use helm::remote::server::{PhoneServer, PhoneServices};
use helm::remote::tls::Certificates;
use helm::remote::uploads::UploadsFolder;
use helm::terminal::pane::Pane;
use helm::theme;
use portable_pty::CommandBuilder;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use serde_json::{json, Value};
use tungstenite::client::IntoClientRequest;
use tungstenite::{Message, WebSocket};

use crate::agent_watch_e2e::{compile_agent, teardown, wait_until, wait_until_within};

/// A full-screen agent (alt screen, like Claude Code) that echoes its input: what
/// the phone types shows up on its screen.
const ECHO_AGENT: &str = "#include <unistd.h>\nint main(void){char b[256];ssize_t n;\
write(1,\"\\033[?1049h\",8);while((n=read(0,b,sizeof b))>0)write(1,b,n);return 0;}\n";

/// An agent that works for ~3 s then falls silent: a finished turn, not yet seen.
const TURN_AGENT: &str = "#include <unistd.h>\nint main(void){static const char s[]=\
\"working on the answer...\\r\\n\";for(int i=0;i<30;i++){write(1,s,sizeof s-1);\
usleep(100000);}pause();return 0;}\n";

/// An agent that titles its terminal the way Claude Code does, then waits.
const TITLED_AGENT: &str = "#include <unistd.h>\nint main(void){static const char t[]=\
\"\\033]2;\\342\\234\\263 Fix login redirect\\007\";write(1,t,sizeof t-1);pause();return 0;}\n";

/// Every server holds the same sleep assertion: the `pmset` check must run alone.
static AWAKE: Mutex<()> = Mutex::new(());

fn awake_lock() -> MutexGuard<'static, ()> {
    AWAKE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) struct Fixture {
    _awake: MutexGuard<'static, ()>,
    pub(crate) agent: Pane,
    shell: Pane,
    pub(crate) registry: Registry,
    _watcher: AgentWatcher,
    devices: PairedDevices,
    alerts: Arc<Mutex<Vec<AccessAlert>>>,
    /// `None` only while restarting.
    server: Option<PhoneServer>,
    launches: crossbeam_channel::Receiver<LaunchedPane>,
    pub(crate) dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self::with_agent(ECHO_AGENT)
    }

    /// An agent compiled from `source` and a plain `cat`, both published, served on
    /// the loopback.
    fn with_agent(source: &str) -> Self {
        Self::with_agent_command(|dir| CommandBuilder::new(compile_agent(dir, "claude", source)))
    }

    /// The agent pane runs the command `agent` builds in the fixture's directory.
    pub(crate) fn with_agent_command(agent: impl FnOnce(&Path) -> CommandBuilder) -> Self {
        let awake = awake_lock();
        let dir = tempfile::tempdir().unwrap();
        let agent = Pane::from_command(agent(dir.path()), 24, 80, || {}).unwrap();
        let shell = Pane::from_command(CommandBuilder::new("cat"), 24, 80, || {}).unwrap();
        let watcher = AgentWatcher::spawn(|| {}, |_| {});
        watcher.track(Track::new(vec![
            WatchedPane::of(&agent, PaneOrigin::default()),
            WatchedPane::of(&shell, PaneOrigin::default()),
        ]));
        let worktree = dir.path().join("worktree");
        std::fs::create_dir(&worktree).unwrap();
        let registry = Registry::default();
        registry.publish(
            vec![
                exposed(&agent, "Tab 1", &worktree),
                exposed(&shell, "Tab 2", &worktree),
            ],
            Some(watcher.link()),
            theme::preset("helm", true),
        );
        let (launcher, launches) = Launcher::channel(|| {});
        let devices = PairedDevices::default();
        let alerts = Arc::new(Mutex::new(Vec::new()));
        let mut fixture = Self {
            _awake: awake,
            agent,
            shell,
            registry,
            _watcher: watcher,
            devices,
            alerts,
            server: None,
            launches,
            dir,
        };
        fixture.server = Some(fixture.start_server(launcher));
        fixture
    }

    fn origin(&self) -> String {
        self.server().origin().expect("a bound server")
    }

    /// The path and query of a freshly offered pairing code.
    fn pairing_path(&self) -> String {
        let url = self.server().offer_pairing().expect("a bound server");
        url[url.find("/pair").unwrap()..].to_owned()
    }

    /// The directory both panes are published with.
    pub(crate) fn worktree(&self) -> PathBuf {
        self.dir.path().join("worktree")
    }

    fn server(&self) -> &PhoneServer {
        self.server.as_ref().expect("a running server")
    }

    /// A server restarted on the same devices' book, as after a Stop or a relaunch.
    fn restart_server(&mut self) {
        self.server = None;
        let (launcher, _) = Launcher::channel(|| {});
        self.server = Some(self.start_server(launcher));
    }

    fn start_server(&self, launcher: Launcher) -> PhoneServer {
        PhoneServer::start_on_address(LOOPBACK, self.services(launcher)).unwrap()
    }

    /// The fixture's own registry, devices' book, alerts and uploads folder.
    fn services(&self, launcher: Launcher) -> PhoneServices {
        let alerts = Arc::clone(&self.alerts);
        PhoneServices {
            registry: self.registry.clone(),
            launcher,
            devices: self.devices.clone(),
            uploads: UploadsFolder::at(self.uploads()),
            certificates: Certificates::at(self.dir.path().join("certificates")),
            alert: Arc::new(move |alert| alerts.lock().unwrap().push(alert)),
        }
    }

    fn uploads(&self) -> PathBuf {
        self.dir.path().join("uploads")
    }

    /// A server restarted on a network the test moves: the address the returned
    /// value holds is what the server finds at its next look.
    fn restart_server_on_a_moving_lan(&mut self) -> Arc<Mutex<Option<Ipv4Addr>>> {
        self.server = None;
        let (launcher, _) = Launcher::channel(|| {});
        let services = self.services(launcher);
        let lan = Arc::new(Mutex::new(Some(LOOPBACK)));
        let found = Arc::clone(&lan);
        let locate = move |_| *found.lock().unwrap();
        self.server = Some(PhoneServer::start_following(LOOPBACK, locate, services).unwrap());
        lan
    }

    fn host(&self) -> String {
        self.origin().trim_start_matches("https://").to_owned()
    }

    fn get(&self, path_and_query: &str, cookie: Option<&str>) -> String {
        let cookie = cookie.map_or(String::new(), |c| format!("Cookie: {c}\r\n"));
        self.get_with(path_and_query, &cookie)
    }

    /// `headers`: whole lines, each ended by `\r\n`.
    pub(crate) fn get_with(&self, path_and_query: &str, headers: &str) -> String {
        let host = self.host();
        let mut stream = tls_connect(&host).unwrap();
        write!(
            stream,
            "GET {path_and_query} HTTP/1.1\r\nHost: {host}\r\n{headers}\r\n"
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    /// `head`: the request line and header lines, each ended by `\r\n`.
    fn request(&self, head: &str, body: &[u8]) -> String {
        let mut stream = tls_connect(&self.host()).unwrap();
        write!(stream, "{head}\r\n").unwrap();
        stream.write_all(body).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    /// The phone sending `shot 1.png` to `pane`; `headers`: whole lines.
    pub(crate) fn upload(&self, pane: &Pane, headers: &str, body: &[u8]) -> String {
        let head = format!(
            "POST /upload?pane={}&name=shot%201.png HTTP/1.1\r\nHost: {}\r\nContent-Length: {}\r\n{headers}",
            pane.uid().get(),
            self.host(),
            body.len()
        );
        self.request(&head, body)
    }

    /// The headers of the page itself: its cookie and its origin.
    pub(crate) fn page_headers(&self, cookie: &str) -> String {
        format!("Cookie: {cookie}\r\nOrigin: {}\r\n", self.origin())
    }

    /// Pairs and returns the `name=value` session cookie.
    pub(crate) fn pair(&self) -> String {
        let response = self.get(&self.pairing_path(), None);
        session_cookie_of(&response).expect("a pairing sets the session cookie")
    }

    pub(crate) fn connect(&self, cookie: &str) -> WebSocket<TlsStream> {
        let host = self.host();
        let stream = tls_connect(&host).unwrap();
        let mut request = format!("wss://{host}/ws").into_client_request().unwrap();
        request
            .headers_mut()
            .insert("Cookie", cookie.parse().unwrap());
        request
            .headers_mut()
            .insert("Origin", self.origin().parse().unwrap());
        let ws = tungstenite::client::client(request, stream).unwrap().0;
        // Polling timeout set after the handshake: a loaded CI runner answers the upgrade late.
        ws.get_ref()
            .sock
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        ws
    }

    pub(crate) fn close(self) {
        drop(self.server);
        teardown(self.agent);
        teardown(self.shell);
    }
}

const LOOPBACK: Ipv4Addr = Ipv4Addr::LOCALHOST;

/// The server closed `ws`, or its connection broke.
pub(crate) type TlsStream = StreamOwned<ClientConnection, TcpStream>;

/// The phone once its user accepted helm's certificate.
fn tls_connect(host: &str) -> std::io::Result<TlsStream> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptedCertificate))
        .with_no_client_auth();
    let name = LOOPBACK.to_string().try_into().unwrap();
    let connection = ClientConnection::new(Arc::new(config), name).unwrap();
    Ok(StreamOwned::new(connection, TcpStream::connect(host)?))
}

#[derive(Debug)]
struct AcceptedCertificate;

impl ServerCertVerifier for AcceptedCertificate {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ED25519,
        ]
    }
}

#[test]
fn a_plain_http_bookmark_is_sent_to_https_and_served_nothing() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();
    let mut stream = TcpStream::connect(fixture.host()).unwrap();
    write!(
        stream,
        "GET /files?pane=1 HTTP/1.1\r\nCookie: {cookie}\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let home = format!("Location: {}/\r\n", fixture.origin());

    fixture.close();
    assert!(response.starts_with("HTTP/1.1 308"), "{response}");
    assert!(response.contains(&home), "{response}");
}

fn is_closed(ws: &mut WebSocket<TlsStream>) -> bool {
    match ws.read() {
        Ok(message) => message.is_close(),
        Err(tungstenite::Error::Io(err)) => !matches!(
            err.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        ),
        Err(_) => true,
    }
}

/// The `name=value` of a response's session `Set-Cookie`.
fn session_cookie_of(response: &str) -> Option<String> {
    let set_cookie = response
        .lines()
        .find_map(|line| line.strip_prefix("Set-Cookie: "))?;
    Some(set_cookie.split(';').next()?.to_owned())
}

fn exposed(pane: &Pane, tab: &str, worktree: &Path) -> ExposedPane {
    ExposedPane {
        uid: pane.uid(),
        project: "api".to_owned(),
        branch: Some("main".to_owned()),
        tab: tab.to_owned(),
        line_stats: (0, 0),
        worktree: worktree.to_path_buf(),
        handle: pane.handle(),
    }
}

/// The next message of `kind` satisfying `accept`, within the helper's deadline.
pub(crate) fn wait_for(
    ws: &mut WebSocket<TlsStream>,
    kind: &str,
    accept: impl Fn(&Value) -> bool,
) -> Option<Value> {
    wait_for_within(ws, Duration::from_secs(5), kind, accept)
}

pub(crate) fn wait_for_within(
    ws: &mut WebSocket<TlsStream>,
    timeout: Duration,
    kind: &str,
    accept: impl Fn(&Value) -> bool,
) -> Option<Value> {
    let mut found = None;
    wait_until_within(timeout, || {
        if let Ok(Message::Text(text)) = ws.read() {
            let message: Value = serde_json::from_str(&text).unwrap();
            if message["type"] == kind && accept(&message) {
                found = Some(message);
            }
        }
        found.is_some()
    });
    found
}

pub(crate) type Accept<'a> = (&'a str, &'a dyn Fn(&Value) -> bool);

/// Reads until each `(kind, accept)` matched once, in whatever order the pushes land:
/// a sequence of `wait_for` drops the other kinds' messages it reads past.
pub(crate) fn wait_for_each<const N: usize>(
    ws: &mut WebSocket<TlsStream>,
    wanted: [Accept; N],
) -> [Option<Value>; N] {
    let mut found = [const { None }; N];
    wait_until_within(Duration::from_secs(5), || {
        if let Ok(Message::Text(text)) = ws.read() {
            let message: Value = serde_json::from_str(&text).unwrap();
            for (slot, (kind, accept)) in found.iter_mut().zip(&wanted) {
                if slot.is_none() && message["type"] == *kind && accept(&message) {
                    *slot = Some(message.clone());
                }
            }
        }
        found.iter().all(Option::is_some)
    });
    found
}

#[test]
fn pairing_spends_the_code_for_a_lasting_session_cookie() {
    let fixture = Fixture::new();
    let pairing = fixture.pairing_path();

    let response = fixture.get(&pairing, None);
    let replayed = fixture.get(&pairing, None);
    let alerts = fixture.alerts.lock().unwrap().clone();

    fixture.close();
    assert!(response.starts_with("HTTP/1.1 303"), "{response}");
    assert!(
        response.contains("Location: /\r\n"),
        "the code leaves the address bar"
    );
    assert!(response.contains("Set-Cookie: helm_session="));
    assert!(response.contains("HttpOnly; SameSite=Lax; Path=/; Max-Age="));
    assert!(
        replayed.starts_with("HTTP/1.1 401"),
        "the code is single use"
    );
    assert_eq!(
        alerts,
        vec![AccessAlert::Paired {
            device: "Browser".to_owned()
        }]
    );
}

#[test]
fn an_unpaired_phone_gets_the_not_paired_page() {
    let fixture = Fixture::new();
    fixture.server().offer_pairing();

    let page = fixture.get("/", None);
    let wrong_code = fixture.get("/pair?t=00", None);

    fixture.close();
    assert!(page.starts_with("HTTP/1.1 401"), "{page}");
    assert!(page.contains("This phone isn't paired"));
    assert!(wrong_code.starts_with("HTTP/1.1 401"));
}

#[test]
fn a_paired_phone_scanning_again_lands_on_its_agents_without_a_second_pairing() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();
    let pairing = fixture.pairing_path();

    let rescanned = fixture.get(&pairing, Some(&cookie));
    let other_phone = fixture.get(&pairing, None);
    let devices = fixture.devices.read(|book| book.devices.len());

    fixture.close();
    assert!(rescanned.starts_with("HTTP/1.1 303"), "{rescanned}");
    assert!(
        !rescanned.contains("Set-Cookie"),
        "the paired phone keeps its device"
    );
    assert!(
        other_phone.starts_with("HTTP/1.1 303"),
        "the code was not spent"
    );
    assert_eq!(devices, 2);
}

#[test]
fn a_page_load_rotates_the_session_cookie() {
    let fixture = Fixture::new();
    let paired = fixture.pair();

    let page = fixture.get("/", Some(&paired));
    let rotated = session_cookie_of(&page).expect("the page load hands a new cookie");
    let asset = fixture.get("/app.css", Some(&rotated));

    fixture.close();
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert_ne!(rotated, paired);
    assert!(asset.starts_with("HTTP/1.1 200"), "{asset}");
}

#[test]
fn the_first_request_carrying_a_rotated_cookie_confirms_it() {
    let fixture = Fixture::new();
    let page = fixture.get("/", Some(&fixture.pair()));
    let rotated = session_cookie_of(&page).expect("the page load hands a new cookie");
    let token = rotated.split_once('=').expect("name=value").1;
    let is_unconfirmed = || fixture.devices.read(|book| book.is_unconfirmed(token));

    let before = is_unconfirmed();
    fixture.get("/app.css", Some(&rotated));
    let after = is_unconfirmed();

    fixture.close();
    assert!(
        before,
        "the answer may have been lost: the old cookie opens"
    );
    assert!(!after, "the old cookie is on its 30 s grace");
}

#[test]
fn a_pairing_outlives_the_server() {
    let mut fixture = Fixture::new();
    let cookie = fixture.pair();
    let port = fixture.origin();

    fixture.restart_server();
    let page = fixture.get("/app.css", Some(&cookie));
    let same_port = fixture.origin() == port;

    fixture.close();
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(same_port, "the phone's bookmark keeps pointing at helm");
}

#[test]
fn an_idle_phone_keeps_hearing_from_the_mac() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);

    let pinged = wait_for(&mut ws, "ping", |_| true);

    fixture.close();
    assert!(
        pinged.is_some(),
        "a page with nothing to show still hears the Mac"
    );
}

#[test]
fn a_phone_that_stops_answering_is_dropped() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);
    wait_for(&mut ws, "agents", |_| true).expect("the paired phone is served");

    let dropped = wait_until_within(Duration::from_secs(15), || {
        fixture.server().connected_devices().is_empty()
    });

    fixture.close();
    assert!(
        dropped,
        "a phone answering no ping no longer counts as connected"
    );
}

#[test]
fn access_follows_the_address_across_a_lease() {
    let mut fixture = Fixture::new();
    let lan = fixture.restart_server_on_a_moving_lan();
    let cookie = fixture.pair();
    let host = fixture.host();
    let mut ws = fixture.connect(&cookie);
    wait_for(&mut ws, "agents", |_| true).expect("the paired phone is served");

    *lan.lock().unwrap() = None;
    let closed = wait_until_within(Duration::from_secs(5), || is_closed(&mut ws));
    let refused = TcpStream::connect(&host).is_err();
    let unbound = fixture.server().origin().is_none();
    let may_sleep = !power_assertions().contains(REASON);
    *lan.lock().unwrap() = Some(LOOPBACK);
    let back = wait_until_within(Duration::from_secs(10), || {
        TcpStream::connect(&host).is_ok()
    });
    let page = fixture.get("/app.css", Some(&cookie));
    let moved = fixture.alerts.lock().unwrap().contains(&AccessAlert::Moved);

    fixture.close();
    assert!(closed, "a socket of the address left is closed");
    assert!(refused && unbound, "nothing listens between two leases");
    assert!(may_sleep, "the Mac is kept awake only while reachable");
    assert!(
        back,
        "the phone's bookmark is served again on the same address"
    );
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(!moved, "the same address back is no news");
}

#[test]
fn a_new_address_is_reported_once_a_phone_is_paired() {
    let mut fixture = Fixture::new();
    fixture.pair();
    fixture
        .devices
        .edit(|book| book.ip = Some([10, 0, 0, 9].into()));

    fixture.restart_server();
    let alerts = fixture.alerts.lock().unwrap().clone();

    fixture.close();
    assert!(alerts.contains(&AccessAlert::Moved), "{alerts:?}");
}

#[test]
fn a_socket_opened_with_a_copied_cookie_closes_once_the_phone_moves_on() {
    let fixture = Fixture::new();
    let copied = fixture.pair();
    let mut thief = fixture.connect(&copied);
    wait_for(&mut thief, "agents", |_| true).expect("the copied cookie opens for now");

    let page = fixture.get("/", Some(&copied));
    let rotated = session_cookie_of(&page).expect("the page load hands a new cookie");
    let token = rotated.split_once('=').expect("name=value").1;
    // The phone came back with its new cookie, and the old one's grace is over.
    fixture.devices.edit(|book| book.confirm(token, 0));
    let closed = wait_until(|| fixture.server().clients() == 0);
    let mut phone = fixture.connect(&rotated);
    let served = wait_for(&mut phone, "agents", |_| true).is_some();

    fixture.close();
    assert!(closed, "the copied cookie's socket outlived its token");
    assert!(served, "the phone's own socket opens");
}

fn is_served(host: &str, cookie: &str) -> bool {
    let head = format!("GET /app.css HTTP/1.1\r\nHost: {host}\r\nCookie: {cookie}\r\n\r\n");
    let mut response = String::new();
    tls_connect(host)
        .and_then(|mut stream| {
            stream.write_all(head.as_bytes())?;
            stream.read_to_string(&mut response)
        })
        .is_ok_and(|_| response.starts_with("HTTP/1.1 200"))
}

#[test]
fn a_machine_opening_connections_without_end_is_refused() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();
    let mut idle: Vec<TcpStream> = (0..40)
        .map(|_| TcpStream::connect(fixture.host()).unwrap())
        .collect();
    let last = idle.last_mut().unwrap();
    last.set_read_timeout(Some(Duration::from_secs(3))).unwrap();

    // Sooner than the 5 s an idle connection is served for.
    let refused = match last.read(&mut [0u8; 1]) {
        Ok(read) => read == 0,
        Err(err) => err.kind() == std::io::ErrorKind::ConnectionReset,
    };
    drop(idle);
    let served = wait_until(|| is_served(&fixture.host(), &cookie));

    fixture.close();
    assert!(refused, "the connection past the cap is closed at once");
    assert!(served, "the places given back serve again");
}

#[test]
fn a_revoked_phone_is_shut_out_and_its_socket_closes() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);
    wait_for(&mut ws, "agents", |_| true).expect("the paired phone is served");
    let connected = fixture.server().connected_devices();

    fixture.devices.edit(|book| book.revoke_all());
    let closed = wait_until_within(Duration::from_secs(3), || is_closed(&mut ws));
    let page = fixture.get("/app.css", Some(&cookie));
    let left = wait_until_within(Duration::from_secs(3), || {
        fixture.server().connected_devices().is_empty()
    });

    fixture.close();
    assert_eq!(connected, vec!["Browser".to_owned()]);
    assert!(left, "a closed socket no longer counts as connected");
    assert!(closed, "the revoked phone's socket is closed");
    assert!(page.starts_with("HTTP/1.1 401"), "{page}");
}

#[test]
fn the_page_wears_helm_theme_from_its_first_paint() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();

    let page = fixture.get("/", Some(&cookie));
    let mut ws = fixture.connect(&cookie);
    let theme = wait_for(&mut ws, "theme", |_| true);

    fixture.close();
    assert!(page.contains("data-theme=\"dark\""), "{page}");
    assert!(
        page.contains("--canvas:#19222d;"),
        "the palette is inlined, not left to the phone's scheme"
    );
    let theme = theme.expect("the socket sends helm's theme on connect");
    assert_eq!(theme["tokens"]["canvas"], "#19222d");
    assert_eq!(
        theme["tokens"]["modified"], "#d6a53a",
        "the chat marks what waits on the user with it"
    );
}

#[test]
fn a_paired_phone_lists_the_agent_only_and_types_into_it() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);
    let agent_id = fixture.agent.uid().get();

    let agents = wait_for(&mut ws, "agents", |m| {
        m["agents"].as_array().is_some_and(|a| !a.is_empty())
    });
    ws.send(Message::text(
        json!({"type": "watch", "id": agent_id, "rows": 30, "cols": 50}).to_string(),
    ))
    .unwrap();
    ws.send(Message::text(
        json!({"type": "send", "id": agent_id, "text": "hello phone"}).to_string(),
    ))
    .unwrap();
    let echoed = wait_for(&mut ws, "screen", |m| m.to_string().contains("hello phone"));

    fixture.close();
    let listed: Vec<u64> = agents.expect("the agent is listed")["agents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_u64().unwrap())
        .collect();
    assert_eq!(listed, [agent_id], "the plain `cat` pane is never exposed");
    let screen = echoed.expect("the typed text reaches the agent's PTY and its screen");
    assert_eq!(screen["writable"], true);
}

#[test]
fn an_agent_row_tells_what_the_agent_does_and_its_project_hue() {
    let fixture = Fixture::with_agent(TITLED_AGENT);
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);

    let theme = wait_for(&mut ws, "theme", |_| true);
    let titled = wait_for(&mut ws, "agents", |m| {
        m["agents"][0]["recap"] == "Fix login redirect"
    });

    fixture.close();
    let titled = titled.expect("the row carries the terminal title, status glyph dropped");
    let lane = theme::project_lane("api");
    assert_eq!(titled["agents"][0]["lane"], lane);
    let hue = theme::preset("helm", true).palette.lane_color(lane);
    assert_eq!(
        theme.expect("the socket sends helm's theme on connect")["tokens"][format!("lane-{lane}")],
        format!("#{:02x}{:02x}{:02x}", hue.r(), hue.g(), hue.b()),
        "the page paints the project dot from the lane's token"
    );
}

#[test]
fn a_project_hidden_from_the_phone_leaves_its_list_and_waits_for_the_mac() {
    let fixture = Fixture::new();
    fixture.registry.publish_projects(vec![PhoneProject {
        root: fixture.worktree(),
        name: "api".to_owned(),
        hidden: false,
        entries: vec![fixture.worktree()],
    }]);
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);

    let [listed, shown] = wait_for_each(
        &mut ws,
        [
            ("agents", &|m| {
                m["agents"].as_array().is_some_and(|a| !a.is_empty())
            }),
            ("projects", &|m| m["projects"][0]["hidden"] == false),
        ],
    );
    let project = shown.as_ref().map(|m| m["projects"][0]["id"].clone());
    ws.send(Message::text(
        json!({"type": "set_project_hidden", "project": project, "hidden": true}).to_string(),
    ))
    .unwrap();
    let [emptied, hidden] = wait_for_each(
        &mut ws,
        [
            ("agents", &|m| {
                m["agents"].as_array().is_some_and(|a| a.is_empty())
            }),
            ("projects", &|m| m["projects"][0]["hidden"] == true),
        ],
    );
    let requests = fixture.registry.take_visibility_requests();

    let worktree = fixture.worktree();
    fixture.close();
    assert!(
        listed.is_some() && shown.is_some(),
        "the project starts shown"
    );
    assert!(emptied.is_some(), "its agent leaves the list at once");
    assert!(hidden.is_some());
    assert_eq!(
        requests,
        [VisibilityRequest {
            root: worktree,
            hidden: true
        }],
        "the UI applies it when it next draws"
    );
}

#[test]
fn an_agent_the_phone_closes_leaves_its_list_and_waits_for_the_mac() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);
    let agent = fixture.agent.uid();
    let shell = fixture.shell.uid();

    let listed = wait_for(&mut ws, "agents", |m| {
        m["agents"].as_array().is_some_and(|a| !a.is_empty())
    });
    for id in [shell.get(), agent.get()] {
        ws.send(Message::text(
            json!({"type": "close", "id": id}).to_string(),
        ))
        .unwrap();
    }
    let emptied = wait_for(&mut ws, "agents", |m| {
        m["agents"].as_array().is_some_and(|a| a.is_empty())
    });
    let requests = fixture.registry.take_close_requests();

    fixture.close();
    assert!(listed.is_some(), "the agent starts listed");
    assert!(emptied.is_some(), "it leaves the list at once");
    assert_eq!(
        requests,
        [agent],
        "the UI closes it when it next draws; a plain shell is never closed"
    );
}

/// The fixture's directory as the only entry, the echo agent (named `claude`, so
/// the watcher knows it) as the only agent.
fn offer_the_echo_agent(fixture: &Fixture) -> u64 {
    let entry = LaunchTarget::new(
        fixture.dir.path().to_path_buf(),
        "api".to_owned(),
        Some("main".to_owned()),
        false,
    );
    let entry_id = entry.id;
    let command = fixture.dir.path().join("claude").display().to_string();
    fixture.registry.publish_targets(LaunchTargets {
        entries: vec![entry],
        agents: vec![Agent::new("Claude Code", &command)],
    });
    entry_id
}

#[test]
fn a_phone_launch_runs_the_agent_with_no_ui_frame() {
    let fixture = Fixture::new();
    let entry_id = offer_the_echo_agent(&fixture);
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);

    let targets = wait_for(&mut ws, "targets", |m| m["entries"][0]["id"] == entry_id);
    ws.send(Message::text(
        json!({"type": "launch", "entry": entry_id, "agent": 0, "rows": 30, "cols": 50})
            .to_string(),
    ))
    .unwrap();
    let launched = wait_for(&mut ws, "launched", |_| true).expect("the launch answers its id");
    let id = launched["id"].as_u64().unwrap();
    ws.send(Message::text(
        json!({"type": "watch", "id": id, "rows": 30, "cols": 50}).to_string(),
    ))
    .unwrap();
    let listed =
        wait_for_within(&mut ws, Duration::from_secs(15), "agents", |m| {
            m["agents"].as_array().unwrap().iter().any(|row| {
                row["id"] == id && row["tab"] == "Claude Code" && row["project"] == "api"
            })
        });
    ws.send(Message::text(
        json!({"type": "send", "id": id, "text": "hello launch"}).to_string(),
    ))
    .unwrap();
    let echoed = wait_for(&mut ws, "screen", |m| {
        m["id"] == id && m.to_string().contains("hello launch")
    });
    let adopted = fixture.launches.try_recv();

    let entry = targets.expect("the phone receives what it may launch")["entries"][0].clone();
    assert!(entry.get("path").is_none(), "the phone never sees a path");
    assert!(
        listed.is_some(),
        "the launched agent is listed with its badge"
    );
    assert!(echoed.is_some(), "the phone types into the launched agent");
    let adopted = adopted.expect("the pane is handed to the UI");
    assert_eq!(adopted.entry, fixture.dir.path());
    assert_eq!(adopted.pane.uid().get(), id);
    teardown(adopted.pane);
    fixture.close();
}

#[test]
fn a_launch_of_an_unknown_entry_or_agent_fails() {
    let fixture = Fixture::new();
    let entry_id = offer_the_echo_agent(&fixture);
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);

    let mut failures = Vec::new();
    for (entry, agent) in [(entry_id.wrapping_add(1), 0), (entry_id, 1)] {
        ws.send(Message::text(
            json!({"type": "launch", "entry": entry, "agent": agent, "rows": 30, "cols": 50})
                .to_string(),
        ))
        .unwrap();
        failures.push(wait_for(&mut ws, "launch_failed", |_| true));
    }

    let nothing_spawned = fixture.launches.try_recv().is_err();

    fixture.close();
    assert!(failures.iter().all(Option::is_some), "{failures:?}");
    assert!(nothing_spawned);
}

fn watch(ws: &mut WebSocket<TlsStream>, agent_id: u64) {
    wait_for(ws, "agents", |m| {
        m["agents"].as_array().is_some_and(|a| !a.is_empty())
    });
    ws.send(Message::text(
        json!({"type": "watch", "id": agent_id, "rows": 30, "cols": 50}).to_string(),
    ))
    .unwrap();
}

#[test]
fn a_swipe_reaches_a_full_screen_agent_as_the_wheel() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);
    let agent_id = fixture.agent.uid().get();

    watch(&mut ws, agent_id);
    let full_screen = wait_for(&mut ws, "screen", |m| m["app_scrolls"] == true);
    ws.send(Message::text(
        json!({"type": "scroll", "id": agent_id, "lines": 2, "line": 3, "col": 4}).to_string(),
    ))
    .unwrap();
    // The PTY echoes the control bytes it receives as `^[`.
    let scrolled = wait_for(&mut ws, "screen", |m| m.to_string().contains("^[[A^[[A"));

    fixture.close();
    assert!(
        full_screen.is_some(),
        "the frame tells the phone the app scrolls"
    );
    assert!(
        scrolled.is_some(),
        "two lines up reach the agent as two ↑ arrows"
    );
}

#[test]
fn watching_a_done_agent_on_the_phone_acknowledges_it() {
    let fixture = Fixture::with_agent(TURN_AGENT);
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);
    let agent_id = fixture.agent.uid().get();
    let done = wait_for_within(&mut ws, Duration::from_secs(20), "agents", |m| {
        m["agents"][0]["badge"] == "done"
    });

    watch(&mut ws, agent_id);
    let seen = wait_for(&mut ws, "agents", |m| m["agents"][0]["badge"] == "idle");

    fixture.close();
    assert!(done.is_some(), "the finished turn turns green");
    assert!(
        seen.is_some(),
        "the phone showing the agent acknowledges its green"
    );
}

pub(crate) fn columns(pane: &Pane) -> usize {
    pane.grid().lock().grid().columns()
}

#[test]
fn a_watching_phone_sizes_the_agent_until_it_leaves() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);
    let agent_id = fixture.agent.uid().get();
    wait_for(&mut ws, "agents", |m| {
        m["agents"].as_array().is_some_and(|a| !a.is_empty())
    });

    ws.send(Message::text(
        json!({"type": "watch", "id": agent_id, "rows": 30, "cols": 50}).to_string(),
    ))
    .unwrap();
    let phone_frame = wait_for(&mut ws, "screen", |m| m["cols"] == 50);
    let phone_columns = columns(&fixture.agent);
    ws.close(None).unwrap();
    let _ = ws.flush();
    let given_back = wait_until(|| columns(&fixture.agent) == 80);

    fixture.close();
    assert!(
        phone_frame.is_some(),
        "the phone gets frames at its own width"
    );
    assert_eq!(phone_columns, 50, "the agent's PTY takes the phone's size");
    assert!(
        given_back,
        "the Mac gets its size back once the phone leaves"
    );
}

/// A paired phone in front of an agent whose worktree holds files of every kind,
/// beside a secret that sits outside it.
struct FilesFixture {
    fixture: Fixture,
    cookie: String,
}

impl FilesFixture {
    fn new() -> Self {
        let fixture = Fixture::new();
        let worktree = fixture.worktree();
        std::fs::write(fixture.dir.path().join("secret.txt"), "outside").unwrap();
        std::fs::create_dir(worktree.join(".git")).unwrap();
        std::fs::write(worktree.join(".git/config"), "[core]").unwrap();
        std::fs::create_dir(worktree.join("out")).unwrap();
        std::fs::write(worktree.join("shot.png"), "0123456789").unwrap();
        std::fs::write(worktree.join("notes.log"), "plain words").unwrap();
        std::fs::write(worktree.join("report.html"), "<p>report</p>").unwrap();
        std::os::unix::fs::symlink("../secret.txt", worktree.join("leak.txt")).unwrap();
        age(&worktree.join("shot.png"), 30);
        age(&worktree.join("out"), 20);
        age(&worktree.join("notes.log"), 10);
        let listed = wait_until(|| !fixture.registry.agents().is_empty());
        assert!(listed, "the watcher sees the fixture's agent");
        let cookie = fixture.pair();
        Self { fixture, cookie }
    }

    fn get(&self, route: &str, pane: &Pane, path: &str, range: Option<&str>) -> String {
        let range = range.map_or(String::new(), |r| format!("Range: {r}\r\n"));
        let headers = format!("Cookie: {}\r\n{range}", self.cookie);
        let query = format!("/{route}?pane={}&path={path}", pane.uid().get());
        self.fixture.get_with(&query, &headers)
    }

    fn file(&self, path: &str) -> String {
        self.get("file", &self.fixture.agent, path, None)
    }
}

/// Sets the entry's modification time `seconds` back.
fn age(path: &Path, seconds: u64) {
    let then = SystemTime::now() - Duration::from_secs(seconds);
    std::fs::File::open(path)
        .unwrap()
        .set_modified(then)
        .unwrap();
}

pub(crate) fn body_of(response: &str) -> &str {
    response.split_once("\r\n\r\n").map_or("", |(_, body)| body)
}

#[test]
fn a_worktree_folder_lists_newest_first_without_git_nor_symlinks() {
    let files = FilesFixture::new();

    let response = files.get("files", &files.fixture.agent, "", None);

    files.fixture.close();
    let listing: Value = serde_json::from_str(body_of(&response)).expect(&response);
    let names: Vec<&str> = listing["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["report.html", "notes.log", "out", "shot.png"]);
    assert_eq!(listing["entries"][2]["dir"], true);
    assert_eq!(listing["entries"][3]["size"], 10);
}

#[test]
fn a_file_goes_out_with_its_type_whole_or_the_range_asked_for() {
    let files = FilesFixture::new();

    let whole = files.file("shot.png");
    let part = files.get("file", &files.fixture.agent, "shot.png", Some("bytes=2-4"));
    let past = files.get("file", &files.fixture.agent, "shot.png", Some("bytes=50-"));
    let unknown_extension = files.file("notes.log");

    files.fixture.close();
    assert!(whole.starts_with("HTTP/1.1 200"), "{whole}");
    assert!(whole.contains("Content-Type: image/png\r\n"));
    assert_eq!(body_of(&whole), "0123456789");
    assert!(part.starts_with("HTTP/1.1 206"), "{part}");
    assert!(part.contains("Content-Range: bytes 2-4/10\r\n"));
    assert_eq!(body_of(&part), "234");
    assert!(past.starts_with("HTTP/1.1 416"), "{past}");
    assert!(unknown_extension.contains("Content-Type: text/plain; charset=utf-8\r\n"));
}

#[test]
fn an_html_file_goes_out_sandboxed() {
    let files = FilesFixture::new();

    let report = files.file("report.html");

    files.fixture.close();
    assert!(report.starts_with("HTTP/1.1 200"), "{report}");
    assert!(report.contains("Content-Security-Policy: sandbox allow-scripts\r\n"));
}

#[test]
fn nothing_outside_the_worktree_nor_its_git_directory_is_served() {
    let files = FilesFixture::new();

    let parent = files.file("..%2Fsecret.txt");
    let symlink = files.file("leak.txt");
    let git = files.file(".git%2Fconfig");
    let git_listing = files.get("files", &files.fixture.agent, ".git", None);

    files.fixture.close();
    for refused in [parent, symlink, git, git_listing] {
        assert!(refused.starts_with("HTTP/1.1 404"), "{refused}");
    }
}

#[test]
fn files_are_served_to_a_paired_phone_for_an_agents_pane_only() {
    let files = FilesFixture::new();

    let plain_shell = files.get("file", &files.fixture.shell, "shot.png", None);
    let unpaired = files.fixture.get(
        &format!(
            "/file?pane={}&path=shot.png",
            files.fixture.agent.uid().get()
        ),
        None,
    );

    files.fixture.close();
    assert!(plain_shell.starts_with("HTTP/1.1 404"), "{plain_shell}");
    assert!(unpaired.starts_with("HTTP/1.1 401"), "{unpaired}");
}

/// This process's power assertions: a helm running beside the tests holds its own.
fn power_assertions() -> String {
    let out = std::process::Command::new("pmset")
        .args(["-g", "assertions"])
        .output()
        .expect("pmset ships with macOS");
    let ours = format!("pid {}(", std::process::id());
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| line.contains(&ours))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn keep_awake_holds_a_sleep_assertion_until_dropped() {
    let _alone = awake_lock();
    let awake = KeepAwake::begin();
    let held = power_assertions().contains(REASON);

    drop(awake);
    let released = !power_assertions().contains(REASON);

    assert!(
        held,
        "the activity must prevent idle system sleep (pmset lists it)"
    );
    assert!(released, "ending the activity must let the Mac sleep again");
}

#[test]
fn a_sent_file_lands_in_the_uploads_folder_and_its_path_in_the_agents_prompt() {
    let fixture = Fixture::new();
    let cookie = fixture.pair();
    let mut ws = fixture.connect(&cookie);
    let agent_id = fixture.agent.uid().get();
    wait_for(&mut ws, "agents", |m| {
        m["agents"].as_array().is_some_and(|a| !a.is_empty())
    });
    ws.send(Message::text(
        json!({"type": "watch", "id": agent_id, "rows": 30, "cols": 200}).to_string(),
    ))
    .unwrap();

    let response = fixture.upload(&fixture.agent, &fixture.page_headers(&cookie), b"PNGDATA");
    let pasted = wait_for(&mut ws, "screen", |m| m.to_string().contains("-shot-1.png"));
    let stored: Vec<(PathBuf, Vec<u8>)> = std::fs::read_dir(fixture.uploads())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| (path.clone(), std::fs::read(path).unwrap()))
        .collect();

    fixture.close();
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let name = serde_json::from_str::<Value>(body_of(&response)).unwrap()["name"].clone();
    assert!(name.as_str().unwrap().ends_with("-shot-1.png"), "{name}");
    assert_eq!(stored.len(), 1);
    let (path, bytes) = &stored[0];
    assert_eq!(bytes, b"PNGDATA");
    let screen = pasted.expect("the stored path reaches the agent's prompt");
    assert!(screen
        .to_string()
        .contains(&path.to_string_lossy().into_owned()));
    assert_ne!(
        screen["cursor"][1], 0,
        "the path waits in the prompt, the cursor after it: no Enter"
    );
}

#[test]
fn an_upload_needs_the_page_an_agent_and_room() {
    let fixture = Fixture::new();
    assert!(wait_until(|| !fixture.registry.agents().is_empty()));
    let cookie = fixture.pair();
    let page = fixture.page_headers(&cookie);

    let unpaired = fixture.upload(
        &fixture.agent,
        &format!("Origin: {}\r\n", fixture.origin()),
        b"x",
    );
    let foreign = fixture.upload(
        &fixture.agent,
        &format!("Cookie: {cookie}\r\nOrigin: http://evil.example\r\n"),
        b"x",
    );
    let plain_shell = fixture.upload(&fixture.shell, &page, b"x");
    let oversized = fixture.request(
        &format!(
            "POST /upload?pane={}&name=big.mov HTTP/1.1\r\nHost: {}\r\nContent-Length: {}\r\n{page}",
            fixture.agent.uid().get(),
            fixture.host(),
            60 * 1024 * 1024
        ),
        b"",
    );
    let stored = std::fs::read_dir(fixture.uploads()).map_or(0, |dir| dir.count());

    fixture.close();
    assert!(unpaired.starts_with("HTTP/1.1 401"), "{unpaired}");
    assert!(foreign.starts_with("HTTP/1.1 403"), "{foreign}");
    assert!(plain_shell.starts_with("HTTP/1.1 404"), "{plain_shell}");
    assert!(oversized.starts_with("HTTP/1.1 413"), "{oversized}");
    assert_eq!(stored, 0, "nothing refused is written");
}

/// The `(line, col)` where `needle` starts on a `screen` frame.
fn cell_of(frame: &Value, needle: &str) -> Option<(usize, usize)> {
    frame["lines"]
        .as_array()?
        .iter()
        .enumerate()
        .find_map(|(line, runs)| {
            let text: String = runs
                .as_array()?
                .iter()
                .filter_map(|run| run["t"].as_str())
                .collect();
            let at = text.find(needle)?;
            Some((line, text[..at].chars().count()))
        })
}

/// The agent echoes `text`; returns the frame showing it.
fn print_on_agent(ws: &mut WebSocket<TlsStream>, agent_id: u64, text: &str) -> Value {
    ws.send(Message::text(
        json!({"type": "send", "id": agent_id, "text": text}).to_string(),
    ))
    .unwrap();
    wait_for(ws, "screen", |m| m.to_string().contains(text)).expect("the agent shows the text")
}

fn tap(ws: &mut WebSocket<TlsStream>, agent_id: u64, frame: &Value, needle: &str) -> Option<Value> {
    let (line, col) = cell_of(frame, needle).expect("the needle is on screen");
    ws.send(Message::text(
        json!({"type": "open_link", "id": agent_id, "line": line, "col": col + 1}).to_string(),
    ))
    .unwrap();
    wait_for_within(ws, Duration::from_secs(1), "link", |_| true)
}

#[test]
fn a_tapped_path_opens_in_the_worktree_or_by_a_grant_outside_it() {
    let files = FilesFixture::new();
    let fixture = &files.fixture;
    let mut ws = fixture.connect(&files.cookie);
    let agent_id = fixture.agent.uid().get();
    ws.send(Message::text(
        json!({"type": "watch", "id": agent_id, "rows": 30, "cols": 500}).to_string(),
    ))
    .unwrap();
    let worktree = fixture.worktree().canonicalize().unwrap();
    let secret = fixture
        .dir
        .path()
        .join("secret.txt")
        .canonicalize()
        .unwrap();
    let text = format!(
        "see {}:3 in {} and {} plain",
        worktree.join("notes.log").display(),
        worktree.join("out").display(),
        secret.display()
    );

    let frame = print_on_agent(&mut ws, agent_id, &text);
    let notes = tap(&mut ws, agent_id, &frame, "notes.log");
    let out = tap(&mut ws, agent_id, &frame, "out ");
    let outside = tap(&mut ws, agent_id, &frame, "secret.txt");
    let plain = tap(&mut ws, agent_id, &frame, "plain");
    let grant = outside
        .as_ref()
        .map(|link| link["grant"].as_str().unwrap().to_owned());
    let query = |pane: &Pane, grant: &str| format!("/file?pane={}&grant={grant}", pane.uid().get());
    let cookie = format!("Cookie: {}\r\n", files.cookie);
    let granted = fixture.get_with(&query(&fixture.agent, grant.as_deref().unwrap()), &cookie);
    let forged = fixture.get_with(&query(&fixture.agent, "0123"), &cookie);
    let other_pane = fixture.get_with(&query(&fixture.shell, grant.as_deref().unwrap()), &cookie);

    files.fixture.close();
    let notes = notes.expect("a file of the worktree opens");
    assert_eq!(
        (&notes["path"], &notes["line"], &notes["name"]),
        (&json!("notes.log"), &json!(3), &json!("notes.log"))
    );
    assert_eq!(notes.get("grant"), None, "inside the worktree, no grant");
    let out = out.expect("a folder of the worktree opens");
    assert_eq!((&out["path"], &out["dir"]), (&json!("out"), &json!(true)));
    let outside = outside.expect("a file outside the worktree opens by a grant");
    assert_eq!(
        outside.get("path"),
        None,
        "the phone gets no path outside the worktree"
    );
    assert!(granted.starts_with("HTTP/1.1 200"), "{granted}");
    assert_eq!(body_of(&granted), "outside");
    assert!(forged.starts_with("HTTP/1.1 404"), "{forged}");
    assert!(other_pane.starts_with("HTTP/1.1 404"), "{other_pane}");
    assert_eq!(plain, None, "plain text opens nothing");
}

#[test]
fn a_pane_keeps_its_newest_grants_only() {
    let fixture = Fixture::new();
    assert!(wait_until(|| !fixture.registry.agents().is_empty()));
    let file = fixture.dir.path().join("secret.txt");
    let agent = fixture.agent.uid();

    let first = fixture.registry.grant(agent, file.clone());
    let newest: Vec<String> = (0..200)
        .map(|_| fixture.registry.grant(agent, file.clone()))
        .collect();

    let opens = |token: &str| fixture.registry.granted(agent.get(), token).is_some();
    let (first_opens, newest_open) = (opens(&first), newest.iter().all(|t| opens(t)));
    fixture.close();
    assert!(!first_opens, "the 201st grant drops the oldest");
    assert!(newest_open);
}
