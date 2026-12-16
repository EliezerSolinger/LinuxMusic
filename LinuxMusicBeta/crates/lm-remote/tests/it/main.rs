//! One test binary for this crate (consolidated: one link instead of one per file).
//! Each module is a former tests/<name>.rs; the shared helpers stay where they were.
mod bandwidth;
mod client_midi;
#[path = "../common/mod.rs"]
mod common;
mod files;
mod freeze;
mod isolation;
mod measure;
mod plugins;
mod remote;
mod throughput;
mod transfers;
