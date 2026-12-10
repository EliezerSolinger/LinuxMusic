//! The Boss CE-2 by its equations against its reference circuit (`spice/ce2.cir`, the engine solving it at each sample):
//! the audio path's gain along the frequency, with the BBD as the gain it is without its delay (the circuit holds none);
//! then what the circuit cannot hold, the BBD's delay, the clock and the LFO, by the behavior their parts' equations give
#![allow(clippy::print_stderr)]

use lm_dsp::analog::ce2::{Ce2, Ce2Settings, lfo_hz, oscillator_hz};
use lm_dsp::circuit::{Circuit, Netlist};
use lm_dsp::math::{log10, sin};

const RATE: f64 = 48000.0;

/// The amplitude (volts peak) of the fundamental of the last half second of a sine of @p amplitude at @p hz through @p run
fn measure(mut run: impl FnMut(f64) -> f64, hz: f64, amplitude: f64, rate: f64, seconds: f64) -> f64 {
    let n = (seconds * rate) as usize;
    let window = (0.5 * rate) as usize;
    let (mut s, mut c) = (0.0, 0.0);
    for i in 0..n {
        let ph = 2.0 * std::f64::consts::PI * hz * i as f64 / rate;
        let v = run(amplitude * sin(ph));
        if i >= n - window {
            s += v * sin(ph);
            c += v * lm_dsp::math::cos(ph);
        }
    }
    2.0 * (s * s + c * c).sqrt() / window as f64
}

fn reference(hz: f64, amplitude: f64) -> f64 {
    let text = include_str!("../spice/ce2.cir");
    let mut c = Circuit::new(&Netlist::parse(text).unwrap(), 2.0 * RATE).expect("builds");
    c.settle(&[0.0]).expect("operating point");
    let mut out = [0.0; 8];
    measure(
        |x| {
            c.step(&[x], &mut out);
            out[0]
        },
        hz,
        amplitude,
        2.0 * RATE,
        1.0,
    )
}

fn equations(hz: f64, amplitude: f64) -> f64 {
    let mut t = Ce2::new(RATE);
    t.set_static_bbd(true);
    t.set(&Ce2Settings::default());
    measure(
        |x| {
            let mut f = x as f32;
            t.process(&mut f);
            f64::from(f)
        },
        hz,
        amplitude,
        RATE,
        1.0,
    )
}

#[test]
fn the_equations_follow_the_circuit() {
    let mut worst = 0.0f64;
    for hz in [60.0, 120.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 6000.0, 9000.0, 14000.0] {
        let c = reference(hz, 0.05);
        let e = equations(hz, 0.05);
        let d = 20.0 * log10(e / c);
        eprintln!("{hz} Hz: circuit {c:.5} V, equations {e:.5} V ({d:+.3} dB)");
        worst = worst.max(d.abs());
    }
    eprintln!("worst {worst:.3} dB");
    assert!(worst < 0.5, "{worst}");
}

/// The clock: the oscillator's frequency rises with Q4's emitter (more current from the LFO), so the delay falls
#[test]
fn the_clock_follows_the_lfo_current() {
    let low = oscillator_hz(0.5);
    let mid = oscillator_hz(3.7);
    let high = oscillator_hz(5.7);
    eprintln!("oscillator {low:.0} Hz, {mid:.0} Hz, {high:.0} Hz");
    assert!(low < mid && mid < high);
    // with D1 off the period is R39 C21 ln((VD - 0.75) / (VD / 2)): about 4.2 us
    assert!((low - 238e3).abs() < 10e3, "{low}");
}

/// The LFO's rate: the integrator's slope over the Schmitt trigger's window, from about 0.3 Hz to 3.6 Hz
#[test]
fn the_lfo_range() {
    let (slow, fast) = (lfo_hz(0.0), lfo_hz(1.0));
    eprintln!("lfo {slow:.3} Hz .. {fast:.3} Hz");
    assert!((0.28..0.36).contains(&slow), "{slow}");
    assert!((3.4..3.7).contains(&fast), "{fast}");
    assert!(lfo_hz(0.5) > slow && lfo_hz(0.5) < fast);
}

/// The BBD's delay: an impulse through the pedal with the LFO still (DEPTH 0) leaves the wet path one delay later
#[test]
fn the_delay_is_the_bbd_s() {
    let mut t = Ce2::new(RATE);
    t.set(&Ce2Settings { rate: 0.0, depth: 0.0, engaged: true });
    let n = (0.02 * RATE) as usize;
    let mut y = vec![0.0f32; n];
    for (i, v) in y.iter_mut().enumerate() {
        *v = if i == 100 { 1.0 } else { 0.0 };
        t.process(v);
    }
    // the dry path's impulse is at 100; the echo is the later large one
    let at = (300..n).max_by(|&a, &b| y[a].abs().total_cmp(&y[b].abs())).unwrap();
    let delay = (at - 100) as f64 / RATE;
    eprintln!("echo at {delay:.5} s, the model's delay {:.5} s", t.delay());
    assert!((delay - t.delay()).abs() < 0.0006, "{delay} against {}", t.delay());
    assert!((0.003..0.006).contains(&delay), "{delay}");
}

/// The chorus: with DEPTH up the delay moves (the wet path's pitch bends), with it down it does not
#[test]
fn depth_moves_the_delay() {
    let range = |depth: f64| {
        let mut t = Ce2::new(RATE);
        t.set(&Ce2Settings { rate: 1.0, depth, engaged: true });
        let (mut lo, mut hi) = (f64::MAX, 0.0f64);
        for _ in 0..(1.0 * RATE) as usize {
            let mut x = 0.0f32;
            t.process(&mut x);
            lo = lo.min(t.delay());
            hi = hi.max(t.delay());
        }
        (lo, hi)
    };
    let (a, b) = range(0.0);
    let (c, d) = range(1.0);
    eprintln!("depth 0: {a:.5}..{b:.5} s; depth 1: {c:.5}..{d:.5} s");
    assert!(b - a < 1e-4);
    assert!(d - c > 1e-3, "{}", d - c);
}
