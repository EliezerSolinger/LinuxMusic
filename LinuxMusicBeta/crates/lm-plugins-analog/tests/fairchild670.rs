//! Fairchild 670: the plugin contract, and what the plugin adds to lm-dsp's 670 (the knobs' mapping, the channels)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::fairchild670::DESCRIPTOR, "fairchild670");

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
    let d = &lm_plugins_analog::fairchild670::DESCRIPTOR;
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
    Value::empty_object().with("params", p).with("reference", Value::bool(true))
}

fn db(x: f32, level: f32) -> f64 {
    20.0 * lm_dsp::math::log10(f64::from(x) / f64::from(lm_dsp::math::powf(10.0, level / 20.0)))
}

/// The defaults are the manual's "normal operation": unity gain below the threshold
#[test]
fn unity_by_default() {
    let g = db(peak(state(&[("thresholdL", 0.0)]), 1, -30.0)[0], -30.0);
    eprintln!("unity: {g:.2} dB");
    assert!(g.abs() < 0.6, "{g}");
}

/// THRESHOLD up: a loud signal held down; down: none
#[test]
fn threshold_limits() {
    let loud = -6.0;
    let off = db(peak(state(&[("thresholdL", 0.0)]), 1, loud)[0], loud);
    let on = db(peak(state(&[("thresholdL", 10.0)]), 1, loud)[0], loud);
    eprintln!("at {loud} dBFS: threshold 0 {off:.1} dB, 10 {on:.1} dB");
    assert!(off - on > 6.0, "{off} {on}");
}

/// A stereo channel: the left loud, the right silent; LAT-VERT spreads the left's limiting to both sum and difference
#[test]
fn stereo_modes() {
    for mode in [0.0, 1.0] {
        let p = peak(state(&[("mode", mode)]), 2, -6.0);
        eprintln!("mode {mode}: left {:.4}, right {:.6}", p[0], p[1]);
        assert_eq!(p.len(), 2);
        assert!(p[0].is_finite() && p[1].is_finite());
        assert!(p[1] < 0.01 * p[0], "{p:?}");
    }
}
