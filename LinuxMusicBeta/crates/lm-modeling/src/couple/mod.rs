//! The coupling stage (docs/lm-modeling-architecture.md 2.4): the bridge as one shared admittance that couples the
//! strings (Weinreich's two-stage decay, detuned unisons), and the sympathetic resonance of idle elements with the
//! sleeping-element rule.

pub mod bridge;
pub mod sympathetic;

pub use bridge::{BridgeCoupling, BridgeParams};
pub use sympathetic::{SleepGate, SleepParams, SympatheticBank};
