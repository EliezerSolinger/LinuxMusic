//! The 6G15's driver: the equations against the reference circuit (`spice/fender6g15-driver.cir`), and the generator
//! of their table (`LM_FIT=1` writes `src/analog/fender6g15_fit.rs`): at each DWELL position a gain and three corners
//! fitted by least squares to the circuit's small-signal response (the coil's current per input volt, 30 Hz to 15
//! kHz), and the power tube's ceiling fitted to its saturation at 1 kHz.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::fender6g15::{F6g15, F6g15Settings};
use lm_dsp::circuit::Circuit;
use lm_dsp::math::{cos, exp, log, log10, pow, sin, tanh};

const RATE: f64 = 96000.0;
/// The coil's resistance (the current is the voltage across it over this)
const COIL_R: f64 = 0.8;

fn circuit(dwell: f64) -> Circuit {
    let mut c = Circuit::from_text(include_str!("../spice/fender6g15-driver.cir"), RATE).unwrap();
    // DWELL: audio taper (10 % at half), the wiper from ground (0) to the top (1)
    let share = (pow(81.0, dwell) - 1.0) / 80.0;
    for (name, v) in [("RDa", 1.0 - share), ("RDb", share)] {
        let id = c.resistor(name).unwrap();
        c.set_resistance(id, (250e3 * v).max(1.0));
    }
    c.settle(&[0.0]).unwrap();
    c
}

/// The coil's current's amplitude (A) for a sine of @p a volts at @p f
fn current(c: &mut Circuit, f: f64, a: f64) -> f64 {
    let n = ((RATE * 0.15) as usize).max((RATE * 20.0 / f) as usize);
    let mut o = [0.0; 2];
    let (mut s, mut q) = (0.0, 0.0);
    for i in 0..2 * n {
        let ph = 2.0 * std::f64::consts::PI * f * i as f64 / RATE;
        c.step(&[a * sin(ph)], &mut o);
        if i >= n {
            s += o[0] * sin(ph);
            q += o[0] * cos(ph);
        }
    }
    2.0 * (s * s + q * q).sqrt() / n as f64 / COIL_R
}

fn model(p: &[f64; 5], f: f64) -> f64 {
    let hp = |c: f64| f / (f * f + c * c).sqrt();
    // (a second-order low-pass: its corner p[3], its Q p[4])
    let x = f / p[3];
    let lp = 1.0 / ((1.0 - x * x) * (1.0 - x * x) + (x / p[4]) * (x / p[4])).sqrt();
    p[0] * hp(p[1]) * hp(p[2]) * lp
}

fn fit(dwell: f64) -> [f64; 5] {
    let freqs: Vec<f64> = (0..18).map(|k| 30.0 * pow(600.0, f64::from(k) / 17.0)).collect();
    let mut c = circuit(dwell);
    let target: Vec<f64> = freqs.iter().map(|f| current(&mut c, *f, 0.001) / 0.001).collect();
    let cost = |q: &[f64; 5]| -> f64 {
        let p = [exp(q[0]), exp(q[1]), exp(q[2]), exp(q[3]), exp(q[4])];
        freqs
            .iter()
            .zip(&target)
            .map(|(f, t)| {
                let d = 20.0 * log10(model(&p, *f) / t);
                d * d
            })
            .sum()
    };
    let mut q = [log(target[7]), log(60.0), log(300.0), log(11000.0), log(1.0)];
    let mut step = [0.5; 5];
    let mut best = cost(&q);
    for _ in 0..600 {
        let mut moved = false;
        for i in 0..5 {
            for sign in [1.0, -1.0] {
                let mut r = q;
                r[i] += sign * step[i];
                let c = cost(&r);
                if c < best {
                    best = c;
                    q = r;
                    moved = true;
                }
            }
        }
        if !moved {
            step.iter_mut().for_each(|s| *s *= 0.5);
            if step[0] < 1e-5 {
                break;
            }
        }
    }
    [exp(q[0]), exp(q[1]), exp(q[2]), exp(q[3]).min(40_000.0), exp(q[4]).clamp(0.3, 4.0)]
}

