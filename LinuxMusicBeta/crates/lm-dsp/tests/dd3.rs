//! The Boss DD-3 by its equations: the analog filters against the reference circuit (`spice/dd3.cir`, the engine solving
//! it at each sample: level within 0.5 dB), and the digital delay's behavior (the time, the companding, the 12 bits, the
//! feedback, the dry signal) by measurement of the equations, as the converter is not a circuit element
#![allow(clippy::print_stderr)]

use lm_dsp::analog::dd3::{AnalogPath, Dd3, Dd3Settings};
use lm_dsp::circuit::{Circuit, Netlist};
use lm_dsp::math::{cos, log10, sin};

const RATE: f64 = 48000.0;
const TAU: f64 = 2.0 * std::f64::consts::PI;

/// A sine's fundamental (peak) over the last half of @p y
fn fundamental(y: &[f64], hz: f64, rate: f64) -> f64 {
    let half = &y[y.len() / 2..];
    let off = y.len() - half.len();
    let (mut s, mut c) = (0.0, 0.0);
    for (i, v) in half.iter().enumerate() {
        let ph = TAU * hz * (i + off) as f64 / rate;
        s += v * sin(ph);
        c += v * cos(ph);
    }
    2.0 * (s * s + c * c).sqrt() / half.len() as f64
}

#[test]
fn the_filters_follow_the_circuit() {
    let text = include_str!("../spice/dd3.cir");
    let mut worst = 0.0f64;
    for hz in [30.0, 200.0, 1000.0, 3000.0, 6000.0, 8000.0, 12000.0] {
        for amplitude in [0.1, 1.0] {
            // (the reference run finely, 8 times the base rate, to be near the continuous circuit)
            let mut c = Circuit::new(&Netlist::parse(text).unwrap(), 8.0 * RATE).expect("builds");
            c.settle(&[0.0]).expect("operating point");
            let (a_i, d_i) = (c.probe("ain").unwrap(), c.probe("dout").unwrap());
            let mut out = vec![0.0; c.probes()];
            let n = (1.5 * 4.0 * RATE) as usize;
            let (mut ain, mut dout) = (Vec::new(), Vec::new());
            for i in 0..2 * n {
                c.step(&[amplitude * sin(TAU * hz * i as f64 / (8.0 * RATE))], &mut out);
                if i % 2 == 0 {
                    ain.push(out[a_i]);
                    dout.push(out[d_i]);
                }
            }
            let mut p = AnalogPath::new(4.0 * RATE);
            let (mut ea, mut ed) = (Vec::new(), Vec::new());
            for i in 0..n {
                let a = p.input(amplitude * sin(TAU * hz * i as f64 / (4.0 * RATE)));
                ea.push(a);
                ed.push(p.output(a));
            }
            for (name, r, e) in [("ain", &ain, &ea), ("dout", &dout, &ed)] {
                let (fr, fe) = (fundamental(r, hz, 4.0 * RATE), fundamental(e, hz, 4.0 * RATE));
                let d = 20.0 * log10(fe / fr);
                eprintln!("{name} {hz} Hz {amplitude} V: circuit {fr:.5} V equations {fe:.5} V ({d:+.3} dB)");
                worst = worst.max(d.abs());
            }
        }
    }
    eprintln!("worst {worst:.3} dB");
    assert!(worst < 0.5, "{worst}");
}

fn pedal(s: Dd3Settings) -> Dd3 {
    let mut d = Dd3::new(RATE);
    d.set(&s);
    // (the clock follows the knob in 30 ms: let it settle before the signal)
    for _ in 0..(RATE * 0.3) as usize {
        let mut x = 0.0f32;
        d.process(&mut x);
    }
    d
}

/// Seconds of the first echo of a 10 ms burst: the centroid of the wet's energy
fn echo_time(ms: f64) -> f64 {
    let mut d = pedal(Dd3Settings { e_level: 1.0, f_back: 0.0, d_time: ms, engaged: true });
    let n = (RATE * (ms * 1e-3 + 0.4)) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut x = if i < 480 { (0.3 * sin(TAU * 1000.0 * i as f64 / RATE)) as f32 } else { 0.0 };
        let dry = x;
        d.process(&mut x);
        out.push(f64::from(x - dry));
    }
    let (mut e, mut t) = (0.0, 0.0);
    for (i, v) in out.iter().enumerate() {
        e += v * v;
        t += v * v * i as f64;
    }
    (t / e - 240.0) / RATE
}

#[test]
fn the_delay_time_is_the_knobs() {
    for ms in [100.0, 150.0, 300.0, 500.0, 780.0] {
        let t = echo_time(ms);
        eprintln!("D.TIME {ms} ms: echo at {:.1} ms", t * 1e3);
        assert!((t * 1e3 - ms).abs() < 0.02 * ms + 1.0, "{ms}: {}", t * 1e3);
    }
}

