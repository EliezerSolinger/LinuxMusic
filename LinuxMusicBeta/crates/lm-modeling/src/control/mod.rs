//! Control logic that sits between the host's events and the chain (docs/lm-modeling-architecture.md 2.5, 4.17):
//! which articulation a note gets ([`articulation`]), what the pedals do to the dampers ([`pedal`]), and the table
//! of sounding notes that carries MPE per-note pitch, pressure and timbre to the element ([`mpe`]).
//!
//! Everything here is plain data and allocation-free after `new`; none of it knows the host's event types (the
//! plugin crate maps them), so models and the lab can drive it with plain numbers.

pub mod articulation;
pub mod damper;
pub mod fingering;
pub mod fretting;
pub mod mpe;
pub mod noises;
pub mod pedal;
pub mod strum;
pub mod tremolo;

pub use fingering::{Fingering, FingeringWeights};
pub use strum::{Direction, StrumConfig, StrumPluck};
pub use tremolo::{TremoloBridge, TremoloConfig, TremoloString};
pub mod piano_pedals;

pub use articulation::{
    Articulation, ArticulationHint, ArticulationMap, ArticulationSelector, ArticulationSet, AutoRules, NoteFacts,
    Resolution,
};
pub use damper::{Damper, DamperParams, has_damper};
pub use piano_pedals::{DamperRack, PianoPedals};
pub use fretting::{FretState, FrettingConfig, FrettingHand, Vibrato, VibratoKind};
pub use mpe::{CHANNELS, Expr, Fingered, FingeringPolicy, IdentityRouter, NoteSlot, NoteTable, StringChannels};
pub use noises::{NoiseConfig, NoiseController, winding_pitch_m};
pub use pedal::Pedals;

pub use crate::resonate::TuningGrid;

/// The pitch of a key in Hz on the default grid: equal temperament, A4 = 440 Hz at key 69.
#[inline]
pub fn key_hz(key: u8) -> f32 {
    key_hz_in(&TuningGrid::EQUAL, key)
}

/// The pitch of a key in Hz on the project's tuning grid (A4, temperament, stretch): the same grid the waveguide's
/// design table is built on, so a note-on lands on a node.
#[inline]
pub fn key_hz_in(grid: &TuningGrid, key: u8) -> f32 {
    grid.key_hz(i32::from(key)) as f32
}
