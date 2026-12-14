//! The DSP core of the ZynAddSubFX port (docs/zyn-port-plan.md, docs/zyn-architecture.md): the pieces the three
//! engines (ADDsynth, SUBsynth, PADsynth) and the effects are built from.
//!
//! Ported from ZynAddSubFX 2.4.4 (GPL-2.0-or-later, the copy kept in `refs/zynaddsubfx`) with "inspired" fidelity: the
//! parameter semantics (the 0..127 integers of the original, so the 1,318 `.xiz` presets map one to one) and the
//! sound are the original's, the defects listed in docs/zyn-architecture.md are not.
//!
//! # Rules every piece follows
//!
//! * `f32`, deterministic (`libm` for the transcendental functions, an own generator for the dice: no global state);
//! * nothing allocates after construction: constructors (and [`oscil::OscilGen::prepare`]) are for the
//!   off-audio-thread build, `process`/`out`/`get` are real-time safe;
//! * **block-size invariant**: nothing depends on how the host cuts the audio. The original ran its envelopes, LFOs and
//!   filter coefficients once per buffer; here a *control step* is a number of seconds the caller passes (the
//!   engine's fixed grid, [`CONTROL_GRID`] samples) to the envelope and the LFO, and the filters recompute their
//!   coefficients on an internal grid of [`CONTROL_GRID`] samples counted from their own start, smoothing what the
//!   caller sets, so the output is identical for any block size (as long as the caller sets parameters on its own
//!   fixed grid, as lm-plugin's instrument does);
//! * subnormals flushed and non-finite values cleared in every recursive state.

#[macro_use]
mod macros;

pub mod analog_filter;
pub mod envelope;
pub mod filter;
pub mod fx;
pub mod formant_filter;
pub mod lfo;
pub mod oscil;
pub mod resonance;
pub mod rng;
pub mod sv_filter;
pub mod unison;
pub mod add;
pub mod halfband;
pub mod kit;
pub mod note;
pub mod pad;
pub mod pad_note;
pub mod sub;
pub mod params;
pub mod util;
pub mod waveshape;
pub mod xiz;

pub use analog_filter::AnalogFilter;
pub use envelope::{Envelope, EnvelopeParams};
pub use filter::{Filter, FilterParams};
pub use formant_filter::FormantFilter;
pub use lfo::{Lfo, LfoParams};
pub use oscil::{OscilGen, OscilParams};
pub use resonance::Resonance;
pub use rng::Rng;
pub use sv_filter::SvFilter;
pub use kit::{Built, Note};
pub use note::{Controls, TICK};
pub use unison::{Unison, UnisonVoices};

/// The most points an envelope has (`MAX_ENVELOPE_POINTS`)
pub const MAX_ENVELOPE_POINTS: usize = 40;
/// The envelope level in dB that means silence (`MIN_ENVELOPE_DB`)
pub const MIN_ENVELOPE_DB: f32 = -400.0;
/// The most stages (cascaded filters, 12 dB/oct each for the 2-pole types) a filter has (`MAX_FILTER_STAGES`)
pub const MAX_FILTER_STAGES: usize = 5;
/// The vowels of a formant filter
pub const FF_MAX_VOWELS: usize = 6;
/// The formants of a vowel
pub const FF_MAX_FORMANTS: usize = 12;
/// The positions of a formant filter's vowel sequence
pub const FF_MAX_SEQUENCE: usize = 8;
/// The harmonics an oscillator's editor sets (`MAX_AD_HARMONICS`)
pub const MAX_AD_HARMONICS: usize = 128;
/// The points of the resonance curve (`N_RES_POINTS`)
pub const N_RES_POINTS: usize = 256;
/// The default length of an oscillator's wave table (`OSCIL_SIZE`)
pub const OSCIL_SIZE: usize = 1024;
/// The grid, in samples, on which filters recompute their coefficients and the engines step envelopes and LFOs
pub const CONTROL_GRID: usize = 16;

/// A recursive state made safe: subnormals to zero, non-finite to zero
#[inline]
pub(crate) fn flush(x: f32) -> f32 {
    if x.abs() < 1.0e-20 || !x.is_finite() { 0.0 } else { x }
}

/// dB to a linear amplitude (`dB2rap`)
#[inline]
pub fn db_to_rap(db: f32) -> f32 {
    libm::expf(db * (core::f32::consts::LN_10 / 20.0))
}

/// A linear amplitude to dB (`rap2dB`)
#[inline]
pub fn rap_to_db(rap: f32) -> f32 {
    20.0 * libm::log10f(rap)
}
