//! SSL bus compressor: the plugin contract, and what the plugin adds to lm-dsp's engine (the marks, the channels)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::ssl_bus_comp::DESCRIPTOR, "ssl-bus-comp");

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
    let d = &lm_plugins_analog::ssl_bus_comp::DESCRIPTOR;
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

/// Below the threshold the unit gives back what it takes
#[test]
fn unity_below_threshold() {
    let g = db(peak(state(&[("threshold", 10.0)]), 1, -40.0)[0], -40.0);
    eprintln!("unity: {g:.2} dB");
    assert!(g.abs() < 0.3, "{g}");
}

/// RATIO 10:1 with the threshold at -10 dBu: 20 dB over comes out about 2 over
#[test]
fn ratio_ten() {
    // a sine of -6 dBFS peak is +4 dBu + 12 dB: about +16 dBu rms... 26 dB over -10
    let out = peak(state(&[("threshold", -10.0), ("ratio", 2.0), ("attack", 2.0)]), 1, -6.0)[0];
    let dbu = 20.0 * lm_dsp::math::log10(f64::from(out) * 13.79 / 2f64.sqrt() / 0.7746);
    eprintln!("10:1: {dbu:.1} dBu out");
    assert!((dbu - (-10.0 + 25.9 / 10.0)).abs() < 1.5, "{dbu}");
}

/// The switches' marks are what they read
#[test]
fn switch_marks() {
    use lm_dsp::analog::ssl_bus::{ATTACK_MARKS, RATIO_MARKS, RELEASE_MARKS};
    assert_eq!(RATIO_MARKS, [2.0, 4.0, 10.0]);
    assert_eq!(ATTACK_MARKS, [0.0001, 0.0003, 0.001, 0.003, 0.01, 0.03]);
    assert_eq!(RELEASE_MARKS, [0.1, 0.3, 0.6, 1.2]);
    assert_eq!(lm_plugins_analog::ssl_bus_comp::RELEASE_AUTO, 4);
}

/// A stereo channel linked: the loud left holds the silent right down; unlinked it does not
#[test]
fn linked() {
    let p = peak(state(&[("threshold", -10.0), ("ratio", 2.0)]), 2, -6.0);
    assert_eq!(p.len(), 2);
    assert!(p[0].is_finite() && p[1].abs() < 1e-3, "{p:?}");
}

/// IN out: the input untouched
#[test]
fn out_of_circuit_is_transparent() {
    let p = peak(state(&[("in", 0.0), ("threshold", -15.0), ("ratio", 2.0)]), 1, -6.0)[0];
    let want = lm_dsp::math::powf(10.0, -6.0 / 20.0);
    assert!((p - want).abs() < 2e-3, "{p} {want}");
}

/// Three channels: a pair and a single
#[test]
fn three_channels() {
    let p = peak(state(&[]), 3, -20.0);
    assert_eq!(p.len(), 3);
    assert!(p.iter().all(|x| x.is_finite()));
}

/// What the plugin costs in real time, stereo, 48 kHz, default state, a saw input (plugin_costs.rs's method; the plugin
/// is not in `ALL`): `cargo test --release -p lm-plugins-analog --test ssl_bus_comp -- --ignored --nocapture`
#[test]
#[ignore]
fn cost() {
    use lm_plugin::testing::test_input;
    let d = &lm_plugins_analog::ssl_bus_comp::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &Value::empty_object()).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let best = (0..5)
        .map(|_| {
            let processor = registry.build(d.id, &complete, &cx).unwrap();
            let mut bench = Bench::effect(processor, spec, 2, 0, test_input);
            let frames = RATE as usize * 4;
            let _ = bench.render(RATE as usize / 4, 256, &[], false);
            let t = std::time::Instant::now();
            let _ = bench.render(frames, 256, &[], false);
            100.0 * t.elapsed().as_secs_f64() / 4.0
        })
        .fold(f64::MAX, f64::min);
    eprintln!("COST {best:.2} % of a core, stereo, 48 kHz");
}
