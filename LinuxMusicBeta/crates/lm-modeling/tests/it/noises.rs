//! The playing noises as string excitations (docs/baixo-lm-study-excitation-noise.md 4): squeak frequency, the
//! amount-0 identity, energy only at the events, and levels against a fingerstyle pluck.

use lm_modeling::SampleRate;
use lm_modeling::control::{NoiseConfig, NoiseController};
use lm_modeling::excite::noise::{NoiseExciter, NoiseParams};
use lm_modeling::excite::{Pluck, PluckGesture, PluckParams};
use lm_modeling::resonate::{StringParams, TuningGrid, Waveguide};
use lm_modeling::stage::{Exciter, Feedback, Resonator, Stage};

const FS: f32 = 48_000.0;
const HZ: f32 = 82.41;
const Z: f32 = 0.5;

fn string() -> Waveguide {
    let p = StringParams {
        pitch_hz: HZ,
        inharmonicity: 1.2e-4,
        sections: 4,
        excite_pos: 0.09,
        length_m: 0.864,
        min_pitch_hz: 30.0,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    };
    let mut w = Waveguide::new(&p, SampleRate::new(FS));
    w.set_pitch(HZ);
    w
}

fn noise() -> NoiseExciter {
    NoiseExciter::new(&NoiseParams { string_impedance: Z, ..NoiseParams::default() }, SampleRate::new(FS))
}

