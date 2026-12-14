//! The acoustic stage (docs/lm-modeling-architecture.md 2.9, 4.14): the body's mechanics (plate modes, the air
//! cavity's Helmholtz resonance coupled to the top, the back), its radiation zones, and up to four virtual mics.
//!
//! * [`state`]: the mechanics as an exact discrete state-space system (stable, passive).
//! * [`cavity`]: the air cavity, `K = K_a g g^T` with the Helmholtz frequency.
//! * [`plate`]: [`AcousticBody`] (a [`crate::Body`] with [`radiation::N_ZONES`] zones) and the presets.
//! * [`radiation`]: zone kinds and geometry.
//! * [`mics`]: [`MicStage`] (an [`crate::Acoustic`] stage over `lm-microfones`' engine) and the mic placements.
//!
//! The direct (DI / piezo) output is the bridge force itself: [`direct_out`].

pub mod cavity;
pub mod mics;
pub mod plate;
pub mod radiation;
pub mod state;

pub use cavity::Cavity;
pub use mics::{MicPlacement, MicStage, MicStageParams};
pub use plate::{AcousticBody, AcousticBodyParams, PlateMode, presets};
pub use radiation::{N_ZONES, ZoneGeom, ZoneKind, standard_zones};

/// The direct output: the bridge force scaled by `gain`, sample by sample (no body, no latency). A piezo-like
/// pickup of the bridge force is this path; it is independent of the body's state by design.
pub fn direct_out(bridge: &[f32], gain: f32, out: &mut [f32]) {
    for (o, b) in out.iter_mut().zip(bridge.iter()) {
        *o = if b.is_finite() { gain * b } else { 0.0 };
    }
}
