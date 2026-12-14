//! Fender Jazz Bass, early 1960s (the '60s model). Sources and confidence: docs/baixo-lm-models.md section 1.
//!
//! * 34 in scale (0.8636 m), 20 frets, maple neck, rosewood board, alder body **[src: Wikipedia Fender Jazz Bass;
//!   vintage listings]**. Nut width 1.5 in (38.1 mm) **[src: vintage listings]**: the `NeckDef` has no nut field, so
//!   it is not stored here (gap). Fingerboard radius 7.25 in **[src: listings]**: no field either (gap).
//! * Two single coils, two pole pieces per string, spaced 3.6 in (91 mm) centre to centre from 1960 to 1970
//!   **[src: Wikipedia]**. Alnico 2 and the DCR/inductance of the '62-style set **[src: Fender Pure Vintage '62
//!   Jazz set, via docs/pickup-simulation.md 1.6]**. Their absolute position from the bridge is **[guess]**.
//! * Controls: volume and tone per pickup (the 1960 stacked pots), the volume-volume-tone layout from 1963
//!   **[src: Wikipedia; wiring summaries]**. This model uses the 1963 layout the brief asks for, with one tone.
//! * Tone cap **0.047 uF [src: wiring summaries, "standard" for volume-volume-tone Jazz wiring; the period value per
//!   year is not verified]**. The older `pickup::presets::JAZZ_WIRING` uses 22 nF **[guess]** and a bridge/neck
//!   selector, which is not the '60s Jazz: left untouched (another agent's file scope); see the docs.
//! * Strings: the stock set of the 1960s is not published; the modern 45-105 round nickel is used **[guess]**.
//! * Bridge: the four-saddle steel bridge of the Precision, **[guess]** for the Jazz.

use super::{at, audio_pot, audio_tone, rig, schematic};
use crate::ControlSpec;
use crate::Family;
use crate::components::{
    BODY_SOLID_ALDER_BASS, BRIDGE_FENDER_BASS_STEEL, JAZZ_BRIDGE_SINGLE, JAZZ_NECK_SINGLE, NECK_MAPLE_BASS_34_20,
    PickupRig, PickupSetup, ROUNDWOUND_NICKEL_045_105,
};
use crate::model_preset::{ModelPreset, Pick};
use crate::pickup::circuit::{SwitchPosition, UnitHookup, UnitSpec, WiringSchematic};

/// Scale length, metres (34 in) **[src]**.
pub const SCALE_M: f32 = 0.8636;
/// Frets **[src]**.
pub const FRETS: u8 = 20;
/// Nut width, metres, 1.5 in **[src: vintage listings]**. Not a `NeckDef` field: recorded for the next framework step.
pub const NUT_WIDTH_M: f32 = 0.0381;
/// Centre-to-centre spacing of the two pickups, metres (3.6 in, 1960 to 1970) **[src: Wikipedia]**.
pub const PICKUP_SPACING_M: f32 = 0.0910;
/// Tone capacitor, farads **[src: wiring summaries; year not verified]**.
pub const TONE_CAP_F: f32 = 0.047e-6;
/// Volume and tone pot, ohms (250k audio) **[src: wiring summaries]**.
pub const POT_OHM: f32 = 250e3;

/// Bridge pickup centre from the bridge, fraction of the scale **[guess: nominal layout]**.
pub const BRIDGE_POS: f32 = 0.09;
/// Neck pickup centre: the bridge one plus the 91 mm spacing over the 863.6 mm scale **[calc from src spacing]**.
pub const NECK_POS: f32 = BRIDGE_POS + PICKUP_SPACING_M / SCALE_M;

/// The two single coils, bridge first.
pub static JAZZ_SETUP_60S: PickupSetup = PickupSetup {
    name: "jazz-1960s",
    pickups: &[at(&JAZZ_BRIDGE_SINGLE, BRIDGE_POS), at(&JAZZ_NECK_SINGLE, NECK_POS)],
};

/// Both pickups on, one selector position (no selector on a Jazz: the two volumes blend them). Unit 0 is the bridge
/// pickup and carries the one tone; unit 1 has no tone.
pub static JAZZ_WIRING_60S: WiringSchematic = schematic(
    [
        UnitSpec { first_coil: 0, n_coils: 1, mutual_k: 0.0, volume: 0, tone: Some(0) },
        UnitSpec { first_coil: 1, n_coils: 1, mutual_k: 0.0, volume: 1, tone: None },
    ],
    [SwitchPosition { units: [UnitHookup::ON, UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF] }],
    [audio_pot(POT_OHM), audio_pot(POT_OHM)],
    [audio_tone(POT_OHM, TONE_CAP_F)],
);

/// The Jazz's pickups and wiring.
pub static JAZZ_RIG_60S: PickupRig = rig(&JAZZ_SETUP_60S, &JAZZ_WIRING_60S);

/// The '60s Jazz Bass. A root model: its own strings, pickups, body, neck and bridge.
pub static JAZZ_BASS_60S: ModelPreset = ModelPreset {
    maker: "Fender",
    year: 1960,
    blurb: "Two single coils, volume and volume and tone, 34 in scale, 20 frets. Brighter than the Precision.",
    strings: Pick::Use(&ROUNDWOUND_NICKEL_045_105),
    pickups: Pick::Use(&JAZZ_RIG_60S),
    body: Pick::Use(&BODY_SOLID_ALDER_BASS),
    neck: Pick::Use(&NECK_MAPLE_BASS_34_20),
    bridge: Pick::Use(&BRIDGE_FENDER_BASS_STEEL),
    controls: Some(ControlSpec::ELECTRIC),
    ..ModelPreset::root("bass.jazz-1960", "Jazz Bass '60s", Family::Bass)
};
