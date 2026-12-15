//! The pickup stages' measurements (docs/pickup-simulation.md 6.5, items 1 to 4 and the piezo).

use core::f64::consts::PI;
use lm_modeling::Resolve;
use lm_modeling::components::STRAT_SINGLE;
use lm_modeling::pickup::adapter::coil_electrical;
use lm_modeling::pickup::presets::{les_paul_params, single_coil, strat_params};
use lm_modeling::pickup::{
    CoilBank, CoilElectrical, CoilMode, ElectrostaticParams, ElectrostaticPickup, Load, MAX_COILS, MAX_STRINGS,
    MagneticControls, MagneticParams, MagneticPickup, PickupCircuit, PiezoEq, PiezoMount, PiezoParams, PiezoPickup,
    TineParams, TinePickup, WiringControls, WiringSchematic,
};
use lm_modeling::{Pickup, PickupInput, SampleRate, Stage};

const FS: f64 = 48_000.0;

fn db(x: f64) -> f64 {
    20.0 * x.log10()
}

/// Amplitude of the component at `f` over `n` samples (a whole number of periods).
fn amp_at(x: &[f64], f: f64, fs: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let w = 2.0 * PI * f * i as f64 / fs;
        re += v * w.cos();
        im += v * w.sin();
    }
    2.0 * (re * re + im * im).sqrt() / x.len() as f64
}

fn bank_params(coil: lm_modeling::pickup::MagneticCoil) -> MagneticParams {
    let mut p = strat_params(false);
    p.n_strings = 1;
    p.n_coils = 1;
    p.coils[0] = coil;
    p
}

fn one_string_coil(pos: f32, aperture: f32, gap: f32) -> lm_modeling::pickup::MagneticCoil {
    let mut c = single_coil(1, pos, coil_electrical(&STRAT_SINGLE.try_resolve().expect("resolves"), 0.0), gap, gap);
    c.aperture_m = aperture;
    c.magnet_gain = 1.0;
    c.pol_h = 0.0;
    c
}

/// Drive a bank with a standing wave `a * sin(k x) * cos(w t)` read at the bank's own taps; returns the EMF.
fn drive_bank(bank: &mut CoilBank, k: f64, a: f64, f: f64, periods: usize) -> Vec<f64> {
    let taps: Vec<f32> = bank.tap_positions().to_vec();
    let n = (FS / f) as usize * periods;
    let mut out = Vec::with_capacity(n);
    let mut inp = [PickupInput::default()];
    let used = [true, false, false, false];
    let mut emf = [0.0; MAX_COILS];
    for i in 0..n {
        let c = (2.0 * PI * f * i as f64 / FS).cos();
        inp[0].tap_count = taps.len() as u8;
        for (q, t) in taps.iter().enumerate() {
            inp[0].taps[q] = (a * (k * f64::from(*t)).sin() * c) as f32;
        }
        bank.tick(&inp, &used, &mut emf);
        out.push(emf[0]);
    }
    out
}

#[test]
fn position_comb_notches_at_predicted_harmonics() {
    let l = 0.648;
    let d = 0.162; // L/4: harmonics 4, 8 vanish
    let p = bank_params(one_string_coil(d as f32, 1e-4, 0.003));
    let f0 = 100.0;
    let a = 1e-5;
    let mut worst: f64 = 0.0;
    for n in 1..=9usize {
        let mut bank = CoilBank::new(&p, SampleRate::new(FS as f32));
        let k = n as f64 * PI / l;
        let fn_hz = n as f64 * f0;
        let out = drive_bank(&mut bank, k, a, fn_hz, 12);
        let skip = out.len() / 6;
        let got = amp_at(&out[skip..], fn_hz, FS);
        let w = 2.0 * PI * fn_hz / FS;
        let expect = FS * w.sin() * a * (n as f64 * PI * d / l).sin().abs();
        if expect < 1e-6 {
            // a notch: far below the neighbours' level
            let neighbour = FS * w.sin() * a;
            assert!(got < neighbour * 0.01, "n={n}: notch only {} dB", db(got / neighbour));
            println!("comb n={n}: notch, {:.1} dB below an unnotched harmonic", -db(got / neighbour));
        } else {
            let err = db(got / expect).abs();
            println!("comb n={n}: got/expect {err:.3} dB");
            worst = worst.max(err);
        }
    }
    assert!(worst < 0.5, "worst comb error {worst} dB");
}

