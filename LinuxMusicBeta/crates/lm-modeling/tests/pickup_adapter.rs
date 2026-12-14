//! The component presets become the stage's constants (`pickup::adapter`, docs/pickup-simulation.md 6.2): one table
//! of electrical values, the units of the positions, the wiring of a humbucker and of a split coil, the output
//! calibration, and the hum cancelling of a reversed winding.

use core::f64::consts::PI;
use lm_modeling::components::{PAF, PRECISION_SPLIT_COIL, STRAT_RIG, STRAT_SINGLE};
use lm_modeling::components::{LES_PAUL_RIG, NO_RIG, PickupAt, PickupRig, PickupSetup};
use lm_modeling::pickup::adapter::{self, AdaptError, REF_PICKUP_OUTPUT_V, REF_STRING_VELOCITY_M_S, coil_electrical};
use lm_modeling::pickup::presets::{
    BASS_SCALE_M, LES_PAUL_SCALE_M, PRECISION_WIRING, STRAT_SCALE_M, precision_params, single_coil, strat_params,
};
use lm_modeling::pickup::{CoilBank, Load, MAX_COILS, MagneticPickup, WiringSchematic};
use lm_modeling::{Pickup, PickupInput, Resolve, SampleRate, Stage};

const FS: f64 = 48_000.0;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1e-12)
}

#[test]
fn one_table_the_coil_halves_give_back_the_pair_totals() {
    // the component table is the only source: the Precision's pair is 10.5 kOhm and 5.9 H (the doc's [src] values)
    let pair = PRECISION_SPLIT_COIL.try_resolve().unwrap();
    assert!(close(f64::from(pair.dcr_ohm), 10_500.0, 1e-9) && close(f64::from(pair.inductance_h), 5.9, 1e-6));
    let half = coil_electrical(&pair, 0.0);
    assert!(close(f64::from(half.r_dc_ohm), 5_250.0, 1e-6), "half DCR {}", half.r_dc_ohm);
    assert!(close(f64::from(half.l_henry), 2.95, 1e-6), "half L {}", half.l_henry);
    // the stage's series pair adds back the totals
    let p = precision_params();
    let r: f64 = (0..2).map(|c| f64::from(p.coils[c].electrical.r_dc_ohm)).sum();
    let l: f64 = (0..2).map(|c| f64::from(p.coils[c].electrical.l_henry)).sum();
    assert!(close(r, 10_500.0, 1e-6) && close(l, 5.9, 1e-6), "pair {r} ohm {l} H");
    // the Jazz neck and bridge are the doc's two values, not a copy of one
    let neck = lm_modeling::components::JAZZ_NECK_SINGLE.try_resolve().unwrap();
    let bridge = lm_modeling::components::JAZZ_BRIDGE_SINGLE.try_resolve().unwrap();
    assert_eq!((neck.dcr_ohm, neck.inductance_h), (7_250.0, 3.2));
    assert_eq!((bridge.dcr_ohm, bridge.inductance_h), (7_500.0, 3.35));
    // the Strat's value is the middle of its range, and the same value reaches the stage
    let strat = STRAT_SINGLE.try_resolve().unwrap();
    let s = strat_params(false);
    assert!(close(f64::from(s.coils[0].electrical.r_dc_ohm), f64::from(strat.dcr_ohm), 1e-6));
    assert!(close(f64::from(s.coils[2].electrical.l_henry), f64::from(strat.inductance_h), 1e-6));
    // a PAF humbucker's coils: the pair's 7.7 kOhm and 4.5 H, split with the coupling of the Les Paul unit
    let paf = PAF.try_resolve().unwrap();
    let lp = lm_modeling::pickup::presets::les_paul_params();
    let k = 0.35f64;
    let l_sum = f64::from(lp.coils[0].electrical.l_henry) * (2.0 + 2.0 * k);
    assert!(close(l_sum, f64::from(paf.inductance_h), 1e-5), "PAF pair {l_sum} H");
}

