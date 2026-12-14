//! Fender Jazz Bass V, 5-string (the American Professional II class, a current production model). Sources and
//! confidence: docs/baixo-lm-models.md section 7.
//!
//! * 5 strings, B0 E1 A1 D2 G2 (`TUNING`), 34 in scale (0.8636 m) **[listing: Musician's Friend, Fender product
//!   pages list 34 in]**. 20 frets **[guess]**: the layer's count; the 5-string's fret count was not confirmed.
//! * Nut 1.875 in (47.6 mm) **[listing: most Jazz Bass V listings, incl. a Reverb listing of the American Pro II]**.
//!   One retailer quotes 1.5 in (38.1 mm) for the same model, and a Fender spec summary in a search result gave the
//!   same 1.5 in: not accepted, since five strings cannot fit 1.5 in at the 19 mm bridge spacing (about 9.5 mm
//!   between the strings at the nut). Fingerboard radius 9.5 in (241 mm) **[listing: Fender Player and American
//!   Pro II Jazz Bass V]**. String spacing at the bridge **[guess]** 19 mm; the components have no field for it.
//! * Pickups: two V-Mod II single coils **[src: Fender listing, via Sweetwater]**. Their DCR, inductance and
//!   magnets were not found: the classic Jazz '60s single-coil layers stand in **[guess]** (`JAZZ_SETUP`,
//!   91 mm apart, bridge at 0.09 and neck at 0.195 of the scale, the same as the '60s model).
//! * Electronics: volume, volume and one master tone, passive **[listing: zZounds spec, "Volume 1 (Middle Pickup),
//!   Volume 2 (Bridge Pickup), Master Tone"; the passive reading is an inference]**. The wiring is the Jazz's
//!   `JAZZ_WIRING` (250k audio pots); the tone capacitor **[guess]**.
//! * Body alder **[guess]**; bridge the steel plate of the Precision layer **[guess]**.
//! * Strings: 45-65-85-105-130 round-wound nickel, the set in `components::ROUNDWOUND_NICKEL_5_045_130`. Its
//!   per-string gauges, tensions and inharmonicity are in docs/baixo-lm-models.md 7.4.

use super::rig;
use crate::ControlSpec;
use crate::Family;
use crate::components::{
    BODY_SOLID_ALDER_BASS, BRIDGE_FENDER_BASS_STEEL, JAZZ_SETUP, NECK_MAPLE_BASS_34_20, NeckDefO, PickupRig,
    ROUNDWOUND_NICKEL_5_045_130,
};
use crate::model_preset::{ModelPreset, Pick};
use crate::pickup::presets::JAZZ_WIRING;
use crate::preset::Layer;

/// Scale length, metres (34 in) **[listing]**.
pub const SCALE_M: f32 = 0.8636;
/// Number of strings.
pub const STRINGS: usize = 5;
/// Open-string tuning, lowest first.
pub const TUNING: [&str; STRINGS] = ["B0", "E1", "A1", "D2", "G2"];
/// Gauges of the strings in inches, lowest first **[listing: the 45-130 set's gauges; the 85 in is the brief's]**.
pub const GAUGES_IN: [f32; STRINGS] = [0.130, 0.105, 0.085, 0.065, 0.045];
/// Nut width, millimetres, 1.875 in **[listing]**.
pub const NUT_WIDTH_MM: f32 = 47.6;
/// Fingerboard radius, millimetres, 9.5 in **[listing]**.
pub const FINGERBOARD_RADIUS_MM: f32 = 241.0;
/// String spacing at the bridge, millimetres **[guess]** (no field carries it: a gap in the docs).
pub const BRIDGE_SPACING_MM: f32 = 19.0;
/// Bridge pickup centre from the bridge, fraction of the scale **[guess]: the '60s layout's**.
pub const BRIDGE_POS: f32 = 0.09;
/// Neck pickup centre: 91 mm from the bridge one over the scale **[guess: spacing as the '60s]**.
pub const NECK_POS: f32 = 0.1954;

/// The Jazz Bass V's neck: the Precision's maple neck with the 1.875 in nut and the 9.5 in radius.
pub static JAZZ_V_NECK: Layer<NeckDefO> = Layer::over(
    "neck-jazz-v",
    &NECK_MAPLE_BASS_34_20,
    NeckDefO {
        nut_width_mm: Some(NUT_WIDTH_MM),
        fingerboard_radius_mm: Some(FINGERBOARD_RADIUS_MM),
        ..NeckDefO::NONE
    },
);

/// The two pickups and the passive volume-volume-tone wiring: the Jazz layout, the components' setup. The V-Mod II
/// values are not published (the layer is a stand-in, marked in the docs).
pub static JAZZ_V_RIG: PickupRig = rig(&JAZZ_SETUP, &JAZZ_WIRING);

