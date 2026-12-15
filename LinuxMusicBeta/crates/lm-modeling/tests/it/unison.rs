//! Piano unisons on a shared bridge: Weinreich's two-stage decay, beating of mistuned strings, una corda's level
//! and passivity.

use crate::common;

use lm_modeling::SampleRate;
use lm_modeling::couple::unison::MAX_UNISON;
use lm_modeling::couple::{BridgeParams, Unison, UnisonParams, una_weights};
use lm_modeling::resonate::{StringParams, T60Curve};

const FS: f32 = 48_000.0;

fn rate() -> SampleRate {
    SampleRate::new(FS)
}

fn string_params() -> StringParams {
    StringParams { t60: T60Curve::two_point(100.0, 14.0, 4000.0, 8.0), glide_s: 0.0, ..StringParams::default() }
}

fn params(strings: u8, conductance: f32, mistune: [f32; 3]) -> UnisonParams {
    UnisonParams {
        strings,
        string: string_params(),
        bridge: BridgeParams { conductance, ..BridgeParams::default() },
        mistune_cents: mistune,
    }
}

/// Mean-square level in dB of `x` over `[t0, t1)` seconds, in windows of 1024 samples, least-squares slope of the
/// level against time (dB per second).
fn slope_db_per_s(x: &[f32], t0: f32, t1: f32) -> f64 {
    let win = 1024usize;
    let (mut ts, mut ls) = (Vec::new(), Vec::new());
    let mut at = (t0 * FS) as usize;
    while at + win <= (t1 * FS) as usize {
        let e: f64 = x[at..at + win].iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / win as f64;
        ts.push((at + win / 2) as f64 / f64::from(FS));
        ls.push(10.0 * e.max(1e-40).log10());
        at += win;
    }
    let n = ts.len() as f64;
    let (mt, ml) = (ts.iter().sum::<f64>() / n, ls.iter().sum::<f64>() / n);
    let num: f64 = ts.iter().zip(&ls).map(|(t, l)| (t - mt) * (l - ml)).sum();
    let den: f64 = ts.iter().map(|t| (t - mt).powi(2)).sum();
    num / den
}

/// Strike the unison with one sample of force `1` at `f` Hz and record the body force for `secs` seconds.
fn strike(u: &mut Unison, secs: f32) -> Vec<f32> {
    let n = (secs * FS) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        out.push(u.tick(if i == 0 { 1.0 } else { 0.0 }));
    }
    out
}

#[test]
fn coupled_detuned_unison_decays_in_two_stages() {
    let mut u = Unison::new(&params(2, 0.004, [0.0, 0.6, 0.0]), rate());
    u.set_pitch(440.0);
    let coupled = strike(&mut u, 6.0);

    let mut free_u = Unison::new(&params(2, 0.0, [0.0, 0.6, 0.0]), rate());
    free_u.set_pitch(440.0);
    let free = strike(&mut free_u, 6.0);

    let prompt = slope_db_per_s(&coupled, 0.05, 0.6);
    let after = slope_db_per_s(&coupled, 2.5, 5.5);
    let free_slope = slope_db_per_s(&free, 0.05, 5.5);
    // the prompt sound falls clearly faster than the aftersound (a factor of two or more in dB per second)
    assert!(prompt < 0.0 && after < 0.0, "both stages decay: prompt {prompt:.1}, after {after:.1} dB/s");
    assert!(prompt < 2.0 * after, "prompt {prompt:.1} vs aftersound {after:.1} dB/s: not two stages");
    // the uncoupled pair has no prompt stage: its decay is far slower than the coupled prompt sound
    assert!(free_slope.abs() < 0.5 * prompt.abs(), "uncoupled {free_slope:.1} dB/s vs prompt {prompt:.1}");
    eprintln!("two-stage: prompt {prompt:.2} dB/s, aftersound {after:.2} dB/s, uncoupled {free_slope:.2} dB/s");
}

