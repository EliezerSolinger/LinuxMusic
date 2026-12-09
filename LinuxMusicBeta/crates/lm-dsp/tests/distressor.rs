//! The Distressor against its manual: the audio HP (-3 dB at 65 Hz, -12 at 30), 1:1 at unity on 5-5-5-5, 20:1 and
//! "Nuke" holding the output "within 1 dB or so", the ATTACK and RELEASE ranges, the audio modes' THD ranges (clean
//! up to 0.3 %, Dist 2 to 3 %, Dist 3 to 20 %), Opto's long release, Link alone, the true bypass.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::distressor::{Distortion, Distressor, Ratio, Settings, attack_time, release_time};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{cos, log10, pow, sin};

const RATE: f64 = 48000.0;

fn amp(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

/// A steady sine through the unit: the gain (dB) of its fundamental and its THD (%, harmonics 2 to 5)
fn run(s: Settings, f: f64, dbu: f64, seconds: f64) -> (f64, f64) {
    let mut u = Distressor::new(RATE);
    u.set(&s);
    let a = amp(dbu);
    let n = (seconds * RATE) as usize;
    let m = (0.2 * RATE) as usize;
    let mut h = [[0.0f64; 2]; 6];
    for i in 0..n {
        let ph = 2.0 * std::f64::consts::PI * f * i as f64 / RATE;
        let mut x = [(a * sin(ph)) as f32];
        u.process(&mut x);
        if i >= n - m {
            for (k, acc) in h.iter_mut().enumerate().skip(1) {
                acc[0] += f64::from(x[0]) * sin(k as f64 * ph);
                acc[1] += f64::from(x[0]) * cos(k as f64 * ph);
            }
        }
    }
    let mag = |k: usize| 2.0 * (h[k][0] * h[k][0] + h[k][1] * h[k][1]).sqrt() / m as f64;
    let thd = 100.0 * (2..6).map(|k| mag(k) * mag(k)).sum::<f64>().sqrt() / mag(1);
    (20.0 * log10(mag(1) / a), thd)
}

#[test]
fn audio_high_pass() {
    let s = Settings { ratio: Ratio::One, audio_hp: true, ..Default::default() };
    let g = |f| run(s, f, -20.0, 1.0).0;
    let (g65, g30, g1k) = (g(65.0), g(30.0), g(1000.0));
    eprintln!("HP: 65 Hz {g65:.2} dB, 30 Hz {g30:.2} dB, 1 kHz {g1k:.2} dB");
    assert!((g65 + 3.0).abs() < 0.5 && (g30 + 12.0).abs() < 2.0 && g1k.abs() < 0.1);
}

#[test]
fn unity_and_brick_walls() {
    let (g, thd) = run(Settings { ratio: Ratio::One, ..Default::default() }, 1000.0, 0.0, 0.5);
    eprintln!("1:1 on 5-5-5-5: {g:.2} dB, THD {thd:.3} %");
    assert!(g.abs() < 0.1 && (0.01..0.3).contains(&thd), "{g} {thd}");
    for ratio in [Ratio::Twenty, Ratio::Nuke] {
        let s = Settings { ratio, release: 10.0, ..Default::default() };
        let lo = run(s, 1000.0, 10.0, 1.5).0 + 10.0;
        let hi = run(s, 1000.0, 20.0, 1.5).0 + 20.0;
        eprintln!("{ratio:?}: output at +10 dBu {lo:.2}, at +20 {hi:.2}");
        assert!((hi - lo).abs() < 1.0, "{ratio:?}");
    }
    // 6:1, its ratio rising: 10 dB more in, under 2 dB more out, 20 dB over its threshold
    let s = Settings { release: 10.0, ..Default::default() };
    let (a, b) = (run(s, 1000.0, 8.0, 1.5).0 + 8.0, run(s, 1000.0, 18.0, 1.5).0 + 18.0);
    eprintln!("6:1: +8 dBu in {a:.2} out, +18 in {b:.2} out");
    assert!(b - a < 2.0 && b > a);
}

#[test]
fn times() {
    assert!((attack_time(0.0) - 50e-6).abs() < 1e-9 && (attack_time(10.0) - 0.03).abs() < 1e-6);
    assert!((release_time(0.0) - 0.05).abs() < 1e-9 && (release_time(10.0) - 3.5).abs() < 1e-6);
    // RELEASE on 5: from a burst's reduction, back 63 % in its time
    let mut u = Distressor::new(RATE);
    u.set(&Settings { ratio: Ratio::Four, ..Default::default() });
    let mut grs = Vec::new();
    for i in 0..(3.0 * RATE) as usize {
        let a = if i < RATE as usize { amp(16.0) } else { 0.0 };
        let mut x = [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE)) as f32];
        u.process(&mut x);
        if i % 48 == 47 {
            grs.push(u.take_meters(0).reduction);
        }
    }
    let start = grs[999];
    let t = grs[1000..].iter().position(|g| *g < start * 0.37).unwrap();
    eprintln!("RELEASE 5: {start:.1} dB back 63 % in {t} ms ({:.0} ms)", release_time(5.0) * 1000.0);
    assert!((t as f64 - release_time(5.0) * 1000.0).abs() < 60.0);
}

#[test]
fn distortion_ranges() {
    for (d, gr_in, lo, hi) in
        [(Distortion::Two, 10.0, 0.4, 3.5), (Distortion::Three, 4.0, 0.25, 3.0), (Distortion::Three, 16.0, 3.0, 25.0)]
    {
        let s = Settings { ratio: Ratio::Nuke, distortion: d, release: 10.5, attack: 0.0, ..Default::default() };
        let (g, thd) = run(s, 200.0, gr_in - 2.0, 1.5);
        eprintln!("{d:?} at {:.1} dB of reduction: THD {thd:.2} %", -g);
        assert!((lo..hi).contains(&thd), "{d:?} {thd}");
    }
}

#[test]
fn opto_link_bypass() {
    let tail = |release: f64| {
        let mut u = Distressor::new(RATE);
        u.set(&Settings { ratio: Ratio::Opto, release, attack: 10.0, ..Default::default() });
        for i in 0..(4.0 * RATE) as usize {
            let a = if i < (2.0 * RATE) as usize { amp(14.0) } else { 0.0 };
            let mut x = [(a * sin(i as f64 * 0.13)) as f32];
            u.process(&mut x);
            if i == (2.0 * RATE) as usize {
                u.take_meters(0);
            }
        }
        u.take_meters(0);
        let mut x = [0.0f32];
        u.process(&mut x);
        u.take_meters(0).reduction
    };
    let (fast, slow) = (tail(0.0), tail(10.0));
    eprintln!("Opto, 2 s after: RELEASE 0 {fast:.1} dB, 10 {slow:.1} dB");
    assert!(slow > 2.0 * fast && slow > 3.0);
    // Link alone: the detector sees half (6 dB less reduction past the knee)
    let s = Settings { ratio: Ratio::Twenty, release: 10.0, ..Default::default() };
    let alone = run(Settings { link: true, ..s }, 1000.0, 12.0, 1.0).0;
    let plain = run(s, 1000.0, 12.0, 1.0).0;
    eprintln!("20:1 at +12 dBu: {plain:.1} dB, in Link alone {alone:.1} dB");
    assert!((alone - plain - 5.7).abs() < 0.6);
    let mut u = Distressor::new(RATE);
    u.set(&Settings { bypass: true, input: 10.0, ..Default::default() });
    let mut x = [0.3f32];
    u.process(&mut x);
    assert_eq!(x[0], 0.3);
}
