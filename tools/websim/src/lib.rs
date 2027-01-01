//! `prisme-websim`: the Pr1sme simulator in a web page (ADR-0010, tier 1, like `tools/sim`).
//!
//! The launcher and the apps built for `wasm32-unknown-unknown`; the page (`site/sim/`) draws
//! the frames on a `<canvas>`, sends keys, touches and the keypad's taps, keeps the files in
//! `localStorage`, and calls [`web::Simulator::step`] when time passes. Giac (C++) and the
//! Python interpreter (a child process) are not in this build: the CAS and Python apps say so.
//!
//! Build: `tools/websim/build.sh` (see `tools/websim/README.md`).

pub mod core;
pub mod files;
pub mod keypad;
// The PC keyboard table, shared with the desktop simulator (a file of its own there, without
// winit types).
#[path = "../../sim/src/pckeys.rs"]
pub mod pckeys;
pub mod web;
