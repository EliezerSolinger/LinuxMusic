//! Control logic that sits between the host's events and the chain (docs/lm-modeling-architecture.md 2.5, 4.17):
//! which articulation a note gets ([`articulation`]), what the pedals do to the dampers ([`pedal`]), and the table
//! of sounding notes that carries MPE per-note pitch, pressure and timbre to the element ([`mpe`]).
//!
//! Everything here is plain data and allocation-free after `new`; none of it knows the host's event types (the
//! plugin crate maps them), so models and the lab can drive it with plain numbers.

pub mod articulation;
pub mod mpe;
pub mod pedal;

pub use articulation::{
    Articulation, ArticulationMap, ArticulationSelector, ArticulationSet, AutoRules, NoteFacts, Resolution,
};
pub use mpe::{Expr, IdentityRouter, NoteSlot, NoteTable};
pub use pedal::Pedals;

/// The pitch of a key in Hz: equal temperament, A4 = 440 Hz at key 69.
#[inline]
pub fn key_hz(key: u8) -> f32 {
    440.0 * libm::exp2f((f32::from(key) - 69.0) / 12.0)
}
