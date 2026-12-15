//! LM Performer: the performance interpreter of the physically modelled instruments
//! (`docs/lm-performer-architecture.md`).
//!
//! Written notes go in, physical gestures come out: the performer decides which string and fret a note sounds on,
//! which technique it gets (legato, slide, muting, ghost, finger or stroke), and when, with a fixed-seed humaniser.
//! It outputs plain numbers in musical-physical units; the instrument model turns them into sound.
//!
//! Rules of this crate, binding on every module:
//!
//! * a leaf: no host types, no DSP, no other crate of ours;
//! * nothing allocates after construction (fixed arrays, bounded queues, counter-based dice with no sequential state);
//! * deterministic: the same notes, setup, profile, amount and seed give the same plan, bit for bit.
//!
//! The [`testkit`] module (phrase builders, plan dump) is compiled for this crate's own tests and for crates that enable
//! the `testkit` feature in their dev-dependencies; it is not part of the shipping build.

pub mod action;
pub mod core;
pub mod family;
pub mod fretted;
pub mod score;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod time;
pub mod vocab;

#[cfg(test)]
mod alloc_guard;

pub use crate::core::profile::{Amount, Profile, ProfileId};
pub use crate::core::rng::{Dice, Stream};
pub use action::{Action, ActionQueue, QueueFull};
pub use core::Performer;
pub use core::horizon::MAX_HORIZON;
pub use family::{Family, Step};
pub use score::{ExprSummary, ScoreMidi, ScoreNote, Window};
pub use time::{SampleTime, TempoView};
pub use vocab::{Articulation, ArticulationLane, Curve, Direction, Directive, Finger, NoteRef, PedalMove, Ramp};
