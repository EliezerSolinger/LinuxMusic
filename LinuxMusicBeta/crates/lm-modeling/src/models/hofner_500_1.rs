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
//!   match; the layout below follows the brief **[unverified]**. The selector positions (both, neck, bridge) are
//!   **[guess]** for the rhythm/solo switch. The bass on/off is not modelled (gap).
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
use crate::pickup::circuit::{SwitchPosition, UnitHookup, UnitSpec, WiringSchematic};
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

/// The 500/1's neck: 30 in, 22 frets, rosewood board **[src]**; the maple neck of the base layer.
pub static HOFNER_NECK: Layer<NeckDefO> = Layer::over(
    "neck-hofner-500-1",
    &NECK_MAPLE_BASS_34_20,
    NeckDefO {
        scale_length_m: Some(SCALE_M),
        frets: Some(FRETS),
        neck_wood: Some(Wood::Maple),
        board_wood: Some(Wood::Rosewood),
        ..NeckDefO::NONE
    },
);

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

/// Two units (each a humbucker, series), each on its own volume. Positions: both (0), neck only (1, "rhythm"), bridge
/// only (2, "solo") **[guess for the rhythm/solo switch]**. No tone circuit (see the module docs).
pub static HOFNER_WIRING: WiringSchematic = schematic(
    [
        UnitSpec { first_coil: 0, n_coils: 2, mutual_k: 0.35, volume: 0, tone: None },
        UnitSpec { first_coil: 2, n_coils: 2, mutual_k: 0.35, volume: 1, tone: None },
    ],
    [
        SwitchPosition { units: [UnitHookup::ON, UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF] },
        SwitchPosition { units: [UnitHookup::OFF, UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF] },
        SwitchPosition { units: [UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF, UnitHookup::OFF] },
    ],
    [audio_pot(VOLUME_OHM), audio_pot(VOLUME_OHM)],
    [],
);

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
