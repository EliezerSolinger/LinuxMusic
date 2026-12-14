//! Music Man StingRay, 1976 (the first model: one large humbucker, active preamp). Sources and confidence:
//! docs/baixo-lm-models.md section 2.
//!
//! * 34 in scale (0.8636 m) **[src: manufacturer and bass-spec listings; the 1976 value is taken as the same]**.
//!   The frets, neck and body of the 1976 are not in the sources read: the modern 20-fret maple neck is used
//!   **[guess]**, alder body **[guess]**.
//! * One humbucker, unusually large pole pieces, wired in parallel (each coil feeds the electronics separately)
//!   **[src: Wikipedia StingRay]**. Alnico at first, ceramic later **[src: Wikipedia; year not given]**: Alnico 5 is
//!   used **[guess]**. The humbucker's DCR, inductance and aperture are **[guess]**: not published.
//! * Position: nearer the bridge than the Precision **[src: Wikipedia, qualitative]**; 0.12 of the scale **[guess]**.
//! * The preamp: active, 9 V battery **[src: Seymour Duncan StingRay preamp page]**. The 18 V of the earlier
//!   `pickup::preamp` doc was not from a source: the 9 V is used (a later two-battery unit would be 18 V). The first
//!   version had 2 bands, bass and treble: `PREAMP_STINGRAY_1976_2BAND`; the 3-band with a midrange is the variation
//!   `STINGRAY_3BAND` (`PREAMP_STINGRAY_3BAND`) **[src: Wikipedia: midrange added later]**. No published frequency
//!   response for the 1976 unit was found (docs/baixo-lm-models.md 2.4): the shelves are a seller's claim, the
//!   midrange is [guess] (see `pickup::presets`).
//! * Neck: nut and fingerboard radius of the Precision layer, **[guess]** for the StingRay (not in the sources read).
//! * Strings: a 45-105 round nickel set **[guess]**. Bridge: barrel saddles on a steel plate **[src: Wikipedia,
//!   qualitative]**, mass and break angle **[guess]**, the Precision's bridge layer used as the nearest.

use super::{at, audio_pot, rig, schematic};
use crate::ControlSpec;
use crate::Family;
use crate::components::{
    BODY_SOLID_ALDER_BASS, BRIDGE_FENDER_BASS_STEEL, CoilWiring, MAGNETIC_BASE, Magnet, NECK_MAPLE_BASS_34_20,
    PickupDefO, PickupRig, PickupSetup, ROUNDWOUND_NICKEL_045_105,
};
use crate::model_preset::{ModelPreset, Pick};
use crate::pickup::circuit::{CoilMode, SwitchPosition, UnitHookup, UnitSpec, WiringSchematic};
use crate::pickup::presets::{PREAMP_STINGRAY_3BAND, PREAMP_STINGRAY_1976_2BAND};
use crate::preset::Layer;

/// Scale length, metres (34 in) **[src]**.
pub const SCALE_M: f32 = 0.8636;
/// Humbucker centre from the bridge, fraction of the scale **[guess]**.
pub const HUMBUCKER_POS: f32 = 0.12;
/// Passive volume pot ahead of the preamp, ohms **[guess]**.
pub const VOLUME_OHM: f32 = 250e3;

/// The StingRay humbucker: one unit of two coils in parallel (`CoilWiring::ParallelHumbucking`), large pole pieces.
/// Every value except the wiring and the magnet is **[guess]**; the sources give no DCR, inductance or aperture.
pub static STINGRAY_HUMBUCKER: Layer<PickupDefO> = Layer::over(
    "stingray-humbucker",
    &MAGNETIC_BASE,
    PickupDefO {
        wiring: Some(CoilWiring::ParallelHumbucking),
        coils: Some(2),
        magnet: Some(Magnet::Alnico5),
        dcr_ohm: Some(8_000.0),
        inductance_h: Some(4.0),
        capacitance_pf: Some(130.0),
        aperture_mm: Some(14.0),
        coil_spacing_mm: Some(19.0),
        strings_per_coil: Some(0),
        gap_bass_mm: Some(3.0),
        gap_treble_mm: Some(3.0),
        pole_radius_mm: Some(2.5),
        ..PickupDefO::NONE
    },
);

/// The one humbucker, bridge-most.
pub static STINGRAY_SETUP: PickupSetup =
    PickupSetup { name: "stingray", pickups: &[at(&STINGRAY_HUMBUCKER, HUMBUCKER_POS)] };

/// One unit (its two coils), in parallel when the selector is on, one volume, no passive tone (the tone is the
/// active preamp's, which is not in the wiring).
pub static STINGRAY_WIRING: WiringSchematic = schematic(
    [UnitSpec { first_coil: 0, n_coils: 2, mutual_k: 0.35, volume: 0, tone: None }],
    [SwitchPosition {
        units: [UnitHookup::with(CoilMode::Parallel), UnitHookup::OFF, UnitHookup::OFF, UnitHookup::OFF],
        bass_cut: false,
    }],
    [audio_pot(VOLUME_OHM)],
    [],
);

