//! Piano dampers: release decay per register, highs damped first, the undamped top ringing on, the landing thump,
//! and passivity.

use crate::common;

use lm_modeling::control::damper::{Damper, DamperParams, has_damper, release_s};
use lm_modeling::control::key_hz;
use lm_modeling::resonate::{StringParams, T60Curve, Waveguide};
use lm_modeling::{Resonator, SampleRate, Stage};

const FS: f32 = 48_000.0;

fn rate() -> SampleRate {
    SampleRate::new(FS)
}

/// A waveguide of key `key` with a long natural decay (4 s at 100 Hz, 4 s at 4 kHz), so the damper is what stops it.
fn string(key: u8) -> Waveguide {
    let p = StringParams {
        pitch_hz: key_hz(key),
        t60: T60Curve::two_point(100.0, 4.0, 4000.0, 4.0),
        glide_s: 0.0,
        ..StringParams::default()
    };
    Waveguide::new(&p, rate())
}

/// Pluck the string (one sample of force), then ring it for `secs` seconds; returns the bridge force.
fn pluck_and_ring(w: &mut Waveguide, secs: f32) -> Vec<f32> {
    let n = (secs * FS) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        out.push(w.tick(if i == 0 { 1.0 } else { 0.0 }).bridge_force);
    }
    out
}

/// RMS level (linear) over `[t, t + 0.02 s)`.
fn level(x: &[f32], t: f32) -> f64 {
    let a = (t * FS) as usize;
    let b = (a + (0.02 * FS) as usize).min(x.len());
    let e: f64 = x[a..b].iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / (b - a).max(1) as f64;
    e.sqrt()
}

/// Seconds after `t0` until the level has fallen `db` below its level at `t0` (the decay time of the release).
fn fall_time(x: &[f32], t0: f32, db: f64) -> f32 {
    let reference = level(x, t0 - 0.05);
    let target = reference * 10f64.powf(-db / 20.0);
    let mut t = t0;
    while t < x.len() as f32 / FS - 0.03 {
        if level(x, t) < target {
            return t - t0;
        }
        t += 0.002;
    }
    f32::INFINITY
}

/// Release a damped string at `t0`: the felt's target goes to 1 and the contact follows the pressure every 64 samples.
fn release_damped(key: u8, secs: f32, t0: f32) -> Vec<f32> {
    let p = DamperParams::default();
    let mut w = string(key);
    let mut d = Damper::new(key, &p, rate(), key_hz(key));
    d.set_target(0.0);
    d.advance(1);
    w.set_fret_contact(&d.contact());
    let mut out = Vec::new();
    let n = (secs * FS) as usize;
    let release_at = (t0 * FS) as usize;
    for i in 0..n {
        if i == release_at {
            d.set_target(1.0);
        }
        if i % 64 == 0 {
            let c = d.advance(64);
            w.set_fret_contact(&c);
        }
        out.push(w.tick(if i == 0 { 1.0 } else { 0.0 }).bridge_force);
    }
    out
}

#[test]
fn release_times_slow_toward_the_bass() {
    let p = DamperParams::default();
    // the release is the documented 50 to 300 ms range, bass slowest
    assert!((release_s(21, &p) - 0.30).abs() < 1e-6);
    assert!((release_s(89, &p) - 0.05).abs() < 1e-6);
    let mut times = Vec::new();
    for &key in &[40u8, 60, 84] {
        let x = release_damped(key, 3.0, 0.5);
        // the decay after the felt lands: the time to fall 20 dB
        let t = fall_time(&x, 0.5, 20.0);
        eprintln!(
            "key {key} ({:.1} Hz): -20 dB after release in {:.3} s (release target {:.3} s)",
            key_hz(key),
            t,
            release_s(key, &p)
        );
        times.push(t);
    }
    assert!(times.iter().all(|t| t.is_finite() && *t < 1.0), "all registers damp: {times:?}");
    assert!(times[0] > times[2], "the bass damps slower than the treble: {times:?}");
    assert!(times[2] < 0.1, "treble release is quick: {:.3} s", times[2]);
    // What the time to -20 dB must be. The release time is the T60 of the fundamental under the full felt, and the felt
    // comes on with a time constant of a third of it, `p(t) = 1 - exp(-3 t / r)`; the level falls `60 / r` dB per
    // second under full pressure, so `-20 dB` is reached when `t - (r / 3)(1 - exp(-3 t / r)) = r / 3`, which is
    // `t = 0.613 r` (about `r / 3` of ramp-free decay plus 0.28 r of ramp). The felt's low-pass takes the highs out
    // sooner than the fundamental, so the measured level (the whole bridge force) may fall a little earlier.
    for (&key, &t) in [40u8, 60, 84].iter().zip(&times) {
        let want = 0.613 * release_s(key, &p);
        assert!(
            (t / want - 1.0).abs() < 0.20,
            "key {key}: -20 dB after {t:.3} s, the release time of {:.3} s gives {want:.3} s",
            release_s(key, &p)
        );
    }
}