#[test]
fn aperture_sinc_null() {
    let ap = 0.012;
    let x0 = |k: f64| (0.5 * PI + 4.0 * PI) / k; // sin(k x0) = 1
    let measure = |ka2: f64| {
        let k = 2.0 * ka2 / ap;
        let p = bank_params(one_string_coil(x0(k) as f32, ap as f32, 0.003));
        let mut bank = CoilBank::new(&p, SampleRate::new(FS as f32));
        let out = drive_bank(&mut bank, k, 1e-5, 1000.0, 12);
        let skip = out.len() / 6;
        let w = 2.0 * PI * 1000.0 / FS;
        amp_at(&out[skip..], 1000.0, FS) / (FS * w.sin() * 1e-5)
    };
    let half = measure(0.5 * PI);
    let null = measure(PI);
    let sinc_half = 1.0 / (0.5 * PI) * (0.5 * PI).sin();
    println!("aperture: ka/2=pi/2 -> {half:.4} (sinc {sinc_half:.4}); ka/2=pi -> {null:.2e}");
    assert!((half / sinc_half - 1.0).abs() < 0.01);
    assert!(null < 0.005, "null residue {null}");
}

/// A peak search on the analog closed form.
fn peak_hz(c: &PickupCircuit) -> f64 {
    let (mut best, mut at) = (0.0, 0.0);
    let mut f = 300.0;
    while f < 20_000.0 {
        let m = c.response(f);
        if m > best {
            best = m;
            at = f;
        }
        f *= 1.0005;
    }
    at
}

fn set_circuit(
    c: &mut PickupCircuit,
    coils: [CoilElectrical; MAX_COILS],
    sch: &WiringSchematic,
    ctl: &WiringControls,
    load: &Load,
) {
    c.set(&coils, &[1.0; MAX_COILS], sch, ctl, load);
}

#[test]
fn single_coil_into_cable_peaks_at_the_lc_frequency() {
    let el = CoilElectrical::new(6000.0, 2.4, 100e-12);
    let load = Load { cable_f: 600e-12, amp_r_ohm: 1.0e6, amp_c_f: 0.0 };
    let mut coils = [el; MAX_COILS];
    coils[1] = el;
    for rate in [48_000.0, 192_000.0] {
        let mut c = PickupCircuit::new(rate);
        set_circuit(&mut c, coils, &WiringSchematic::single_pickup(), &WiringControls::default(), &load);
        let expect = 1.0 / (2.0 * PI * (2.4f64 * 700e-12).sqrt());
        let got = peak_hz(&c);
        println!("RLC analog peak {got:.1} Hz, 1/(2 pi sqrt(LC)) = {expect:.1} Hz");
        assert!((got / expect - 1.0).abs() < 0.02);
        // the real-time filter at the host rate: bilinear warping shows at 48 kHz
        let mut best = (0.0, 0.0);
        let mut f = 0.7 * expect;
        while f < 1.3 * expect {
            let m = c.filter_response(f);
            if m > best.0 {
                best = (m, f);
            }
            f += expect * 0.01;
        }
        println!("  filter at {rate} Hz: peak {:.0} Hz ({:+.2} %)", best.1, 100.0 * (best.1 / expect - 1.0));
        assert!((best.1 / expect - 1.0).abs() < 0.02);
    }
}

fn strat_circuit(switch: u8, volume: f32, tone: f32) -> PickupCircuit {
    let p = strat_params(false);
    let mut el = [CoilElectrical::new(1.0, 1e-3, 0.0); MAX_COILS];
    let mut pol = [1.0; MAX_COILS];
    for c in 0..p.n_coils as usize {
        el[c] = p.coils[c].electrical;
        pol[c] = p.coils[c].string_sign();
    }
    let ctl =
        WiringControls { switch, volume: [volume; 4], tone: [tone; 4], mode_override: [None; 4], blend: [1.0; 4] };
    let mut c = PickupCircuit::new(FS);
    c.set(&el, &pol, &p.wiring, &ctl, &p.load);
    c
}

