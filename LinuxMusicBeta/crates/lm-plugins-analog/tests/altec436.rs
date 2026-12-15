//! Altec 436C: the plugin contract, and what the plugin adds to lm-dsp's unit (the dials' mapping, the channels)

lm_plugin::contract_tests!(lm_plugins_analog::altec436::DESCRIPTOR, "altec436");

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

const RATE: u32 = 48000;

static AMP: AtomicU32 = AtomicU32::new(0);
static AMP_LOCK: Mutex<()> = Mutex::new(());

fn sine(frame: u64, _channel: usize, rate: u32) -> f32 {
    f32::from_bits(AMP.load(Ordering::SeqCst)) * lm_dsp::math::sinf(2.0 * std::f32::consts::PI * 1000.0 * frame as f32 / rate as f32)
}

/// A 1 kHz sine of peak @p amp on every channel: the output's peak over its last 50 ms, per channel
fn peak(state: Value, channels: u16, amp: f32) -> Vec<f32> {
    let d = &lm_plugins_analog::altec436::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let _guard = AMP_LOCK.lock().unwrap();
    AMP.store(amp.to_bits(), Ordering::SeqCst);
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 1, sine);
    let total = 2 * RATE as usize;
    let out = bench.render(total, 256, &[], false);
    out.iter().map(|ch| ch[total - 2400..].iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect()
}

fn state(params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(k, Value::real(*v).unwrap());
    }
    Value::empty_object().with("params", p)
}

/// INPUT GAIN turns the level: quieter at a lower dial
#[test]
fn input_gain_sets_the_level() {
    let low = peak(state(&[("gain", 3.0)]), 1, 0.01)[0];
    let high = peak(state(&[("gain", 9.0)]), 1, 0.01)[0];
    assert!(high > 8.0 * low, "{low} {high}");
}

/// The threshold's dial raises the level the unit compresses from: at a hot input the high threshold leaves more out
#[test]
fn threshold_raises_the_output() {
    let low = peak(state(&[("gain", 10.0), ("threshold", 0.0)]), 1, 0.125)[0];
    let high = peak(state(&[("gain", 10.0), ("threshold", 10.0)]), 1, 0.125)[0];
    assert!(high > 1.3 * low, "{low} {high}");
}

/// Channels are independent units: a stereo track's channels agree, and more channels are more units
#[test]
fn channels() {
    let p = peak(state(&[]), 2, 0.125);
    assert_eq!(p.len(), 2);
    assert!((p[0] - p[1]).abs() < 1e-6, "{p:?}");
    let p3 = peak(state(&[]), 3, 0.125);
    assert!(p3.iter().all(|v| (v - p[0]).abs() < 1e-3), "{p3:?}");
}

/// The cost, percent of a core, stereo, 48 kHz, a saw in: `cargo test --release -p lm-plugins-analog --test altec436
/// -- --ignored --nocapture` (the machine is often loaded: repeat, best run); the target is under 3 %
#[test]
#[ignore]
fn cost() {
    use lm_plugin::testing::test_input;
    let d = &lm_plugins_analog::altec436::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &Value::empty_object()).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &complete, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, test_input);
    let _ = bench.render(RATE as usize / 4, 256, &[], false);
    let mut best = f64::MAX;
    for _ in 0..5 {
        let t = std::time::Instant::now();
        let _ = bench.render(RATE as usize * 2, 256, &[], false);
        best = best.min(100.0 * t.elapsed().as_secs_f64() / 2.0);
    }
    eprintln!("COST altec436 {best:.2} %");
}
