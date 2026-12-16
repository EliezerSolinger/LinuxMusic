//! One test binary for this crate (consolidated: one link instead of one per file).
//! Each module is a former tests/<name>.rs; the shared helpers stay where they were.
#[path = "../common/mod.rs"]
mod common;
mod compile;
mod expression;
mod lookahead;
mod midimap;
mod modulators;
mod stretch;
mod v8;
