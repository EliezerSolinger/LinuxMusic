//! The Phase 90 by its equations against its reference circuit (`spice/phase90.cir`, the engine solving it at each
//! sample): the gain along the frequency at fixed gates (the notches' places), the distortion of the JFET channel along
//! the input's level, and the sweep (a moving gate) as the short-time level over a second
#![allow(clippy::print_stderr)]

use lm_dsp::analog::phase90::{Phase90, Phase90Settings, VGS_MAX, VGS_MIN};
use lm_dsp::circuit::{Circuit, Netlist};
use lm_dsp::math::{cos, log10, sin};

const RATE: f64 = 48000.0;
const TAU: f64 = std::f64::consts::TAU;

fn circuit() -> Circuit {
    let mut c = Circuit::new(&Netlist::parse(include_str!("../spice/phase90.cir")).unwrap(), 2.0 * RATE).expect("builds");
    c.settle(&[0.0, -2.1]).expect("operating point");
    c
}

/// The output's component at @p k times @p hz (volts peak) over @p y, which starts at sample @p first
fn component(y: &[f64], hz: f64, k: f64, rate: f64, first: usize) -> f64 {
    let (mut s, mut c) = (0.0, 0.0);
    for (i, v) in y.iter().enumerate() {
        let ph = TAU * hz * k * (first + i) as f64 / rate;
        s += v * sin(ph);
        c += v * cos(ph);
    }
    2.0 * (s * s + c * c).sqrt() / y.len() as f64
}

/// Fundamental and THD (%) of a sine run for 1.5 s, measured over the last half second
fn measure(mut run: impl FnMut(f64) -> f64, hz: f64, amplitude: f64, rate: f64) -> (f64, f64) {
    let n = (1.5 * rate) as usize;
    let window = (0.5 * rate) as usize;
    let mut y = Vec::with_capacity(window);
    for i in 0..n {
        let v = run(amplitude * sin(TAU * hz * i as f64 / rate));
        if i >= n - window {
            y.push(v);
        }
    }
    let f = component(&y, hz, 1.0, rate, n - window);
    let h: f64 = (2..8).map(|k| { let c = component(&y, hz, f64::from(k), rate, n - window); c * c }).sum::<f64>().sqrt();
    (f, 100.0 * h / f)
}

fn both(vgs: f64, hz: f64, amplitude: f64) -> ((f64, f64), (f64, f64)) {
    let mut c = circuit();
    let mut out = [0.0; 2];
    let reference = measure(
        |x| {
            c.step(&[x, vgs], &mut out);
            out[0] - 5.1
        },
        hz,
        amplitude,
        2.0 * RATE,
    );
    let mut p = Phase90::new(RATE);
    let ours = measure(
        |x| {
            let mut f = x as f32;
            p.process_gate(&mut f, vgs);
            f64::from(f)
        },
        hz,
        amplitude,
        RATE,
    );
    (reference, ours)
}

/// The level within 0.5 dB and the distortion within 15 % (or half a point), at gates from the pinch-off to the sweep's top
#[test]
fn the_equations_follow_the_circuit() {
    let mut worst = 0.0f64;
    for vgs in [-2.2, -2.0, -1.9, -1.8, -1.7] {
        for hz in [100.0, 330.0, 1000.0, 3000.0] {
            for amplitude in [0.02, 0.2, 0.5] {
                let (c, e) = both(vgs, hz, amplitude);
                let d = 20.0 * log10(e.0 / c.0);
                eprintln!(
                    "vgs {vgs} {hz} Hz {amplitude} V: circuit {:.4} V THD {:.2} %, equations {:.4} V THD {:.2} % ({d:+.2} dB)",
                    c.0, c.1, e.0, e.1
                );
                // a notch's depth is the allpass's phase error: judged by the level next to it, not deep inside
                if c.0 < 0.1 * amplitude {
                    continue;
                }
                worst = worst.max(d.abs());
                assert!((e.1 - c.1).abs() < (0.15 * c.1).max(0.5), "vgs {vgs} {hz} Hz {amplitude} V: THD {} against {}", c.1, e.1);
            }
        }
    }
    eprintln!("worst {worst:.2} dB");
    assert!(worst < 0.5, "{worst}");
}

