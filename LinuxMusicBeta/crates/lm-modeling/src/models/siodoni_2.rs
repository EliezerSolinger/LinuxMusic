//! Siodoni Luthieria 2-string handmade bass (Brazil): a placeholder. Sources and confidence: docs/baixo-lm-models.md
//! section 6.
//!
//! Searches (Portuguese and English, the maker's name, Instagram, Mercado Livre) found no public page, scale, pickup or
//! tuning for this maker or this instrument. Only the brief is known: a 2-string bass, handmade, Brazil. Every field
//! below is therefore unset; nothing here is a spec. A two-string bass is rare; the string count is from the brief.
//! Needed from the maker: scale, string gauges and tuning, body wood and construction, pickup type and position, wiring.

use crate::Family;
use crate::model_preset::ModelPreset;

/// Number of strings **[brief]**.
pub const STRINGS: u8 = 2;
/// Scale length: unknown (no source). `None` until given by the maker or measured.
pub const SCALE_M: Option<f32> = None;

/// The Siodoni 2-string, a placeholder with its name and its string count only.
pub static SIODONI_2: ModelPreset = ModelPreset {
    maker: "Siodoni Luthieria",
    year: 0,
    blurb: "Handmade two-string bass, Brazil. Placeholder: no public specification found.",
    ..ModelPreset::root("bass.siodoni-2", "Siodoni 2-string", Family::Bass)
};
