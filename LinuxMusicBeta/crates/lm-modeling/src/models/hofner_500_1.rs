//! Höfner 500/1 "violin bass" (the Beatles' bass). Sources and confidence: docs/baixo-lm-models.md section 3.
//!
//! * 30 in scale (760 mm in the listings; 762 mm is 30 in exactly; the listings' 760 is used **[src: Wikipedia
//!   infobox, retailers]**). 22 frets on the modern models, rosewood board, maple neck **[src: retailers,
//!   Wikipedia]**. The nut width is 42 mm on the modern models and 1 9/16 in (39.7 mm) on a 1966 example **[src:
//!   listings]**: not a `NeckDef` field (gap).
//! * Hollow body, no soundholes, spruce top and maple back and sides **[src: Wikipedia]**. The body layer below is
//!   the maple of the back and sides; the spruce top and the air cavity are NOT modelled: a hollow body needs an
//!   air-cavity and top-plate model (framework gap). Mass **[guess]**.
//! * Two humbuckers, Höfner 511B **[src: Wikipedia infobox; retailers, "Staple humbuckers"]**. Before 1962 both sat
//!   together near the neck heel; from 1962 the second moved up against the bridge **[src: Wikipedia]**. Positions
//!   below are the post-1962 layout, bridge 0.12 and neck 0.26 of the scale **[guess]**. Magnet, DCR and inductance
//!   are **[guess]** (no published values found). The 1966 listing calls them "Nova-Sonic" **[src: listing]**.
//! * Controls: volume and volume, a rhythm/solo switch and a bass on/off switch: the brief's layout. The Wikipedia
//!   text says "two rotary knobs ... three sliding knobs, controlling tone and pickup selection", which does not
//!   match; the layout below follows the brief **[unverified]**. Rhythm is the neck pickup, solo the bridge pickup
//!   **[guess]**. The bass switch is a passive bass cut (a series 0.01 uF into a 100 kOhm shunt, a corner near 160 Hz)
//!   **[guess: no circuit published]**, in circuit in the "bass off" positions, so the selector has four positions:
//!   rhythm, solo, and each with the cut.
//! * Neck: 42 mm nut (modern models) **[listing]**, 22 frets **[listing]**; the fingerboard radius is not in the
//!   sources read: 241 mm, the modern Fender default **[guess]**.
//! * Strings: flatwounds stock **[brief; not verified]**. The flatwound set of the components layer, at this
//!   scale: the same E1 pitch (41.203 Hz), so the tension is Mersenne's at 762 mm, not the 864 mm one.

use super::{at, audio_pot, rig, schematic};
use crate::ControlSpec;
use crate::Family;
use crate::components::{
    BRIDGE_FENDER_BASS_STEEL, BodyDefO, CoilWiring, FLATWOUND_SS, MAGNETIC_BASE, Magnet, NECK_MAPLE_BASS_34_20,
    NeckDefO, PickupDefO, PickupRig, PickupSetup, StringSetO, WOOD_MAPLE, Wood,
};
use crate::model_preset::{ModelPreset, Pick};
use crate::pickup::circuit::{BassCut, SwitchPosition, UnitHookup, UnitSpec, WiringSchematic};
use crate::preset::Layer;

/// Scale length, metres: 30 in, as the listings give it (760 mm) **[src]**.
pub const SCALE_M: f32 = 0.760;
/// Frets, the modern count **[src: retailers]**.
pub const FRETS: u8 = 22;
/// Bridge pickup centre from the bridge, fraction of the scale **[guess]**.
pub const BRIDGE_POS: f32 = 0.12;
/// Neck pickup centre from the bridge, fraction of the scale **[guess]**.
pub const NECK_POS: f32 = 0.26;
/// Volume pot, ohms **[guess]**.
pub const VOLUME_OHM: f32 = 250e3;

/// The E1 string of a 30 in bass at the standard pitch: (2 L f)^2 in (m/s)^2, with f = 41.203 Hz. The flatwound
/// set keeps its linear density, so its tension follows Mersenne at this scale **[calc]**.
const HOFNER_E1_C2: f32 = (2.0 * SCALE_M * 41.203) * (2.0 * SCALE_M * 41.203);

/// The 500/1's neck: 30 in, 22 frets, rosewood board **[src]**; the maple neck of the base layer. Nut 42 mm
/// **[listing, modern]**; radius 241 mm **[guess]**.
pub static HOFNER_NECK: Layer<NeckDefO> = Layer::over(
    "neck-hofner-500-1",
    &NECK_MAPLE_BASS_34_20,
    NeckDefO {
        scale_length_m: Some(SCALE_M),
        frets: Some(FRETS),
        neck_wood: Some(Wood::Maple),
        board_wood: Some(Wood::Rosewood),
        nut_width_mm: Some(NUT_WIDTH_MM),
        fingerboard_radius_mm: Some(241.0),
        ..NeckDefO::NONE
    },
);

/// Nut width, millimetres, modern models **[listing]**.
pub const NUT_WIDTH_MM: f32 = 42.0;
/// The bass switch's cut: a series capacitor, farads **[guess]**.
pub const BASS_CUT_CAP_F: f32 = 0.01e-6;
/// The bass switch's shunt resistor at the output, ohms **[guess]**: the corner is 1 / (2 pi R C), about 159 Hz. A
/// shunt of this size still loads the high-impedance pickup at the top: about half the level at 3 kHz, as a passive
/// cut does (`tests/shared_tone.rs` states the loss).
pub const BASS_CUT_SHUNT_OHM: f32 = 100e3;

