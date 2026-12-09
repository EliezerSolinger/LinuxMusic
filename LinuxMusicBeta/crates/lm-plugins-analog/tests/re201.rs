//! Roland RE-201: the plugin contract, and what the plugin adds to lm-dsp's (the controls' mapping, the channels)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::re201::DESCRIPTOR, "re201");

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
    let d = &lm_plugins_analog::re201::DESCRIPTOR;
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

/// With ECHO and REVERB down and the volume at its middle, the dry signal passes at unity
#[test]
fn dry_at_unity() {
    let g = db(peak(state(&[("echo", 0.0), ("reverb", 0.0)]), 1, -20.0)[0], -20.0);
    assert!(g.abs() < 0.1, "{g}");
}

/// The echo adds to the dry signal
#[test]
fn echo_adds() {
    let dry = peak(state(&[("echo", 0.0), ("reverb", 0.0)]), 1, -20.0)[0];
    let wet = peak(state(&[("echo", 1.0), ("intensity", 0.5)]), 1, -20.0)[0];
    eprintln!("dry {dry:.4}, with the echo {wet:.4}");
    assert!(wet > dry * 1.1, "{dry} {wet}");
}