/// The delay path's gain for a sine of @p amplitude volts at 1 kHz (dB), compander included
fn path_gain(amplitude: f64, ms: f64) -> f64 {
    let mut d = pedal(Dd3Settings { e_level: 1.0, f_back: 0.0, d_time: ms, engaged: true });
    let n = (RATE * (ms * 1e-3 + 0.6)) as usize;
    let mut wet = Vec::new();
    for i in 0..n {
        let x0 = (amplitude * sin(TAU * 1000.0 * i as f64 / RATE)) as f32;
        let mut x = x0;
        d.process(&mut x);
        wet.push(f64::from(x - x0));
    }
    20.0 * log10(fundamental(&wet, 1000.0, RATE) / amplitude)
}

#[test]
fn the_compander_keeps_the_level() {
    let reference = path_gain(0.3, 200.0);
    for a in [0.003, 0.01, 0.03, 0.1, 0.3, 1.0] {
        let g = path_gain(a, 200.0);
        eprintln!("{a} V: delay path {g:+.2} dB");
        assert!((g - reference).abs() < 1.0, "{a}: {g} against {reference}");
    }
    assert!(reference.abs() < 1.5, "{reference}");
}

/// The 12 bits: the noise and distortion the quantizer leaves under a sine, at three levels
#[test]
fn the_twelve_bits() {
    let mut snr = Vec::new();
    for a in [0.001, 0.01, 0.1] {
        let mut d = pedal(Dd3Settings { e_level: 1.0, f_back: 0.0, d_time: 100.0, engaged: true });
        let n = RATE as usize;
        let mut wet = Vec::new();
        for i in 0..n {
            let x0 = (a * sin(TAU * 1000.0 * i as f64 / RATE)) as f32;
            let mut x = x0;
            d.process(&mut x);
            wet.push(f64::from(x - x0));
        }
        let half = &wet[wet.len() / 2..];
        let f = fundamental(&wet, 1000.0, RATE);
        let rms = (half.iter().map(|v| v * v).sum::<f64>() / half.len() as f64).sqrt();
        let rest = (rms * rms - f * f / 2.0).max(0.0).sqrt();
        let s = 20.0 * log10(f / std::f64::consts::SQRT_2 / rest.max(1e-12));
        eprintln!("{a} V: signal to noise and distortion {s:.1} dB");
        snr.push(s);
    }
    assert!(snr[2] > 45.0, "{snr:?}");
    assert!(snr[0] > 15.0, "{snr:?}");
}

/// The repeats: F.BACK 0.5 halves each (6 dB), the endless setting keeps them, nothing grows
#[test]
fn the_feedback() {
    let repeats = |f: f64| -> Vec<f64> {
        let mut d = pedal(Dd3Settings { e_level: 1.0, f_back: f, d_time: 100.0, engaged: true });
        let n = (RATE * 1.2) as usize;
        let mut peaks = vec![0.0f64; 8];
        for i in 0..n {
            let x0 = if i < 2880 { (0.2 * sin(TAU * 1000.0 * i as f64 / RATE)) as f32 } else { 0.0 };
            let mut x = x0;
            d.process(&mut x);
            let k = i * 10 / (RATE as usize);
            if k > 0 && k <= 8 {
                peaks[k - 1] += f64::from(x - x0) * f64::from(x - x0) / 4800.0;
            }
        }
        peaks
    };
    let p: Vec<f64> = repeats(0.5).iter().map(|v| v.sqrt()).collect();
    eprintln!("F.BACK 0.5: {p:?}");
    let r = 20.0 * log10(p[2] / p[1]);
    // (0.8 of the ratio is 1.9 dB under 6; the burst overshoot gives some back)
    assert!((r + 7.9).abs() < 2.0, "{r}");
    let q: Vec<f64> = repeats(1.0).iter().map(|v| v.sqrt()).collect();
    eprintln!("F.BACK 1: {q:?}");
    assert!(q[7] < q[1] * 1.5, "{q:?}");
    assert!(q[7] > 0.3 * q[1], "{q:?}");
    let z: Vec<f64> = repeats(0.0).iter().map(|v| v.sqrt()).collect();
    assert!(z[3] < 0.01 * z[1], "{z:?}");
}

#[test]
fn the_dry_signal_is_whole() {
    let mut d = pedal(Dd3Settings { e_level: 0.0, f_back: 1.0, d_time: 300.0, engaged: true });
    for i in 0..48000 {
        let x0 = (0.3 * sin(TAU * 440.0 * i as f64 / RATE)) as f32;
        let mut x = x0;
        d.process(&mut x);
        assert!((x - x0).abs() < 1e-6);
    }
    let mut d = pedal(Dd3Settings { e_level: 1.0, f_back: 0.5, d_time: 300.0, engaged: false });
    for i in 0..48000 {
        let x0 = (0.3 * sin(TAU * 440.0 * i as f64 / RATE)) as f32;
        let mut x = x0;
        d.process(&mut x);
        assert!((x - x0).abs() < 1e-6, "{i}");
    }
}