fn pluck() -> Pluck {
    let mut p = Pluck::new(&PluckParams { string_impedance: Z, ..PluckParams::default() }, SampleRate::new(FS));
    p.trigger(&PluckGesture { velocity: 0.7, position: 0.2, hz: HZ });
    p
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

fn db(a: f32, b: f32) -> f32 {
    20.0 * (a / b).log10()
}

/// Fingerstyle note: the motion the pickup reads.
fn pluck_peak() -> f32 {
    let mut w = string();
    let mut p = pluck();
    let mut v = 0.0;
    let mut out = Vec::new();
    for _ in 0..(FS as usize / 2) {
        let f = p.force(&Feedback { contact_velocity: v, ..Default::default() });
        let o = w.tick(f);
        v = o.contact_velocity;
        out.push(o.motion);
    }
    peak(&out)
}

fn dtft(x: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    let w = core::f64::consts::TAU * hz / f64::from(FS);
    for (i, &v) in x.iter().enumerate() {
        re += f64::from(v) * (w * i as f64).cos();
        im -= f64::from(v) * (w * i as f64).sin();
    }
    (re * re + im * im).sqrt()
}

/// A slide of `fret_per_s` for `secs` from fret 3 up, at pressure `p`, through the controller; the exciter's forces
/// and the string's motion.
fn slide_run(amount: f32, speed_mps: f32, secs: f32, p: f32) -> (Vec<f32>, Vec<f32>) {
    let mut ex = noise();
    let mut c = NoiseController::new(NoiseConfig { amount, ..NoiseConfig::default() });
    let mut w = string();
    let (mut forces, mut motion) = (Vec::new(), Vec::new());
    let block = 48usize;
    let dt = block as f32 / FS;
    // move along the scale: fret position from the distance, d = L (1 - 2^(-f/12))
    let l = 0.864f32;
    let mut d = l * (1.0 - (-3.0f32 / 12.0).exp2());
    c.note_on(&mut ex, 0.5, p, 3);
    for _ in 0..(secs * FS) as usize / block {
        d += speed_mps * dt;
        let fret = -12.0 * (1.0 - d / l).log2();
        c.slide(&mut ex, fret, dt, p);
        for _ in 0..block {
            let f = ex.next_force();
            forces.push(f);
            motion.push(w.tick(f).motion);
        }
    }
    (forces, motion)
}

#[test]
fn squeak_frequency_is_speed_over_winding_pitch() {
    for speed in [0.15f32, 0.3, 0.5] {
        let (forces, _) = slide_run(1.0, speed, 0.4, 1.0);
        let want = f64::from(speed) / 0.25e-3;
        let mut best = (0.0, 0.0);
        let mut f = want * 0.5;
        while f < want * 1.5 {
            let m = dtft(&forces, f);
            if m > best.1 {
                best = (f, m);
            }
            f += want * 0.002;
        }
        assert!((best.0 - want).abs() / want < 0.05, "speed {speed}: line at {} want {want}", best.0);
    }
}

#[test]
fn amount_zero_is_identical_to_no_noises() {
    let run = |with: bool| {
        let mut ex = noise();
        let mut c = NoiseController::new(NoiseConfig { amount: 0.0, ..NoiseConfig::default() });
        let mut w = string();
        let mut p = pluck();
        let mut v = 0.0;
        let mut out = Vec::new();
        for i in 0..24_000 {
            if with && i % 480 == 0 {
                c.note_on(&mut ex, 0.8, 1.0, 5);
                c.slide(&mut ex, 5.0 + (i / 480) as f32 * 0.2, 0.01, 1.0);
                c.palm(&mut ex, 1.0);
                c.note_off(&mut ex, 1.0);
            }
            let n = if with { ex.next_force() } else { 0.0 };
            let f = p.force(&Feedback { contact_velocity: v, ..Default::default() }) + n;
            let o = w.tick(f);
            v = o.contact_velocity;
            out.push(o.motion.to_bits());
        }
        out
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn each_noise_makes_energy_only_at_its_event() {
    let mut ex = noise();
    let mut c = NoiseController::new(NoiseConfig { amount: 1.0, ..NoiseConfig::default() });
    // silent before
    assert!((0..2000).all(|_| ex.next_force() == 0.0));
    let burst = |ex: &mut NoiseExciter, n: usize| -> f32 { (0..n).map(|_| ex.next_force().abs()).fold(0.0, f32::max) };
    c.note_on(&mut ex, 1.0, 1.0, 5);
    assert!(burst(&mut ex, 600) > 0.0, "landing");
    assert!(burst(&mut ex, 4000) == 0.0, "landing ends");
    c.palm(&mut ex, 1.0);
    assert!(burst(&mut ex, 600) > 0.0, "clatter");
    assert!(burst(&mut ex, 4000) == 0.0);
    c.note_off(&mut ex, 1.0);
    assert!(burst(&mut ex, 400) > 0.0, "lift");
    assert!(burst(&mut ex, 4000) == 0.0);
    c.ghost(&mut ex, 0.8);
    assert!(burst(&mut ex, 400) > 0.0, "ghost");
    assert!(burst(&mut ex, 4000) == 0.0);
    // a fret crossing without a wound string: a click and nothing after
    let mut c2 = NoiseController::new(NoiseConfig { amount: 1.0, winding_m: 0.0, ..NoiseConfig::default() });
    c2.note_on(&mut ex, 0.5, 1.0, 3);
    burst(&mut ex, 600);
    c2.slide(&mut ex, 3.6, 0.01, 1.0);
    assert!(burst(&mut ex, 100) == 0.0, "no crossing, no click");
    c2.slide(&mut ex, 4.3, 0.01, 1.0);
    assert!(burst(&mut ex, 100) > 0.0, "click");
    assert!(burst(&mut ex, 4000) == 0.0);
    // the squeak runs only while sliding
    let mut c3 = NoiseController::new(NoiseConfig { amount: 1.0, ..NoiseConfig::default() });
    c3.note_on(&mut ex, 0.5, 1.0, 3);
    burst(&mut ex, 600);
    c3.slide(&mut ex, 3.0 + 0.3, 0.02, 1.0);
    assert!(burst(&mut ex, 2000) > 0.0, "squeak");
    c3.slide(&mut ex, 3.3, 0.02, 1.0);
    burst(&mut ex, 100);
    assert!(burst(&mut ex, 4000) == 0.0, "stopped");
    assert!(ex.is_quiet());
}

#[test]
fn deterministic_given_the_seed_and_bounded() {
    let a = slide_run(1.0, 0.3, 0.2, 1.0).0;
    let b = slide_run(1.0, 0.3, 0.2, 1.0).0;
    assert_eq!(a, b);
    let bound = 1.2 * 4.0; // ref force * a (1 here), a few overlapping pulses
    assert!(peak(&a) < bound && a.iter().all(|v| v.is_finite()));
}

#[test]
fn levels_against_a_fingerstyle_note() {
    let note = pluck_peak();
    // default amount: the squeak of a medium slide, full pressure
    let (_, m) = slide_run(0.35, 0.3, 0.3, 1.0);
    let squeak = peak(&m[12_000..]); // away from the landing
    let s = db(squeak, note);
    eprintln!("squeak default {s:.1} dB");
    assert!((-35.0..=-25.0).contains(&s), "squeak {s} dB");
    let (_, m) = slide_run(1.0, 0.3, 0.3, 1.0);
    let s1 = db(peak(&m[12_000..]), note);
    eprintln!("squeak full {s1:.1} dB");
    assert!(s1 < -15.0, "squeak at amount 1 {s1}");

    let one = |f: &dyn Fn(&mut NoiseController, &mut NoiseExciter)| {
        let mut ex = noise();
        let mut c = NoiseController::new(NoiseConfig { amount: 0.35, ..NoiseConfig::default() });
        let mut w = string();
        c.note_on(&mut ex, 0.0, 0.0, 5);
        f(&mut c, &mut ex);
        let out: Vec<f32> = (0..FS as usize / 4).map(|_| w.tick(ex.next_force()).motion).collect();
        db(peak(&out), note)
    };
    let landing = one(&|c, e| c.note_on(e, 1.0, 1.0, 5));
    let lift = one(&|c, e| c.note_off(e, 1.0));
    let clatter = one(&|c, e| c.palm(e, 1.0));
    let click = one(&|c, e| {
        c.slide(e, 5.2, 0.02, 1.0);
        c.slide(e, 5.9, 0.02, 1.0);
        c.slide(e, 6.1, 0.02, 1.0);
    });
    eprintln!("landing {landing:.1} lift {lift:.1} clatter {clatter:.1} click {click:.1}");
    for (n, v) in [("landing", landing), ("lift", lift), ("clatter", clatter), ("click", click)] {
        assert!(v < -20.0 && v > -60.0, "{n} {v} dB");
    }
    // a ghost note is a played note: a normal level, under the open note's
    let ghost = one(&|c, e| c.ghost(e, 1.0));
    eprintln!("ghost {ghost:.1}");
    assert!(ghost < 0.0 && ghost > -25.0, "ghost {ghost}");
}
