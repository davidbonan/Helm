//! Codex's TUI as it starts in a canary's pane.

use helm::terminal::pane::Pane;

use crate::agent_pane::{screen, settled};
use crate::canary::check;

/// The trust screen's button: never pressed, it writes the user's config.
const TRUST: &str = "Trust and continue";
/// Preselected at each launch while an update exists: Enter would install it.
const UPDATE: &str = "Update now";
const ESC: &[u8] = b"\x1b";

/// Once a Codex just launched takes a prompt, the update it offers skipped.
pub fn ready(pane: &Pane) -> Result<(), String> {
    check(settled(pane), "Codex's TUI never settled")?;
    check(
        !screen(pane).contains(TRUST),
        "the scratch repo asks for trust: run from a folder Codex trusts",
    )?;
    if screen(pane).contains(UPDATE) {
        pane.input(ESC).unwrap();
        check(settled(pane), "Codex's TUI never settled")?;
    }
    check(
        !screen(pane).contains(UPDATE),
        "Codex still offers its update",
    )
}
