//! dbx 266XL: the plugin contract, and what the plugin adds to lm-dsp's (the dial's marks, the gate's OFF, the channels)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::dbx_xl::xl266::DESCRIPTOR, "dbx266xl");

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
    let d = &lm_plugins_analog::dbx_xl::xl266::DESCRIPTOR;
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
    let g = db(peak(state(&[]), 1, -40.0)[0], -40.0);
    eprintln!("unity: {g:.2} dB");
    assert!(g.abs() < 0.3, "{g}");
}

/// RATIO at infinity, the hard knee: the output held at the threshold
#[test]
fn infinity_limits() {
    // -10 dBu threshold; -6 dBFS peak in is +9 dBu
    let out = peak(state(&[("threshold1", -10.0), ("ratio1", 1.0), ("overEasy1", 0.0)]), 1, -6.0)[0];
    let dbu = 20.0 * lm_dsp::math::log10(f64::from(out) * 13.8 / 2f64.sqrt() / 0.7746);
    eprintln!("infinity: {dbu:.1} dBu out");
    assert!((dbu + 10.0).abs() < 1.5, "{dbu}");
}

/// The dial's marks are the ratios they read
#[test]
fn dial_marks() {
    use lm_plugins_analog::dbx_xl::{RATIO_MARKS, travel};
    for (i, (label, k)) in RATIO_MARKS.iter().enumerate() {
        assert!((travel(i as f64 / 4.0) - k).abs() < 1e-12, "{label}");
    }
}

/// The gate's threshold: at its lowest it is OFF; above the signal it shuts it
#[test]
fn gate() {
    let off = db(peak(state(&[]), 1, -60.0)[0], -60.0);
    assert!(off.abs() < 0.3, "{off}");
    let shut = db(peak(state(&[("gateThreshold1", 0.0), ("ratio1", 0.0), ("gateRatio1", 4.0)]), 1, -40.0)[0], -40.0);
    eprintln!("gate shut: {shut:.1} dB");
    assert!(shut < -40.0, "{shut}");
}

/// A stereo channel: both outputs, channel 2 silent stays silent
#[test]
fn stereo() {
    let p = peak(state(&[]), 2, -6.0);
    assert_eq!(p.len(), 2);
    assert!(p[0] > 0.1 && p[1].abs() < 1e-3, "{p:?}");
}
