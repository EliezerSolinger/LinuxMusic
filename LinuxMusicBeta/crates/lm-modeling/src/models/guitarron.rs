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
//! The strings: `components::NYLON_WOUND_GUITARRON`, one mixed set: the three lowest-pitched strings wound metal, the
//! three highest nylon (`top_count` 3). Every value in it is a [guess] at a reference scale of 0.90 m (the scale is
//! not published here). Not here: the string lengths (the scale stays `None`), the body and its radiation (acoustic
//! stage), the mics.

use crate::Family;
use crate::components::NYLON_WOUND_GUITARRON;
use crate::model_preset::{ModelPreset, Pick};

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
    strings: Pick::Use(&NYLON_WOUND_GUITARRON),
    controls: Some(super::ACOUSTIC_CONTROLS),
    ..ModelPreset::root("bass.guitarron", "Guitarrón", Family::Bass)
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{StringMaterial, Winding};
    use crate::preset::Resolve;

    #[test]
    fn the_three_lowest_strings_are_wound_and_the_three_highest_nylon() {
        let s = GUITARRON.resolve().strings;
        assert!(s.is_mixed());
        assert_eq!(s.top_count, 3);
        let n = TUNING.len();
        // pitch order: the lowest string first (A1 D2 G2 A2 C3 E3 sorted by frequency)
        for i in 0..3 {
            let w = s.for_string(i, n);
            assert_eq!((w.material, w.winding), (StringMaterial::NickelWound, Winding::Round), "string {i}");
        }
        for i in 3..6 {
            let t = s.for_string(i, n);
            assert_eq!((t.material, t.winding), (StringMaterial::Nylon, Winding::Plain), "string {i}");
            assert!(t.linear_density_kg_m < s.linear_density_kg_m, "nylon is lighter than the wound");
        }
    }

    #[test]
    fn the_nylon_tension_is_mersenne_at_a2_on_the_reference_scale() {
        let top = GUITARRON.resolve().strings.top_set();
        let want = f64::from(top.linear_density_kg_m) * (2.0 * 0.90 * 110.0f64).powi(2);
        assert!((f64::from(top.tension_n) - want).abs() / want < 0.01, "{} vs {want}", top.tension_n);
    }
}
