//! Ibanez SR506, 6-string, with two humbuckers and an active 3-band preamp (the EQB-IIIS class). Sources and
//! confidence: docs/baixo-lm-models.md section 8.
//!
//! * 6 strings, B0 E1 A1 D2 G2 C3 (`TUNING`), 34 in scale (864 mm) **[src: fan wiki; listings]**. 24 frets
//!   **[src: fan wiki: 24-fret rosewood board]**.
//! * Nut 54 mm **[src: fan wiki, the original SR506]**; a 2008 retailer listing gives 2-1/16 in (about 52 mm): the
//!   fan-wiki figure is used. Radius 400 mm **[listing: the SR506E; the original's radius not found]**. String
//!   spacing at the bridge 16.5 mm **[listing: the original's Accu-cast B106]**: no field carries it (a gap).
//! * Pickups: two humbuckers, bridge and neck **[listing: Bartolini MK-1 pair, described as passive]**. The
//!   humbucker's magnet, DCR, inductance and the positions are **[guess]**: the layer is the PAF humbucker with the
//!   bass values guessed, and the positions 0.12 and 0.25 of the scale.
//! * Switching: a three-way selector (bridge, both, neck) **[guess]**; one master volume **[guess]**; the passive
//!   tone is replaced by the active EQ.
//! * Preamp: active 3-band EQ, bass, mid and treble **[listing: EQB-IIIS, 3-band with a mid-frequency switch;
//!   a 9 V battery **[guess]**]**. Its shelf and peak frequencies and ranges are not published: all **[guess]**.
//! * Body: mahogany **[src: fan wiki, original mahogany body]**, mass **[guess]**. Bridge: the steel plate of the
//!   Fender bass layer **[guess]** (the original is an Accu-cast B106).
//! * Strings: 32-45-65-85-105-130 round-wound nickel, `components::ROUNDWOUND_NICKEL_6_032_130`; per-string numbers in
//!   docs/baixo-lm-models.md 8.4.

use super::{at, audio_pot, schematic};
use crate::ControlSpec;
use crate::Family;
use crate::components::{
    BRIDGE_FENDER_BASS_STEEL, BodyDefO, Magnet, NECK_MAPLE_BASS_34_20, NeckDefO, PAF, PickupDefO,
    PickupRig, PickupSetup, ROUNDWOUND_NICKEL_6_032_130, WOOD_MAHOGANY,
};
use crate::model_preset::{ModelPreset, Pick};
use crate::pickup::circuit::{CoilMode, SwitchPosition, UnitHookup, UnitSpec, WiringSchematic};
use crate::pickup::preamp::ActivePreampO;
use crate::preset::Layer;

/// Scale length, metres (34 in; the fan wiki's 864 mm is the rounded figure) **[src]**.
pub const SCALE_M: f32 = 0.8636;
/// Number of strings.
pub const STRINGS: usize = 6;
/// Open-string tuning, lowest first.
pub const TUNING: [&str; STRINGS] = ["B0", "E1", "A1", "D2", "G2", "C3"];
/// Gauges of the strings in inches, lowest first **[listing: the 32-130 set's gauges]**.
pub const GAUGES_IN: [f32; STRINGS] = [0.130, 0.105, 0.085, 0.065, 0.045, 0.032];
/// Frets **[src: fan wiki]**.
pub const FRETS: u8 = 24;
/// Nut width, millimetres **[src: fan wiki]**.
pub const NUT_WIDTH_MM: f32 = 54.0;
/// Fingerboard radius, millimetres **[listing: SR506E]**.
pub const FINGERBOARD_RADIUS_MM: f32 = 400.0;
/// String spacing at the bridge, millimetres **[listing: the original's Accu-cast B106]**. No field carries it.
pub const BRIDGE_SPACING_MM: f32 = 16.5;
/// Bridge humbucker centre from the bridge, fraction of the scale **[guess]**.
pub const BRIDGE_POS: f32 = 0.12;
/// Neck humbucker centre from the bridge, fraction of the scale **[guess]**.
pub const NECK_POS: f32 = 0.25;

