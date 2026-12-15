//! The BD-2's experimental fitted model (`Bd2::new_fitted`) against the reference circuit and against the exact
//! equations (not a test of the played model: `cargo test --release --test bd2_study -- --ignored --nocapture`): level
//! and THD over the grid of `tests/bd2.rs`, the sample-level error against the exact model on guitar-like signals, and
//! the cost
#![allow(clippy::print_stderr)]

use lm_dsp::analog::bd2::{Bd2, Bd2Settings};
use lm_dsp::circuit::{Circuit, Netlist};
use lm_dsp::math::{log10, sin};

const RATE: f64 = 48000.0;

fn taper(rotation: f64) -> f64 {
    let k = 2.0 * lm_dsp::math::log(9.0);
    ((lm_dsp::math::exp(k * rotation) - 1.0) / (lm_dsp::math::exp(k) - 1.0)).clamp(1e-4, 1.0 - 1e-4)
}

fn circuit(s: &Bd2Settings) -> Circuit {
    let text = include_str!("../spice/bd2.cir");
    let r = (250e3 * taper(s.gain)).max(1.0);
    let ratio = taper(s.level);
    let text = text
        .replace("RGA gm o1 25k", &format!("RGA gm o1 {r:.3}"))
        .replace("RGB gm2 o2 25k", &format!("RGB gm2 o2 {r:.3}"))
        .replace("RTA tt wp 5k", &format!("RTA tt wp {:.3}", (10e3 * (1.0 - s.tone)).max(1.0)))
        .replace("RTB wp tb 5k", &format!("RTB wp tb {:.3}", (10e3 * s.tone).max(1.0)))
        .replace("RLH wp lw 90k", &format!("RLH wp lw {:.3}", 100e3 * (1.0 - ratio)))
        .replace("RLL lw 0 10k", &format!("RLL lw 0 {:.3}", 100e3 * ratio));
    let mut c = Circuit::new(&Netlist::parse(&text).unwrap(), 2.0 * RATE).expect("builds");
    c.settle(&[0.0]).expect("operating point");
    c
}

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

fn ours(mut t: Bd2, s: &Bd2Settings, hz: f64, amplitude: f64) -> (f64, f64) {
    t.set(s);
    measure(
        |x| {
            let mut f = x as f32;
            t.process(&mut f);
            f64::from(f)
        },
        hz,
        amplitude,
        RATE,
    )
}

#[test]
#[ignore]
fn grid() {
    let (mut worst, mut worst_exact, mut worst_thd) = (0.0f64, 0.0f64, 0.0f64);
    let mut over = 0;
    for (gain, tone, level) in [(0.5, 0.5, 0.5), (0.1, 0.3, 0.7), (0.9, 0.8, 0.4), (0.0, 0.0, 1.0), (1.0, 1.0, 0.6)] {
        let s = Bd2Settings { gain, tone, level, engaged: true };
        for hz in [150.0, 1000.0, 4000.0] {
            for amplitude in [0.002, 0.01, 0.05, 0.2, 0.6] {
                let mut c = circuit(&s);
                let mut out = [0.0; 8];
                let r = measure(
                    |x| {
                        c.step(&[x], &mut out);
                        out[0]
                    },
                    hz,
                    amplitude,
                    2.0 * RATE,
                );
                let e = ours(Bd2::new(RATE), &s, hz, amplitude);
                let f = ours(Bd2::new_fitted(RATE), &s, hz, amplitude);
                let d = 20.0 * log10(f.0 / r.0);
                let de = 20.0 * log10(e.0 / r.0);
                let dthd = (f.1 - r.1).abs();
                let rel = dthd / r.1.max(1e-9);
                let counted = r.0 <= 2.0;
                eprintln!(
                    "gain {gain} tone {tone} level {level} {hz} Hz {amplitude} V: circuit {:.4} V THD {:.2} %, exact {:+.2} dB THD {:.2} %, fitted {d:+.2} dB THD {:.2} % (dTHD {dthd:.2} pt, {:.0} %){}",
                    r.0, r.1, de, e.1, f.1, rel * 100.0, if counted { "" } else { " [circuit over 2 V: not counted]" }
                );
                if counted {
                    worst = worst.max(d.abs());
                    worst_exact = worst_exact.max(de.abs());
                    if dthd > 1.0 && rel > 0.25 {
                        over += 1;
                    }
                    worst_thd = worst_thd.max(dthd);
                }
            }
        }
    }
    eprintln!("worst level: fitted {worst:.2} dB, exact {worst_exact:.2} dB; THD cases over both bounds {over}; worst THD gap {worst_thd:.2} pt");
}

