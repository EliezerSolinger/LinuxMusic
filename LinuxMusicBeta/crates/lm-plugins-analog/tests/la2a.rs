//! LA-2A: the plugin contract, and what the plugin adds to lm-dsp's LA-2A (the pad, the units, the channels)

lm_plugin::contract_tests!(lm_plugins_analog::la2a::DESCRIPTOR, "la2a");

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;

const RATE: u32 = 48000;

/// A 1 kHz sine at -18 dBFS peak (+4 dBu) on every channel
fn sine(frame: u64, _channel: usize, rate: u32) -> f32 {
    0.125_9 * lm_dsp::math::sinf(2.0 * std::f32::consts::PI * 1000.0 * frame as f32 / rate as f32)
}

/// The output's peak over its last quarter, on @p channels channels, with @p state
fn peak(state: Value, channels: u16) -> Vec<f32> {
    let d = &lm_plugins_analog::la2a::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 1, sine);
    let total = RATE as usize;
    let out = bench.render(total, 256, &[], false);
    out.iter().map(|ch| ch[3 * total / 4..].iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect()
}

fn state(params: &[(&str, f64)], reference: bool) -> Value {
    let mut p = Value::empty_object();
    for (k, v) in params {
        p = p.with(k, Value::real(*v).unwrap());
    }
    Value::empty_object().with("params", p).with("reference", Value::bool(reference))
}

/// The jumper plug's pad: at GAIN 50 the reference unit gives back what it takes, on one channel or on a pair
#[test]
fn half_gain_is_unity() {
    for channels in [1u16, 2] {
        let peaks = peak(state(&[("gain", 50.0)], true), channels);
        for p in &peaks {
            let db = 20.0 * lm_dsp::math::log10(f64::from(*p / 0.125_9));
            assert!(db.abs() < 0.3, "{channels} channels: {db} dB");
        }
        assert_eq!(peaks.len(), usize::from(channels));
    }
}

/// Peak reduction brings a loud signal down; two instances (two units) differ slightly
#[test]
fn it_levels_and_units_differ() {
    let loud = peak(state(&[("gain", 50.0), ("peakReduction", 70.0)], true), 1)[0];
    assert!(loud < 0.125_9 * 0.7, "{loud}");
    let unit = |n: i64| peak(state(&[("gain", 50.0)], false).with("unit", Value::int(n)), 1)[0];
    let (a, b) = (unit(11), unit(12));
    assert!((a - b).abs() > 1e-4 && (a / b - 1.0).abs() < 0.2, "{a} {b}");
}