/// The sweep: a triangle moves the gates over a second (4 Hz), a 700 Hz sine of 0.1 V, the level over 5 ms windows
/// against the circuit's (compared above the notch's floor)
#[test]
fn the_sweep_follows_the_circuit() {
    let mut c = circuit();
    let mut p = Phase90::new(RATE);
    let lfo = 4.0;
    let n = RATE as usize;
    let window = (0.005 * RATE) as usize;
    let (mut ours, mut theirs) = (Vec::new(), Vec::new());
    let mut out = [0.0; 2];
    let gate = |t: f64| {
        let ph = (lfo * t).rem_euclid(1.0);
        let tri = if ph < 0.5 { 2.0 * ph } else { 2.0 - 2.0 * ph };
        VGS_MIN + (VGS_MAX - VGS_MIN) * tri
    };
    for i in 0..n {
        let t = i as f64 / RATE;
        let mut f = (0.1 * sin(TAU * 700.0 * t)) as f32;
        p.process_gate(&mut f, gate(t));
        ours.push(f64::from(f));
        // the circuit runs at twice the rate: two steps per sample
        for h in [0.0, 0.5] {
            let t = t + h / RATE;
            c.step(&[0.1 * sin(TAU * 700.0 * t), gate(t)], &mut out);
        }
        theirs.push(out[0] - 5.1);
    }
    let rms = |v: &[f64]| (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt();
    let mut worst = 0.0f64;
    for w in (RATE as usize / 4..n - window).step_by(window) {
        let (a, b) = (rms(&ours[w..w + window]), rms(&theirs[w..w + window]));
        let d = 20.0 * log10(a / b);
        if b > 0.1 * 0.1 / 2f64.sqrt() {
            worst = worst.max(d.abs());
        }
    }
    eprintln!("sweep: worst {worst:.2} dB");
    assert!(worst < 0.6, "{worst}");
}

/// The notch moves with the gate and the effect is the allpass's: the level of the output (input plus the shifted
/// signal) never rises over the input's, and dips deep somewhere in the band
#[test]
fn the_notch_moves() {
    let notch = |vgs: f64| {
        let mut best = (f64::MAX, 0.0);
        for k in 0..60 {
            let hz = 80.0 * lm_dsp::math::exp(0.0677 * f64::from(k));
            let mut p = Phase90::new(RATE);
            let (g, _) = measure(
                |x| {
                    let mut f = x as f32;
                    p.process_gate(&mut f, vgs);
                    f64::from(f)
                },
                hz,
                0.05,
                RATE,
            );
            assert!(g / 0.05 < 1.02, "{hz} Hz: {g}");
            if g < best.0 {
                best = (g, hz);
            }
        }
        best
    };
    let (low, f_low) = notch(VGS_MIN);
    let (high, f_high) = notch(VGS_MAX);
    eprintln!("notch at {f_low:.0} Hz ({:.3}) with the channel off, {f_high:.0} Hz ({:.3}) at the top", low / 0.05, high / 0.05);
    assert!(f_high > 2.0 * f_low, "{f_low} {f_high}");
    assert!(low / 0.05 < 0.15 && high / 0.05 < 0.15);
}

/// Bypassed: the input as it is
#[test]
fn bypassed() {
    let mut p = Phase90::new(RATE);
    p.set(&Phase90Settings { speed: 0.5, engaged: false });
    let mut y = 0.0f32;
    for i in 0..4800 {
        let mut x = (0.3 * sin(TAU * 440.0 * i as f64 / RATE)) as f32;
        let d = x;
        p.process(&mut x);
        // the footswitch's millisecond of crossfade first
        if i > 200 {
            y = y.max((x - d).abs());
        }
    }
    assert!(y < 1e-6, "{y}");
}
