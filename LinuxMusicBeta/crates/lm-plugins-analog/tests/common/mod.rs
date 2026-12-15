//! What the LOW LATENCY tests of the heavy units share: a render of the plugin, the hash of the "off" sound (kept from
//! before the switch existed), the deviation of the switched mode (ESR after aligning the delay), a spectrum probe
#![allow(dead_code, clippy::print_stderr)]

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;

pub const RATE: u32 = 48000;

/// A saw, a sine and a little noise (the plugin cost test's material)
pub use lm_plugin::testing::test_input as material;

/// An instrument's phrase: three partials under a slow swell
pub fn phrase(frame: u64, ch: usize, rate: u32) -> f32 {
    let t = frame as f32 / rate as f32;
    let tau = 2.0 * std::f32::consts::PI;
    let env = 0.5 + 0.5 * lm_dsp::math::sinf(tau * 0.7 * t + ch as f32);
    env * (0.5 * lm_dsp::math::sinf(tau * 196.0 * t)
        + 0.3 * lm_dsp::math::sinf(tau * 1568.0 * t)
        + 0.1 * lm_dsp::math::sinf(tau * 5200.0 * t))
}

pub fn low(state: &Value, on: bool) -> Value {
    state.clone().with("lowLatency", Value::text(if on { "on" } else { "off" }))
}

pub fn build(d: &'static Descriptor, state: &Value, channels: u16) -> (Box<dyn lm_render::Processor>, ProcessSpec) {
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    (registry.build(d.id, state, &cx).unwrap(), spec)
}

pub fn latency(d: &'static Descriptor, state: &Value) -> u32 {
    build(d, state, 2).0.latency()
}

pub fn render(
    d: &'static Descriptor,
    state: &Value,
    input: fn(u64, usize, u32) -> f32,
    frames: usize,
) -> Vec<Vec<f32>> {
    let (p, spec) = build(d, state, 2);
    Bench::effect(p, spec, 2, 0, input).render(frames, 256, &[], false)
}

pub fn fnv(out: &[Vec<f32>]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for ch in out {
        for v in ch {
            h = (h ^ u64::from(v.to_bits())).wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

/// The error-to-signal ratio (dB) of @p b against @p a over the second half, at the lag (samples, within +-@p span)
/// that matches best: the modes' delays differ by the half-band filters'
pub fn esr(a: &[Vec<f32>], b: &[Vec<f32>], span: i64) -> (f64, i64) {
    let mut best = (f64::MAX, 0);
    for lag in -span..=span {
        let (mut e, mut s) = (0.0f64, 0.0f64);
        for (ca, cb) in a.iter().zip(b) {
            for i in ca.len() / 2..ca.len() - span as usize - 1 {
                let x = f64::from(ca[i]);
                let y = f64::from(cb[(i as i64 + lag) as usize]);
                e += (x - y) * (x - y);
                s += x * x;
            }
        }
        let r = e / s.max(1e-30);
        if r < best.0 {
            best = (r, lag);
        }
    }
    (10.0 * best.0.log10(), best.1)
}

/// The level (dB) of the Goertzel bin at @p hz in channel 0, second half
pub fn bin_db(x: &[f32], hz: f64) -> f64 {
    let x = &x[x.len() / 2..];
    let w = 2.0 * std::f64::consts::PI * hz / f64::from(RATE);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        re += f64::from(*v) * (w * i as f64).cos();
        im += f64::from(*v) * (w * i as f64).sin();
    }
    20.0 * ((re * re + im * im).sqrt() * 2.0 / x.len() as f64 + 1e-12).log10()
}

/// An impulse through the plugin: the frame of the output's largest peak
pub fn impulse_peak(d: &'static Descriptor, state: &Value) -> usize {
    fn imp(frame: u64, _: usize, _: u32) -> f32 {
        if frame == 100 { 0.2 } else { 0.0 }
    }
    let out = render(d, state, imp, 2000);
    out[0].iter().enumerate().fold((0, 0.0f32), |m, (i, v)| if v.abs() > m.1 { (i, v.abs()) } else { m }).0 - 100
}

/// The response to a small impulse (channel 0, @p frames long)
pub fn impulse_response(d: &'static Descriptor, state: &Value, frames: usize) -> Vec<f32> {
    fn imp(frame: u64, _: usize, _: u32) -> f32 {
        if frame == 0 { 0.01 } else { 0.0 }
    }
    render(d, state, imp, frames).swap_remove(0)
}

/// The smoothed magnitude spectrum (dB, a power average over a third of an octave) at 48 log-spaced frequencies from
/// 100 Hz to 10 kHz, of a response, over its first @p seconds
pub fn smoothed_spectrum(h: &[f32], seconds: f64) -> Vec<f64> {
    let n = ((seconds * f64::from(RATE)) as usize).min(h.len());
    (0..48)
        .map(|k| {
            let centre = 100.0 * (100.0f64).powf(k as f64 / 47.0);
            let mut power = 0.0;
            let taps = 9;
            for j in 0..taps {
                let f = centre * 2.0f64.powf((j as f64 / (taps - 1) as f64 - 0.5) / 3.0);
                let w = 2.0 * std::f64::consts::PI * f / f64::from(RATE);
                let (mut re, mut im) = (0.0, 0.0);
                for (i, v) in h[..n].iter().enumerate() {
                    re += f64::from(*v) * (w * i as f64).cos();
                    im += f64::from(*v) * (w * i as f64).sin();
                }
                power += re * re + im * im;
            }
            10.0 * (power / taps as f64 + 1e-30).log10()
        })
        .collect()
}

/// The energy decay curve (dB re the total, Schroeder's backward integral) every @p step seconds up to @p seconds
pub fn decay_curve(h: &[f32], seconds: f64, step: f64) -> Vec<f64> {
    let total: f64 = h.iter().map(|v| f64::from(*v).powi(2)).sum();
    let mut tail = total;
    let mut out = Vec::new();
    let every = (step * f64::from(RATE)) as usize;
    for (i, v) in h.iter().enumerate() {
        if i % every == 0 && (i as f64) / f64::from(RATE) <= seconds {
            out.push(10.0 * (tail / total + 1e-30).log10());
        }
        tail -= f64::from(*v).powi(2);
    }
    out
}

/// The largest and the mean absolute difference of two curves
pub fn curve_distance(a: &[f64], b: &[f64]) -> (f64, f64) {
    let d: Vec<f64> = a.iter().zip(b).map(|(x, y)| (x - y).abs()).collect();
    (d.iter().fold(0.0, |m: f64, v| m.max(*v)), d.iter().sum::<f64>() / d.len() as f64)
}

/// The time (s) a response's energy decay curve takes to go from -10 dB to -40 dB, as a decay time over 60 dB (T30 x 2)
pub fn decay_time(h: &[f32]) -> f64 {
    let curve = decay_curve(h, h.len() as f64 / f64::from(RATE), 0.01);
    let at = |db: f64| curve.iter().position(|c| *c <= db).unwrap_or(curve.len()) as f64 * 0.01;
    2.0 * (at(-40.0) - at(-10.0))
}