/// The SR506 humbucker: the PAF's series humbucking coils over the magnetic base, with the bass values **[guess]**
/// (DCR, inductance, capacitance, the magnet). The listings give no electrical data.
pub static SR506_HUMBUCKER: Layer<PickupDefO> = Layer::over(
    "sr506-humbucker",
    &PAF,
    PickupDefO {
        magnet: Some(Magnet::Alnico5),
        dcr_ohm: Some(9_500.0),
        inductance_h: Some(5.5),
        capacitance_pf: Some(120.0),
        ..PickupDefO::NONE
    },
);

/// The two humbuckers, bridge first.
pub static SR506_SETUP: PickupSetup = PickupSetup {
    name: "sr506",
    pickups: &[at(&SR506_HUMBUCKER, BRIDGE_POS), at(&SR506_HUMBUCKER, NECK_POS)],
};

/// Each humbucker on its own unit (its two coils), a master volume, no passive tone (the active EQ replaces it).
/// Positions: bridge, both in parallel, neck **[guess]**.
pub static SR506_WIRING: WiringSchematic = schematic(
    [
        UnitSpec { first_coil: 0, n_coils: 2, mutual_k: 0.35, volume: 0, tone: None },
        UnitSpec { first_coil: 2, n_coils: 2, mutual_k: 0.35, volume: 0, tone: None },
    ],
    [
        SwitchPosition {
            units: [UnitHookup::with(CoilMode::Parallel), UnitHookup::OFF, UnitHookup::OFF, UnitHookup::OFF],
            bass_cut: false,
        },
        SwitchPosition {
            units: [
                UnitHookup::with(CoilMode::Parallel),
                UnitHookup::with(CoilMode::Parallel),
                UnitHookup::OFF,
                UnitHookup::OFF,
            ],
            bass_cut: false,
        },
        SwitchPosition {
            units: [UnitHookup::OFF, UnitHookup::with(CoilMode::Parallel), UnitHookup::OFF, UnitHookup::OFF],
            bass_cut: false,
        },
    ],
    [audio_pot(250e3)],
    [],
);

/// The SR506's pickups and wiring.
pub static SR506_RIG: PickupRig = PickupRig { setup: &SR506_SETUP, wiring: &SR506_WIRING };

/// The active 3-band preamp of the SR506 **[guess]**: bass shelf at 40 Hz, a mid peak at 500 Hz (Q 0.7), treble
/// shelf at 8 kHz, each of 12 dB; a 9 V battery, about 4 V of swing **[guess]**. Nothing is published.
pub static PREAMP_SR506_EQ3: Layer<ActivePreampO> = Layer::root(
    "preamp-sr506-eq3",
    ActivePreampO {
        gain: Some(1.0),
        bass_hz: Some(40.0),
        bass_range_db: Some(12.0),
        mid_hz: Some(500.0),
        mid_q: Some(0.7),
        mid_range_db: Some(12.0),
        treble_hz: Some(8_000.0),
        treble_range_db: Some(12.0),
        headroom_v: Some(4.0),
        ..ActivePreampO::NONE
    },
);

/// The SR506's body: mahogany **[src: fan wiki]**, mass **[guess]**.
pub static BODY_SR506: Layer<BodyDefO> =
    Layer::over("body-sr506-mahogany", &WOOD_MAHOGANY, BodyDefO { mass_kg: Some(3.2), ..BodyDefO::NONE });

/// The SR506's neck: the maple bass neck with the 24-fret board, the 54 mm nut and the 400 mm radius.
pub static NECK_SR506: Layer<NeckDefO> = Layer::over(
    "neck-sr506",
    &NECK_MAPLE_BASS_34_20,
    NeckDefO {
        frets: Some(FRETS),
        nut_width_mm: Some(NUT_WIDTH_MM),
        fingerboard_radius_mm: Some(FINGERBOARD_RADIUS_MM),
        ..NeckDefO::NONE
    },
);

