//! The Dyna Comp by its equations against its reference circuit (`spice/dynacomp.cir`, the engine solving it at each sample):
//! the output's level (within 0.5 dB) and distortion along the input's level, for the knobs' settings, once the envelope has
//! settled; and the envelope's attack and release (a loud burst, then a quiet tone) as the level of the output over time
#![allow(clippy::print_stderr)]

use lm_dsp::analog::dynacomp::{DynaComp, DynaCompSettings, sensitivity_ohms};
use lm_dsp::circuit::{Circuit, Netlist};
use lm_dsp::math::{log10, sin};

const RATE: f64 = 48000.0;

/// The pot's track fraction at a rotation, as the equations' taper
fn volume_ratio(level: f64) -> f64 {
    let k = 2.0 * lm_dsp::math::log(9.0);
    ((lm_dsp::math::exp(k * level) - 1.0) / (lm_dsp::math::exp(k) - 1.0)).clamp(1e-4, 1.0 - 1e-4)
}

/// The reference circuit with the knobs set
fn circuit(s: &DynaCompSettings) -> Circuit {
    let ratio = volume_ratio(s.output);
    let text = include_str!("../spice/dynacomp.cir")
        .replace("RVOLU ov out 23.5k", &format!("RVOLU ov out {:.3}", 47e3 * (1.0 - ratio)))
        .replace("RVOLL out 0 23.5k", &format!("RVOLL out 0 {:.3}", 47e3 * ratio))
        .replace("RSENS e3 s1 235k", &format!("RSENS e3 s1 {:.3}", sensitivity_ohms(s.sensitivity).max(1.0)));
    let mut c = Circuit::new(&Netlist::parse(&text).unwrap(), 2.0 * RATE).expect("builds");
    c.settle(&[0.0, 0.0]).expect("operating point");
    c
}

/// The fundamental (volts peak) and THD (%) of @p y (one sample per `(index, value)` at @p rate) at @p hz
fn analyse(y: &[(usize, f64)], hz: f64, rate: f64) -> (f64, f64) {
    let component = |k: f64| {
        let (mut s, mut c) = (0.0, 0.0);
        for &(i, v) in y {
            let ph = 2.0 * std::f64::consts::PI * hz * k * i as f64 / rate;
            s += v * sin(ph);
            c += v * lm_dsp::math::cos(ph);
        }
        2.0 * (s * s + c * c).sqrt() / y.len() as f64
    };
    let f = component(1.0);
    // (the harmonics under 0.4 of the equations' rate, short of their half-band filter's transition: the circuit runs at twice the rate)
    let h: f64 = (2..8)
        .filter(|&k| hz * f64::from(k) < 0.4 * RATE)
        .map(|k| component(f64::from(k)) * component(f64::from(k)))
        .sum::<f64>()
        .sqrt();
    (f, 100.0 * h / f)
}

/// The output of a sine of @p amplitude volts at @p hz over @p seconds: the last half second's fundamental and THD
fn measure(mut run: impl FnMut(f64) -> f64, hz: f64, amplitude: f64, rate: f64, seconds: f64) -> (f64, f64) {
    let n = (seconds * rate) as usize;
    let window = (0.5 * rate) as usize;
    let mut y = Vec::with_capacity(window);
    for i in 0..n {
        let v = run(amplitude * sin(2.0 * std::f64::consts::PI * hz * i as f64 / rate));
        if i >= n - window {
            y.push((i, v));
        }
    }
    analyse(&y, hz, rate)
}

fn both(s: DynaCompSettings, hz: f64, amplitude: f64) -> ((f64, f64), (f64, f64)) {
    let mut c = circuit(&s);
    let mut out = [0.0; 3];
    let reference = measure(
        |x| {
            c.step(&[x, 0.0], &mut out);
            out[0]
        },
        hz,
        amplitude,
        2.0 * RATE,
        2.5,
    );
    let mut d = DynaComp::new(RATE);
    d.set(&s);
    let ours = measure(
        |x| {
            let mut f = x as f32;
            d.process(&mut f);
            f64::from(f)
        },
        hz,
        amplitude,
        RATE,
        2.5,
    );
    (reference, ours)
}