/// The Jazz Bass V, 5-string. A root model: its own strings, pickups, body, neck and bridge; no preamp.
pub static JAZZ_BASS_V: ModelPreset = ModelPreset {
    maker: "Fender",
    year: 1990,
    blurb: "Five strings B0 to G2, two single coils, volume, volume and one tone, 34 in scale. The low B is the reason.",
    strings: Pick::Use(&ROUNDWOUND_NICKEL_5_045_130),
    pickups: Pick::Use(&JAZZ_V_RIG),
    body: Pick::Use(&BODY_SOLID_ALDER_BASS),
    neck: Pick::Use(&JAZZ_V_NECK),
    bridge: Pick::Use(&BRIDGE_FENDER_BASS_STEEL),
    controls: Some(ControlSpec::ELECTRIC),
    ..ModelPreset::root("bass.jazz-v", "Jazz Bass V", Family::Bass)
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::{Resolve, Resolved};

    /// Newtons per pound-force.
    const N_PER_LBF: f64 = 4.448_222;

    /// Equal-temperament frequency of a note name such as "B0" or "G2" (A4 = 440 Hz).
    fn hz(note: &str) -> f64 {
        let b = note.as_bytes();
        let pc = match b[0] {
            b'C' => 0,
            b'D' => 2,
            b'E' => 4,
            b'F' => 5,
            b'G' => 7,
            b'A' => 9,
            b'B' => 11,
            _ => panic!("note {note}"),
        };
        let midi = (i32::from(b[1] - b'0') + 1) * 12 + pc;
        440.0 * 2f64.powf(f64::from(midi - 69) / 12.0)
    }

    #[test]
    fn every_root_field_is_set() {
        let p = JAZZ_BASS_V.resolve();
        assert_ne!(p.strings, <crate::components::StringSet as Resolved>::ROOT, "strings");
        assert_ne!(p.neck, <crate::components::NeckDef as Resolved>::ROOT, "neck");
        assert_ne!(p.body, <crate::components::BodyDef as Resolved>::ROOT, "body");
        assert_ne!(p.bridge, <crate::components::BridgeDef as Resolved>::ROOT, "bridge");
        assert!(p.preamp.is_none(), "passive");
        assert_eq!(p.pickups.used().len(), 2);
        for pk in p.pickups.used() {
            assert_ne!(pk.def, <crate::components::PickupDef as Resolved>::ROOT, "pickup");
        }
    }

    #[test]
    fn pickups_are_inside_the_scale_bridge_first_and_91_mm_apart() {
        let p = JAZZ_BASS_V.resolve();
        let used = p.pickups.used();
        for pk in used {
            assert!(pk.position > 0.0 && pk.position < 1.0, "position {}", pk.position);
        }
        assert!(used[0].position < used[1].position, "bridge first");
        let gap_m = (used[1].position - used[0].position) * SCALE_M;
        assert!((gap_m - 0.091).abs() < 0.0005, "spacing {gap_m} m");
    }

    #[test]
    fn the_neck_has_the_five_string_nut_and_the_9_5_inch_radius() {
        let n = JAZZ_BASS_V.resolve().neck;
        assert!((n.nut_width_mm - NUT_WIDTH_MM).abs() < 1e-4);
        assert!((n.fingerboard_radius_mm - 241.0).abs() < 1e-3);
        assert!((n.scale_length_m - SCALE_M).abs() < 1e-4);
        // a five-string nut must leave room: at least 9 mm between the outer strings' neighbours at the nut
        assert!(n.nut_width_mm / (STRINGS as f32 - 1.0) >= 9.0);
    }

    #[test]
    fn open_strings_are_b0_e1_a1_d2_g2() {
        let want = [30.868, 41.203, 55.000, 73.416, 97.999];
        for (i, note) in TUNING.iter().enumerate() {
            let f = hz(note);
            assert!((f - want[i]).abs() < 0.01, "{note}: {f} Hz, want {}", want[i]);
        }
        assert!(TUNING.windows(2).all(|w| hz(w[0]) < hz(w[1])), "lowest first");
    }

    #[test]
    fn per_string_tensions_are_mersenne_and_inside_the_published_range() {
        let s = JAZZ_BASS_V.resolve().strings;
        let d_low = f64::from(s.gauge_mm);
        assert!((d_low - f64::from(GAUGES_IN[0]) * 25.4).abs() < 0.01, "lowest string gauge");
        // the set's tension is the lowest string's Mersenne tension at its pitch on this scale
        let want = f64::from(s.linear_density_kg_m) * (2.0 * f64::from(SCALE_M) * hz(TUNING[0])).powi(2);
        assert!((f64::from(s.tension_n) - want).abs() / want < 0.01, "{} vs {want}", s.tension_n);
        for (i, note) in TUNING.iter().enumerate() {
            let d = f64::from(GAUGES_IN[i]) * 25.4;
            // the linear density scales with the square of the diameter (same material and winding)
            let mu = f64::from(s.linear_density_kg_m) * (d / d_low).powi(2);
            let t_lbf = mu * (2.0 * f64::from(SCALE_M) * hz(note)).powi(2) / N_PER_LBF;
            // published range for 34 in round-wound sets: 30 to 55 lbf per string
            assert!((30.0..=55.0).contains(&t_lbf), "{note}: {t_lbf:.1} lbf");
        }
    }
}