/// The Ibanez SR506, 6-string. A root model: its own strings, pickups, body, neck, bridge and active preamp.
pub static IBANEZ_SR506: ModelPreset = ModelPreset {
    maker: "Ibanez",
    year: 2004,
    blurb: "Six strings B0 to C3, two humbuckers, active 3-band EQ, 34 in scale, 24 frets. A wide, clear low end.",
    strings: Pick::Use(&ROUNDWOUND_NICKEL_6_032_130),
    pickups: Pick::Use(&SR506_RIG),
    body: Pick::Use(&BODY_SR506),
    neck: Pick::Use(&NECK_SR506),
    bridge: Pick::Use(&BRIDGE_FENDER_BASS_STEEL),
    preamp: Pick::Use(&PREAMP_SR506_EQ3),
    controls: Some(ControlSpec::ELECTRIC),
    ..ModelPreset::root("bass.ibanez-sr506", "Ibanez SR506", Family::Bass)
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::{Resolve, Resolved};

    /// Newtons per pound-force.
    const N_PER_LBF: f64 = 4.448_222;

    /// Equal-temperament frequency of a note name such as "B0" or "C3" (A4 = 440 Hz).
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
        let p = IBANEZ_SR506.resolve();
        assert_ne!(p.strings, <crate::components::StringSet as Resolved>::ROOT, "strings");
        assert_ne!(p.neck, <crate::components::NeckDef as Resolved>::ROOT, "neck");
        assert_ne!(p.body, <crate::components::BodyDef as Resolved>::ROOT, "body");
        assert_ne!(p.bridge, <crate::components::BridgeDef as Resolved>::ROOT, "bridge");
        assert!(p.preamp.is_some(), "the active EQ is in the preamp slot");
        assert_eq!(p.pickups.used().len(), 2);
        for pk in p.pickups.used() {
            assert_ne!(pk.def, <crate::components::PickupDef as Resolved>::ROOT, "pickup");
        }
    }

    #[test]
    fn the_active_eq_is_three_bands() {
        let pre = IBANEZ_SR506.resolve().preamp.expect("preamp");
        assert!(pre.mid_range_db > 0.0, "a mid band");
        assert!(pre.bass_hz < pre.mid_hz && pre.mid_hz < pre.treble_hz);
    }

    #[test]
    fn pickups_are_inside_the_scale_bridge_first() {
        let p = IBANEZ_SR506.resolve();
        let used = p.pickups.used();
        for pk in used {
            assert!(pk.position > 0.0 && pk.position < 1.0, "position {}", pk.position);
        }
        assert!(used[0].position < used[1].position, "bridge first");
        assert_eq!(SR506_RIG.wiring.n_units as usize, SR506_RIG.setup.pickups.len());
    }

    #[test]
    fn the_neck_has_the_24_fret_board_and_the_54_mm_nut() {
        let n = IBANEZ_SR506.resolve().neck;
        assert_eq!(n.frets, 24);
        assert!((n.nut_width_mm - NUT_WIDTH_MM).abs() < 1e-4);
        assert!((n.fingerboard_radius_mm - 400.0).abs() < 1e-3);
        assert!((n.scale_length_m - SCALE_M).abs() < 1e-4);
    }

    #[test]
    fn open_strings_are_b0_e1_a1_d2_g2_c3() {
        let want = [30.868, 41.203, 55.000, 73.416, 97.999, 130.813];
        for (i, note) in TUNING.iter().enumerate() {
            let f = hz(note);
            assert!((f - want[i]).abs() < 0.01, "{note}: {f} Hz, want {}", want[i]);
        }
        assert!(TUNING.windows(2).all(|w| hz(w[0]) < hz(w[1])), "lowest first");
    }

    #[test]
    fn per_string_tensions_are_mersenne_and_inside_the_published_range() {
        let s = IBANEZ_SR506.resolve().strings;
        let d_low = f64::from(s.gauge_mm);
        assert!((d_low - f64::from(GAUGES_IN[0]) * 25.4).abs() < 0.01, "lowest string gauge");
        let want = f64::from(s.linear_density_kg_m) * (2.0 * f64::from(SCALE_M) * hz(TUNING[0])).powi(2);
        assert!((f64::from(s.tension_n) - want).abs() / want < 0.01, "{} vs {want}", s.tension_n);
        for (i, note) in TUNING.iter().enumerate() {
            let d = f64::from(GAUGES_IN[i]) * 25.4;
            let mu = f64::from(s.linear_density_kg_m) * (d / d_low).powi(2);
            let t_lbf = mu * (2.0 * f64::from(SCALE_M) * hz(note)).powi(2) / N_PER_LBF;
            // published range for 34 in round-wound sets: 30 to 55 lbf per string
            assert!((30.0..=55.0).contains(&t_lbf), "{note}: {t_lbf:.1} lbf");
        }
    }
}
