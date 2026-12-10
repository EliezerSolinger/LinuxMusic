//! What an effect's sound is measured with (docs/rack-sound.md): the plugin run by the contract's bench on a test
//! signal, and the figures a unit's maker would print: level, harmonics, noise, frequency response.

#![allow(dead_code)]

use std::cell::Cell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

pub const RATE: u32 = 48_000;
/// The peak of a sine at 0 VU (-18 dBFS): the desk's calibration
pub const NOMINAL: f32 = 0.125_892_54;

/// The test signal: a sine of `hz` and `peak` (0 Hz: silence), the same on both sides
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Signal {
    pub hz: f32,
    pub peak: f32,
}

impl Signal {
    pub const SILENCE: Signal = Signal { hz: 0.0, peak: 0.0 };

    /// A sine at 0 VU
    pub fn nominal(hz: f32) -> Signal {
        Signal { hz, peak: NOMINAL }
    }

    /// A sine `db` above (or below) 0 VU
    pub fn at(hz: f32, db: f32) -> Signal {
        Signal { hz, peak: NOMINAL * 10f32.powf(db / 20.0) }
    }
}

thread_local! {
    static SIGNAL: Cell<Signal> = const { Cell::new(Signal::SILENCE) };
}

fn input(frame: u64, _ch: usize, rate: u32) -> f32 {
    let s = SIGNAL.with(Cell::get);
    if s.hz <= 0.0 {
        return 0.0;
    }
    s.peak * (frame as f64 * f64::from(s.hz) * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

/// The effect's output (one vector per channel) for `frames` of `signal`, on a channel of `channels` channels, with
/// `params` over its defaults
pub fn render(d: &'static Descriptor, channels: u16, params: &[(&str, f64)], signal: Signal, frames: usize) -> Vec<Vec<f32>> {
    render_with(d, channels, params, signal, frames, &[])
}

/// A parameter of `d` taking `value` at frame `at`, for [`render_with`]
pub fn change(d: &'static Descriptor, key: &str, value: f32, at: u64) -> Timed {
    let index = d.schema().params.iter().position(|p| p.key == key).unwrap_or_else(|| panic!("{}: no parameter {key}", d.id));
    Timed::new(at, EventKind::Param { index: index as u32, value })
}

/// [`render`] with parameters changing while it plays ([`change`]), in the order of their frames
pub fn render_with(
    d: &'static Descriptor,
    channels: u16,
    params: &[(&str, f64)],
    signal: Signal,
    frames: usize,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    SIGNAL.with(|s| s.set(signal));
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    // (a unit with no parameters, only fields, takes no `params` object)
    let state = if params.is_empty() { Value::empty_object() } else { Value::empty_object().with(PARAMS_KEY, p) };
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap_or_else(|e| panic!("{}: {e}", d.id));
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input);
    bench.render(frames, 256, events, false)
}

/// The peak of the component at `hz` in `x` from frame `from` on (by correlation: exact for a steady tone)
pub fn tone(x: &[f32], hz: f32, from: usize) -> f32 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    let n = x.len() - from;
    for (i, v) in x[from..].iter().enumerate() {
        let p = f64::from(hz) * std::f64::consts::TAU * (i + from) as f64 / f64::from(RATE);
        s += f64::from(*v) * p.sin();
        c += f64::from(*v) * p.cos();
    }
    (2.0 * (s * s + c * c).sqrt() / n as f64) as f32
}

pub fn rms(x: &[f32], from: usize) -> f32 {
    (x[from..].iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / (x.len() - from) as f64).sqrt() as f32
}

/// A ratio in decibels
pub fn db(ratio: f32) -> f32 {
    20.0 * ratio.max(1e-12).log10()
}

/// The second and the third harmonic of a tone of `hz`, each relative to the fundamental (0.01 is 1 %)
pub fn harmonics(x: &[f32], hz: f32, from: usize) -> (f32, f32) {
    let f = tone(x, hz, from).max(1e-12);
    (tone(x, 2.0 * hz, from) / f, tone(x, 3.0 * hz, from) / f)
}

/// What is in `x` besides the tone of `hz`: the RMS of the rest (noise and distortion), in dBFS. The tone is fitted
/// and taken away sample by sample, so a residue far under it is still measured
pub fn residue_dbfs(x: &[f32], hz: f32, from: usize) -> f32 {
    let n = (x.len() - from) as f64;
    let phase = |i: usize| f64::from(hz) * std::f64::consts::TAU * i as f64 / f64::from(RATE);
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate().skip(from) {
        s += f64::from(*v) * phase(i).sin();
        c += f64::from(*v) * phase(i).cos();
    }
    let (a, b) = (2.0 * s / n, 2.0 * c / n);
    let rest: f64 = x
        .iter()
        .enumerate()
        .skip(from)
        .map(|(i, v)| (f64::from(*v) - a * phase(i).sin() - b * phase(i).cos()).powi(2))
        .sum();
    db((rest / n).sqrt() as f32)
}

/// The effect's gain in decibels at `hz`, measured with a sine at 0 VU on the left side after a second of settling
pub fn gain_db(d: &'static Descriptor, params: &[(&str, f64)], hz: f32) -> f32 {
    let out = render(d, 2, params, Signal::nominal(hz), 96_000);
    db(tone(&out[0], hz, 48_000) / NOMINAL)
}

/// The effect's own noise: its output's RMS in dBFS with silence at its input (the left side, the second second)
pub fn noise_dbfs(d: &'static Descriptor, params: &[(&str, f64)]) -> f32 {
    let out = render(d, 2, params, Signal::SILENCE, 96_000);
    db(rms(&out[0], 48_000))
}

/// Every sample is a number, and none is absurd
pub fn sane(out: &[Vec<f32>]) -> bool {
    out.iter().all(|ch| ch.iter().all(|v| v.is_finite() && v.abs() < 64.0))
}
