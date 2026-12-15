//! Manley SLAM!: the plugin contract, and what the plugin adds to lm-dsp's unit (the dials' mapping, the stereo pairs,
//! the live frame)

lm_plugin::contract_tests!(lm_plugins_analog::manley_slam::DESCRIPTOR, "manley-slam");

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
    f32::from_bits(AMP.load(Ordering::SeqCst))
        * lm_dsp::math::sinf(2.0 * std::f32::consts::PI * 1000.0 * frame as f32 / rate as f32)
}

/// A 1 kHz sine of peak @p amp on every channel: the output's peak over its last 50 ms, per channel
fn peak(state: Value, channels: u16, amp: f32) -> Vec<f32> {
    let d = &lm_plugins_analog::manley_slam::DESCRIPTOR;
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

/// The threshold knobs: fully clockwise (10) is out, so a quiet input passes at unity
#[test]
fn out_of_the_limiter_the_signal_passes() {
    let p = peak(state(&[]), 1, 0.01)[0];
    assert!((p - 0.01).abs() < 0.0015, "{p}");
}

/// The OPTO threshold limits: a lower knob (more limiting) gives a quieter output for the same hot input
#[test]
fn the_opto_threshold_limits() {
    let out = peak(state(&[("elop", 10.0)]), 1, 1.0)[0];
    let limited = peak(state(&[("elop", 2.0)]), 1, 1.0)[0];
    assert!(limited < 0.6 * out, "{out} {limited}");
}

/// LIMIT off passes the signal past the limiters: the same hot input comes out louder than limited
#[test]
fn limit_off_is_a_bypass_of_the_limiters() {
    let limited = peak(state(&[("elop", 2.0), ("fet", 2.0)]), 1, 1.0)[0];
    let free = peak(state(&[("elop", 2.0), ("fet", 2.0), ("limit", 0.0)]), 1, 1.0)[0];
    assert!(free > 1.5 * limited, "{limited} {free}");
}

/// Channels: a stereo track's channels agree (linked), and an odd count adds a mono unit that agrees too
#[test]
fn channels() {
    let p = peak(state(&[("elop", 2.0)]), 2, 0.5);
    assert_eq!(p.len(), 2);
    assert!((p[0] - p[1]).abs() < 1e-5, "{p:?}");
    let p3 = peak(state(&[("elop", 2.0)]), 3, 0.5);
    assert_eq!(p3.len(), 3);
    assert!(p3.iter().all(|v| (v - p[0]).abs() < 1e-3), "{p3:?}");
}

/// The cost, percent of a core, stereo, 48 kHz, a saw in: `cargo test --release -p lm-plugins-analog --test manley_slam
/// -- --ignored --nocapture` (the machine is often loaded: repeat, best run); the target is under 3 %
#[test]
#[ignore]
fn cost() {
    use lm_plugin::testing::test_input;
    let d = &lm_plugins_analog::manley_slam::DESCRIPTOR;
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
    eprintln!("COST manley_slam {best:.2} %");
}
