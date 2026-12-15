//! One test binary for this crate (consolidated: one link instead of one per file).
//! Each module is a former tests/<name>.rs; the shared helpers stay where they were.
mod ab;
mod behaviour;
#[path = "../measure/mod.rs"]
mod measure;
mod unit;
