//! The wiring schematics of the instruments whose pickup setups are in `components` (docs/pickup-simulation.md 1.5,
//! 6.2), and the stage constants built from them through the adapter. The electrical values are not here: they are
//! the one table in `components` (`PRECISION_SPLIT_COIL`, `STRAT_SINGLE`, ...), read by `pickup::adapter`.
//!
//! The Precision's pots and cap: 250k audio volume and 250k audio tone, a 0.1 uF tone cap **[src: Fender reissue
//! wiring sheet, as summarised in docs/baixo-lm-precision.md; verify for the '57]**; the aftermarket kits use 0.047 uF.

use super::adapter::{magnetic_params, magnetic_params_with};
use super::circuit::{
    Bleed, Load, MAX_POSITIONS, MAX_TONES, MAX_UNITS, MAX_VOLUMES, PotSpec, SwitchPosition, Taper, ToneSpec,
    UnitHookup, UnitSpec, WiringSchematic,
};
use super::magnetic::{MagneticCoil, MagneticParams};
use super::preamp::ActivePreampO;
use crate::components::{LES_PAUL_RIG, PRECISION_RIG, STRAT_RIG};
use crate::preset::Layer;

const fn unit(first: u8, n: u8, k: f32, volume: u8, tone: Option<u8>) -> UnitSpec {
    UnitSpec { first_coil: first, n_coils: n, mutual_k: k, volume, tone }
}

const fn pos(units: [UnitHookup; MAX_UNITS]) -> SwitchPosition {
    SwitchPosition { units, bass_cut: false }
}

const UNIT_NONE: UnitSpec = unit(0, 1, 0.0, 0, None);
const HOOK_OFF: [UnitHookup; MAX_UNITS] = [UnitHookup::OFF; MAX_UNITS];
const POT_NONE: PotSpec = PotSpec { ohms: 1.0e9, taper: Taper::Linear, bleed: None };
const TONE_NONE: ToneSpec = ToneSpec { pot_ohms: 1.0, taper: Taper::Linear, cap_f: 1e-9, on_sum: false };

/// A wiring with no units (acoustic models): silent.
pub static NO_WIRING: WiringSchematic = WiringSchematic {
    n_units: 0,
    units: [UNIT_NONE; MAX_UNITS],
    n_positions: 1,
    positions: [pos(HOOK_OFF); MAX_POSITIONS],
    n_volumes: 0,
    volumes: [POT_NONE; MAX_VOLUMES],
    n_tones: 0,
    tones: [TONE_NONE; MAX_TONES],
    bass_cut: None,
};

/// Fender Precision: one split coil (its two halves in series, humbucking), one 250k audio volume and one 250k audio
/// tone with a 0.1 uF cap **[src, verify for '57]**, one selector position. The network of pickup-simulation 6.2.
/// Pub constants below: [`PRECISION_VOLUME_OHM`], [`PRECISION_TONE_OHM`], [`PRECISION_TONE_CAP_F`].
pub static PRECISION_WIRING: WiringSchematic = WiringSchematic {
    n_units: 1,
    units: [unit(0, 2, 0.0, 0, Some(0)), UNIT_NONE, UNIT_NONE, UNIT_NONE],
    n_positions: 1,
    positions: [
        pos([UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF, UnitHookup::OFF]),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
    ],
    n_volumes: 1,
    volumes: [PotSpec { ohms: PRECISION_VOLUME_OHM, taper: Taper::Audio, bleed: None }; MAX_VOLUMES],
    n_tones: 1,
    tones: [ToneSpec { pot_ohms: PRECISION_TONE_OHM, taper: Taper::Audio, cap_f: PRECISION_TONE_CAP_F, on_sum: false };
        MAX_TONES],
    bass_cut: None,
};

/// The Precision's volume pot, ohms (250k audio) **[src: aftermarket and reissue summaries]**.
pub const PRECISION_VOLUME_OHM: f32 = 250e3;
/// The Precision's tone pot, ohms (250k audio) **[src: same]**.
pub const PRECISION_TONE_OHM: f32 = 250e3;
/// The Precision's tone cap, farads (0.1 uF) **[src: Fender reissue sheet; verify for '57]**.
pub const PRECISION_TONE_CAP_F: f32 = 0.1e-6;

