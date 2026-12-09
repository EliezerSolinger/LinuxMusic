//! The dbx 160X against its manual (the 160A's, whose controls and law it shares): the threshold's range, the ratio
//! from 1:1 to infinity and on to -1:1, OverEasy against the hard knee, the output gain and swing, the detector's time
//! constant, the strap.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::dbx160x::{Dbx160x, Dbx160xSettings, RMS_TIME, ratio_of};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{log10, pow, sin};

const RATE: f64 = 48000.0;
const TAU: f64 = 2.0 * std::f64::consts::PI;

fn amplitude(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

fn dbu(peak: f64) -> f64 {
    20.0 * log10(peak * f64::from(VOLTS_PER_UNIT) / 2f64.sqrt() / 0.7746)
}

/// @p seconds of a 1 kHz sine at @p level; the output's peak over the last 0.05 s (dBu)
fn tone(u: &mut Dbx160x, level: f64, seconds: f64) -> f64 {
    let a = amplitude(level);
    let n = (seconds * RATE) as usize;
    let mut peak = 0.0f64;
    for i in 0..n {
        let mut f = [(a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32];
        u.process(&mut f);
        if i >= n - (0.05 * RATE) as usize {
            peak = peak.max(f64::from(f[0]).abs());
        }
    }
    dbu(peak)
}

fn unit(s: Dbx160xSettings) -> Dbx160x {
    let mut u = Dbx160x::new(RATE, None, 1);
    u.set(&s);
    u
}

/// The threshold's range: with the hard knee at infinity:1 the output stays at the threshold, from -40 to +20 dBu
#[test]
fn threshold_range() {
    for threshold in [-40.0, -10.0, 20.0] {
        {
            let mut u =
                unit(Dbx160xSettings { threshold_dbu: threshold, ratio: 1.0, over_easy: false, ..Default::default() });
            let below = tone(&mut u, threshold - 10.0, 0.6);
            // (+20 dBu less 5 dB: the input's own ceiling)
            let over = if threshold > 10.0 { 3.0 } else { 15.0 };
            let above = tone(&mut u, threshold + over, 0.6);
            eprintln!("threshold {threshold}: {:.2} below, {above:.2} with {over} dB over", below - (threshold - 10.0));
            assert!((below - (threshold - 10.0)).abs() < 0.3, "{below}");
            assert!((above - threshold).abs() < 1.0, "{above}");
        }
    }
}

/// The ratio: the output's rise for 20 dB above the threshold
#[test]
fn ratios() {
    for k in [0.0, 0.5, 0.75, 1.0, 2.0] {
        let mut u = unit(Dbx160xSettings { ratio: k, over_easy: false, ..Default::default() });
        // (from 5 to 25 dB over the threshold, the output under its swing)
        let a = tone(&mut u, -5.0, 0.6);
        let b = tone(&mut u, 15.0, 0.6);
        let want = 20.0 * (1.0 - k);
        eprintln!("travel {k} ({:.2}:1): {:.2} dB out for 20 in (want {want:.1})", ratio_of(k), b - a);
        assert!((b - a - want).abs() < 0.8, "{k}: {}", b - a);
    }
}

/// OverEasy: the knee spread round the threshold (below it already compressing, above it not yet the full ratio)
#[test]
fn over_easy() {
    let at = |over_easy: bool, level: f64| {
        let mut u = unit(Dbx160xSettings { ratio: 1.0, over_easy, ..Default::default() });
        tone(&mut u, level, 0.6) - level
    };
    let (soft, hard) = (at(true, -15.0), at(false, -15.0));
    eprintln!("5 dB under the threshold: OverEasy {soft:.2} dB, hard {hard:.2} dB");
    assert!(hard > -0.3 && soft < -0.5, "{soft} {hard}");
    let (soft, hard) = (at(true, 10.0), at(false, 10.0));
    eprintln!("20 dB over: OverEasy {soft:.2} dB, hard {hard:.2} dB");
    assert!((soft - hard).abs() < 2.0, "{soft} {hard}");
}

/// OUTPUT GAIN up to +20 dB; the output's swing, +25 dBu
#[test]
fn output_gain_and_swing() {
    let mut u = unit(Dbx160xSettings { ratio: 0.0, output_db: 20.0, ..Default::default() });
    let g = tone(&mut u, -20.0, 0.3) + 20.0;
    eprintln!("output gain {g:.2} dB");
    assert!((g - 20.0).abs() < 0.3);
    let max = tone(&mut u, 20.0, 0.3);
    eprintln!("driven: {max:.1} dBu out");
    assert!(max > 23.0 && max < 26.5, "{max}");
}

/// The detector's time constant: after a step up, the gain reduction reaches 63 % of its dB in about RMS_TIME
#[test]
fn time_constant() {
    let mut u = unit(Dbx160xSettings { ratio: 1.0, over_easy: false, ..Default::default() });
    tone(&mut u, -30.0, 0.3);
    let a = amplitude(10.0);
    let mut grs = Vec::new();
    for i in 0..(1.0 * RATE) as usize {
        let mut f = [(a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32];
        u.process(&mut f);
        grs.push(u.reduction(0));
    }
    let end = *grs.last().unwrap();
    // (the mean square at 63 % of its final value is 2 dB under it)
    let t = grs.iter().position(|g| *g >= end + 10.0 * log10(0.632)).unwrap() as f64 / RATE;
    eprintln!("GR {end:.1} dB; the mean square at 63 % in {:.1} ms (the detector's {:.1} ms)", t * 1e3, RMS_TIME * 1e3);
    assert!((t - RMS_TIME).abs() < 0.3 * RMS_TIME, "{t}");
}

/// The strap: a loud left holds a quiet right down
#[test]
fn strapped() {
    for link in [true, false] {
        let mut u = Dbx160x::new(RATE, None, 2);
        u.set(&Dbx160xSettings { ratio: 1.0, link, ..Default::default() });
        let a = amplitude(10.0);
        for i in 0..(0.5 * RATE) as usize {
            let mut f = [(a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32, 0.0];
            u.process(&mut f);
        }
        eprintln!("link {link}: GR left {:.1}, right {:.1}", u.reduction(0), u.reduction(1));
        if link { assert!(u.reduction(1) > 5.0) } else { assert!(u.reduction(1) < 0.5) }
    }
}

/// The curves played against the reference circuit's: the generated table is the circuit's static curve, and the
/// circuit run sample by sample on a detector's swing (its fastest, 38 ms) stays on it
#[test]
fn curves_follow_the_circuit() {
    use lm_dsp::analog::dbx160x::{CONTROL_NETLIST, CURVE_FROM, CURVE_STEP, over_easy_db, reference_curves};
    use lm_dsp::circuit::Circuit;
    let (easy, _) = reference_curves();
    for (i, e) in easy.iter().enumerate().step_by(20) {
        let db = (CURVE_FROM + CURVE_STEP * i as f64) / 0.0061;
        // (the table written to 7 decimals of a volt)
        assert!((over_easy_db(db) - (-e / 0.148)).abs() < 1e-5, "{db}");
    }
    let mut c = Circuit::from_text(CONTROL_NETLIST, RATE).unwrap();
    let (a, b) = (c.resistor("RV146a").unwrap(), c.resistor("RV146b").unwrap());
    c.set_resistance(a, 10e3);
    c.set_resistance(b, 10e3);
    c.settle(&[-0.3]).unwrap();
    let mut out = [0.0; 3];
    let mut worst = 0.0f64;
    for i in 0..(0.5 * RATE) as usize {
        // the detector's output rising and falling at 125 dB/s, its own pace
        let t = i as f64 / RATE;
        let v = -0.3 + 0.6 * (1.0 - (2.0 * t - 0.5).abs() * 2.0).max(0.0);
        c.step(&[v], &mut out);
        let db = v / 0.0061;
        worst = worst.max((-out[0] / 0.148 - over_easy_db(db)).abs());
    }
    eprintln!("the circuit run against its static curve: {worst:.3} dB");
    assert!(worst < 0.1, "{worst}");
}
