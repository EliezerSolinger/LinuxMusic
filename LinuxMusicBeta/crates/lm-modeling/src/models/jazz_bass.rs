//! Fender Jazz Bass, early 1960s (the '60s model). Sources and confidence: docs/baixo-lm-models.md section 1.
//!
//! * 34 in scale (0.8636 m), 20 frets, maple neck, rosewood board, alder body **[src: Wikipedia Fender Jazz Bass;
//!   vintage listings]**. Nut width 1.5 in (38.1 mm) and fingerboard radius 7.25 in (184.15 mm) **[src: vintage
//!   listings]**: the `NeckDef` fields of this model's neck layer.
//! * Two single coils, two pole pieces per string, 3.6 in (91 mm) apart centre to centre from 1960 to 1970
//!   **[src: Wikipedia]**. Alnico 2 and the DCR/inductance of the '62-style set **[src: Fender Pure Vintage '62
//!   Jazz set, via docs/pickup-simulation.md 1.6]**. Their absolute position from the bridge is **[guess]** (the
//!   setup is `components::JAZZ_SETUP`).
//! * Controls: volume, volume and one shared tone, the 1960s layout **[listing; Wikipedia]**: the tone hangs on the
//!   sum of the two volumes (`pickup::presets::JAZZ_WIRING`). Pots 250k audio, tone cap 0.047 uF **[listing:
//!   wiring summaries; period value not verified]**.
//! * Strings: the stock set of the 1960s is not published; the modern 45-105 round nickel is used **[guess]**.
//! * Bridge: the four-saddle steel bridge of the Precision **[guess]** for the Jazz.

use super::rig;
use crate::ControlSpec;
use crate::Family;
use crate::components::{
    BODY_SOLID_ALDER_BASS, BRIDGE_FENDER_BASS_STEEL, JAZZ_SETUP, NECK_MAPLE_BASS_34_20, NeckDefO, PickupRig,
    ROUNDWOUND_NICKEL_045_105,
};
use crate::model_preset::{ModelPreset, Pick};
use crate::pickup::presets::JAZZ_WIRING;
use crate::preset::Layer;

/// Scale length, metres (34 in) **[src]**.
pub const SCALE_M: f32 = 0.8636;
/// Frets **[src]**.
pub const FRETS: u8 = 20;
/// Nut width, millimetres, 1.5 in **[src: vintage listings]**.
pub const NUT_WIDTH_MM: f32 = 38.1;
/// Fingerboard radius, millimetres, 7.25 in **[src: vintage listings]**.
pub const FINGERBOARD_RADIUS_MM: f32 = 184.15;
/// Centre-to-centre spacing of the two pickups, metres (3.6 in, 1960 to 1970) **[src: Wikipedia]**.
pub const PICKUP_SPACING_M: f32 = 0.0910;
/// Bridge pickup centre from the bridge, fraction of the scale **[guess: nominal layout]**.
pub const BRIDGE_POS: f32 = 0.09;
/// Neck pickup centre: the bridge one plus the 91 mm spacing over the 863.6 mm scale **[calc from src spacing]**.
pub const NECK_POS: f32 = BRIDGE_POS + PICKUP_SPACING_M / SCALE_M;

/// The '60s neck: the Precision's maple neck with the Jazz's nut and fingerboard radius.
pub static JAZZ_NECK_60S: Layer<NeckDefO> = Layer::over(
    "neck-jazz-60s",
    &NECK_MAPLE_BASS_34_20,
    NeckDefO { nut_width_mm: Some(NUT_WIDTH_MM), fingerboard_radius_mm: Some(FINGERBOARD_RADIUS_MM), ..NeckDefO::NONE },
);

/// The Jazz's pickups and wiring: the components' setup (91 mm apart) and the 1960s volume-volume-tone wiring.
pub static JAZZ_RIG_60S: PickupRig = rig(&JAZZ_SETUP, &JAZZ_WIRING);

/// The '60s Jazz Bass. A root model: its own strings, pickups, body, neck and bridge; no preamp.
pub static JAZZ_BASS_60S: ModelPreset = ModelPreset {
    maker: "Fender",
    year: 1960,
    blurb: "Two single coils, volume and volume and one tone, 34 in scale, 20 frets. Brighter than the Precision.",
    strings: Pick::Use(&ROUNDWOUND_NICKEL_045_105),
    pickups: Pick::Use(&JAZZ_RIG_60S),
    body: Pick::Use(&BODY_SOLID_ALDER_BASS),
    neck: Pick::Use(&JAZZ_NECK_60S),
    bridge: Pick::Use(&BRIDGE_FENDER_BASS_STEEL),
    controls: Some(ControlSpec::ELECTRIC),
    ..ModelPreset::root("bass.jazz-1960", "Jazz Bass '60s", Family::Bass)
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pickup::circuit::MAX_UNITS;
    use crate::preset::Resolve;

    #[test]
    fn pickups_are_91_mm_apart_bridge_first() {
        let p = JAZZ_BASS_60S.resolve();
        let used = p.pickups.used();
        assert_eq!(used.len(), 2);
        let gap_m = (used[1].position - used[0].position) * SCALE_M;
        assert!((gap_m - 0.091).abs() < 0.0005, "spacing {gap_m} m");
        assert!((used[0].position - BRIDGE_POS).abs() < 1e-6 && used[0].position < used[1].position);
    }

    #[test]
    fn the_neck_carries_the_jazz_nut_and_radius() {
        let n = JAZZ_BASS_60S.resolve().neck;
        assert!((n.nut_width_mm - 38.1).abs() < 1e-4);
        assert!((n.fingerboard_radius_mm - 184.15).abs() < 1e-3, "7.25 in");
        assert_eq!((n.frets, n.scale_length_m), (20, SCALE_M));
    }

    #[test]
    fn the_wiring_is_volume_volume_and_one_shared_tone() {
        let w = &JAZZ_WIRING;
        assert_eq!(w.n_volumes, 2, "one volume per pickup");
        assert_eq!(w.n_tones, 1, "one tone");
        assert!(w.tones[0].on_sum, "the tone loads the sum of the volumes");
        assert!((w.tones[0].cap_f - 0.047e-6).abs() < 1e-12);
        // both pickups name the one tone, so it stays in circuit whichever is selected
        assert_eq!(w.units[0].tone, Some(0));
        assert_eq!(w.units[1].tone, Some(0));
        assert_eq!((w.units[0].volume, w.units[1].volume), (0, 1));
        assert!(w.n_units as usize <= MAX_UNITS);
    }

    #[test]
    fn the_model_has_no_preamp_and_a_passive_tone() {
        let p = JAZZ_BASS_60S.resolve();
        assert!(p.preamp.is_none());
        assert!(p.controls.tone);
    }
}