#[test]
fn units_are_metres_from_the_fraction_of_the_scale() {
    // the Strat's three coils at 0.085, 0.17 and 0.247 of the 648 mm scale: 55, 110 and 160 mm from the saddle
    let s = strat_params(false);
    let want = [0.085, 0.17, 0.247].map(|f| f * STRAT_SCALE_M);
    for (c, w) in want.iter().enumerate() {
        let got = s.coils[c].pos_from_bridge_m;
        assert!((got - w).abs() < 1e-6, "coil {c} at {got} m, want {w} m");
    }
    assert!((s.coils[2].pos_from_bridge_m - 0.160).abs() < 0.001, "the neck coil is 16 cm from the bridge, not 25");
    // the same conversion for a bass and a humbucker: the Les Paul bridge pair straddles 54 mm by 19 mm
    let lp = lm_modeling::pickup::presets::les_paul_params();
    let (a, b) = (lp.coils[0].pos_from_bridge_m, lp.coils[1].pos_from_bridge_m);
    assert!((b - a - 0.019).abs() < 1e-6, "coils 19 mm apart: {}", b - a);
    assert!(((a + b) * 0.5 - 0.0859 * LES_PAUL_SCALE_M).abs() < 1e-6);
    let p = precision_params();
    // the Precision's split coil at 0.165 of the scale (docs/baixo-lm-precision.md 4); its halves 5 mm either side
    assert!((p.coils[0].pos_from_bridge_m - 0.165 * BASS_SCALE_M + 0.005).abs() < 1e-5);
}

#[test]
fn a_humbucker_reverses_the_second_coil_and_its_magnet() {
    let lp = lm_modeling::pickup::presets::les_paul_params();
    assert_eq!(lp.coils[0].string_sign(), 1.0);
    assert_eq!(lp.coils[1].string_sign(), 1.0, "the strings' signals add");
    assert_eq!((lp.coils[1].polarity, lp.coils[1].magnet_sign), (-1.0, -1.0), "the winding and the magnet reversed");
    // a single coil is not reversed
    assert_eq!(strat_params(false).coils[0].string_sign(), 1.0);
}

#[test]
fn the_split_coil_reads_its_own_two_strings() {
    let p = precision_params();
    assert_eq!(p.n_strings, 4);
    assert_eq!(&p.coils[0].strings[..4], &[1.0, 1.0, 0.0, 0.0], "the bridge half reads E and A");
    assert_eq!(&p.coils[1].strings[..4], &[0.0, 0.0, 1.0, 1.0], "the other half reads D and G");
    // stage level: a string moved reaches its own half only
    let mut bank = CoilBank::new(&p, SampleRate::new(FS as f32));
    let taps = bank.tap_positions().to_vec();
    for moving in [0usize, 2] {
        let mut inp = [PickupInput::default(); 4];
        for (s, i) in inp.iter_mut().enumerate() {
            i.element = s as u8;
            i.tap_count = taps.len() as u8;
            let a = if s == moving { 1e-4 } else { 0.0 };
            for (q, t) in i.taps.iter_mut().enumerate().take(taps.len()) {
                *t = a * (1.0 + q as f32 * 0.01);
            }
        }
        let mut emf = [0.0; MAX_COILS];
        // the first sample starts the flux from rest, the second one moves it
        bank.tick(&inp, &[true, true, false, false], &mut emf);
        let mut inp2 = inp;
        for i in inp2.iter_mut() {
            for t in i.taps.iter_mut() {
                *t *= 1.5;
            }
        }
        bank.tick(&inp2, &[true, true, false, false], &mut emf);
        let (h0, h1) = (emf[0].abs(), emf[1].abs());
        if moving == 0 {
            assert!(h0 > 1e-3 && h1 < 1e-12 * h0.max(1.0), "string 0 reaches the bridge half only: {h0} {h1}");
        } else {
            assert!(h1 > 1e-3 && h0 < 1e-12 * h1.max(1.0), "string 2 reaches the neck half only: {h0} {h1}");
        }
        bank.reset();
    }
}

