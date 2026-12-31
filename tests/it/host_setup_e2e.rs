//! Claude's settings, skills and memory, the same for the sessions of a host as for those
//! of this Mac (specs/hosts.md §6).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use helm::host::platform::Platform;
use helm::host::setup::login_shell::LoginShell;
use helm::host::setup::{bring_back, AgentSetup, Sending, Sent};

use crate::host_exchange_e2e::{project, read, write};
use crate::two_macs::{permissions, TwoMacs};

struct Setting {
    macs: TwoMacs,
    root: PathBuf,
    shell: LoginShell,
}

impl Setting {
    fn new() -> Self {
        let macs = TwoMacs::served();
        macs.empty_there();
        write(&macs.here, ".claude/skills/kept/SKILL.md", "kept");
        write(&macs.here, ".claude/skills/old/SKILL.md", "old");
        Self {
            root: project(&macs),
            shell: LoginShell::read(&macs.here),
            macs,
        }
    }

    fn send(&self, worktrees: &[&Path]) -> Sent {
        let sending = Sending {
            host: &self.macs.host(),
            platform: Platform::OWN,
            shell: &self.shell,
            worktrees: worktrees.iter().map(|root| root.to_path_buf()).collect(),
        };
        let setup = AgentSetup {
            config: self.macs.here.join(".claude"),
            program: None,
            root: self.root.clone(),
            extra_paths: Vec::new(),
        };
        sending.run(&setup).unwrap()
    }

    fn bring_back(&self) -> Vec<PathBuf> {
        let host = self.macs.host();
        let mut service = host.service().unwrap();
        let mut brought = bring_back((&host, &mut service), &self.root).unwrap();
        brought.sort();
        brought
    }

    /// Relative to the home folder.
    fn memory(&self) -> String {
        let name = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
        let project: String = self.root.to_string_lossy().chars().map(name).collect();
        format!(".claude/projects/{project}/memory/MEMORY.md")
    }
}

#[test]
fn what_an_agent_changes_of_claudes_settings_there_is_here_too() {
    let setting = Setting::new();
    let (here, there) = (&setting.macs.here, &setting.macs.there);
    assert_eq!(setting.send(&[]), Sent::default());
    assert_eq!(setting.bring_back(), Vec::<PathBuf>::new());

    write(there, ".claude/skills/kept/SKILL.md", "better");
    write(there, ".claude/skills/new/run.sh", "new");
    write(there, &setting.memory(), "learned");
    write(there, ".zshrc", "changed");
    let brought = setting.bring_back();

    let expected = [
        &setting.memory(),
        ".claude/skills/kept/SKILL.md",
        ".claude/skills/new/run.sh",
    ];
    assert_eq!(brought, expected.map(PathBuf::from));
    assert_eq!(read(here, ".claude/skills/kept/SKILL.md"), "better");
    assert_eq!(read(here, &setting.memory()), "learned");
    assert_ne!(read(here, ".zshrc"), "changed");
}

#[test]
fn what_the_user_deletes_here_does_not_come_back_from_there() {
    let setting = Setting::new();
    setting.send(&[]);
    fs::remove_dir_all(setting.macs.here.join(".claude/skills/old")).unwrap();
    write(&setting.macs.there, ".claude/skills/kept/SKILL.md", "left");

    let sent = setting.send(&[]);

    assert_eq!(sent.brought, [Path::new(".claude/skills/kept/SKILL.md")]);
    let skills = |home: &Path| fs::read_dir(home.join(".claude/skills")).unwrap().count();
    assert_eq!(skills(&setting.macs.here), 1);
    assert_eq!(skills(&setting.macs.there), 1);
}

#[test]
fn what_the_host_had_of_its_own_is_kept_aside_there() {
    let setting = Setting::new();
    let there = &setting.macs.there;
    write(there, ".claude/skills/mine/SKILL.md", "the host's");
    write(there, ".claude/history.jsonl", "the host's");

    let sent = setting.send(&[]);

    assert_eq!(sent.kept_aside, [Path::new(".claude/skills")]);
    let kept = setting.macs.folder(there).join("replaced");
    let kept = fs::read_dir(kept).unwrap().next().unwrap().unwrap().path();
    assert_eq!(read(&kept, ".claude/skills/mine/SKILL.md"), "the host's");
    assert_eq!(read(there, ".claude/skills/kept/SKILL.md"), "kept");
    assert_eq!(read(there, ".claude/history.jsonl"), "the host's");
    write(there, ".claude/skills/mine/SKILL.md", "again");
    assert_eq!(setting.send(&[]).kept_aside, Vec::<PathBuf>::new());
}

#[test]
fn a_home_closed_to_others_there_stays_so() {
    let setting = Setting::new();
    let there = &setting.macs.there;
    fs::set_permissions(there, fs::Permissions::from_mode(0o700)).unwrap();

    setting.send(&[]);

    assert!(there.join(".claude/skills/kept").exists());
    assert_eq!(permissions(there), 0o700);
}

#[test]
fn a_project_the_settings_name_keeps_its_history_and_its_sessions_work() {
    let setting = Setting::new();
    let (here, there) = (&setting.macs.here, &setting.macs.there);
    std::os::unix::fs::symlink(&setting.root, here.join(".claude/skills/shared")).unwrap();
    let git_dir = there.join("my project/.git");

    setting.send(&[]);
    assert!(there.join("my project/lib.rs").exists());
    assert!(!git_dir.exists());

    write(there, "my project/lib.rs", "a session's work");
    write(here, "my project/new.rs", "sent by its own way");
    setting.send(&[&setting.root]);
    assert_eq!(read(there, "my project/lib.rs"), "a session's work");
    assert!(!there.join("my project/new.rs").exists());
}

#[test]
fn dotfiles_kept_elsewhere_lead_somewhere_there_too() {
    let setting = Setting::new();
    let (here, there) = (&setting.macs.here, &setting.macs.there);
    write(here, "dotfiles/gitconfig", "[user]\n\tname = Me\n");
    fs::rename(here.join(".claude"), here.join("dotfiles/claude")).unwrap();
    write(here, "dotfiles/claude/.credentials.json", "secret");
    for (link, target) in [(".gitconfig", "gitconfig"), (".claude", "claude")] {
        let target = Path::new("dotfiles").join(target);
        std::os::unix::fs::symlink(target, here.join(link)).unwrap();
    }

    setting.send(&[]);

    assert_eq!(read(there, ".gitconfig"), read(here, "dotfiles/gitconfig"));
    assert_eq!(read(there, ".claude/skills/kept/SKILL.md"), "kept");
    assert!(!there.join(".claude/.credentials.json").exists());
    write(there, ".claude/skills/kept/SKILL.md", "better");
    write(there, ".claude/commands/new.md", "new");
    setting.bring_back();
    assert_eq!(read(here, ".claude/skills/kept/SKILL.md"), "better");
    assert_eq!(read(here, ".claude/commands/new.md"), "new");
    assert!(here.join(".claude").is_symlink());
}
