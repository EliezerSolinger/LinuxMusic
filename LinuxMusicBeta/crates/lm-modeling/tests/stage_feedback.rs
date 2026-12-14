//! The amp-to-player feedback path (crates/lm-modeling/src/couple/stage_feedback.rs) on a stand-in string: a damped
//! two-pole resonator at 110 Hz, driven by a pluck and by the path's forces, with the path's output fed back.

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use lm_modeling::SampleRate;
use lm_modeling::couple::stage_feedback::{FeedbackMode, StageFeedback, StageFeedbackParams};
use std::f64::consts::{PI, TAU};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const FS: f32 = 48_000.0;
const F0: f64 = 110.0;
/// Pole radius giving a T60 of about 1 s at 110 Hz.
const R0: f64 = 0.999_856;

/// `y[n] = a1 y[n-1] + a2 y[n-2] + b f[n]`, a resonance at `F0`: `|H(F0)| = peak` at the start, the damping is changed
/// later with `damp` (the gain `b` stays, as a physical damper lowers the resonance).
struct Stand {
    theta: f64,
    a1: f64,
    a2: f64,
    b: f64,
    y1: f64,
    y2: f64,
}

impl Stand {
    fn new(peak: f64) -> Self {
        let theta = TAU * F0 / f64::from(FS);
        let (a1, a2) = Self::coefs(R0, theta);
        let (dr, di) = Self::den(a1, a2, theta);
        Self { theta, a1, a2, b: peak * dr.hypot(di), y1: 0.0, y2: 0.0 }
    }

    fn coefs(r: f64, theta: f64) -> (f64, f64) {
        (2.0 * r * theta.cos(), -r * r)
    }

    /// `D(e^{j theta}) = 1 - a1 e^{-j theta} - a2 e^{-2j theta}`, as (re, im).
    fn den(a1: f64, a2: f64, theta: f64) -> (f64, f64) {
        (1.0 - a1 * theta.cos() - a2 * (2.0 * theta).cos(), a1 * theta.sin() + a2 * (2.0 * theta).sin())
    }

    /// The phase of `H(e^{j theta})` (the stand-in's response to a force at `F0`), radians.
    fn arg_h(&self) -> f64 {
        let (dr, di) = Self::den(self.a1, self.a2, self.theta);
        -di.atan2(dr)
    }

    fn damp(&mut self, r: f64) {
        let (a1, a2) = Self::coefs(r, self.theta);
        self.a1 = a1;
        self.a2 = a2;
    }