/// The hollow body: the maple of back and sides, no air cavity, no spruce top (gap). Mass **[guess]**.
pub static HOFNER_BODY: Layer<BodyDefO> =
    Layer::over("body-hofner-500-1", &WOOD_MAPLE, BodyDefO { mass_kg: Some(1.8), ..BodyDefO::NONE });

/// Flatwounds at 30 in: the components' flatwound layer, its tension re-derived at this scale from the same linear
/// density **[calc from the components layer; the gauge and density are the flatwound guess]**.
pub static HOFNER_FLATWOUND_30: Layer<StringSetO> = Layer::over(
    "flatwound-30in-hofner",
    &FLATWOUND_SS,
    StringSetO { tension_n: Some(0.0368 * HOFNER_E1_C2), ..StringSetO::NONE },
);

/// The 511B humbucker [guess on every electrical value; the sources give the name only].
pub static HOFNER_511B: Layer<PickupDefO> = Layer::over(
    "hofner-511b",
    &MAGNETIC_BASE,
    PickupDefO {
        wiring: Some(CoilWiring::SeriesHumbucking),
        coils: Some(2),
        magnet: Some(Magnet::Alnico2),
        dcr_ohm: Some(7_000.0),
        inductance_h: Some(3.5),
        capacitance_pf: Some(120.0),
        aperture_mm: Some(14.0),
        coil_spacing_mm: Some(19.0),
        strings_per_coil: Some(0),
        gap_bass_mm: Some(3.0),
        gap_treble_mm: Some(3.0),
        pole_radius_mm: Some(2.0),
        ..PickupDefO::NONE
    },
);

/// The two humbuckers, bridge first.
pub static HOFNER_SETUP: PickupSetup =
    PickupSetup { name: "hofner-500-1", pickups: &[at(&HOFNER_511B, BRIDGE_POS), at(&HOFNER_511B, NECK_POS)] };

/// Two units (each a humbucker, series), each on its own volume: bridge (unit 0, solo) and neck (unit 1, rhythm).
/// The rhythm/solo switch selects the pickup **[guess]**; the bass switch puts the passive bass cut in circuit, so the
/// positions are rhythm (0), solo (1), and rhythm and solo with the bass cut (2 and 3). No tone circuit (see the
/// module docs).
pub static HOFNER_WIRING: WiringSchematic = WiringSchematic {
    bass_cut: Some(BassCut { cap_f: BASS_CUT_CAP_F, shunt_ohm: BASS_CUT_SHUNT_OHM }),
    ..schematic(
        [
            UnitSpec { first_coil: 0, n_coils: 2, mutual_k: 0.35, volume: 0, tone: None },
            UnitSpec { first_coil: 2, n_coils: 2, mutual_k: 0.35, volume: 1, tone: None },
        ],
        [
            SwitchPosition {
                units: [UnitHookup::OFF, UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF],
                bass_cut: false,
            },
            SwitchPosition {
                units: [UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF, UnitHookup::OFF],
                bass_cut: false,
            },
            SwitchPosition {
                units: [UnitHookup::OFF, UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF],
                bass_cut: true,
            },
            SwitchPosition {
                units: [UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF, UnitHookup::OFF],
                bass_cut: true,
            },
        ],
        [audio_pot(VOLUME_OHM), audio_pot(VOLUME_OHM)],
        [],
    )
};

/// The 500/1's pickups and wiring.
pub static HOFNER_RIG: PickupRig = rig(&HOFNER_SETUP, &HOFNER_WIRING);

/// The Höfner 500/1, a hollow bass with flatwounds.
pub static HOFNER_500_1: ModelPreset = ModelPreset {
    maker: "Höfner",
    year: 1956,
    blurb: "Hollow violin-shaped bass, 30 in scale, two humbuckers. The bass of the early Beatles.",
    strings: Pick::Use(&HOFNER_FLATWOUND_30),
    pickups: Pick::Use(&HOFNER_RIG),
    body: Pick::Use(&HOFNER_BODY),
    neck: Pick::Use(&HOFNER_NECK),
    bridge: Pick::Use(&BRIDGE_FENDER_BASS_STEEL),
    controls: Some(ControlSpec::ELECTRIC),
    ..ModelPreset::root("bass.hofner-500-1", "Höfner 500/1", Family::Bass)
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::Resolve;

    #[test]
    fn rhythm_and_solo_pick_one_pickup_each_and_the_bass_switch_adds_the_cut_to_each() {
        let w = &HOFNER_WIRING;
        assert_eq!(w.n_positions, 4);
        let rhythm = w.positions[0];
        let solo = w.positions[1];
        assert_eq!((rhythm.units[0].on, rhythm.units[1].on), (false, true), "rhythm: neck only");
        assert_eq!((solo.units[0].on, solo.units[1].on), (true, false), "solo: bridge only");
        assert!(!rhythm.bass_cut && !solo.bass_cut);
        assert!(w.positions[2].bass_cut && w.positions[3].bass_cut);
        assert_eq!(w.positions[2].units, rhythm.units);
        assert_eq!(w.positions[3].units, solo.units);
        let cut = w.bass_cut.expect("a bass cut");
        assert!((cut.cap_f - 0.01e-6).abs() < 1e-12 && cut.shunt_ohm == 100e3);
        let corner = 1.0 / (2.0 * core::f32::consts::PI * cut.shunt_ohm * cut.cap_f);
        assert!((corner - 159.0).abs() < 2.0, "corner {corner} Hz");
    }

    #[test]
    fn the_neck_has_the_500_1_nut_and_its_scale() {
        let n = HOFNER_500_1.resolve().neck;
        assert!((n.nut_width_mm - 42.0).abs() < 1e-4);
        assert_eq!((n.frets, n.scale_length_m), (22, SCALE_M));
    }
}
