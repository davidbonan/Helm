//! Files of this Mac given to an agent of a host by their path (specs/hosts.md §8).

use std::fs;
use std::time::Duration;

use helm::terminal::pane::Pane;

use crate::agent_watch_e2e::wait_until_within;
use crate::host_exchange_e2e::{read, write};
use crate::two_macs::{shown, FakeHelm, TwoMacs};

/// Its terminal echoes what it is given.
const READING: &str = "echo ready; exec cat > /dev/null";

struct Giving {
    macs: TwoMacs,
    pane: Pane,
    _helm: FakeHelm,
}

impl Giving {
    fn new() -> Self {
        let macs = TwoMacs::served();
        macs.agent(&macs.there, READING);
        macs.open("s1", &[]);
        let helm = macs.helm();
        let pane = macs.attach("s1", &helm);
        let giving = Self {
            macs,
            pane,
            _helm: helm,
        };
        giving.wait_for("ready");
        giving
    }

    fn paste(&self, text: &str) {
        let pasted = format!("\x1b[200~{text}\x1b[201~");
        self.pane.feed(pasted.as_bytes()).unwrap();
    }

    /// Until its terminal shows `text`, however it wraps it: all that it was given.
    fn wait_for(&self, text: &str) -> String {
        let given = || shown(&self.pane).replace('\n', "");
        let is_given = wait_until_within(Duration::from_secs(20), || given().contains(text));
        assert!(is_given, "{}", given());
        given()
    }
}

#[test]
fn a_dropped_file_is_there_before_its_path_and_a_key_never_is() {
    let giving = Giving::new();
    let here = &giving.macs.here;
    write(here, "Desktop/a shot.png", "shot");
    write(here, ".ssh/id_ed25519", "secret");

    let shot = format!("{}/Desktop/a\\ shot.png", here.display());
    let key = format!("{}/.ssh/id_ed25519", here.display());
    giving.paste(&format!("look at {shot} not {key}"));

    giving.wait_for("id_ed25519");
    assert_eq!(read(&giving.macs.there, "Desktop/a shot.png"), "shot");
    assert!(!giving.macs.there.join(".ssh/id_ed25519").exists());
}

#[test]
fn a_file_of_a_folder_only_this_mac_has_is_given_under_another_path() {
    let giving = Giving::new();
    let passing = tempfile::tempdir_in("/private/tmp").unwrap();
    write(passing.path(), "shot.png", "shot");

    let shot = passing.path().join("shot.png");
    giving.paste(&shot.to_string_lossy());

    let given = giving.wait_for("shot.png");
    assert!(!given.contains(&*shot.to_string_lossy()), "{given}");
    assert_eq!(uploaded_there(&giving.macs), b"shot");
}

#[test]
fn the_image_of_the_clipboard_is_given_as_a_file() {
    let giving = Giving::new();
    let image = "#!/bin/sh\necho '«data PNGf89504E47»'\n";
    giving.macs.program_here("osascript", image);

    giving.pane.feed(b"\x16").unwrap();

    giving.wait_for("clipboard.png");
    assert_eq!(uploaded_there(&giving.macs), b"\x89PNG");
}

#[test]
fn a_call_finds_the_file_of_this_mac_it_names_and_what_it_writes_comes_back() {
    let macs = TwoMacs::served();
    let script = r#"
HELM="$HOME/Library/Application Support/helm-dev/host/helm"
hook() { printf '{"hook_event_name":"%s","tool_name":"%s","tool_input":%s}' "$1" "$2" "$3" | "$HELM" hook; }
echo ready
read -r _
hook PreToolUse Bash '{"command":"cat ~/notes/a.md \"$HOME/.ssh/key\" > ~/new.md"}'
cat ~/notes/a.md
cat ~/.ssh/key || echo "no key"
mkdir -p ~/drafts; echo written > ~/drafts/b.md
hook PostToolUse Write "{\"file_path\":\"$HOME/drafts/b.md\"}"
read -r _
"#;
    macs.agent(&macs.there, script);
    write(&macs.here, "notes/a.md", "from this Mac");
    write(&macs.here, ".ssh/key", "secret");
    let work = macs.there.join("work");
    fs::create_dir(&work).unwrap();
    macs.open_in(&work, "s1", &[]);
    let helm = macs.helm();

    let pane = macs.attach("s1", &helm);

    let within = Duration::from_secs(20);
    let shows = |text: &str| wait_until_within(within, || shown(&pane).contains(text));
    assert!(shows("ready"));
    pane.feed(b"\n").unwrap();
    assert!(shows("from this Mac"), "{}", shown(&pane));
    assert!(shows("no key"), "{}", shown(&pane));
    let written = macs.here.join("drafts/b.md");
    assert!(wait_until_within(within, || written.exists()));
}

/// The one file helm copied there from no folder of the home.
fn uploaded_there(macs: &TwoMacs) -> Vec<u8> {
    let caches = macs.there.join("Library/Caches");
    let mut folders = vec![caches];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            if entry.path().is_dir() {
                folders.push(entry.path());
            } else {
                return fs::read(entry.path()).unwrap();
            }
        }
    }
    panic!("no file was copied there");
}
