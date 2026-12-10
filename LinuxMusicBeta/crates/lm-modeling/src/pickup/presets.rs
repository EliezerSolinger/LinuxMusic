//! Component presets of the pickups (docs/pickup-simulation.md 1.6, section 6.2): coils, wiring schematics and
//! the system parameters of a few instruments. Values come from the doc's table and are tagged **[verify]** there:
//! positions and magnet gains are placeholders until the data validation (section 6.5).

use super::circuit::{
    Bleed, CoilElectrical, Load, MAX_COILS, MAX_POSITIONS, MAX_TONES, MAX_UNITS, MAX_VOLUMES, PotSpec, SwitchPosition,
    Taper, ToneSpec, UnitHookup, UnitSpec, WiringSchematic,
};
use super::magnetic::{MAX_STRINGS, MagneticCoil, MagneticParams};

/// Fender Stratocaster vintage single coil. **[verify]**
pub const STRAT_SINGLE: CoilElectrical = CoilElectrical::new(5900.0, 2.4, 90e-12);
/// Gibson PAF-type coil (one half of the humbucker). **[verify]**
pub const PAF_COIL: CoilElectrical = CoilElectrical::new(4000.0, 2.1, 70e-12);
/// Fender Precision split-coil half (Pure Vintage '62: 10.5 kOhm, 5.9 H for the pair).
pub const PRECISION_HALF: CoilElectrical = CoilElectrical::new(5250.0, 2.95, 80e-12);
/// Fender Jazz Bass '62 neck coil.
pub const JAZZ_NECK: CoilElectrical = CoilElectrical::new(7250.0, 3.2, 90e-12);

fn weights(n: usize, f: impl Fn(usize) -> f32) -> [f32; MAX_STRINGS] {
    let mut w = [0.0; MAX_STRINGS];
    for (s, v) in w.iter_mut().enumerate().take(n) {
        *v = f(s);
    }
    w
}

/// A single coil under all `n` strings at `pos_m` from the bridge.
pub fn single_coil(n: usize, pos_m: f32, el: CoilElectrical, gap_bass_m: f32, gap_treble_m: f32) -> MagneticCoil {
    MagneticCoil {
        pos_from_bridge_m: pos_m,
        aperture_m: 0.006,
        polarity: 1.0,
        strings: weights(n, |_| 1.0),
        gap_bass_m,
        gap_treble_m,
        pole_radius_m: 0.0016,
        magnet_gain: 0.12,
        pull_n: 0.0,
        pol_h: 0.5,
        electrical: el,
    }
}

const fn pos1(u: [UnitHookup; MAX_UNITS]) -> SwitchPosition {
    SwitchPosition { units: u }
}

/// Fender Stratocaster: three single coils (bridge 0, middle 1, neck 2), a 5-way switch (positions 1..5 are
/// indices 0..4: bridge, bridge+middle, middle, middle+neck, neck), one 250k audio volume with a 1000 pF treble
/// bleed option off, tone 1 (neck) and tone 2 (middle) 250k with 22 nF caps. Positions 2 and 4 are two coils in
/// parallel.
pub fn strat_params(bleed: bool) -> MagneticParams {
    use UnitHookup as H;
    let off = H::OFF;
    let on = H::ON;
    let unit = |first, tone| UnitSpec { first_coil: first, n_coils: 1, mutual_k: 0.0, volume: 0, tone };
    let mut units = [unit(0, None); MAX_UNITS];
    units[1] = unit(1, Some(1));
    units[2] = unit(2, Some(0));
    let mut positions = [pos1([off; MAX_UNITS]); MAX_POSITIONS];
    positions[0] = pos1([on, off, off, off]);
    positions[1] = pos1([on, on, off, off]);
    positions[2] = pos1([off, on, off, off]);
    positions[3] = pos1([off, on, on, off]);
    positions[4] = pos1([off, off, on, off]);
    let bleed = bleed.then_some(Bleed { cap_f: 1000e-12, series_ohm: 0.0, parallel_ohm: 130e3 });
    let vol = PotSpec { ohms: 250e3, taper: Taper::Audio, bleed };
    let tone = ToneSpec { pot_ohms: 250e3, taper: Taper::Audio, cap_f: 22e-9 };
    let mut coils = [MagneticCoil::NONE; MAX_COILS];
    coils[0] = single_coil(6, 0.050, STRAT_SINGLE, 0.0032, 0.0022);
    coils[1] = single_coil(6, 0.105, STRAT_SINGLE, 0.0032, 0.0022);
    coils[2] = single_coil(6, 0.160, STRAT_SINGLE, 0.0032, 0.0022);
    MagneticParams {
        n_strings: 6,
        n_coils: 3,
        coils,
        wiring: WiringSchematic {
            n_units: 3,
            units,
            n_positions: 5,
            positions,
            n_volumes: 1,
            volumes: [vol; MAX_VOLUMES],
            n_tones: 2,
            tones: [tone; MAX_TONES],
        },
        load: Load::STANDARD,
        preamp: None,
    }
}

/// Gibson Les Paul: two humbuckers (bridge 0, neck 1), a 3-way toggle (neck, both, bridge), two 500k audio
/// volumes and two 500k tones with 22 nF caps (the 50s wiring is not modelled), series coils.
pub fn les_paul_params() -> MagneticParams {
    use UnitHookup as H;
    let off = H::OFF;
    let on = H::ON;
    let unit =
        |first, vol, tone| UnitSpec { first_coil: first, n_coils: 2, mutual_k: 0.35, volume: vol, tone: Some(tone) };
    let mut units = [unit(0, 0, 0); MAX_UNITS];
    units[1] = unit(2, 1, 1);
    let mut positions = [pos1([off; MAX_UNITS]); MAX_POSITIONS];
    positions[0] = pos1([off, on, off, off]);
    positions[1] = pos1([on, on, off, off]);
    positions[2] = pos1([on, off, off, off]);
    let vol = PotSpec { ohms: 500e3, taper: Taper::Audio, bleed: None };
    let tone = ToneSpec { pot_ohms: 500e3, taper: Taper::Audio, cap_f: 22e-9 };
    let coil = |pos: f32, pol: f32| {
        let mut c = single_coil(6, pos, PAF_COIL, 0.0030, 0.0025);
        c.polarity = pol;
        c.aperture_m = 0.010;
        c.magnet_gain = 0.08;
        c
    };
    let mut coils = [MagneticCoil::NONE; MAX_COILS];
    coils[0] = coil(0.0445, 1.0);
    coils[1] = coil(0.0635, 1.0);
    coils[2] = coil(0.1445, 1.0);
    coils[3] = coil(0.1635, 1.0);
    MagneticParams {
        n_strings: 6,
        n_coils: 4,
        coils,
        wiring: WiringSchematic {
            n_units: 2,
            units,
            n_positions: 3,
            positions,
            n_volumes: 2,
            volumes: [vol; MAX_VOLUMES],
            n_tones: 2,
            tones: [tone; MAX_TONES],
        },
        load: Load::STANDARD,
        preamp: None,
    }
}
