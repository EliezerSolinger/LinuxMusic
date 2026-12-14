//! Analysis of rendered and recorded notes (6.2). Offline, f64.
//!
//! - [`fft`]: a small f64 complex FFT.
//! - [`wav`]: WAV reading and writing (`hound`).
//! - [`partials`]: precise peak frequency (DTFT refinement), STFT peak picking with parabolic interpolation,
//!   McAulay-Quatieri tracking, the sliding single-bin envelope.
//! - [`inharm`]: YIN f0, `f0` and `B` by the partial search and regression, the `B(note)` curve fit.
//! - [`t60`]: T60 per partial (with the double decay by AIC), Schroeder backward integration.
//! - [`body_ir`]: deconvolution by a known excitation, minimum-phase split, modal extraction.
//! - [`attack`]: the one attack estimator (analytic-signal envelope, 10 to 90 % rise) for recordings and renders.
//! - [`transient`]: onset, sustain model by joint least squares, transient = attack minus sustain.
//!
//! Not done: ESPRIT / vector fitting for overlapping modes (peak picking is used), see the report.

pub mod attack;
pub mod body_ir;
pub mod fft;
pub mod inharm;
pub mod partials;
pub mod t60;
pub mod transient;
pub mod wav;
