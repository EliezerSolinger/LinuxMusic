//! The Klon Centaur by its equations against its reference circuit (`spice/klon.cir`, the engine solving it at each sample):
//! the output's level (within 0.6 dB) and distortion along the input's level, for the knobs' settings
#![allow(clippy::print_stderr)]

use lm_dsp::analog::klon::{Klon, KlonSettings};
use lm_dsp::circuit::{Circuit, Netlist};
use lm_dsp::math::{log10, sin};

const RATE: f64 = 48000.0;

/// The audio taper pot's fraction at a rotation
fn taper(rotation: f64) -> f64 {
    let k = 2.0 * lm_dsp::math::log(9.0);
    ((lm_dsp::math::exp(k * rotation) - 1.0) / (lm_dsp::math::exp(k) - 1.0)).clamp(1e-4, 1.0 - 1e-4)
}

/// The reference circuit with the knobs set
fn circuit(s: &KlonSettings) -> Circuit {
    let text = include_str!("../spice/klon.cir");
    let a = 100e3 * s.gain;
    let b = 100e3 * (1.0 - s.gain);
    let ratio = taper(s.level);
    let text = text
        .replace("RAU m g 50k", &format!("RAU m g {:.3}", a.max(1.0)))
        .replace("RAL g 0 50k", &format!("RAL g 0 {:.3}", b.max(1.0)))
        .replace("RB1 z 0 50k", &format!("RB1 z 0 {:.3}", a.max(1.0)))
        .replace("RB3 r 0 50k", &format!("RB3 r 0 {:.3}", b.max(1.0)))
        .replace("RTA ra wp 5k", &format!("RTA ra wp {:.3}", (10e3 * (1.0 - s.treble)).max(1.0)))
        .replace("RTB wp rb 5k", &format!("RTB wp rb {:.3}", (10e3 * s.treble).max(1.0)))
        .replace("RVOLH vt out 5k", &format!("RVOLH vt out {:.3}", 10e3 * (1.0 - ratio)))
        .replace("RVOLL out 0 5k", &format!("RVOLL out 0 {:.3}", 10e3 * ratio));
    let mut c = Circuit::new(&Netlist::parse(&text).unwrap(), 2.0 * RATE).expect("builds");
    c.settle(&[0.0]).expect("operating point");
    c
}

/// The output's fundamental (volts peak) and THD (%) of a sine of @p amplitude volts at @p hz, over the last half second
fn measure(mut run: impl FnMut(f64) -> f64, hz: f64, amplitude: f64, rate: f64) -> (f64, f64) {
    let n = (1.5 * rate) as usize;
    let window = (0.5 * rate) as usize;
    let mut y = Vec::with_capacity(window);
    for i in 0..n {
        let v = run(amplitude * sin(2.0 * std::f64::consts::PI * hz * i as f64 / rate));
        if i >= n - window {
            y.push((i, v));
        }
    }
    let component = |k: f64| {
        let (mut s, mut c) = (0.0, 0.0);
        for &(i, v) in &y {
            let ph = 2.0 * std::f64::consts::PI * hz * k * i as f64 / rate;
            s += v * sin(ph);
            c += v * lm_dsp::math::cos(ph);
        }
        2.0 * (s * s + c * c).sqrt() / y.len() as f64
    };
    let f = component(1.0);
    let h: f64 = (2..8).map(|k| component(f64::from(k)) * component(f64::from(k))).sum::<f64>().sqrt();
    (f, 100.0 * h / f)
}

fn both(s: KlonSettings, hz: f64, amplitude: f64) -> ((f64, f64), (f64, f64)) {
    let mut c = circuit(&s);
    let mut out = [0.0; 4];
    let reference = measure(
        |x| {
            c.step(&[x], &mut out);
            out[0]
        },
        hz,
        amplitude,
        2.0 * RATE,
    );
    let mut t = Klon::new(RATE);
    t.set(&s);
    let ours = measure(
        |x| {
            let mut f = x as f32;
            t.process(&mut f);
            f64::from(f)
        },
        hz,
        amplitude,
        RATE,
    );
    (reference, ours)
}

#[test]
fn the_equations_follow_the_circuit() {
    let mut worst = 0.0f64;
    for (gain, treble, level) in [(0.5, 0.5, 0.5), (0.1, 0.3, 0.7), (0.9, 0.8, 0.4), (0.0, 0.0, 1.0), (1.0, 1.0, 0.6)] {
        let s = KlonSettings { gain, treble, level, engaged: true };
        for hz in [150.0, 1000.0, 4000.0] {
            for amplitude in [0.01, 0.05, 0.2, 0.6] {
                // (the reference amplifiers have no rails: with the gain stage's output over the supply the equations' swing decides)
                if gain > 0.8 && amplitude > 0.1 {
                    continue;
                }
                let (c, e) = both(s, hz, amplitude);
                let d = 20.0 * log10(e.0 / c.0);
                eprintln!(
                    "gain {gain} treble {treble} level {level} {hz} Hz {amplitude} V: circuit {:.4} V THD {:.2} %, equations {:.4} V THD {:.2} % ({d:+.2} dB)",
                    c.0, c.1, e.0, e.1
                );
                worst = worst.max(d.abs());
                assert!((e.1 - c.1).abs() < (0.15 * c.1).max(0.5), "{s:?} {hz} Hz {amplitude} V: THD {} against {}", c.1, e.1);
            }
        }
    }
    eprintln!("worst {worst:.2} dB");
    assert!(worst < 0.6, "{worst}");
}
