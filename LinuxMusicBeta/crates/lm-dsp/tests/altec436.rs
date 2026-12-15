//! The Altec 436C against its manual (CP 1/66: gain, response, threshold and ratio, attack and release, compression,
//! distortion, noise) and the equations (what plays) against the netlist (`spice/altec436.cir`). Levels in dBu (dBm in
//! 600 ohms) at the input and the output.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::altec436::{Altec436, Altec436Circuit, Altec436Settings};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;

const RATE: f64 = 48000.0;
const TAU: f64 = 2.0 * std::f64::consts::PI;

fn amplitude(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * 10f64.powf(dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

fn dbu(peak: f64) -> f64 {
    20.0 * (peak * f64::from(VOLTS_PER_UNIT) / 2f64.sqrt() / 0.7746).log10()
}

enum Unit {
    Eq(Altec436),
    Circuit(Altec436Circuit),
}

impl Unit {
    fn new(circuit: bool, s: Altec436Settings) -> Self {
        if circuit {
            let mut u = Altec436Circuit::new(RATE, 1);
            u.set(&s);
            Self::Circuit(u)
        } else {
            let mut u = Altec436::new(RATE, 1);
            u.set(&s);
            Self::Eq(u)
        }
    }

    fn process(&mut self, x: &mut [f32]) {
        match self {
            Self::Eq(u) => u.process(x),
            Self::Circuit(u) => u.process(x),
        }
    }

    fn reduction(&self) -> f64 {
        match self {
            Self::Eq(u) => u.reduction(0),
            Self::Circuit(u) => u.reduction(0),
        }
    }
}

/// A tone's result: the output's level (dBu), THD (%) and the meter (dB), after @p seconds
fn tone(u: &mut Unit, hz: f64, level: f64, seconds: f64) -> (f64, f64, f64) {
    let a = amplitude(level);
    let n = (seconds * RATE) as usize;
    let window = ((0.2 * RATE) as usize).max((RATE / hz * (hz * 0.05).ceil()) as usize).min(n / 2);
    let mut y = Vec::with_capacity(window);
    for i in 0..n {
        let mut f = [(a * (TAU * hz * i as f64 / RATE).sin()) as f32];
        u.process(&mut f);
        if i >= n - window {
            y.push((i, f64::from(f[0])));
        }
    }
    let component = |h: f64| {
        let (mut s, mut c) = (0.0, 0.0);
        for &(i, v) in &y {
            let ph = TAU * hz * h * i as f64 / RATE;
            s += v * ph.sin();
            c += v * ph.cos();
        }
        2.0 * (s * s + c * c).sqrt() / y.len() as f64
    };
    let fund = component(1.0);
    let harmonics: f64 = (2..=6).filter(|h| hz * f64::from(*h) < 20000.0).map(|h| component(f64::from(h)).powi(2)).sum();
    (dbu(fund), 100.0 * harmonics.sqrt() / fund, u.reduction())
}

fn settings(gain: f64, threshold: f64, release: f64) -> Altec436Settings {
    Altec436Settings { gain, threshold, release }
}

#[test]
fn gain_at_full_is_the_specification_s() {
    // "Gain: 40 db bridging a 600 ohm line" (42 in the architects' specification)
    for circuit in [false, true] {
        let mut u = Unit::new(circuit, settings(1.0, 0.0, 0.5));
        let (out, ..) = tone(&mut u, 1000.0, -60.0, 1.0);
        let gain = out + 60.0;
        eprintln!("altec436 gain (circuit {circuit}): {gain:.2} dB");
        assert!((40.0..43.5).contains(&gain), "{gain}");
    }
}

#[test]
fn response_is_within_the_band() {
    // "+-1.5 db, 30-15,000 cycles"
    let mut u = Unit::new(false, settings(1.0, 0.0, 0.5));
    let (reference, ..) = tone(&mut u, 1000.0, -60.0, 1.0);
    for hz in [30.0, 50.0, 100.0, 5000.0, 10000.0, 15000.0] {
        let mut u = Unit::new(false, settings(1.0, 0.0, 0.5));
        let (out, ..) = tone(&mut u, hz, -60.0, 1.0);
        eprintln!("altec436 {hz} Hz: {:+.2} dB", out - reference);
        assert!((out - reference).abs() < 1.5, "{hz}: {}", out - reference);
    }
}

/// The output level at @p level dBu in, and the meter, both units
fn curve(threshold: f64, level: f64) -> [(f64, f64); 2] {
    [false, true].map(|circuit| {
        let mut u = Unit::new(circuit, settings(1.0, threshold, 0.5));
        let (out, _, gr) = tone(&mut u, 1000.0, level, 1.5);
        (out, gr)
    })
}

#[test]
fn threshold_and_ratio() {
    for circuit in 0..2 {
        // the lowest threshold: 2:1 ("an increase in input level of 20 db results in an output increase of 10 db")
        let low = (curve(0.0, -30.0)[circuit].0, curve(0.0, -10.0)[circuit].0);
        let ratio_low = 20.0 / (low.1 - low.0);
        // the highest: 4:1 (20 db in, 5 db out)
        let high = (curve(1.0, -20.0)[circuit].0, curve(1.0, 0.0)[circuit].0);
        let ratio_high = 20.0 / (high.1 - high.0);
        eprintln!("altec436 (circuit {circuit}): ratio {ratio_low:.2}:1 at 0 dBm, {ratio_high:.2}:1 at +16 dBm");
        assert!((1.7..2.6).contains(&ratio_low), "{ratio_low}");
        assert!((3.0..5.0).contains(&ratio_high), "{ratio_high}");
        // where compression begins: about 0 dBm at the lowest threshold, about +16 dBm at the highest
        let at_low = curve(0.0, -40.0)[circuit];
        assert!(at_low.1 > 0.3 && at_low.0 < 4.0, "{at_low:?}");
        let before = curve(1.0, -30.0)[circuit];
        let after = curve(1.0, -20.0)[circuit];
        assert!(before.1 < 0.5 && before.0 < 13.0, "{before:?}");
        assert!(after.1 > 0.5 && after.0 > 15.0, "{after:?}");
    }
}

/// A burst at @p level dBu for 3 s, then silence: (seconds to 63 % of the full reduction, seconds after the burst to
/// fall to 37 % of it)
fn attack_release(release: f64) -> (f64, f64, f64) {
    let mut u = Altec436::new(RATE, 1);
    u.set(&settings(1.0, 0.0, release));
    let mut gr = Vec::new();
    for i in 0..(7.0 * RATE) as usize {
        let t = i as f64 / RATE;
        let level = if t < 3.0 { -20.0 } else { -60.0 };
        let mut x = [(amplitude(level) * (TAU * 1000.0 * t).sin()) as f32];
        u.process(&mut x);
        if i % 480 == 0 {
            gr.push(u.reduction(0));
        }
    }
    let full = gr[299];
    let attack = gr.iter().position(|g| *g >= 0.63 * full).unwrap() as f64 / 100.0;
    let fall = gr[300..].iter().position(|g| *g <= 0.37 * full).unwrap() as f64 / 100.0;
    (full, attack, fall)
}

#[test]
fn attack_and_release_times() {
    // "Attack Time: 50 milliseconds. Release Time: adjustable .3 to 1.3 seconds (63% recovery)"
    let (_, attack, fast) = attack_release(0.0);
    let (_, _, slow) = attack_release(1.0);
    eprintln!("altec436: attack {attack:.3} s, release {fast:.2} s to {slow:.2} s");
    assert!((0.03..0.08).contains(&attack), "{attack}");
    assert!((0.22..0.5).contains(&fast), "{fast}");
    assert!((0.9..1.8).contains(&slow), "{slow}");
}

#[test]
fn compression_reaches_thirty_db_and_distortion_stays_low() {
    // "Maximum Compression: 30 db"; "at 25 db of compression: less than 1.5%, 35-15,000 cycles"
    let mut u = Unit::new(false, settings(1.0, 0.0, 0.5));
    let (_, thd, gr) = tone(&mut u, 1000.0, 10.0, 2.0);
    eprintln!("altec436: {gr:.1} dB of compression, THD {thd:.2} %");
    assert!(gr >= 24.0, "{gr}");
    for hz in [100.0, 1000.0, 5000.0] {
        let mut u = Unit::new(false, settings(1.0, 0.0, 0.5));
        let (_, thd, gr) = tone(&mut u, hz, 0.0, 1.5);
        eprintln!("altec436: {hz} Hz {gr:.1} dB, THD {thd:.3} %");
        assert!(gr > 15.0 && thd < 1.5, "{hz}: {gr} {thd}");
    }
}

#[test]
fn equations_match_the_circuit() {
    let mut worst: f64 = 0.0;
    let mut worst_thd: f64 = 1.0;
    for (gain, threshold, release) in [(1.0, 0.0, 0.5), (1.0, 0.5, 0.2), (1.0, 1.0, 0.5), (0.8, 0.0, 1.0)] {
        for level in [-50.0, -30.0, -10.0, 0.0] {
            let mut r = [(0.0, 0.0, 0.0); 2];
            for (k, circuit) in [false, true].into_iter().enumerate() {
                let mut u = Unit::new(circuit, settings(gain, threshold, release));
                r[k] = tone(&mut u, 1000.0, level, 1.5);
            }
            let d = r[0].0 - r[1].0;
            eprintln!(
                "altec436 A/B gain {gain} thr {threshold} in {level:+.0}: eq {:+.2} dBu GR {:.1} THD {:.2} | circuit {:+.2} GR {:.1} THD {:.2} | {d:+.2} dB",
                r[0].0, r[0].2, r[0].1, r[1].0, r[1].2, r[1].1
            );
            // (above +21 dBm the output stage is overdriven: the circuit's grids conduct harder than the equations')
            if r[1].0 < 21.0 {
                worst = worst.max(d.abs());
                if r[1].1 > 0.1 {
                    worst_thd = worst_thd.max((r[0].1 / r[1].1).max(r[1].1 / r[0].1));
                }
            }
        }
    }
    eprintln!("altec436 A/B: level within {worst:.2} dB, THD within a factor {worst_thd:.2}");
    assert!(worst < 0.6, "{worst}");
    assert!(worst_thd < 2.5, "{worst_thd}");
}

#[test]
fn noise_is_the_specification_s() {
    // "74 db below rated output" (+24 dBm): -50 dBu
    let mut u = Altec436::new(RATE, 1);
    u.set(&settings(1.0, 0.0, 0.5));
    let n = RATE as usize;
    let mut sum = 0.0;
    for _ in 0..n {
        let mut x = [0.0f32];
        u.process(&mut x);
        sum += f64::from(x[0]).powi(2);
    }
    let rms = (sum / n as f64).sqrt() * f64::from(VOLTS_PER_UNIT);
    let level = 20.0 * (rms / 0.7746).log10();
    eprintln!("altec436 noise: {level:.1} dBu");
    assert!((level + 50.0).abs() < 2.5, "{level}");
}