#[test]
fn strat_positions_2_and_4_are_parallel_coils() {
    let load = Load::STANDARD;
    let (l, cw) = (2.4f64, 90e-12);
    let cc = f64::from(load.cable_f + load.amp_c_f);
    let single = 1.0 / (2.0 * PI * (l * (cw + cc)).sqrt());
    let parallel = 1.0 / (2.0 * PI * ((l / 2.0) * (2.0 * cw + cc)).sqrt());
    let mut seen = Vec::new();
    for (idx, label) in
        [(0u8, "1 bridge"), (1, "2 bridge+middle"), (2, "3 middle"), (3, "4 middle+neck"), (4, "5 neck")]
    {
        let c = strat_circuit(idx, 1.0, 1.0);
        let f = peak_hz(&c);
        let gain_lf = c.response(100.0);
        println!("Strat position {label}: peak {f:.0} Hz, LF gain {gain_lf:.3}");
        seen.push((f, gain_lf));
    }
    // the heavy 250k loads damp the peak (it sits a few % below 1/(2 pi sqrt(LC))): compare the pairs' ratio
    let want = parallel / single;
    println!("predicted peak ratio parallel/single {want:.3}");
    for (par, sing) in [(1usize, 0usize), (3, 2)] {
        let got = seen[par].0 / seen[sing].0;
        println!("  position {} over {}: {got:.3}", par + 1, sing + 1);
        assert!((got / want - 1.0).abs() < 0.04);
    }
    for i in [0usize, 2, 4] {
        assert!((seen[i].0 / single - 1.0).abs() < 0.10);
    }
    // two equal EMFs through two coils in parallel (each with the other shorted): the same level as one coil
    assert!((db(seen[1].1 / seen[0].1)).abs() < 1.0);
}

#[test]
fn les_paul_volume_at_seven_loses_treble() {
    let p = les_paul_params();
    let mut el = [CoilElectrical::new(1.0, 1e-3, 0.0); MAX_COILS];
    let mut pol = [1.0; MAX_COILS];
    for c in 0..4 {
        el[c] = p.coils[c].electrical;
        pol[c] = p.coils[c].string_sign();
    }
    let at = |vol: f32| {
        let ctl =
            WiringControls { switch: 2, volume: [vol; 4], tone: [1.0; 4], mode_override: [None; 4], blend: [1.0; 4] };
        let mut c = PickupCircuit::new(FS);
        c.set(&el, &pol, &p.wiring, &ctl, &p.load);
        (c.response(100.0), c.response(2000.0), c.response(5000.0), peak_hz(&c))
    };
    let full = at(1.0);
    let seven = at(0.7);
    let tilt = |r: (f64, f64, f64, f64)| db(r.2 / r.0);
    println!(
        "LP vol 10: LF {:.3} 2k/100 {:.2} dB 5k/100 {:.2} dB peak {:.0} Hz",
        full.0,
        db(full.1 / full.0),
        tilt(full),
        full.3
    );
    println!(
        "LP vol 7: LF {:.3} 2k/100 {:.2} dB 5k/100 {:.2} dB peak {:.0} Hz",
        seven.0,
        db(seven.1 / seven.0),
        tilt(seven),
        seven.3
    );
    let loss = db(full.1 / full.0) - db(seven.1 / seven.0);
    println!("treble loss at 2 kHz relative to 100 Hz: {loss:.2} dB (5 kHz: {:.2} dB)", tilt(full) - tilt(seven));
    assert!(loss > 3.0);
    assert!(seven.0 < full.0);
}

#[test]
fn humbucker_series_parallel_split() {
    let p = les_paul_params();
    let mut el = [CoilElectrical::new(1.0, 1e-3, 0.0); MAX_COILS];
    let mut pol = [1.0; MAX_COILS];
    for c in 0..4 {
        el[c] = p.coils[c].electrical;
        pol[c] = p.coils[c].string_sign();
    }
    let run = |mode: Option<CoilMode>| {
        let mut ctl = WiringControls { switch: 2, ..WiringControls::default() }; // bridge only
        ctl.mode_override[0] = mode;
        let mut c = PickupCircuit::new(FS);
        c.set(&el, &pol, &p.wiring, &ctl, &p.load);
        (c.response(100.0), peak_hz(&c))
    };
    let series = run(None);
    let parallel = run(Some(CoilMode::Parallel));
    let split = run(Some(CoilMode::Single(0)));
    let oop = run(Some(CoilMode::OutOfPhase));
    println!("series   LF {:.3}  peak {:.0} Hz", series.0, series.1);
    println!("parallel LF {:.3}  peak {:.0} Hz", parallel.0, parallel.1);
    println!("split    LF {:.3}  peak {:.0} Hz", split.0, split.1);
    println!("out of phase LF {:.4} (series {:.3})", oop.0, series.0);
    let s_over_p = db(series.0 / parallel.0);
    println!("series over parallel: {s_over_p:.2} dB; split over parallel {:.2} dB", db(split.0 / parallel.0));
    assert!((s_over_p - 6.0).abs() < 1.0);
    assert!(db(split.0 / parallel.0).abs() < 1.0);
    assert!(series.1 < split.1 && split.1 < parallel.1);
    assert!(oop.0 < 0.1 * series.0, "out of phase cancels the string signal at low frequency");
}