/// A guitar-like signal: saw notes with decaying envelopes and noise bursts (volts)
fn guitar(seconds: f64, peak: f64) -> Vec<f32> {
    let n = (seconds * RATE) as usize;
    let mut seed = 12345u64;
    let mut noise = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as f64 / (1u64 << 31) as f64) * 2.0 - 1.0
    };
    let notes = [110.0, 164.8, 220.0, 146.8, 82.4, 196.0];
    let len = (0.45 * RATE) as usize;
    let mut x = vec![0.0f64; n];
    for (k, f) in notes.iter().enumerate() {
        let start = (k as f64 * 0.4 * RATE) as usize;
        for i in 0..len.min(n.saturating_sub(start)) {
            let t = i as f64 / RATE;
            let env = lm_dsp::math::exp(-4.0 * t) * (1.0 - lm_dsp::math::exp(-t / 0.002));
            let saw = 2.0 * ((f * t) % 1.0) - 1.0;
            let burst = if i < 480 { 0.5 * noise() } else { 0.0 };
            x[start + i] += env * (saw + burst);
        }
    }
    let m = x.iter().fold(0.0f64, |a, v| a.max(v.abs())).max(1e-9);
    x.iter().map(|v| (v / m * peak) as f32).collect()
}

fn esr(s: &Bd2Settings, peak: f64) -> f64 {
    let x = guitar(2.8, peak);
    let (mut a, mut b) = (Bd2::new(RATE), Bd2::new_fitted(RATE));
    a.set(s);
    b.set(s);
    let (mut num, mut den) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let (mut p, mut q) = (*v, *v);
        a.process(&mut p);
        b.process(&mut q);
        if i > 4800 {
            num += f64::from(p - q).powi(2);
            den += f64::from(p).powi(2);
        }
    }
    10.0 * log10(num / den.max(1e-30))
}

#[test]
#[ignore]
fn sample_level() {
    for (label, s) in [
        ("default", Bd2Settings::default()),
        ("GAIN 0", Bd2Settings { gain: 0.0, ..Default::default() }),
        ("GAIN 1", Bd2Settings { gain: 1.0, ..Default::default() }),
        ("GAIN 0.75", Bd2Settings { gain: 0.75, tone: 0.8, level: 0.7, engaged: true }),
    ] {
        for peak in [0.05, 0.3] {
            eprintln!("ESR {label} peak {peak} V: {:.1} dB", esr(&s, peak));
        }
    }
}

#[test]
#[ignore]
fn cost() {
    let n = 96000;
    for (gain, amp) in [(0.5, 0.01), (0.5, 0.1), (0.5, 0.6), (1.0, 0.1), (0.0, 0.1)] {
        for fitted in [false, true] {
            let mut b = if fitted { Bd2::new_fitted(RATE) } else { Bd2::new(RATE) };
            b.set(&Bd2Settings { gain, ..Default::default() });
            let mut best = f64::MAX;
            for _ in 0..5 {
                let t = std::time::Instant::now();
                for i in 0..n {
                    let mut f = (amp * sin(2.0 * std::f64::consts::PI * 220.0 * i as f64 / RATE)) as f32;
                    b.process(&mut f);
                }
                best = best.min(t.elapsed().as_secs_f64());
            }
            eprintln!(
                "{} gain {gain} amp {amp}: {:.1} ns/sample, {:.2} % of a core per channel",
                if fitted { "fitted" } else { "exact " },
                best * 1e9 / n as f64,
                100.0 * best / (n as f64 / RATE)
            );
        }
    }
}
