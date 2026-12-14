//! The coupling stage (docs/lm-modeling-architecture.md 2.4): the bridge as one shared admittance that couples the
//! strings (Weinreich's two-stage decay, detuned unisons), and the sympathetic resonance of idle elements with the
//! sleeping-element rule.

pub mod bridge;
pub mod stage_feedback;
pub mod sympathetic;
pub mod unison;

pub use bridge::{BridgeCoupling, BridgeParams};
pub use sympathetic::{SleepGate, SleepParams, SympatheticBank};
pub use unison::{Unison, UnisonParams, una_weights};