/// The StingRay's pickup and wiring.
pub static STINGRAY_RIG: PickupRig = rig(&STINGRAY_SETUP, &STINGRAY_WIRING);

/// The StingRay, 1976: the 2-band active preamp on a 9 V battery.
pub static STINGRAY_1976: ModelPreset = ModelPreset {
    maker: "Music Man",
    year: 1976,
    blurb: "One large humbucker, active 2-band preamp on a 9 V battery, bright and punchy, 34 in scale.",
    strings: Pick::Use(&ROUNDWOUND_NICKEL_045_105),
    pickups: Pick::Use(&STINGRAY_RIG),
    body: Pick::Use(&BODY_SOLID_ALDER_BASS),
    neck: Pick::Use(&NECK_MAPLE_BASS_34_20),
    bridge: Pick::Use(&BRIDGE_FENDER_BASS_STEEL),
    preamp: Pick::Use(&PREAMP_STINGRAY_1976_2BAND),
    controls: Some(ControlSpec::ELECTRIC),
    ..ModelPreset::root("bass.stingray-1976", "StingRay 1976", Family::Bass)
};

/// The StingRay with the later 3-band preamp (a midrange): the same instrument, its preamp varied.
pub static STINGRAY_3BAND: ModelPreset = ModelPreset {
    preamp: Pick::Use(&PREAMP_STINGRAY_3BAND),
    ..ModelPreset::over("bass.stingray-3band", "StingRay, 3-band preamp", &STINGRAY_1976)
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pickup::preamp::{Preamp, PreampControls};
    use crate::preset::Resolve;

    const RATE: f64 = 48_000.0;

    fn db(x: f64) -> f64 {
        20.0 * libm::log10(x)
    }

    #[test]
    fn the_1976_preamp_is_two_band_on_nine_volts() {
        let p = STINGRAY_1976.resolve();
        let pre = p.preamp.expect("the StingRay has an active preamp");
        assert_eq!(pre.mid_range_db, 0.0, "two bands: no midrange");
        assert_eq!(pre.headroom_v, 4.0, "a 9 V supply: about 4 V of swing [guess]");
        assert_eq!((pre.bass_hz, pre.treble_hz), (40.0, 10_000.0));
        assert!((pre.bass_range_db - 10.5).abs() < 1e-6 && (pre.treble_range_db - 18.0).abs() < 1e-6);
    }

    #[test]
    fn the_3_band_variation_adds_a_midrange_and_keeps_the_rest() {
        let two = STINGRAY_1976.resolve();
        let three = STINGRAY_3BAND.resolve();
        let (a, b) = (two.preamp.unwrap(), three.preamp.unwrap());
        assert_eq!(STINGRAY_3BAND.depth(), Some(2));
        assert!(b.mid_range_db > 0.0 && (b.mid_hz - 500.0).abs() < 1e-6);
        assert_eq!(
            (a.bass_hz, a.bass_range_db, a.treble_hz, a.treble_range_db),
            (b.bass_hz, b.bass_range_db, b.treble_hz, b.treble_range_db)
        );
        assert_eq!(two.pickups, three.pickups);
        assert_eq!(two.body, three.body);
    }

    #[test]
    fn the_preamp_shelves_reach_their_ranges_at_full_rotation() {
        let pre = STINGRAY_1976.resolve().preamp.unwrap();
        let full = PreampControls { bass: 1.0, mid: 0.5, treble: 1.0 };
        let p = Preamp::new(&pre, &full, RATE);
        // far below the bass shelf and far above the treble shelf, the shelves are at their full gains
        assert!((db(p.eq_magnitude(5.0, RATE)) - 10.5).abs() < 0.3, "bass {}", db(p.eq_magnitude(5.0, RATE)));
        assert!(
            (db(p.eq_magnitude(20_000.0, RATE)) - 18.0).abs() < 0.5,
            "treble {}",
            db(p.eq_magnitude(20_000.0, RATE))
        );
        // flat at the controls' centre
        let flat = Preamp::new(&pre, &PreampControls::default(), RATE);
        assert!(db(flat.eq_magnitude(1_000.0, RATE)).abs() < 0.2);
    }

    #[test]
    fn the_preamp_clips_softly_at_its_headroom() {
        let pre = STINGRAY_1976.resolve().preamp.unwrap();
        let mut p = Preamp::new(&pre, &PreampControls::default(), RATE);
        let mut peak: f64 = 0.0;
        for i in 0..4800 {
            let x = 10.0 * libm::sin(2.0 * core::f64::consts::PI * 1_000.0 * i as f64 / RATE);
            peak = peak.max(p.process(x).abs());
        }
        assert!(peak < 4.0 + 1e-6 && peak > 3.0, "peak {peak} V: the 9 V supply's swing");
    }

    #[test]
    fn the_wiring_is_one_humbucker_on_one_volume_and_no_passive_tone() {
        assert_eq!((STINGRAY_WIRING.n_units, STINGRAY_WIRING.n_volumes, STINGRAY_WIRING.n_tones), (1, 1, 0));
        assert!(STINGRAY_WIRING.bass_cut.is_none());
    }
}