#[test]
fn the_top_notes_have_no_damper_and_ring_on() {
    assert!(has_damper(89) && !has_damper(90) && !has_damper(108));
    // a top note with no felt: the natural decay of 4 s at 4 kHz (about 1.3 s to fall 20 dB)
    let mut w = string(96);
    let free = pluck_and_ring(&mut w, 3.0);
    // 10 dB: the natural decay of the top note is slow enough that 20 dB is not reached in the window
    let ring = fall_time(&free, 0.5, 10.0);
    let damped = fall_time(&release_damped(60, 3.0, 0.5), 0.5, 10.0);
    eprintln!("top key 96 rings: -10 dB in {ring:.3} s; damped key 60: {damped:.3} s");
    // a T60 of 4 s falls 10 dB in 4 / 6 = 0.67 s: the bound is that less a margin. (It was 1 s while the loop design
    // of a high string at 48 kHz decayed too slowly, a T60 above 6 s; see `design_loop_kind`.)
    assert!(ring > 0.5, "the top note rings on: {ring:.3} s");
    assert!(
        (ring / (4.0 / 6.0) - 1.0).abs() < 0.12,
        "-10 dB of a T60 of 4 s takes 0.667 s, within 12 % (measured -9 %): {ring:.3} s"
    );
    assert!(ring > 5.0 * damped, "and much longer than a damped note: {ring:.3} vs {damped:.3} s");
}

#[test]
fn the_t60_of_the_string_itself_is_the_preset_s() {
    // The loose bound above (`ring > 0.5`) would pass a string decaying six times too fast. The preset is a T60 of 4 s
    // at every frequency of the string below 4 kHz: the level of the bridge force falls 60 dB in 4 s, measured from
    // 0.3 s on (after the pluck's transient, to the whole-signal RMS) for undamped keys 40, 60, 84 and 96. Measured with
    // the fitted loop (fundamental within 3 % of the preset at every key): 3.60 s (-10 %), 3.93 s (-1.7 %), 3.95 s
    // (-1.2 %), 3.90 s (-2.4 %). Key 40's 10 % is the physics of the design, not slack: above 4 kHz the asked T60 falls
    // (`waveguide::extended_t60`, the visco-elastic law), and a low string's pluck has a rich top that decays sooner and
    // so takes the broadband level down a little faster than the preset's 4 s; the high keys have no such content. The
    // bound is 12 %: the worst measured plus the 2 % this broadband estimate varies with the pluck's phase.
    for key in [40u8, 60, 84, 96] {
        let mut w = string(key);
        let free = pluck_and_ring(&mut w, 7.0);
        let t = fall_time(&free, 0.3, 60.0);
        eprintln!("key {key}: -60 dB in {t:.3} s (preset 4 s)");
        assert!(
            t.is_finite() && (t / 4.0 - 1.0).abs() < 0.12,
            "key {key}: T60 {t:.3} s against the preset's 4 s (tolerance 12 %)"
        );
    }
}

#[test]
fn the_felt_damps_the_highs_first() {
    // the partial at 4 f0 falls away faster than the fundamental after the felt lands
    let key = 60u8;
    let f0 = key_hz(key);
    let x = release_damped(key, 1.6, 0.3);
    let fund = common::track(&x, f64::from(FS), f64::from(f0), 64);
    let high = common::track(&x, f64::from(FS), f64::from(4.0 * f0), 64);
    let at = |env: &[f64], t: f32| env[(t * FS) as usize];
    let drop = |env: &[f64]| 20.0 * (at(env, 0.36) / at(env, 0.6).max(1e-30)).log10();
    let fund_db = drop(&fund.env);
    let high_db = drop(&high.env);
    eprintln!("drop 0.36 -> 0.6 s: fundamental {fund_db:.1} dB, 4th partial {high_db:.1} dB");
    assert!(high_db > fund_db + 3.0, "the highs fall first: {high_db:.1} vs {fund_db:.1} dB");
}

#[test]
fn a_damped_string_never_gains_energy() {
    let key = 50u8;
    let p = DamperParams::default();
    let mut w = string(key);
    let mut d = Damper::new(key, &p, rate(), key_hz(key));
    d.set_target(0.0);
    d.advance(1);
    w.set_fret_contact(&d.contact());
    for i in 0..(0.01 * FS) as usize {
        w.tick(if i == 0 { 1.0 } else { 0.0 });
    }
    d.set_target(1.0);
    let mut last = w.rail_energy();
    let mut worst = 0.0f64;
    for _ in 0..40 {
        for i in 0..(FS as usize / 100) {
            if i % 64 == 0 {
                let c = d.advance(64);
                w.set_fret_contact(&c);
            }
            w.tick(0.0);
        }
        let e = w.rail_energy();
        worst = worst.max((e - last) / last.max(1e-30));
        last = e;
    }
    assert!(worst < 0.005, "energy rose by {worst:.4} with the felt on");
}

#[test]
fn the_landing_makes_a_soft_thump_and_lifting_does_not() {
    let p = DamperParams::default();
    let mut d = Damper::new(60, &p, rate(), key_hz(60));
    d.set_target(0.0);
    assert!(!d.set_target(0.0));
    assert!(d.set_target(1.0), "the felt lands: a thump");
    let peak = (0..(0.01 * FS) as usize).map(|_| d.thump_sample().abs()).fold(0.0f32, f32::max);
    assert!(peak > 0.0 && peak < 3.0 * p.thump_force, "soft: peak {peak} vs force {}", p.thump_force);
    // silent after about twenty thump times
    for _ in 0..(0.4 * FS) as usize {
        d.thump_sample();
    }
    assert!(!d.thump_active(), "the thump is over in 0.4 s");
    assert!(!d.set_target(0.0), "lifting is quiet");
    assert_eq!(d.thump_sample(), 0.0);
}
