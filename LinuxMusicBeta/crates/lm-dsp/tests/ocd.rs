//! The OCD by its equations against its reference circuit (`spice/ocd.cir`, the engine solving it at each sample):
//! the output's level (within 0.6 dB) and distortion along the input's level, for the knobs' settings
#![allow(clippy::print_stderr)]

use lm_dsp::analog::ocd::{Ocd, OcdSettings, drive_ohms, tone_ohms, volume_ratio};
use lm_dsp::circuit::{Circuit, Netlist};
use lm_dsp::math::{log10, sin};

const RATE: f64 = 48000.0;

/// The reference circuit with the knobs set
fn circuit(s: &OcdSettings) -> Circuit {
    let text = include_str!("../spice/ocd.cir");
    let ratio = volume_ratio(s.level);
    let mut text = text
        .replace("RDRIVE fb o1 1meg", &format!("RDRIVE fb o1 {:.3}", drive_ohms(s.drive)))
        .replace("RTONE tn vb 5k", &format!("RTONE tn vb {:.3}", tone_ohms(s.tone)))
        .replace("RVOLH v2 vl 250k", &format!("RVOLH v2 vl {:.3}", 500e3 * (1.0 - ratio)))
        .replace("RVOLL vl vb 250k", &format!("RVOLL vl vb {:.3}", 500e3 * ratio));
    if s.hp {
        text = text.replace("C4 um2 o2 1n", "C4 um2 o2 0.001p").replace("R14 tp tn 1k", "R14 tp tn 500");
    }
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
    // the harmonics under 20 kHz, the same for both (the equations run at a lower rate than the circuit)
    let h: f64 = (2..8).filter(|k| hz * f64::from(*k) < 20e3).map(|k| component(f64::from(k)) * component(f64::from(k))).sum::<f64>().sqrt();
    (f, 100.0 * h / f)
}

fn both(s: OcdSettings, hz: f64, amplitude: f64) -> ((f64, f64), (f64, f64)) {
    let mut c = circuit(&s);
    let mut out = [0.0; 3];
    let reference = measure(
        |x| {
            c.step(&[x], &mut out);
            out[0]
        },
        hz,
        amplitude,
        2.0 * RATE,
    );
    let mut t = Ocd::new(RATE);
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
    for (drive, tone, level, hp) in [(0.5, 0.5, 0.5, false), (0.1, 0.3, 0.7, false), (0.9, 0.8, 0.4, true), (0.0, 0.0, 1.0, true), (1.0, 1.0, 0.6, false)] {
        let s = OcdSettings { drive, tone, level, hp, engaged: true };
        for hz in [150.0, 1000.0, 4000.0] {
            for amplitude in [0.01, 0.05, 0.2, 0.6] {
                let (c, e) = both(s, hz, amplitude);
                let d = 20.0 * log10(e.0 / c.0);
                eprintln!(
                    "drive {drive} tone {tone} level {level} hp {hp} {hz} Hz {amplitude} V: circuit {:.4} V THD {:.2} %, equations {:.4} V THD {:.2} % ({d:+.2} dB)",
                    c.0, c.1, e.0, e.1
                );
                worst = worst.max(d.abs());
                // the distortion within 15 % of the circuit's, or half a point
                assert!(
                    (e.1 - c.1).abs() < (0.15 * c.1).max(0.5),
                    "{s:?} {hz} Hz {amplitude} V: THD {} against {}",
                    c.1,
                    e.1
                );
            }
        }
    }
    eprintln!("worst {worst:.2} dB");
    assert!(worst < 0.6, "{worst}");
}
