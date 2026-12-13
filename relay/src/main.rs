//! `helm-relay --listen <addr> --pages <dir> --rooms <file>` (specs/relay.md §6.4).

use std::net::TcpListener;
use std::path::PathBuf;
use std::process::ExitCode;

use helm_relay::server::{serve, Config};

const USAGE: &str = "usage: helm-relay [--listen <addr>] --pages <dir> --rooms <file>";
const DEFAULT_LISTEN: &str = "127.0.0.1:7381";

struct Flags {
    listen: String,
    pages: PathBuf,
    rooms: PathBuf,
}

impl Flags {
    fn parse(mut args: impl Iterator<Item = String>) -> Option<Self> {
        let mut listen = DEFAULT_LISTEN.to_owned();
        let (mut pages, mut rooms) = (None, None);
        while let Some(flag) = args.next() {
            let value = args.next()?;
            match flag.as_str() {
                "--listen" => listen = value,
                "--pages" => pages = Some(PathBuf::from(value)),
                "--rooms" => rooms = Some(PathBuf::from(value)),
                _ => return None,
            }
        }
        Some(Self {
            listen,
            pages: pages?,
            rooms: rooms?,
        })
    }
}

fn main() -> ExitCode {
    let Some(flags) = Flags::parse(std::env::args().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let listener = match TcpListener::bind(&flags.listen) {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("listen on {}: {err}", flags.listen);
            return ExitCode::FAILURE;
        }
    };
    eprintln!("helm-relay listening on {}", flags.listen);
    serve(listener, Config::new(flags.pages, flags.rooms));
    ExitCode::SUCCESS
}
