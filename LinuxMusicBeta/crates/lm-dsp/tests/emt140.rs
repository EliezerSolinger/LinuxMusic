//! The EMT 140: its modes (about 0.2 to each hertz), its reverberation time at 500 Hz where the damper sets it (1 to
//! 5 s), the highs dying sooner, the two pickups different, its cost.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::emt140::{DECAY, Emt140, mode_frequency, t60};
use lm_dsp::math::{log10, sin};

const RATE: f64 = 48000.0;

#[test]
fn modal_density() {
    let u = Emt140::new(RATE);
    // The plate's own density from its modes' formula: how many lie between 1 and 2 kHz
    let k = (1..400)
        .flat_map(|m| (1..200).map(move |n| mode_frequency(m, n)))
        .filter(|f| (1000.0..2000.0).contains(f))
        .count();
    eprintln!(
        "{} modes ring; the plate has {:.2} per Hz (1-2 kHz); the first at {:.2} Hz",
        u.modes(),
        k as f64 / 1000.0,
        mode_frequency(1, 1)
    );
    assert!((k as f64 / 1000.0 - 1.31).abs() < 0.1, "{k}");
    assert!(u.modes() > 2500 && u.modes() < 4500, "{}", u.modes());
}

/// A 500 Hz tone, stopped: the level's fall (dB/s) gives the reverberation time
fn measured_t60(decay: f64, f: f64) -> f64 {
    let mut u = Emt140::new(RATE);
    u.set_decay(decay);
    let on = (0.5 * RATE) as usize;
    let mut env = Vec::new();
    let mut acc = 0.0;
    for i in 0..on + (2.0 * RATE) as usize {
        let x = if i < on { sin(2.0 * std::f64::consts::PI * f * i as f64 / RATE) } else { 0.0 };
        let (l, _) = u.process(x);
        acc += l * l;
        if (i + 1) % 480 == 0 {
            env.push(10.0 * log10(acc / 480.0 + 1e-30));
            acc = 0.0;
        }
    }
    // The fall from 100 ms to 1.6 s after the tone stops (10 ms blocks), by a least-squares line
    let pts: Vec<(f64, f64)> = (60..210).map(|k| (k as f64 * 0.01, env[k])).collect();
    let n = pts.len() as f64;
    let (sx, sy) = pts.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + x, b + y));
    let (sxx, sxy) = pts.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + x * x, b + x * y));
    let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx);
    -60.0 / slope
}

#[test]
fn reverberation_time() {
    for t in [DECAY.0, 2.5, DECAY.1] {
        let m = measured_t60(t, 500.0);
        eprintln!("damper at {t} s: {m:.2} s at 500 Hz (want {:.2})", t60(t, 500.0));
        assert!((m / t - 1.0).abs() < 0.25, "{t}: {m}");
    }
    let (low, high) = (measured_t60(3.0, 500.0), measured_t60(3.0, 8000.0));
    eprintln!("3 s: 500 Hz {low:.2} s, 8 kHz {high:.2} s");
    assert!(high < low * 0.7, "{low} {high}");
}

#[test]
fn two_pickups() {
    let mut u = Emt140::new(RATE);
    let (mut l, mut r, mut lr) = (0.0, 0.0, 0.0);
    for i in 0..(RATE as usize) {
        let (a, b) = u.process(if i == 0 { 1.0 } else { 0.0 });
        l += a * a;
        r += b * b;
        lr += a * b;
    }
    let c = lr / (l * r).sqrt();
    eprintln!("the pickups' correlation {c:.3}");
    assert!(c.abs() < 0.3, "{c}");
}

#[test]
#[ignore]
fn cost() {
    let mut u = Emt140::new(RATE);
    let n = 48000;
    let t = std::time::Instant::now();
    let mut s = 0.0;
    for i in 0..n {
        s += u.process(sin(i as f64 * 0.1)).0;
    }
    let us = t.elapsed().as_secs_f64() * 1e6 / n as f64;
    eprintln!("{us:.3} us per sample, {:.1} % of a core at 48 kHz ({s:.1})", us * RATE / 1e4);
}

/// A steady noise in, the plate's level out about the same (within 6 dB), at the middle of the damper's travel
#[test]
fn level() {
    let mut u = Emt140::new(RATE);
    u.set_decay(2.5);
    let mut seed = 1u64;
    let (mut i2, mut o2) = (0.0, 0.0);
    for i in 0..(4.0 * RATE) as usize {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let x = ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.5;
        let (l, _) = u.process(x);
        if i > (2.0 * RATE) as usize {
            i2 += x * x;
            o2 += l * l;
        }
    }
    let db = 10.0 * log10(o2 / i2);
    eprintln!("noise: the plate {db:.1} dB about its input");
    assert!(db.abs() < 6.0, "{db}");
}
