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

/// Band edges in Hz, the ONE source of the band definition: the Surrey generator (`examples/surrey_gen.rs`) takes
/// its polar and diffuse bands from these, and the band splitter crosses over at the interior ones.
pub const BAND_EDGES_HZ: [f32; N_BANDS + 1] = [100.0, 210.0, 595.0, 1414.0, 2828.0, 5657.0, 16000.0];

/// Band centre frequencies in Hz: the geometric means of [`BAND_EDGES_HZ`] (the test `band_centres_are_the_geometric_means_of_the_edges`
/// keeps them in step).
pub const BAND_CENTERS_HZ: [f32; N_BANDS] = [144.9, 353.5, 917.2, 1999.7, 3999.7, 9513.8];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn band_centres_are_the_geometric_means_of_the_edges() {
        for b in 0..N_BANDS {
            let want = libm::sqrtf(BAND_EDGES_HZ[b] * BAND_EDGES_HZ[b + 1]);
            assert!(
                (BAND_CENTERS_HZ[b] / want - 1.0).abs() < 1e-3,
                "band {b}: centre {} vs geometric mean {want}",
                BAND_CENTERS_HZ[b]
            );
        }
        assert!(BAND_EDGES_HZ.windows(2).all(|w| w[0] < w[1]), "edges ascend");
    }
}
