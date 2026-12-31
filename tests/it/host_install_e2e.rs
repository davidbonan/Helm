//! helm putting itself on a host and keeping itself up to date there
//! (specs/hosts.md §4, §10).

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::time::SystemTime;

use helm::host::check::{condition, make_home, repairs, Gap, Repair, Urgency};
use helm::host::install::{bring_up, build_of, hello};
use helm::host::setup::login_shell::LoginShell;
use helm::host::user_terminal;
use helm::host::Host;

use crate::two_macs::{permissions, TwoMacs};

/// This helm, as if built at another date.
fn rebuilt(host: &Host, at: &Path) -> Host {
    fs::copy(&host.program, at).unwrap();
    let copy = fs::File::options().append(true).open(at).unwrap();
    copy.set_modified(SystemTime::now()).unwrap();
    Host {
        program: at.to_owned(),
        ..host.clone()
    }
}

#[test]
fn a_blank_mac_runs_the_service_and_follows_this_helm_s_updates() {
    let macs = TwoMacs::new();
    let host = macs.host();
    assert!(hello(&host).is_err());

    bring_up(&host).unwrap();

    let first = hello(&host).unwrap().build;
    assert_eq!(first, build_of(&host.program).unwrap());
    macs.agent(&macs.there, "echo ready; read -r _");
    macs.open("s1", &[]);
    let updated = rebuilt(&host, &macs.here.join("helm"));

    bring_up(&updated).unwrap();
    assert_eq!(hello(&updated).unwrap().build, first, "a session runs");
    macs.stop("s1");
    bring_up(&updated).unwrap();

    assert_ne!(hello(&updated).unwrap().build, first);
    let builds = macs.folder(&macs.there).join("builds");
    assert_eq!(fs::read_dir(builds).unwrap().count(), 1);
}

#[test]
fn the_home_helm_makes_on_a_host_is_its_accounts_alone() {
    let macs = TwoMacs::new();
    fs::remove_dir_all(&macs.there).unwrap();

    make_home(&macs.host()).unwrap();

    assert_eq!(permissions(&macs.there), 0o700);
}

#[test]
fn a_mac_nobody_is_signed_in_on_says_what_is_missing() {
    let macs = TwoMacs::new();
    macs.close_session();
    let host = macs.host();

    let missing = bring_up(&host).unwrap_err().to_string();

    assert_eq!(missing, "nobody opened a session on its screen");
    assert!(condition(&host).unwrap().gaps.contains(&Gap::Session));
}

/// A program Homebrew's `formula` puts in the `bin` of this Mac.
fn brewed(macs: &TwoMacs, (formula, tap, program): (&str, &str, &str)) {
    let version = macs.here.join("brew/Cellar").join(formula).join("1.0");
    fs::create_dir_all(version.join("bin")).unwrap();
    let receipt = format!(r#"{{"source":{{"tap":"{tap}"}}}}"#);
    fs::write(version.join("INSTALL_RECEIPT.json"), receipt).unwrap();
    fs::write(version.join("bin").join(program), "").unwrap();
    let bin = macs.here.join("brew/bin");
    fs::create_dir_all(&bin).unwrap();
    symlink(version.join("bin").join(program), bin.join(program)).unwrap();
}

#[test]
fn a_mac_is_only_asked_the_programs_claudes_settings_call() {
    let macs = TwoMacs::new();
    brewed(&macs, ("hooked", "homebrew/core", "hooked-tool"));
    brewed(&macs, ("tapped", "me/tap", "tapped-tool"));
    brewed(&macs, ("unrelated", "homebrew/core", "unrelated-tool"));
    brewed(&macs, ("shared", "homebrew/core", "shared-tool"));
    let shared = macs.there.join("brew/bin/shared-tool");
    fs::create_dir_all(shared.parent().unwrap()).unwrap();
    fs::write(&shared, "").unwrap();
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
    let path = macs.here.join("brew/bin").to_string_lossy().into_owned();
    let shell = LoginShell {
        variables: [("PATH".to_owned(), path)].into(),
        ..LoginShell::default()
    };
    let called = ["hooked-tool", "nowhere-tool", "shared-tool", "tapped-tool"];
    let called = called.map(str::to_owned).into();

    let repairs = repairs(&macs.host(), &called, &shell);

    let host = macs.host();
    let brew = "/opt/homebrew/bin/brew install hooked me/tap/tapped";
    let asked = Repair {
        told:
            "your Claude settings call hooked-tool, nowhere-tool, tapped-tool, not installed there"
                .to_owned(),
        advice: "Sessions run; the hooks and servers that call it fail.",
        command: Some(format!("ssh -t {} '{brew}'", host.ssh.address())),
        urgency: Urgency::Recommended,
    };
    assert!(repairs.contains(&asked), "{repairs:?}");
}

#[test]
fn a_fix_runs_in_the_terminal_app_and_leaves_no_file_behind() {
    let tmp = tempfile::tempdir().unwrap();
    let said = tmp.path().join("said");
    let open = tmp.path().join("open");
    let runs_it = format!("#!/bin/sh\nTERM=xterm \"$1\" > '{}'\n", said.display());
    fs::write(&open, runs_it).unwrap();
    fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
    let folder = tmp.path().join("host");

    let command = "echo 'it'\\''s fixed'";
    user_terminal::run_with(&open, &folder, ("M1", command)).unwrap();

    let said = fs::read_to_string(said).unwrap();
    assert!(said.contains("\nit's fixed\n"), "{said}");
    assert!(said.contains("it checks M1 again"), "{said}");
    assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
}