/// Fender Jazz Bass, '60s: two single coils, each on its own volume pot (volume, volume), and one tone pot with its
/// cap shared by both pickups: the tone hangs on the node where the two volume wipers join, so it loads the sum of
/// the selected pickups (the one tone of the 1960s Jazz). Both pickups are always on: no selector. The pots are 250k
/// audio **[listing: CTS 250k audio, two volume and one tone]**; the tone cap 0.047 uF **[wiring summaries,
/// "standard" for volume-volume-tone; the period value per year is not verified]**. Unit 0 is the bridge pickup,
/// unit 1 the neck pickup; both name tone 0 (so the tone stays in circuit whichever of them is on).
pub static JAZZ_WIRING: WiringSchematic = WiringSchematic {
    n_units: 2,
    units: [unit(0, 1, 0.0, 0, Some(0)), unit(1, 1, 0.0, 1, Some(0)), UNIT_NONE, UNIT_NONE],
    n_positions: 1,
    positions: [
        pos([UnitHookup::ON, UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF]),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
    ],
    n_volumes: 2,
    volumes: [PotSpec { ohms: JAZZ_POT_OHM, taper: Taper::Audio, bleed: None }; MAX_VOLUMES],
    n_tones: 1,
    tones: [ToneSpec { pot_ohms: JAZZ_POT_OHM, taper: Taper::Audio, cap_f: JAZZ_TONE_CAP_F, on_sum: true }; MAX_TONES],
    bass_cut: None,
};

/// The Jazz's pots: 250k audio, each volume and the tone **[listing]**.
pub const JAZZ_POT_OHM: f32 = 250e3;
/// The Jazz's tone cap, farads: 0.047 uF **[wiring summaries; period value not verified]**.
pub const JAZZ_TONE_CAP_F: f32 = 0.047e-6;

/// Fender Stratocaster: three single coils (bridge 0, middle 1, neck 2), a 5-way switch (positions 1..5 are
/// indices 0..4: bridge, bridge+middle, middle, middle+neck, neck), one 250k audio volume with the treble bleed
/// off (see [`strat_wiring`]), tone 1 (neck) and tone 2 (middle) 250k with 22 nF caps. Positions 2 and 4 are two
/// coils in parallel.
pub static STRAT_WIRING: WiringSchematic = WiringSchematic {
    n_units: 3,
    units: [unit(0, 1, 0.0, 0, None), unit(1, 1, 0.0, 0, Some(1)), unit(2, 1, 0.0, 0, Some(0)), UNIT_NONE],
    n_positions: 5,
    positions: [
        pos([UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF, UnitHookup::OFF]),
        pos([UnitHookup::ON, UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF]),
        pos([UnitHookup::OFF, UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF]),
        pos([UnitHookup::OFF, UnitHookup::ON, UnitHookup::ON, UnitHookup::OFF]),
        pos([UnitHookup::OFF, UnitHookup::OFF, UnitHookup::ON, UnitHookup::OFF]),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
    ],
    n_volumes: 1,
    volumes: [PotSpec { ohms: 250e3, taper: Taper::Audio, bleed: None }; MAX_VOLUMES],
    n_tones: 2,
    tones: [ToneSpec { pot_ohms: 250e3, taper: Taper::Audio, cap_f: 22e-9, on_sum: false }; MAX_TONES],
    bass_cut: None,
};

/// The Strat's wiring with or without the treble bleed on the volume (1000 pF, 130 kOhm across it).
pub fn strat_wiring(bleed: bool) -> WiringSchematic {
    let mut w = STRAT_WIRING;
    let bleed = bleed.then_some(Bleed { cap_f: 1000e-12, series_ohm: 0.0, parallel_ohm: 130e3 });
    w.volumes = [PotSpec { ohms: 250e3, taper: Taper::Audio, bleed }; MAX_VOLUMES];
    w
}

/// Gibson Les Paul: two humbuckers (bridge unit 0, neck unit 1), a 3-way toggle (neck, both, bridge), two 500k audio
/// volumes and two 500k tones with 22 nF caps (the 50s wiring is not modelled). Series coils with a coupling of 0.35.
pub static LES_PAUL_WIRING: WiringSchematic = WiringSchematic {
    n_units: 2,
    units: [unit(0, 2, 0.35, 0, Some(0)), unit(2, 2, 0.35, 1, Some(1)), UNIT_NONE, UNIT_NONE],
    n_positions: 3,
    positions: [
        pos([UnitHookup::OFF, UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF]),
        pos([UnitHookup::ON, UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF]),
        pos([UnitHookup::ON, UnitHookup::OFF, UnitHookup::OFF, UnitHookup::OFF]),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
        pos(HOOK_OFF),
    ],
    n_volumes: 2,
    volumes: [PotSpec { ohms: 500e3, taper: Taper::Audio, bleed: None }; MAX_VOLUMES],
    n_tones: 2,
    tones: [ToneSpec { pot_ohms: 500e3, taper: Taper::Audio, cap_f: 22e-9, on_sum: false }; MAX_TONES],
    bass_cut: None,
};