#[test]
fn even_harmonics_grow_as_the_pickup_is_raised() {
    let f0 = 82.0;
    let a = 0.6e-3;
    let mut last: Option<(f64, f64)> = None;
    for gap_mm in [8.0f32, 5.0, 3.0, 2.0] {
        let p = bank_params(one_string_coil(0.1, 1e-4, gap_mm * 1e-3));
        let mut bank = CoilBank::new(&p, SampleRate::new(FS as f32));
        let n = 48_000usize; // 82 Hz * 1 s: a whole number of periods
        let used = [true, false, false, false];
        let mut emf = [0.0; MAX_COILS];
        let mut out = Vec::new();
        for i in 0..n {
            let x = (a * (2.0 * PI * f0 * i as f64 / FS).sin()) as f32;
            bank.tick(&[PickupInput { motion: x, ..PickupInput::default() }], &used, &mut emf);
            out.push(emf[0]);
        }
        let h1 = amp_at(&out[4800..], f0, FS);
        let h2 = amp_at(&out[4800..], 2.0 * f0, FS);
        let h3 = amp_at(&out[4800..], 3.0 * f0, FS);
        println!("gap {gap_mm} mm: H1 {h1:.4} V, H2/H1 {:.1} dB, H3/H1 {:.1} dB", db(h2 / h1), db(h3 / h1));
        if let Some((pr1, pr2)) = last {
            assert!(h2 / h1 > pr2, "H2/H1 must grow as the gap shrinks");
            assert!(h1 > pr1, "level must grow as the gap shrinks");
        }
        last = Some((h1, h2 / h1));
    }
}

fn run_stage<S: Pickup>(s: &mut S, f: f64, amp: f32, n: usize, mk: impl Fn(f32) -> PickupInput) -> Vec<f64> {
    (0..n).map(|i| f64::from(s.tick(&[mk(amp * (2.0 * PI * f * i as f64 / FS).sin() as f32)]))).collect()
}

#[test]
fn piezo_high_pass_corner() {
    let (r, c) = (1.0e6, 1.0e-9);
    let p = PiezoParams {
        n_strings: 1,
        weights: [1.0; MAX_STRINGS],
        sens_v_per_n: 1.0,
        c_p_f: c as f32,
        mount: [PiezoMount { hz: 2000.0, q: 2.0, gain_db: 0.0 }; 2],
        preamp_in_ohm: r as f32,
        c_load_f: 0.0,
        eq: PiezoEq::FLAT,
    };
    let s = PiezoPickup::new(&p, SampleRate::new(FS as f32));
    let fc = 1.0 / (2.0 * PI * r * c);
    let m = s.electrical_response(fc);
    println!("piezo corner {fc:.2} Hz: |H| = {:.3} dB", db(m));
    assert!((db(m) + 3.0103).abs() < 0.05);
    // the running stage: -3 dB re the passband at the corner
    let mut s = PiezoPickup::new(&p, SampleRate::new(FS as f32));
    let mk = |v: f32| PickupInput { bridge_force: v, ..PickupInput::default() };
    let n = 48_000 * 2;
    let hi = run_stage(&mut s, 3000.0, 1.0, n, mk);
    s.reset();
    let lo = run_stage(&mut s, fc, 1.0, n, mk);
    // choose whole periods at the corner: fc = 159.1549 Hz is not integer; use amplitude from the tail
    let tail = |x: &[f64]| x[x.len() / 2..].iter().fold(0.0f64, |a, v| a.max(v.abs()));
    let ratio = db(tail(&lo) / tail(&hi));
    println!("piezo stage: corner/passband {ratio:.2} dB");
    assert!((ratio + 3.0).abs() < 0.3);
    // a loaded cable moves the corner: the capacitive divider lowers the passband and raises the corner
    let p2 = PiezoParams { c_load_f: 1e-9, ..p };
    let s2 = PiezoPickup::new(&p2, SampleRate::new(FS as f32));
    assert!(s2.electrical_response(5000.0) < 0.55);
}

