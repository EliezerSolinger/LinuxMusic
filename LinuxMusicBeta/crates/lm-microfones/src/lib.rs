//! The virtual microphone engine (`docs/lm-modeling-architecture.md` 1 and 2.9, `docs/microphone-simulation.md`).
//!
//! Depends on `lm-dsp` only; knows nothing of instruments, plugins or the project. Pure and deterministic: all
//! maths goes through `libm`, nothing allocates after `new`.
//!
//! * [`pattern`]: the analytic first-order family `a + (1 - a) cos(theta)`, per band.
//! * [`proximity`]: the near-field term `1 + 1/(j k r)` and a real-time filter for it.
//! * [`model`]: the data of a mic model (settings, electronics, provenance), all `'static` constants.
//! * [`engine`]: [`MicEngine`], which combines arrivals (direct path plus images) into one mono signal.
//!
//! Convention for every direction in this crate: a direction is a unit vector in the world frame that points
//! FROM the mic TO the sound source (the direction the sound comes from). The mic angle `theta` is the angle
//! between the mic axis and that vector.
#![allow(clippy::excessive_precision)]

pub mod electronics;
pub mod engine;
pub mod filters;
pub mod models;
pub mod model;
pub mod pattern;
pub mod proximity;
pub mod rate;

pub use electronics::ElectronicsChain;
pub use engine::{Arrival, MicEngine};
pub use filters::{BandSplitter, ResponseEq};
pub use model::{
    DataQuality, Electronics, MicKind, MicModel, MicSetting, Nonlinearity, PolarTable, Powering, ProxCurve, ResponsePoint,
};
pub use pattern::{BandPattern, FirstOrder, fit_first_order_a};
pub use proximity::{ProximityFilter, SPEED_OF_SOUND_M_S};
pub use rate::SampleRate;

/// Number of octave-ish bands of the per-band pattern tables (microphone-simulation.md 5.3: 4-6 bands).
pub const N_BANDS: usize = 6;

/// Band centre frequencies in Hz (125, 250-500, 1k, 2k, 4k, 8k+). **[guess]** edges to tune with the first data.
pub const BAND_CENTERS_HZ: [f32; N_BANDS] = [125.0, 354.0, 1000.0, 2000.0, 4000.0, 8000.0];