/// The StingRay 1976's active preamp, 2 bands (bass shelf and treble shelf), on a 9 V battery **[src: Seymour Duncan
/// StingRay preamp page: 9 V; Wikipedia: first version 2 bands]**. No curve of the 1976 unit is published (docs/
/// baixo-lm-models.md 2.4). The ranges are **[listing]** seller claims for a clone of the pre-Ernie Ball 2-band
/// preamp (bass +14/-7 dB at 40 Hz, treble +20/-16 dB at 10 kHz); `ActivePreamp` has one symmetric range per band, so
/// the boost and the cut are averaged here: 10.5 dB and 18 dB **[guess]**. The headroom: about 4 V of swing from a
/// 9 V supply, scaled from the 18 V figure (8 V) **[guess]**. Gain at unity **[guess]**.
pub static PREAMP_STINGRAY_1976_2BAND: Layer<ActivePreampO> = Layer::root(
    "preamp-stingray-1976-2band",
    ActivePreampO {
        gain: Some(1.0),
        bass_hz: Some(40.0),
        bass_range_db: Some(10.5),
        treble_hz: Some(10_000.0),
        treble_range_db: Some(18.0),
        headroom_v: Some(4.0),
        ..ActivePreampO::NONE
    },
);

/// The StingRay's 3-band preamp (the later version with a midrange) **[src: Wikipedia: a midrange was added later;
/// Seymour Duncan: bass, midrange and treble controls]**. The midrange centre near 500 Hz **[forum, a current 3-band
/// design]**; its Q and range are **[guess]**: nothing is published. The shelves are those of the 2-band preset.
pub static PREAMP_STINGRAY_3BAND: Layer<ActivePreampO> = Layer::over(
    "preamp-stingray-3band",
    &PREAMP_STINGRAY_1976_2BAND,
    ActivePreampO { mid_hz: Some(500.0), mid_q: Some(0.7), mid_range_db: Some(6.0), ..ActivePreampO::NONE },
);

/// Scale lengths of the instruments (metres): the Stratocaster 25.5 in, the Les Paul 24.75 in, a 34 in bass.
pub const STRAT_SCALE_M: f32 = 0.6477;
pub const LES_PAUL_SCALE_M: f32 = 0.62865;
pub const BASS_SCALE_M: f32 = 0.8636;

/// The Precision's stage constants (4 strings, 34 inch scale).
pub fn precision_params() -> MagneticParams {
    magnetic_params(&PRECISION_RIG, BASS_SCALE_M, 4, Load::STANDARD).expect(SETUP_MATCHES)
}

/// The Strat's stage constants, the treble bleed on or off.
pub fn strat_params(bleed: bool) -> MagneticParams {
    magnetic_params_with(STRAT_RIG.setup, &strat_wiring(bleed), STRAT_SCALE_M, 6, Load::STANDARD)
        .expect(SETUP_MATCHES)
}

/// The Les Paul's stage constants (6 strings).
pub fn les_paul_params() -> MagneticParams {
    magnetic_params(&LES_PAUL_RIG, LES_PAUL_SCALE_M, 6, Load::STANDARD).expect(SETUP_MATCHES)
}

/// Why the static setups cannot fail: each is checked against its wiring by the tests.
const SETUP_MATCHES: &str = "the component setup matches its wiring (pickup tests)";

/// A single coil at `pos_m` from the bridge, reading `n` strings, with the given electrical values and pole gap
/// (for tests that build their own pickup). Output gain at the reference, Alnico V.
pub fn single_coil(
    n: usize,
    pos_m: f32,
    el: super::circuit::CoilElectrical,
    gap_bass_m: f32,
    gap_treble_m: f32,
) -> MagneticCoil {
    let mut strings = [0.0; super::magnetic::MAX_STRINGS];
    for s in strings.iter_mut().take(n) {
        *s = 1.0;
    }
    MagneticCoil {
        pos_from_bridge_m: pos_m,
        aperture_m: 0.006,
        polarity: 1.0,
        magnet_sign: 1.0,
        strings,
        gap_bass_m,
        gap_treble_m,
        pole_radius_m: 0.0016,
        magnet_gain: super::adapter::REF_MAGNET_GAIN,
        pull_n: 0.0,
        pol_h: 0.5,
        electrical: el,
    }
}
