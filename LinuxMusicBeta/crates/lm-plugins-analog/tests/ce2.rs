//! Boss CE-2: the plugin contract, and what the plugin adds to lm-dsp's (the controls' mapping, the channels,
//! the footswitch)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::ce2::DESCRIPTOR, "ce2");

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;

const RATE: u32 = 48000;

/// The tests share the sine's amplitude: one renders at a time
static BENCH: Mutex<()> = Mutex::new(());
static AMPLITUDE: AtomicU32 = AtomicU32::new(0);

/// A 1 kHz sine on channel 0 (channel 1 silent)
fn sine(frame: u64, channel: usize, rate: u32) -> f32 {
    if channel > 0 {
        return 0.0;
    }
    f32::from_bits(AMPLITUDE.load(Ordering::Relaxed))
        * lm_dsp::math::sinf(2.0 * std::f32::consts::PI * 1000.0 * frame as f32 / rate as f32)
}

/// Each channel's output peak over the last quarter of 1.5 s, for a sine of @p level dBFS peak on channel 0
fn peak(state: Value, channels: u16, level: f32) -> Vec<f32> {
    let d = &lm_plugins_analog::ce2::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let _turn = BENCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    AMPLITUDE.store(lm_dsp::math::powf(10.0, level / 20.0).to_bits(), Ordering::Relaxed);
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 1, sine);
    let total = RATE as usize * 3 / 2;
    let out = bench.render(total, 256, &[], false);
    out.iter().map(|ch| ch[3 * total / 4..].iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect()
}

fn state(params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(k, Value::real(*v).unwrap());
    }
    Value::empty_object().with("params", p)
}

fn db(x: f32, level: f32) -> f64 {
    20.0 * lm_dsp::math::log10(f64::from(x) / f64::from(lm_dsp::math::powf(10.0, level / 20.0)))
}

/// The footswitch out: the input as it is
#[test]
fn bypassed() {
    let g = db(peak(state(&[("engaged", 0.0), ("depth", 1.0)]), 1, -30.0)[0], -30.0);
    assert!(g.abs() < 0.01, "{g}");
}

/// The sine's peak in each 50 ms window of the last second and a half of 2 s, for the state's pedal
fn windows(state: Value) -> Vec<f32> {
    let d = &lm_plugins_analog::ce2::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let _turn = BENCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    AMPLITUDE.store(lm_dsp::math::powf(10.0, -30.0f32 / 20.0).to_bits(), Ordering::Relaxed);
    let mut bench = Bench::effect(processor, ProcessSpec { sample_rate: RATE, max_block: 256 }, 1, 1, sine);
    let out = bench.render(2 * RATE as usize, 256, &[], false);
    let step = RATE as usize / 20;
    out[0][RATE as usize / 2..].chunks(step).map(|w| w.iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect()
}

/// The spread of the windows' peaks (dB, highest over lowest)
fn spread(w: &[f32]) -> f64 {
    let hi = w.iter().fold(0.0f32, |m, v| m.max(*v));
    let lo = w.iter().fold(f32::MAX, |m, v| m.min(*v));
    20.0 * lm_dsp::math::log10(f64::from(hi / lo))
}

/// DEPTH moves the BBD's clock, so the wet path's delay sweeps and, against the dry path, the comb sweeps with it (the
/// sine's level goes up and down); with DEPTH at 0 the delay stands and the level with it. RATE sets how fast: a slow
/// LFO leaves a window the same as the next, a fast one does not
#[test]
fn depth_sweeps_the_comb() {
    let still = spread(&windows(state(&[("depth", 0.0), ("rate", 1.0)])));
    let swept = spread(&windows(state(&[("depth", 1.0), ("rate", 1.0)])));
    eprintln!("depth 0: {still:.2} dB, depth 1: {swept:.2} dB");
    assert!(still < 0.3, "{still}");
    assert!(swept > 3.0, "{swept}");
}

/// RATE: the fast LFO changes the level between neighbouring windows more than the slow one
#[test]
fn rate_sets_the_speed() {
    let change = |rate: f64| {
        let w = windows(state(&[("depth", 1.0), ("rate", rate)]));
        w.windows(2).map(|p| (20.0 * lm_dsp::math::log10(f64::from(p[1] / p[0]))).abs()).fold(0.0f64, f64::max)
    };
    let (slow, fast) = (change(0.0), change(1.0));
    eprintln!("largest step between windows: slow {slow:.2} dB, fast {fast:.2} dB");
    assert!(fast > 2.0 * slow, "{slow} {fast}");
}

/// Each channel is its own pedal, with the same controls: a signal on channel 0 alone leaves channel 1 silent
#[test]
fn channels_do_not_mix() {
    let p = peak(state(&[]), 2, -20.0);
    assert!(p[0] > 0.01 && p[1] < 1e-4, "{p:?}");
}
