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
