//! Gates Sta-Level: the plugin contract, and what the plugin adds to lm-dsp's unit (the controls, the units, the channels)

lm_plugin::contract_tests!(lm_plugins_analog::gates_sta_level::DESCRIPTOR, "gates-sta-level");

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

/// A 1 kHz sine of peak @p amp on every channel
fn peak(state: Value, channels: u16, amp: f32) -> Vec<f32> {
    let d = &lm_plugins_analog::gates_sta_level::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let _guard = AMP_LOCK.lock().unwrap();
    AMP.store(amp.to_bits(), Ordering::SeqCst);
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 1, sine);
    let total = 4 * RATE as usize;
    let out = bench.render(total, 256, &[], false);
    out.iter().map(|ch| ch[total - 2400..].iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect()
}

fn state(params: &[(&str, f64)], reference: bool) -> Value {
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(k, Value::real(*v).unwrap());
    }
    Value::empty_object().with("params", p).with("reference", Value::bool(reference))
}

/// The leveler levels: 20 dB more input gives much less than 20 dB more output; with the 6AL5 pulled it is linear
#[test]
fn it_levels() {
    let at = |amp: f32, leveling: f64| peak(state(&[("input", 70.0), ("leveling", leveling)], true), 1, amp)[0];
    let (lo, hi) = (at(0.0125, 1.0), at(0.125, 1.0));
    let ratio = 20.0 * lm_dsp::math::log10(f64::from(hi / lo)) / 20.0;
    assert!(ratio < 0.6, "level change {ratio}");
    let (lo, hi) = (at(0.0005, 0.0), at(0.005, 0.0));
    assert!((hi / lo - 10.0).abs() < 0.5, "linear: {}", hi / lo);
}

/// Both channels are independent amplifiers of the same settings; two units differ slightly
#[test]
fn channels_and_units() {
    let p = peak(state(&[("input", 60.0)], true), 2, 0.05);
    assert_eq!(p.len(), 2);
    assert!((p[0] / p[1] - 1.0).abs() < 0.01, "{p:?}");
    let unit = |n: i64| peak(state(&[("input", 60.0)], false).with("unit", Value::int(n)), 1, 0.0005)[0];
    let (a, b) = (unit(11), unit(12));
    assert!((a - b).abs() > 1e-5 && (a / b - 1.0).abs() < 0.2, "{a} {b}");
}
