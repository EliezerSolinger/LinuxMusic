//! One test binary for this crate (consolidated: one link instead of one per file).
//! Each module is a former tests/<name>.rs; the shared helpers stay where they were.
mod basics;
#[path = "../common/mod.rs"]
mod common;
mod gestures;
mod history;
mod marks;
mod midimap;
mod mirror;
mod note_effects;
mod performance;
mod rules;
mod upgrade_4000g;
