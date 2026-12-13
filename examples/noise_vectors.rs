//! Test vectors for the phone's Noise channel (specs/relay.md §4, §10), from `snow`:
//! `cargo run --example noise_vectors > tests/js/noise_vectors.json`.

#[path = "noise_vectors/vectors.rs"]
mod vectors;

fn main() {
    let vectors = serde_json::to_string_pretty(&vectors::generate()).expect("vectors serialize");
    println!("{vectors}");
}
