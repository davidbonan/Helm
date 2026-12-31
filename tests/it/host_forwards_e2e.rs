//! A dev server of this Mac on the `localhost` of a host (specs/hosts.md §8), `ssh` a script.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use helm::host::forwards::{Forwards, Served};
use helm::host::ssh::Ssh;
use helm::host::Host;

use crate::agent_watch_e2e::wait_until;

/// Port 3000 of this Mac, for a host reached by an `ssh` that does `script`.
fn served(folder: &Path, script: &str) -> Served {
    let ssh = folder.join("ssh");
    fs::write(
        &ssh,
        format!("#!/bin/sh\ncd {}\n{script}", folder.display()),
    )
    .unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
    let host = Host {
        name: "vps".to_owned(),
        ssh: Ssh::through(ssh, "vps"),
        home: folder.to_owned(),
        folder: folder.to_owned(),
        program: "/usr/bin/true".into(),
    };
    Served { host, port: 3000 }
}

#[test]
fn a_server_is_lent_as_long_as_it_is_wanted() {
    let folder = tempfile::tempdir().unwrap();
    let served = served(folder.path(), "echo \"$$ $*\" > lent\nexec cat\n");
    let lent = || fs::read_to_string(folder.path().join("lent")).unwrap_or_default();
    let mut forwards = Forwards::default();

    assert_eq!(forwards.keep(HashSet::from([served])), []);
    assert!(wait_until(|| lent().ends_with("vps cat\n")));
    assert!(lent().contains("RemoteForward=3000 localhost:3000"));
    assert!(lent().contains("ForwardAgent=no"));
    let pid: i32 = lent().split(' ').next().unwrap().parse().unwrap();
    let is_up = || unsafe { libc::kill(pid, 0) } == 0;
    assert!(is_up());

    forwards.keep(HashSet::new());
    assert!(!is_up());
}

#[test]
fn a_port_the_host_uses_itself_is_told_once() {
    let folder = tempfile::tempdir().unwrap();
    // ssh goes on: the forwards of the user's own config may fail as well.
    let script = "echo 'bind [127.0.0.1]:5432: Address already in use' >&2\n\
                  echo 'Warning: remote port forwarding failed for listen port 3000' >&2\n\
                  exec cat\n";
    let served = served(folder.path(), script);
    let wanted = HashSet::from([served.clone()]);
    let mut forwards = Forwards::default();
    let mut told = Vec::new();

    let is_told = wait_until(|| {
        told.extend(forwards.keep(wanted.clone()));
        !told.is_empty()
    });

    assert!(is_told);
    assert_eq!(told, [served]);
    assert_eq!(forwards.keep(wanted), []);
}