#[test]
fn mistuned_strings_beat_at_the_mistuning_frequency() {
    // two uncoupled strings, one 10 cents sharp: the beat is 440 (2^(10/1200) - 1) = 2.54 Hz
    let mut u = Unison::new(&params(2, 0.0, [0.0, 10.0, 0.0]), rate());
    u.set_pitch(440.0);
    let x = strike(&mut u, 4.0);
    let expect = 440.0 * (2f64.powf(10.0 / 1200.0) - 1.0);
    // a 50 ms boxcar nulls the 880 Hz ripple of the 440 Hz band; the beat (2.5 Hz) passes
    let t = common::track(&x, f64::from(FS), 440.0, 2400);
    // the envelope of the 440 Hz band oscillates at the beat: count its crossings of its mean
    // the log of the envelope less its straight decay (a decaying envelope crosses its plain mean too seldom)
    let env: Vec<f64> = t.env[FS as usize / 2..].iter().map(|v| v.max(1e-30).ln()).collect();
    let n = env.len() as f64;
    let (mt, me) = ((n - 1.0) / 2.0, env.iter().sum::<f64>() / n);
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (i, v) in env.iter().enumerate() {
        sxy += (i as f64 - mt) * (v - me);
        sxx += (i as f64 - mt) * (i as f64 - mt);
    }
    let slope = sxy / sxx;
    let detrended: Vec<f64> = env.iter().enumerate().map(|(i, v)| v - me - slope * (i as f64 - mt)).collect();
    let mut crossings = 0usize;
    for w in detrended.windows(2) {
        if w[0] * w[1] < 0.0 {
            crossings += 1;
        }
    }
    let beat = crossings as f64 / 2.0 / (detrended.len() as f64 / f64::from(FS));
    assert!((beat - expect).abs() < 0.15 * expect, "beat {beat:.2} Hz, expected {expect:.2} Hz");
    eprintln!("beat {beat:.3} Hz (expected {expect:.3})");

    // in tune: no beating. Two identical uncoupled strings are exactly twice one string, so the envelope ratio
    // to a single string is a constant (a beat would make it swing)
    let mut tuned = Unison::new(&params(2, 0.0, [0.0; 3]), rate());
    tuned.set_pitch(440.0);
    let y = strike(&mut tuned, 4.0);
    let mut single = Unison::new(&params(1, 0.0, [0.0; 3]), rate());
    single.set_pitch(440.0);
    let z = strike(&mut single, 4.0);
    let ty = common::track(&y, f64::from(FS), 440.0, 2400);
    let tz = common::track(&z, f64::from(FS), 440.0, 2400);
    let mut ratios: Vec<f64> =
        (FS as usize / 2..(3.5 * FS) as usize).step_by(97).map(|i| ty.env[i] / tz.env[i]).collect();
    ratios.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = ratios[ratios.len() / 2];
    let spread = ratios.iter().fold(0.0f64, |a, &r| a.max((r - med).abs())) / med;
    assert!(spread < 0.02, "tuned unison beats by {spread:.4} against one string");
}

#[test]
fn una_corda_lowers_the_attack_level_by_the_struck_share() {
    let attack = |u: f32| -> f64 {
        let mut k = Unison::new(&params(3, 0.004, [0.0; 3]), rate());
        k.set_pitch(330.0);
        k.set_una_corda(u);
        let x = strike(&mut k, 0.2);
        let e: f64 = x[..(0.1 * FS) as usize].iter().map(|&v| f64::from(v).powi(2)).sum();
        e.sqrt()
    };
    let full = attack(0.0);
    let shifted = attack(1.0);
    let ratio = shifted / full;
    // two of three strings struck: the attack amplitude is about 2/3 (-3.5 dB)
    assert!(ratio > 0.5 && ratio < 0.85, "una corda attack ratio {ratio:.3}");
    eprintln!("una corda attack ratio {ratio:.3}");
    assert_eq!(una_weights(3, 1.0)[..3], [0.5, 1.0, 1.0], "the shifted string keeps its light strike");
}

#[test]
fn una_corda_is_a_continuous_shift() {
    let w = |u: f32| una_weights(3, u);
    let mid = w(0.5);
    assert!(mid[0] > 0.0 && mid[0] < 1.0, "the half shift is between the two strikes: {mid:?}");
    assert!(w(0.5)[1] >= w(1.0)[1] && w(0.0)[0] >= w(0.5)[0]);
    assert_eq!(una_weights(1, 0.7)[0], 1.0);
}

#[test]
fn the_unison_is_passive() {
    let mut u = Unison::new(&params(3, 0.01, [0.0, 0.5, -0.4]), rate());
    u.set_pitch(262.0);
    let _ = strike(&mut u, 0.01);
    let energy = |u: &Unison| -> f64 { (0..u.len()).map(|k| u.string(k).unwrap().rail_energy()).sum() };
    let mut last = energy(&u);
    let mut max_rise = 0.0f64;
    for _ in 0..8 {
        for _ in 0..(FS as usize / 4) {
            u.tick(0.0);
        }
        let e = energy(&u);
        max_rise = max_rise.max((e - last) / last.max(1e-30));
        last = e;
    }
    assert!(max_rise < 0.005, "energy rose by {max_rise:.4} without input");
}

#[test]
fn una_corda_strikes_two_of_three_strings() {
    // the shifted string still gets the light strike (half the force), not silence
    assert_eq!(una_weights(3, 0.0)[..3], [1.0, 1.0, 1.0]);
    assert_eq!(una_weights(3, 1.0)[..3], [0.5, 1.0, 1.0]);
    assert_eq!(una_weights(1, 1.0)[0], 1.0, "one string is never shifted");
}

#[test]
fn una_corda_two_string_note_is_lightly_struck_not_silent() {
    assert_eq!(una_weights(2, 0.0)[..2], [1.0, 1.0]);
    assert_eq!(una_weights(2, 1.0)[..2], [0.5, 1.0], "the bichord's shifted string gets the light strike");
    // no string of a 2-string note is silent at any position
    for i in 0..=20 {
        let w = una_weights(2, i as f32 / 20.0);
        assert!(w[0] > 0.0 && w[1] > 0.0, "u={}: {w:?}", i as f32 / 20.0);
    }
}

#[test]
fn una_corda_weights_stay_in_range_and_move_monotone() {
    for n in 1..=MAX_UNISON {
        let mut last = una_weights(n, 0.0);
        for i in 1..=20 {
            let w = una_weights(n, i as f32 / 20.0);
            for k in 0..n {
                assert!((0.0..=1.0).contains(&w[k]), "n={n} u={i}: {w:?}");
                assert!(w[k] <= last[k] + 1e-6, "a string never gains force as the corda shifts (n={n})");
            }
            last = w;
        }
    }
}