    fn step(&mut self, f: f64) -> f64 {
        let y = self.a1 * self.y1 + self.a2 * self.y2 + self.b * f;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

fn params(mode: FeedbackMode, distance_m: f32) -> StageFeedbackParams {
    StageFeedbackParams { mode, distance_m, ..Default::default() }
}

fn rate() -> SampleRate {
    SampleRate::new(FS)
}

fn wrap(x: f64) -> f64 {
    let mut e = x % TAU;
    if e > PI {
        e -= TAU;
    }
    if e < -PI {
        e += TAU;
    }
    e
}

/// The distance (m) at which the feedback loop is in phase with the stand-in at `F0`: the loop phase `arg H + arg P`
/// is zero modulo 2 pi, so the feedback adds to the sound at the fundamental, the case that sustains most.
fn in_phase_distance(stand: &Stand) -> f32 {
    let target = stand.arg_h();
    let mut best = (f64::INFINITY, 0.0f32);
    let mut m = 0.1f32;
    while m <= 3.3 {
        let fb = StageFeedback::new(&params(FeedbackMode::Gentle, m), rate());
        let (pr, pi) = fb.path_response(F0 as f32);
        let err = wrap(target + f64::from(pi).atan2(f64::from(pr))).abs();
        if err < best.0 {
            best = (err, m);
        }
        m += 0.0005;
    }
    println!("in-phase search: best error {:.5} rad at {:.4} m", best.0, best.1);
    best.1
}

/// A pluck (impulse of `pluck`) through the stand-in, with the path's forces fed back, for `seconds`. `drive` is an
/// external sinusoid at `F0` of that amplitude (0 for none) added to the feedback.
fn run(stand: &mut Stand, fb: Option<&mut StageFeedback>, seconds: f64, pluck: f64, drive: f64) -> Vec<f64> {
    let n = (seconds * f64::from(FS)) as usize;
    let mut out = Vec::with_capacity(n);
    let mut feedback = 0.0f64;
    let mut fb = fb;
    for i in 0..n {
        let ext = if i == 0 { pluck } else { 0.0 } + drive * (stand.theta * i as f64).sin();
        let y = stand.step(ext + feedback);
        feedback = match fb.as_deref_mut() {
            Some(path) => f64::from(path.tick(y as f32)[0]),
            None => 0.0,
        };
        out.push(y);
    }
    out
}

/// Time (s) from the peak until the 10 ms envelope falls 60 dB below it.
fn t60_s(y: &[f64]) -> f64 {
    let win = 480;
    let env: Vec<f64> = y.chunks(win).map(|c| c.iter().fold(0.0f64, |m, v| m.max(v.abs()))).collect();
    let (pk_i, pk) = env.iter().enumerate().fold((0, 0.0f64), |a, (i, &v)| if v > a.1 { (i, v) } else { a });
    let w = env[pk_i..].iter().position(|&v| v < pk * 1e-3).unwrap_or(env.len() - pk_i);
    (w * win) as f64 / f64::from(FS)
}

fn peak(y: &[f64]) -> f64 {
    y.iter().fold(0.0f64, |m, v| m.max(v.abs()))
}

#[test]
fn off_is_bit_identical_to_no_feedback() {
    let mut a = Stand::new(1.0);
    let mut b = Stand::new(1.0);
    let mut off = StageFeedback::new(&params(FeedbackMode::Off, 1.5), rate());
    let without = run(&mut a, None, 2.0, 1.0, 0.0);
    let with_off = run(&mut b, Some(&mut off), 2.0, 1.0, 0.0);
    assert!(without.iter().zip(&with_off).all(|(x, y)| x.to_bits() == y.to_bits()));
    assert!(off.tick(0.5).iter().all(|f| f.to_bits() == 0));
}

#[test]
fn gentle_adds_a_little_sustain_and_stays_stable() {
    let distance = in_phase_distance(&Stand::new(1.0));

    // (a) the level at the fundamental, a steady drive: at most 3.2 dB more (the linear bound 1 / (1 - 0.3) is 3.1 dB)
    let drive = 1.0e-3;
    let mut a = Stand::new(1.0);
    let off = run(&mut a, None, 3.0, 0.0, drive);
    let mut b = Stand::new(1.0);
    let mut gentle = StageFeedback::new(&params(FeedbackMode::Gentle, distance), rate());
    let on = run(&mut b, Some(&mut gentle), 3.0, 0.0, drive);
    let tail = |y: &[f64]| peak(&y[y.len() - 24_000..]);
    let gain_db = 20.0 * (tail(&on) / tail(&off)).log10();
    println!("gentle: distance {distance:.4} m, level change {gain_db:.2} dB");
    assert!(gain_db > 0.0 && gain_db <= 3.2, "level change {gain_db} dB");

    // (b) the sustain of a pluck: T60 longer, and no growth at the end
    let mut a = Stand::new(1.0);
    let off = run(&mut a, None, 4.0, 1.0, 0.0);
    let mut b = Stand::new(1.0);
    let mut gentle = StageFeedback::new(&params(FeedbackMode::Gentle, distance), rate());
    let on = run(&mut b, Some(&mut gentle), 4.0, 1.0, 0.0);
    let (t_off, t_on) = (t60_s(&off), t60_s(&on));
    println!("gentle: T60 off {t_off:.3} s, on {t_on:.3} s");
    assert!(t_on > t_off, "T60 {t_on} not longer than {t_off}");
    assert!(t_on / t_off <= 1.5, "T60 ratio {}", t_on / t_off);
    assert!(on.iter().all(|v| v.is_finite()));
    assert!(peak(&on[on.len() - 24_000..]) <= peak(&on[..24_000]));
}

#[test]
fn strong_never_runs_away_and_decays_after_damping() {
    // Two strings: the normal gain (a linear loop of 0.86 at the peak) and a high gain (3x: the linear loop would
    // grow, so only the limiter holds it).
    for gain in [1.0, 3.0] {
        let distance = {
            let s = Stand::new(gain);
            in_phase_distance(&s)
        };
        let mut s = Stand::new(gain);
        let mut fb = StageFeedback::new(&params(FeedbackMode::Strong, distance), rate());
        let ceiling = fb.force_ceiling();
        let y = run(&mut s, Some(&mut fb), 30.0, 1.0, 0.0);
        assert!(y.iter().all(|v| v.is_finite()), "gain {gain}: non-finite");
        let total = peak(&y);
        println!("strong gain {gain}: peak {total:.3}, force ceiling {ceiling}");
        assert!(total < 5.0, "gain {gain}: peak {total} above the fixed ceiling");
        // no growth trend: the last five seconds are not louder than the five before them
        let late = peak(&y[y.len() - 5 * 48_000..]);
        let mid = peak(&y[5 * 48_000..10 * 48_000]);
        assert!(late <= 1.1 * mid, "gain {gain}: late {late} above mid {mid}");

        // damp the string: the feedback no longer finds a loop, and the output goes to silence
        s.damp(0.9);
        let tail = run_continue(&mut s, &mut fb, 3.0);
        let last = peak(&tail[tail.len() - 48_000..]);
        println!("strong gain {gain}: after damping, last second peak {last:e}");
        assert!(last < 1e-6, "gain {gain}: still {last} after damping");
    }
}

/// `run` from the current state of the stand-in and the path (no pluck, no drive).
fn run_continue(stand: &mut Stand, fb: &mut StageFeedback, seconds: f64) -> Vec<f64> {
    let n = (seconds * f64::from(FS)) as usize;
    let mut feedback = 0.0f64;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let y = stand.step(feedback);
        feedback = f64::from(fb.tick(y as f32)[0]);
        out.push(y);
    }
    out
}

#[test]
fn delay_matches_distance_over_speed_of_sound() {
    // Bypass the colouration so the centroid of the echo is the pure delay. A linear-interpolated echo has positive
    // weights on two samples, so its centroid is exactly the delay.
    let mut p = params(FeedbackMode::Gentle, 1.5);
    p.high_pass_hz = 0.0;
    p.low_pass_hz = 0.0;
    for distance in [0.5f32, 1.5, 4.0] {
        p.distance_m = distance;
        let mut fb = StageFeedback::new(&p, rate());
        let expect = f64::from(distance) * f64::from(FS) / 343.0;
        assert!((f64::from(fb.delay_samples()) - expect).abs() < 1e-3);
        let len = expect as usize + 50;
        let (mut num, mut den) = (0.0f64, 0.0f64);
        for n in 0..len {
            let x = if n == 0 { 1.0e-3 } else { 0.0 };
            let f = f64::from(fb.tick(x)[0]);
            num += n as f64 * f;
            den += f;
        }
        let centroid = num / den;
        println!("distance {distance} m: expected {expect:.3} samples, centroid {centroid:.3}");
        assert!((centroid - expect).abs() <= 1.0, "distance {distance}: centroid {centroid} vs {expect}");
    }
}

#[test]
fn tick_and_events_do_not_allocate() {
    let p = params(FeedbackMode::Strong, 1.5);
    let mut fb = StageFeedback::new(&p, rate());
    let mut sink = 0.0f32;
    assert_no_alloc(|| {
        for n in 0..4096 {
            sink += fb.tick(((n as f32) * 0.01).sin())[0];
        }
        fb.set_mode(FeedbackMode::Gentle);
        fb.retune(&params(FeedbackMode::Gentle, 2.0), rate());
        let _ = fb.path_response(110.0);
        for _ in 0..512 {
            sink += fb.tick(0.1)[0];
        }
        fb.set_mode(FeedbackMode::Off);
        sink += fb.tick(0.1)[0];
        fb.reset();
    });
    assert!(sink.is_finite());
}