#[test]
fn a_uniform_hum_cancels_in_the_reversed_winding_and_a_single_coil_hears_it() {
    let rate = SampleRate::new(FS as f32);
    let mut pk = MagneticPickup::new(&precision_params(), rate);
    let mut single = MagneticPickup::new(&strat_params(false), rate);
    let mut worst_p: f64 = 0.0;
    let mut worst_s: f64 = 0.0;
    let quiet = [PickupInput::default(); 6];
    for i in 0..4800 {
        let hum = 1e-3 * (2.0 * PI * 60.0 * i as f64 / FS).sin();
        worst_p = worst_p.max(f64::from(pk.tick_with_hum(&quiet[..4], hum)).abs());
        worst_s = worst_s.max(f64::from(single.tick_with_hum(&quiet[..6], hum)).abs());
    }
    println!("60 Hz hum of 1 mV: humbucker output {worst_p:e} V, single coil {worst_s:e} V");
    assert!(worst_s > 1e-4, "a single coil picks the hum up: {worst_s}");
    assert!(worst_p < 1e-9, "the reversed winding cancels it: {worst_p}");
}

#[test]
fn a_typical_pluck_gives_the_reference_output_and_its_dbfs() {
    // a 41.2 Hz string (E1) swinging at 0.1 m/s at the pickup: displacement amplitude v / (2 pi f)
    let f = 41.2f64;
    let amp = f64::from(REF_STRING_VELOCITY_M_S) / (2.0 * PI * f);
    let mut pk = MagneticPickup::new(&precision_params(), SampleRate::new(FS as f32));
    let taps = pk.tap_positions().to_vec();
    let mut peak: f64 = 0.0;
    let n = (FS / f) as usize * 20;
    for i in 0..n {
        let x = amp * (2.0 * PI * f * i as f64 / FS).sin();
        let mut inp = [PickupInput::default(); 4];
        inp[0].tap_count = taps.len() as u8;
        for t in inp[0].taps.iter_mut().take(taps.len()) {
            *t = x as f32;
        }
        let y = f64::from(pk.tick(&inp));
        if i > n / 2 {
            peak = peak.max(y.abs());
        }
    }
    let dbfs = adapter::volts_to_dbfs(peak as f32);
    println!("typical pluck: {peak:.3} V peak = {dbfs:.1} dBFS (reference {REF_PICKUP_OUTPUT_V} V)");
    assert!(peak > 0.1 && peak < 0.3, "a passive bass pluck is 100 to 300 mV: {peak}");
    assert!((peak / f64::from(REF_PICKUP_OUTPUT_V) - 1.0).abs() < 0.15, "near the reference {peak}");
    assert!(dbfs < -10.0 && dbfs > -20.0);
    assert_eq!(adapter::volts_to_dbfs(adapter::FULL_SCALE_V), 0.0, "1 V is 0 dBFS");
}

#[test]
fn an_unmatched_or_non_magnetic_setup_is_an_error() {
    let rig = &STRAT_RIG;
    // the wrong wiring for the setup: three units needed
    let w: &WiringSchematic = rig.wiring;
    let mut two = *w;
    two.n_units = 2;
    assert_eq!(
        adapter::magnetic_params_with(rig.setup, &two, STRAT_SCALE_M, 6, Load::STANDARD).err(),
        Some(AdaptError::UnitMismatch { index: 2 })
    );
    // a piezo cannot be magnetic
    static PIEZO_AT: [PickupAt; 1] =
        [PickupAt { pickup: &lm_modeling::components::PIEZO_UNDERSADDLE, position: 0.2 }];
    static PIEZO_SET: PickupSetup = PickupSetup { name: "piezo", pickups: &PIEZO_AT };
    static PIEZO_RIG: PickupRig = PickupRig { setup: &PIEZO_SET, wiring: &PRECISION_WIRING };
    assert_eq!(
        adapter::magnetic_params(&PIEZO_RIG, 0.65, 6, Load::STANDARD).err(),
        Some(AdaptError::NotMagnetic { index: 0 })
    );
    // the empty rig is an empty instrument, not a panic
    assert!(adapter::magnetic_params(&NO_RIG, 0.65, 6, Load::STANDARD).is_ok());
    assert!(adapter::magnetic_params(&LES_PAUL_RIG, LES_PAUL_SCALE_M, 6, Load::STANDARD).is_ok());
}

#[test]
fn a_single_coil_helper_is_the_reference_gain() {
    let c = single_coil(1, 0.1, coil_electrical(&STRAT_SINGLE.try_resolve().unwrap(), 0.0), 0.003, 0.003);
    assert!(close(f64::from(c.magnet_gain), f64::from(adapter::REF_MAGNET_GAIN), 1e-6));
}
