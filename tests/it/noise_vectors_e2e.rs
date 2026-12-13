//! Keeps `tests/js/noise_vectors.json` equal to what `snow` produces, and runs the
//! `relay.js` tests against it when `node` is installed (specs/relay.md §10).

use std::path::Path;
use std::process::Command;

#[path = "../../examples/noise_vectors/vectors.rs"]
mod vectors;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

#[test]
fn the_checked_in_vectors_are_what_snow_produces() {
    let text = std::fs::read_to_string(Path::new(ROOT).join("tests/js/noise_vectors.json"))
        .expect("tests/js/noise_vectors.json");
    let checked_in: serde_json::Value = serde_json::from_str(&text).expect("vectors are JSON");
    assert!(
        checked_in == vectors::generate(),
        "stale vectors: cargo run --example noise_vectors > tests/js/noise_vectors.json"
    );
}

#[test]
fn relay_js_passes_its_node_tests() {
    let Ok(output) = Command::new("node")
        .args(["--test", "tests/js/*.test.mjs"])
        .current_dir(ROOT)
        .output()
    else {
        eprintln!("node not found: tests/js skipped");
        return;
    };
    assert!(
        output.status.success(),
        "node --test tests/js failed:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
