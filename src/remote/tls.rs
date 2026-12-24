//! What encrypts the phone's connection (specs/remote.md §3.3): a certificate helm signs
//! itself, one per LAN address, kept so that the phone accepts it once.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rcgen::{CertificateParams, DnType, ExtendedKeyUsagePurpose, KeyPair, SanType};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

pub const CERTIFICATES_DIR: &str = "phone_certificates";

/// First byte of a TLS connection: a handshake record.
const TLS_HANDSHAKE: u8 = 0x16;

pub type PhoneStream = StreamOwned<ServerConnection, PhoneTcp>;

/// The certificates helm signed, by address; nothing kept without a directory.
#[derive(Debug, Clone, Default)]
pub struct Certificates {
    dir: Option<PathBuf>,
}

impl Certificates {
    pub fn load() -> Self {
        Self {
            dir: crate::persistence::support_file(CERTIFICATES_DIR),
        }
    }

    pub fn at(dir: PathBuf) -> Self {
        Self { dir: Some(dir) }
    }

    /// The TLS setup of a server on `ip`, its certificate signed on the first call.
    pub fn server_config(&self, ip: Ipv4Addr) -> io::Result<Arc<ServerConfig>> {
        let path = self.dir.as_ref().map(|dir| dir.join(format!("{ip}.pem")));
        let kept = path
            .as_deref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|pem| config_from(&pem).ok());
        if let Some(config) = kept {
            return Ok(config);
        }
        let pem = sign_for(ip).map_err(io::Error::other)?;
        if let Some(path) = &path {
            write_private(path, pem.as_bytes())?;
        }
        config_from(pem.as_bytes())
    }
}

/// A certificate for `ip` and its key, as PEM.
fn sign_for(ip: Ipv4Addr) -> Result<String, rcgen::Error> {
    let key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, "helm");
    params.subject_alt_names = vec![SanType::IpAddress(IpAddr::V4(ip))];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let certificate = params.self_signed(&key)?;
    Ok(certificate.pem() + &key.serialize_pem())
}

fn config_from(pem: &[u8]) -> io::Result<Arc<ServerConfig>> {
    let certificate = CertificateDer::from_pem_slice(pem).map_err(io::Error::other)?;
    let key = PrivateKeyDer::from_pem_slice(pem).map_err(io::Error::other)?;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|builder| {
            builder
                .with_no_client_auth()
                .with_single_cert(vec![certificate], key)
        })
        .map(Arc::new)
        .map_err(io::Error::other)
}

/// Whole or not at all, and never readable by another user.
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let draft = path.with_extension("draft");
    let _ = std::fs::remove_file(&draft);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&draft)?;
    file.write_all(bytes)?;
    std::fs::rename(&draft, path)
}

/// The socket under the TLS: while a deadline is set, no read outlasts it, however
/// slowly the bytes trickle in.
pub struct PhoneTcp {
    tcp: TcpStream,
    deadline: Option<Instant>,
}

impl PhoneTcp {
    pub fn until(tcp: TcpStream, deadline: Instant) -> Self {
        Self {
            tcp,
            deadline: Some(deadline),
        }
    }

    /// Lifts the deadline: from now on each read has `timeout`.
    pub fn read_within(&mut self, timeout: Duration) -> io::Result<()> {
        self.deadline = None;
        self.tcp.set_read_timeout(Some(timeout))
    }

    pub fn tcp(&self) -> &TcpStream {
        &self.tcp
    }
}

impl Read for PhoneTcp {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if let Some(deadline) = self.deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.tcp.set_read_timeout(Some(left))?;
        }
        self.tcp.read(buffer)
    }
}

impl Write for PhoneTcp {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.tcp.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

/// Whether the peer opens with TLS, nothing read; a bookmark made before helm encrypted
/// asks in plain HTTP.
pub fn speaks_tls(tcp: &TcpStream) -> bool {
    let mut first = [0u8; 1];
    matches!(tcp.peek(&mut first), Ok(1) if first[0] == TLS_HANDSHAKE)
}

pub fn accept(tcp: PhoneTcp, config: Arc<ServerConfig>) -> Result<PhoneStream, rustls::Error> {
    Ok(StreamOwned::new(ServerConnection::new(config)?, tcp))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn an_address_keeps_its_certificate_private_to_the_user() {
        let dir = tempfile::tempdir().unwrap();
        let certificates = Certificates::at(dir.path().join("certs"));
        let path = dir.path().join("certs/192.168.1.20.pem");

        certificates
            .server_config(Ipv4Addr::new(192, 168, 1, 20))
            .unwrap();
        let signed = std::fs::read(&path).unwrap();
        certificates
            .server_config(Ipv4Addr::new(192, 168, 1, 20))
            .unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), signed, "accepted once");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_damaged_certificate_is_signed_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("127.0.0.1.pem");
        std::fs::write(&path, "garbage").unwrap();

        Certificates::at(dir.path().to_path_buf())
            .server_config(Ipv4Addr::LOCALHOST)
            .unwrap();

        assert!(config_from(&std::fs::read(&path).unwrap()).is_ok());
    }

    #[test]
    fn bytes_trickling_in_do_not_outlast_the_deadline() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut slow = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (tcp, _) = listener.accept().unwrap();
        std::thread::spawn(move || {
            while slow.write_all(b"x").is_ok() {
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let started = Instant::now();

        let read = PhoneTcp::until(tcp, started + Duration::from_millis(200))
            .take(500)
            .read_to_end(&mut Vec::new());

        assert!(read.is_err(), "{read:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