#[test]
#[ignore]
fn generate() {
    let mut text = String::from(
        "//! The 6G15 driver's equations' measured parts, from its reference circuit (made by `tests/fender6g15_fit.rs`\n\
         //! with `LM_FIT=1`: do not edit).\n\n\
         /// At each DWELL position (0 to 1 by 0.1): the gain (the coil's amperes per input volt, in the band), the two\n\
         /// high-passes' corners (Hz), the second-order low-pass's corner (Hz) and Q\n\
         pub const DRIVER: [(f64, f64, f64, f64, f64); 11] = [\n",
    );
    for k in 0..11 {
        let p = fit(f64::from(k) / 10.0);
        text += &format!("    ({:.6e}, {:.3}, {:.3}, {:.2}, {:.2}),\n", p[0], p[1], p[2], p[3], p[4]);
    }
    text += "];\n";
    // The ceiling: DWELL full, 1 kHz, the input from 10 mV to 1 V; y = A tanh(g x / A), g the small-signal gain
    let mut c = circuit(1.0);
    let g = current(&mut c, 1000.0, 0.001) / 0.001;
    let pts: Vec<(f64, f64)> =
        [0.01, 0.03, 0.1, 0.2, 0.3, 0.5, 1.0].iter().map(|a| (*a, current(&mut c, 1000.0, *a))).collect();
    let cost = |a: f64| -> f64 {
        pts.iter()
            .map(|(x, y)| {
                let d = 20.0 * log10(a * tanh(g * x / a) / y);
                d * d
            })
            .sum()
    };
    let (mut lo, mut hi) = (0.01, 1.0);
    for _ in 0..80 {
        let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if cost(m1) < cost(m2) { hi = m2 } else { lo = m1 }
    }
    text += &format!(
        "/// The power tube's ceiling (A of the coil's current: y = A tanh(g x / A))\npub const SATURATION: f64 = {:.6};\n",
        0.5 * (lo + hi)
    );
    if std::env::var_os("LM_FIT").is_some() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/fender6g15_fit.rs"), text).unwrap();
    }
}

/// The equations' driver against the circuit: within 1.5 dB from 40 Hz to 10 kHz at every DWELL position (small
/// signals), and the saturation within 1.5 dB at 1 kHz from 10 mV to 1 V
#[test]
fn driver_matches_the_circuit() {
    let mut worst = 0.0f64;
    for k in [1, 3, 5, 7, 10] {
        let dwell = f64::from(k) / 10.0;
        let mut c = circuit(dwell);
        let mut u = F6g15::new(RATE);
        u.set(&F6g15Settings { dwell, ..Default::default() });
        for f in [40.0, 100.0, 300.0, 1000.0, 3000.0, 10000.0] {
            let d = (20.0 * log10(current(&mut c, f, 0.001) / 0.001 / u.driver_magnitude(f))).abs();
            worst = worst.max(d);
            assert!(d < 1.5, "DWELL {dwell} {f} Hz: {d:.2} dB");
        }
    }
    eprintln!("small signals: worst {worst:.2} dB");
    let mut c = circuit(1.0);
    let g = current(&mut c, 1000.0, 0.001) / 0.001;
    for a in [0.01, 0.1, 0.3, 1.0] {
        let circuit_i = current(&mut c, 1000.0, a);
        let model_i =
            lm_dsp::analog::fender6g15_fit::SATURATION * tanh(g * a / lm_dsp::analog::fender6g15_fit::SATURATION);
        let d = 20.0 * log10(model_i / circuit_i);
        eprintln!("{a} V: circuit {:.1} mA, equations {:.1} mA ({d:+.2} dB)", circuit_i * 1e3, model_i * 1e3);
        assert!(d.abs() < 1.5, "{a}: {d}");
    }
}

#[test]
#[ignore]
fn shape() {
    for dwell in [0.1, 0.5, 1.0] {
        let mut c = circuit(dwell);
        let mut u = F6g15::new(RATE);
        u.set(&F6g15Settings { dwell, ..Default::default() });
        let mut row = String::new();
        for f in [30.0, 60.0, 150.0, 400.0, 1000.0, 2500.0, 5000.0, 8000.0, 12000.0, 16000.0] {
            row += &format!(
                " {f}:{:.1}/{:.1}",
                20.0 * log10(current(&mut c, f, 0.001) / 0.001),
                20.0 * log10(u.driver_magnitude(f))
            );
        }
        eprintln!("dwell {dwell}:{row}");
    }
}