#[test]
fn electrostatic_corner_and_even_harmonics() {
    let p = ElectrostaticParams {
        elements: 1,
        bias_v: 170.0,
        gap_m: 1e-3,
        c_rest_f: 3e-12,
        c_stray_f: 7e-12,
        r_in_ohm: 22e6,
    };
    let mut s = ElectrostaticPickup::new(&p, SampleRate::new(FS as f32));
    println!("electrostatic corner {:.0} Hz", s.corner_hz());
    let mut h2 = Vec::new();
    for amp in [0.05e-3f32, 0.4e-3] {
        s.reset();
        let f0 = 480.0;
        let out = run_stage(&mut s, f0, amp, 48_000, |v| PickupInput { motion: v, ..PickupInput::default() });
        let (h1, h2a) = (amp_at(&out[4800..], f0, FS), amp_at(&out[4800..], 2.0 * f0, FS));
        println!("reed {amp:e} m: H2/H1 {:.1} dB", db(h2a / h1));
        h2.push(h2a / h1);
    }
    assert!(h2[1] > 3.0 * h2[0], "bark grows with amplitude");
}

#[test]
fn tine_even_harmonics_grow_with_voicing() {
    let base = TineParams {
        elements: 1,
        gap_m: 0.004,
        pole_radius_m: 0.0024,
        offset_m: 0.0,
        magnet_gain: 1.0,
        coil: CoilElectrical::new(1500.0, 0.3, 30e-12),
        load: Load { cable_f: 100e-12, amp_r_ohm: 1e6, amp_c_f: 0.0 },
    };
    let mut prev = 0.0;
    for off in [0.0f32, 0.001, 0.002] {
        let mut s = TinePickup::new(&TineParams { offset_m: off, ..base }, SampleRate::new(FS as f32));
        let f0 = 480.0;
        let out = run_stage(&mut s, f0, 0.4e-3, 48_000, |v| PickupInput { motion: v, ..PickupInput::default() });
        let (h1, h2) = (amp_at(&out[4800..], f0, FS), amp_at(&out[4800..], 2.0 * f0, FS));
        println!("tine voicing offset {off} m: H2/H1 {:.1} dB", db(h2 / h1));
        assert!(h2 / h1 > prev);
        prev = h2 / h1;
    }
}

#[test]
fn full_stage_series_over_split_level_through_the_stage() {
    // a real run: the Les Paul bridge humbucker, series vs split, same string motion
    let p = les_paul_params();
    let level = |mode: Option<CoilMode>| {
        let mut c = MagneticControls::default();
        c.wiring.switch = 2;
        c.wiring.mode_override[0] = mode;
        let mut s = MagneticPickup::with_controls(&p, &c, SampleRate::new(FS as f32));
        let taps: Vec<f32> = s.tap_positions().to_vec();
        let f0 = 110.0;
        let n = 48_000;
        let mut out = Vec::new();
        for i in 0..n {
            let t = i as f64 / FS;
            let mut inp = [PickupInput::default(); 6];
            for (k, inpk) in inp.iter_mut().enumerate() {
                inpk.element = k as u8;
                inpk.tap_count = taps.len() as u8;
                for (q, pos) in taps.iter().enumerate() {
                    // string 2 only, fundamental, 0.4 mm: the whole humbucker sees the same vibration
                    let a = if k == 2 { 0.4e-3 * (std::f64::consts::PI * f64::from(*pos) / 0.628).sin() } else { 0.0 };
                    inpk.taps[q] = (a * (2.0 * PI * f0 * t).sin()) as f32;
                }
            }
            out.push(f64::from(s.tick(&inp)));
        }
        amp_at(&out[4800..], f0, FS)
    };
    let series = level(None);
    let split = level(Some(CoilMode::Single(0)));
    let parallel = level(Some(CoilMode::Parallel));
    println!("stage level at 110 Hz: series {series:.4} V, split {split:.4} V, parallel {parallel:.4} V");
    // the coils sit 19 mm apart on a 628 mm string: their fundamentals are sin(pi d / L) apart
    let s0 = (std::f64::consts::PI * 0.0445 / 0.628).sin();
    let s1 = (std::f64::consts::PI * 0.0635 / 0.628).sin();
    let want_series = db((s0 + s1) / s0);
    let want_parallel = db(0.5 * (s0 + s1) / s0);
    println!("geometry predicts series/split {want_series:.2} dB, parallel/split {want_parallel:.2} dB");
    assert!((db(series / split) - want_series).abs() < 1.0);
    assert!((db(parallel / split) - want_parallel).abs() < 1.0);
}
