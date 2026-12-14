//! Mexican guitarrón: an acoustic six-string bass placeholder. Sources and confidence: docs/baixo-lm-models.md
//! section 5.
//!
//! Known **[src: Wikipedia, Guitarrón mexicano; fetched]**: six strings, re-entrant tuning A1 D2 G2 C3 E3 A2; the
//! high three nylon and the low three wound metal; fretless; played by plucking two strings at a time in octaves with
//! the right hand; a very large, deep body with two angled back panels in a shallow V; cedar sides and back, tacote
//! top; loud enough acoustically for small venues. No scale length, no string lengths and no body dimensions were
//! published in the sources read: the museum entry for one instrument (43.5 x 18.75 x 12 in) is one maker's example,
//! not a spec. The scale is therefore `None` (see `SCALE_M`); the neck slot is left unset, so the root default scale
//! is NOT this instrument's (it is 0.6477 m, a guitar).
//!
//! Not here: the string lengths and sets (a nylon and wound-metal mixed set: no layer), the body and its radiation
//! (acoustic stage), the mics.

use crate::Family;
use crate::model_preset::ModelPreset;

/// Tuning, lowest first. Re-entrant: the pitch is not monotonic along the strings **[src]**.
pub const TUNING: [&str; 6] = ["A1", "D2", "G2", "C3", "E3", "A2"];
/// Scale length: not published in the sources read. `None` until measured on an instrument or from a builder's
/// specification.
pub const SCALE_M: Option<f32> = None;

/// The guitarrón, a placeholder with only its acoustic controls and its name.
pub static GUITARRON: ModelPreset = ModelPreset {
    maker: "",
    year: 0,
    blurb: "Mexican six-string acoustic bass, re-entrant tuning, played in octaves. Placeholder: specs not measured.",
    controls: Some(super::ACOUSTIC_CONTROLS),
    ..ModelPreset::root("bass.guitarron", "Guitarrón", Family::Bass)
};
