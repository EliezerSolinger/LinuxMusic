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
//! * The preamp: active, 9 V battery **[src: Seymour Duncan StingRay preamp page]** (the 18 V in
//!   `docs/pickup-simulation.md` 1.10 and `pickup::preamp` is not from a source read here: a conflict, flagged).
//!   The first version had 2 bands, bass and treble, a midrange added later **[src: Wikipedia]**. No published
//!   frequency response for the 1976 unit was found (docs/baixo-lm-models.md 2.4). The `pickup::preamp::ActivePreamp`
//!   constants are not set here: a `ModelPreset` has no preamp slot yet (framework gap, reported).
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
    }],
    [audio_pot(VOLUME_OHM)],
    [],
);

/// The StingRay's pickup and wiring.
pub static STINGRAY_RIG: PickupRig = rig(&STINGRAY_SETUP, &STINGRAY_WIRING);

/// The StingRay, 1976. Electric, with the active preamp not yet a model slot (see the module docs).
pub static STINGRAY_1976: ModelPreset = ModelPreset {
    maker: "Music Man",
    year: 1976,
    blurb: "One large humbucker, active preamp on a 9 V battery, bright and punchy, 34 in scale.",
    strings: Pick::Use(&ROUNDWOUND_NICKEL_045_105),
    pickups: Pick::Use(&STINGRAY_RIG),
    body: Pick::Use(&BODY_SOLID_ALDER_BASS),
    neck: Pick::Use(&NECK_MAPLE_BASS_34_20),
    bridge: Pick::Use(&BRIDGE_FENDER_BASS_STEEL),
    controls: Some(ControlSpec::ELECTRIC),
    ..ModelPreset::root("bass.stingray-1976", "StingRay 1976", Family::Bass)
};
