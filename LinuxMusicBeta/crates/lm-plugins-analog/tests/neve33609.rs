//! Neve 33609/J: the plugin contract, and what the plugin adds to lm-dsp's unit (the knobs' mapping, the units, the channels)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::neve33609::DESCRIPTOR, "neve33609");

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// The tests share the sine's settings: one renders at a time
static BENCH: Mutex<()> = Mutex::new(());

const RATE: u32 = 48000;

// The bench takes a function: its sine's amplitude and channels from here (each test sets them before rendering)
static AMPLITUDE: AtomicU32 = AtomicU32::new(0);
static ALL_CHANNELS: AtomicBool = AtomicBool::new(false);

fn sine(frame: u64, channel: usize, rate: u32) -> f32 {
    // (the other channels 30 dB under channel 0 unless all are the same)
    let a = f32::from_bits(AMPLITUDE.load(Ordering::Relaxed));
    let a = if channel == 0 || ALL_CHANNELS.load(Ordering::Relaxed) { a } else { a * 0.031_6 };
    a * lm_dsp::math::sinf(2.0 * std::f32::consts::PI * 1000.0 * frame as f32 / rate as f32)
}

/// The output's peak over its last quarter, on @p channels channels, with @p state, for a 1 kHz sine of @p level
/// dBFS peak on channel 0 (and on the others if @p all)
fn peak(state: Value, channels: u16, level: f32, all: bool) -> Vec<f32> {
    let d = &lm_plugins_analog::neve33609::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let _turn = BENCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    AMPLITUDE.store(lm_dsp::math::powf(10.0, level / 20.0).to_bits(), Ordering::Relaxed);
    ALL_CHANNELS.store(all, Ordering::Relaxed);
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

/// Below the threshold and with the limiter out: unity gain, make-up 0
#[test]
fn unity_below_threshold() {
    let g = db(peak(state(&[("c_threshold", 15.0)]), 1, -40.0, false)[0], -40.0);
    eprintln!("unity gain {g:.2} dB");
    assert!(g.abs() < 0.5, "{g}");
}

/// GAIN makes up the output by its setting (compressor in)
#[test]
fn makeup_gain() {
    let g = db(peak(state(&[("c_threshold", 15.0), ("c_gain", 10.0)]), 1, -40.0, false)[0], -40.0);
    eprintln!("make-up 10 dB: gain {g:.2} dB");
    assert!((g - 10.0).abs() < 0.5, "{g}");
}

/// A loud signal over the threshold is held down by the compressor, more with a higher ratio
#[test]
fn compresses() {
    let loud = -6.0;
    let out = |ratio: f64| db(peak(state(&[("c_threshold", 0.0), ("c_ratio", ratio)]), 1, loud, false)[0], loud);
    let (low, high) = (out(0.0), out(4.0));
    eprintln!("at {loud} dBFS: 1.5:1 {low:.1} dB, 6:1 {high:.1} dB");
    assert!(low < -3.0 && high < low - 3.0, "{low} {high}");
}

/// The limiter holds a loud signal at its level where the compressor alone does not
#[test]
fn limits() {
    let loud = -6.0;
    let off = db(peak(state(&[("c_in", 0.0)]), 1, loud, false)[0], loud);
    let on = db(peak(state(&[("c_in", 0.0), ("l_in", 1.0)]), 1, loud, false)[0], loud);
    eprintln!("at {loud} dBFS: limiter out {off:.1} dB, in {on:.1} dB");
    assert!(off.abs() < 0.5 && on < -3.0, "{off} {on}");
}

/// BY-PASS: the signal as it is
#[test]
fn bypass() {
    let g = db(peak(state(&[("c_threshold", 0.0), ("bypass", 1.0)]), 1, -6.0, false)[0], -6.0);
    assert!(g.abs() < 0.01, "{g}");
}

/// STEREO ties the two channels' control lines: the loud left holds the quiet right down
#[test]
fn stereo_pair_links() {
    let level = -10.0;
    let right = |link: f64| {
        let peaks = peak(state(&[("stereo", link), ("c_threshold", 0.0)]), 2, level, false);
        assert_eq!(peaks.len(), 2);
        peaks[1]
    };
    let (linked, free) = (right(1.0), right(0.0));
    let held = 20.0 * lm_dsp::math::log10(f64::from(free / linked));
    eprintln!("the right held down {held:.1} dB by the link");
    assert!(held > 3.0, "{held}");
}

/// What the unit costs in real time (percent of one core, stereo, 48 kHz, a saw input), compressing and limiting:
/// `cargo test --release -p lm-plugins-analog --test neve33609 cost -- --ignored --nocapture`
#[test]
#[ignore]
fn cost() {
    use lm_plugin::testing::test_input;
    let d = &lm_plugins_analog::neve33609::DESCRIPTOR;
    for (name, params) in [
        ("default", state(&[("c_threshold", 4.0)])),
        ("compress and limit", state(&[("c_threshold", 4.0), ("l_in", 1.0), ("l_threshold", 0.0)])),
    ] {
        let registry = Registry::new(&[d]).unwrap();
        let complete = registry.complete(d.id, &params).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(d.id, &complete, &cx).unwrap();
        let mut bench = Bench::effect(processor, spec, 2, 0, test_input);
        let _ = bench.render(RATE as usize / 4, 256, &[], false);
        let t = std::time::Instant::now();
        let _ = bench.render(RATE as usize * 4, 256, &[], false);
        eprintln!("COST {name}: {:.2} % of a core", 100.0 * t.elapsed().as_secs_f64() / 4.0);
    }
}

/// LOW LATENCY (tables and roots in place of the circuit's exponentials; the latency is 0 in both modes): the settled
/// output level of a compressing, limiting unit stays within 0.1 dB of the exact mode's from -30 to 0 dBFS
#[test]
fn low_latency_deviation_is_measured_and_small() {
    let params = [("c_ratio", 3.0), ("c_threshold", 6.0), ("c_gain", 6.0), ("l_in", 1.0)];
    let low = state(&params).with("lowLatency", Value::text("on"));
    let exact = state(&params);
    let mut worst = 0.0f64;
    for level in [-30.0, -18.0, -10.0, -6.0, 0.0] {
        let a = db(peak(exact.clone(), 1, level, false)[0], level);
        let b = db(peak(low.clone(), 1, level, false)[0], level);
        eprintln!("{level} dBFS: off {a:.3} dB, on {b:.3} dB, difference {:+.3}", b - a);
        worst = worst.max((b - a).abs());
    }
    assert!(worst < 0.1, "{worst}");
    let d = &lm_plugins_analog::neve33609::DESCRIPTOR;
    for st in [exact, low] {
        let registry = Registry::new(&[d]).unwrap();
        let complete = registry.complete(d.id, &st).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
        assert_eq!(registry.build(d.id, &st, &cx).unwrap().latency(), 0);
    }
}
