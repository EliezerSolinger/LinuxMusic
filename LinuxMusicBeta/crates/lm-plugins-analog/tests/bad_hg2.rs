//! Black Box Analog Design HG-2: the plugin contract, and what the plugin adds to lm-dsp's unit (the dials' mapping,
//! the channels, the meter's frame)

lm_plugin::contract_tests!(lm_plugins_analog::bad_hg2::DESCRIPTOR, "bad-hg2");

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
    let d = &lm_plugins_analog::bad_hg2::DESCRIPTOR;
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

/// OUTPUT is the level: the dial at 10 is unity, at 0 it is 24 dB down
#[test]
fn output_sets_the_level() {
    let low = peak(state(&[("output", 0.0)]), 1, 0.05)[0];
    let high = peak(state(&[("output", 10.0)]), 1, 0.05)[0];
    let db = 20.0 * (high / low).log10();
    assert!((db - 24.0).abs() < 1.5, "{db}");
}

/// PENTODE is gain: a higher dial is louder at a small level (the stages are linear there)
#[test]
fn pentode_is_gain() {
    let low = peak(state(&[("pentode", 0.0)]), 1, 0.001)[0];
    let high = peak(state(&[("pentode", 10.0)]), 1, 0.001)[0];
    let db = 20.0 * (high / low).log10();
    assert!((db - 14.0).abs() < 1.0, "{db}");
}

/// The parallel path adds level when engaged at full saturation (the manual's "RMS pushing saturation")
#[test]
fn saturation_adds_level() {
    let dry = peak(state(&[("sat_on", 0.0)]), 1, 0.05)[0];
    let wet = peak(state(&[("sat_on", 1.0), ("saturation", 10.0)]), 1, 0.05)[0];
    assert!(wet > 1.05 * dry, "{dry} {wet}");
}

/// Channels are independent units: a stereo track's channels agree, and more channels are more units
#[test]
fn channels() {
    let p = peak(state(&[]), 2, 0.01);
    assert_eq!(p.len(), 2);
    assert!((p[0] - p[1]).abs() < 1e-6, "{p:?}");
    let p3 = peak(state(&[]), 3, 0.01);
    assert!(p3.iter().all(|v| (v - p[0]).abs() < 1e-3), "{p3:?}");
}

/// TRIM moves one side only: a stereo pair with the left at +0.2 dB is that much louder on the left
#[test]
fn trim_moves_one_side() {
    let p = peak(state(&[("trim_l", 0.2)]), 2, 0.01);
    let db = 20.0 * (p[0] / p[1]).log10();
    assert!((db - 0.2).abs() < 0.03, "{db}");
}

/// The cost, percent of a core, stereo, 48 kHz, a saw in: `cargo test --release -p lm-plugins-analog --test bad_hg2
/// -- --ignored --nocapture` (the machine is often loaded: repeat, best run); the target is under 3 %
#[test]
#[ignore]
fn cost() {
    use lm_plugin::testing::test_input;
    let d = &lm_plugins_analog::bad_hg2::DESCRIPTOR;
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
    eprintln!("COST bad_hg2 {best:.2} %");
}