#[test]
fn the_equations_follow_the_circuit() {
    let mut worst = 0.0f64;
    for (output, sensitivity) in [(0.5, 0.5), (0.8, 1.0), (0.3, 0.0), (0.6, 0.8)] {
        let s = DynaCompSettings { output, sensitivity, engaged: true };
        for hz in [150.0, 1000.0, 4000.0] {
            for amplitude in [0.005, 0.03, 0.2, 1.0] {
                let (c, e) = both(s, hz, amplitude);
                let d = 20.0 * log10(e.0 / c.0);
                eprintln!(
                    "output {output} sensitivity {sensitivity} {hz} Hz {amplitude} V: circuit {:.5} V THD {:.2} %, equations {:.5} V THD {:.2} % ({d:+.2} dB)",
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
    assert!(worst < 0.5, "{worst}");
}

/// A loud burst and then a quiet tone: the output's level (dB) in tenths of a second, both models, against each other
#[test]
fn the_envelope_follows_the_circuit() {
    let s = DynaCompSettings::default();
    let tone = |t: f64| {
        // 0.3 s at 20 mV, 0.5 s at 0.6 V, 2 s at 20 mV
        let a = if (0.3..0.8).contains(&t) { 0.6 } else { 0.02 };
        a * sin(2.0 * std::f64::consts::PI * 1000.0 * t)
    };
    let rate = 2.0 * RATE;
    let mut c = circuit(&s);
    let mut out = [0.0; 3];
    let mut d = DynaComp::new(RATE);
    d.set(&s);
    let seconds = 2.8;
    let step = (0.1 * RATE) as usize;
    // the audio's peaks skip a window's first 3 ms (the equations' oversampling filters delay the signal by a sample or
    // two, and a step's edge is in it), the envelope is compared at the windows' ends
    let skip = (0.003 * RATE) as usize;
    let (mut pc, mut pe) = (0.0f64, 0.0f64);
    let (mut worst, mut worst_env) = (0.0f64, 0.0f64);
    for i in 0..(seconds * RATE) as usize {
        let mut ref_env = 0.0;
        for k in 0..2 {
            c.step(&[tone((2 * i + k) as f64 / rate), 0.0], &mut out);
            if i % step >= skip {
                pc = pc.max(out[0].abs());
            }
            ref_env = out[2];
        }
        let mut f = tone(i as f64 / RATE) as f32;
        d.process(&mut f);
        if i % step >= skip {
            pe = pe.max(f64::from(f).abs());
        }
        if (i + 1) % step == 0 {
            let db = 20.0 * log10(pe / pc);
            let de = d.envelope() - ref_env;
            eprintln!(
                "t {:.1} s: circuit {pc:.5} V, equations {pe:.5} V ({db:+.2} dB); C10 {ref_env:.3} V, equations {:.3} V",
                0.1 * ((i + 1) / step) as f64,
                d.envelope()
            );
            worst = worst.max(db.abs());
            worst_env = worst_env.max(de.abs());
            pc = 0.0;
            pe = 0.0;
        }
    }
    assert!(worst_env < 0.15, "{worst_env}");
    assert!(worst < 0.5, "{worst}");
}

#[test]
fn bypassed_is_the_input() {
    let mut d = DynaComp::new(RATE);
    d.set(&DynaCompSettings { engaged: false, ..DynaCompSettings::default() });
    let mut worst = 0.0f32;
    for i in 0..4800 {
        let x = 0.3 * sin(2.0 * std::f64::consts::PI * 440.0 * f64::from(i) / RATE) as f32;
        let mut y = x;
        d.process(&mut y);
        if i > 100 {
            worst = worst.max((y - x).abs());
        }
    }
    assert!(worst < 1e-6, "{worst}");
}
