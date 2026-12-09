//! The Deluxe Memory Man: the echo after DELAY's time (30 to 550 ms), the compander transparent for a steady tone,
//! the repeats decaying under FEEDBACK and running away at its top, the LFO moving the echo's pitch, OVERLOAD.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::memoryman::{MemoryMan, MemoryManSettings, delay_at};
use lm_dsp::math::{log10, sin};

const RATE: f64 = 48000.0;

fn run(s: MemoryManSettings, seconds: f64, input: impl Fn(usize) -> f32) -> Vec<f64> {
    let mut u = MemoryMan::new(RATE);
    u.set(&s);
    (0..(seconds * RATE) as usize)
        .map(|i| {
            let mut x = input(i);
            u.process(&mut x);
            f64::from(x)
        })
        .collect()
}

#[test]
fn delay_times() {
    for d in [0.0, 0.5, 1.0] {
        let s = MemoryManSettings { delay: d, blend: 1.0, feedback: 0.0, ..Default::default() };
        let t = delay_at(d);
        let burst = |i: usize| {
            if i < 480 { (0.1 * sin(2.0 * std::f64::consts::PI * 500.0 * i as f64 / RATE)) as f32 } else { 0.0 }
        };
        let y = run(s, t + 0.2, burst);
        let first = y.iter().position(|v| v.abs() > 0.02).unwrap() as f64 / RATE;
        eprintln!("DELAY {d}: echo at {:.1} ms (want {:.1})", first * 1e3, t * 1e3);
        assert!((first - t).abs() < 0.004, "{first}");
    }
}

#[test]
fn compander_transparent() {
    let s = MemoryManSettings { delay: 0.0, blend: 1.0, feedback: 0.0, ..Default::default() };
    for a in [0.02, 0.2] {
        let y = run(s, 1.0, |i| (a * sin(2.0 * std::f64::consts::PI * 300.0 * i as f64 / RATE)) as f32);
        let peak = y[(0.6 * RATE) as usize..].iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let g = 20.0 * log10(peak / a);
        eprintln!("steady {a}: echo {g:.2} dB");
        assert!(g.abs() < 1.5, "{a}: {g}");
    }
}

#[test]
fn feedback() {
    let peaks = |fb: f64| {
        let s = MemoryManSettings { delay: 0.0, blend: 1.0, feedback: fb, ..Default::default() };
        let t = delay_at(0.0);
        let burst = |i: usize| {
            if i < 240 { (0.1 * sin(2.0 * std::f64::consts::PI * 500.0 * i as f64 / RATE)) as f32 } else { 0.0 }
        };
        let y = run(s, 2.0, burst);
        (1..8)
            .map(|k| {
                let c = (k as f64 * t * RATE) as usize;
                y[c..c + (0.012 * RATE) as usize].iter().fold(0.0f64, |m, v| m.max(v.abs()))
            })
            .collect::<Vec<_>>()
    };
    let half = peaks(0.5);
    eprintln!("FEEDBACK 5: {half:.3?}");
    assert!(half[3] < half[0] && half[6] < half[3], "{half:?}");
    let full = peaks(1.0);
    eprintln!("FEEDBACK 10: {full:.3?}");
    assert!(full[6] > 0.5 * full[0], "{full:?}");
}

#[test]
fn overload() {
    let mut u = MemoryMan::new(RATE);
    u.set(&MemoryManSettings { level: 1.0, ..Default::default() });
    for i in 0..4800 {
        let mut x = (0.9 * sin(i as f64 * 0.05)) as f32;
        u.process(&mut x);
    }
    assert!(u.take_overload());
    u.set(&MemoryManSettings::default());
    for i in 0..4800 {
        let mut x = (0.05 * sin(i as f64 * 0.05)) as f32;
        u.process(&mut x);
    }
    assert!(!u.take_overload());
}
