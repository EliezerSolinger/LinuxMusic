//! Black Box Analog Design HG-2, plugin version: the contract, and what the plugin adds to the hardware's engine
//! (AIR AMOUNT, INPUT GAIN, DENSITY, MIX, CAL, BYPASS)

lm_plugin::contract_tests!(lm_plugins_analog::bad_hg2_plugin::DESCRIPTOR, "bad-hg2-plugin");

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

const RATE: u32 = 48000;

static AMP: AtomicU32 = AtomicU32::new(0);
static HZ: AtomicU32 = AtomicU32::new(0);
static AMP_LOCK: Mutex<()> = Mutex::new(());

fn sine(frame: u64, _channel: usize, rate: u32) -> f32 {
    f32::from_bits(AMP.load(Ordering::SeqCst)) * lm_dsp::math::sinf(2.0 * std::f32::consts::PI * f32::from_bits(HZ.load(Ordering::SeqCst)) * frame as f32 / rate as f32)
}

/// A 1 kHz sine of peak @p amp on every channel: the output's peak over its last 50 ms, per channel
fn peak(state: Value, channels: u16, amp: f32) -> Vec<f32> {
    peak_at(state, channels, amp, 1000.0)
}

fn peak_at(state: Value, channels: u16, amp: f32, hz: f32) -> Vec<f32> {
    let d = &lm_plugins_analog::bad_hg2_plugin::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let _guard = AMP_LOCK.lock().unwrap();
    AMP.store(amp.to_bits(), Ordering::SeqCst);
    HZ.store(hz.to_bits(), Ordering::SeqCst);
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


fn db(a: f32, b: f32) -> f32 {
    20.0 * (a / b).log10()
}

/// The default state is the hardware's neutral: the same output as the hardware plugin `bad-hg2` at its defaults
#[test]
fn defaults_are_the_hardware_neutral() {
    let d = &lm_plugins_analog::bad_hg2::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let _guard = AMP_LOCK.lock().unwrap();
    AMP.store(0.05f32.to_bits(), Ordering::SeqCst);
    HZ.store(1000.0f32.to_bits(), Ordering::SeqCst);
    let mut bench = Bench::effect(processor, spec, 1, 1, sine);
    let total = 2 * RATE as usize;
    let out = bench.render(total, 256, &[], false);
    let hw = out[0][total - 2400..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    drop(_guard);
    let pl = peak(state_of(&[]), 1, 0.05)[0];
    assert!((db(pl, hw)).abs() < 0.01, "{hw} {pl}");
}

fn state_of(p: &[(&str, f64)]) -> Value {
    state(p)
}

/// AIR AMOUNT scales the lift above 10 kHz: 0 is none, 5 the hardware's +4 dB, 10 twice that; AIR out leaves it flat
#[test]
fn air_amount_scales_the_lift() {
    let off = peak_at(state(&[("air", 0.0)]), 1, 0.001, 16000.0)[0];
    let lift = |amount: f64| db(peak_at(state(&[("air", 1.0), ("air_amount", amount)]), 1, 0.001, 16000.0)[0], off);
    let (l0, l5, l10) = (lift(0.0), lift(5.0), lift(10.0));
    assert!(l0.abs() < 0.05, "{l0}");
    assert!(l5 > 2.5 && l5 < 4.3, "{l5}");
    assert!((l10 / l5 - 2.0).abs() < 0.12, "{l5} {l10}");
    // the 1 kHz is untouched
    let a = peak(state(&[("air", 0.0)]), 1, 0.001)[0];
    let b = peak(state(&[("air", 1.0), ("air_amount", 10.0)]), 1, 0.001)[0];
    assert!(db(b, a).abs() < 0.3, "{}", db(b, a));
    // AIR out: the amount does nothing
    let c = peak_at(state(&[("air", 0.0), ("air_amount", 10.0)]), 1, 0.001, 16000.0)[0];
    assert!(db(c, off).abs() < 1e-3);
}

/// INPUT GAIN feeds the processed path only (small level: the stages are linear): +6 dB in is +6 dB out at MIX 100, and
/// nothing at MIX 0 (the dry signal is not affected)
#[test]
fn input_gain_is_the_wet_path_only() {
    let base = peak(state(&[]), 1, 0.001)[0];
    let up = peak(state(&[("input_gain", 6.0)]), 1, 0.001)[0];
    assert!((db(up, base) - 6.0).abs() < 0.1, "{}", db(up, base));
    let dry0 = peak(state(&[("mix", 0.0)]), 1, 0.01)[0];
    let dry6 = peak(state(&[("mix", 0.0), ("input_gain", 12.0)]), 1, 0.01)[0];
    assert!((dry0 - dry6).abs() < 1e-6 && (dry0 - 0.01).abs() < 2e-5, "{dry0} {dry6}");
}

/// MIX is the wet share: 0 is the input, and half is between (linear sum of the two signals)
#[test]
fn mix_blends_dry_and_wet() {
    let amp = 0.001;
    let wet = peak(state(&[("pentode", 10.0)]), 1, amp)[0];
    let half = peak(state(&[("pentode", 10.0), ("mix", 50.0)]), 1, amp)[0];
    let expect = 0.5 * (wet + amp);
    assert!((half - expect).abs() < 0.03 * expect, "{half} {expect}");
}

/// BYPASS passes the input through (after its crossfade)
#[test]
fn bypass_is_the_input() {
    let y = peak(state(&[("bypass", 1.0), ("pentode", 10.0), ("saturation", 10.0), ("sat_on", 1.0)]), 2, 0.3);
    assert!(y.iter().all(|v| (v - 0.3).abs() < 1e-5), "{y:?}");
}

/// DENSITY drives the tubes harder with the level kept: the same level at a small signal, more distortion at a high one
/// (a hot sine peaks lower than the unit's linear gain would give)
#[test]
fn density_keeps_the_level_and_adds_drive() {
    let small0 = peak(state(&[]), 1, 0.001)[0];
    let small = peak(state(&[("density", 100.0)]), 1, 0.001)[0];
    assert!(db(small, small0).abs() < 0.3, "{}", db(small, small0));
    let hot0 = peak(state(&[]), 1, 0.3)[0];
    let hot = peak(state(&[("density", 100.0)]), 1, 0.3)[0];
    assert!(db(hot, hot0) < -0.5, "{}", db(hot, hot0));
    // the other way is cleaner: more level at the same hot input
    let clean = peak(state(&[("density", -100.0)]), 1, 0.3)[0];
    assert!(clean > hot0, "{clean} {hot0}");
}

/// CAL: DARK lowers the top, BRIGHT raises it, 1 kHz is untouched
#[test]
fn cal_tilts_the_top() {
    let at = |cal: f64, hz: f32| peak_at(state(&[("cal", cal)]), 1, 0.001, hz)[0];
    let (d, n, b) = (at(0.0, 16000.0), at(1.0, 16000.0), at(2.0, 16000.0));
    assert!(d < n && n < b, "{d} {n} {b}");
    assert!((db(b, n) - 1.0).abs() < 0.3 && (db(n, d) - 1.0).abs() < 0.3, "{} {}", db(b, n), db(n, d));
    assert!(db(at(2.0, 1000.0), at(1.0, 1000.0)).abs() < 0.2);
}

/// SAT. FREQ LOW keeps the highs out of the parallel path (as the hardware's): the added level at 8 kHz is smaller than
/// with FLAT
#[test]
fn sat_freq_low_keeps_highs_out() {
    let on = |f: f64| peak_at(state(&[("sat_on", 1.0), ("saturation", 10.0), ("sat_freq", f), ("pentode", 0.0), ("triode", 0.0)]), 1, 0.1, 8000.0)[0];
    assert!(on(0.0) < 0.85 * on(1.0), "{} {}", on(0.0), on(1.0));
}

/// Stereo: both channels agree; a pair of pairs agree with each other
#[test]
fn channels() {
    let p = peak(state(&[("saturation", 5.0), ("sat_on", 1.0), ("density", 50.0), ("input_gain", 3.0)]), 4, 0.1);
    assert!(p.iter().all(|v| (v - p[0]).abs() < 1e-5), "{p:?}");
}

/// The cost, percent of a core, stereo, 48 kHz: `cargo test --release -p lm-plugins-analog --test bad_hg2_plugin --
/// --ignored --nocapture` (repeat, best run); the target is under 3 %
#[test]
#[ignore]
fn cost() {
    use lm_plugin::testing::test_input;
    let d = &lm_plugins_analog::bad_hg2_plugin::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let busy = state(&[("sat_on", 1.0), ("saturation", 6.0), ("air", 1.0), ("density", 30.0), ("mix", 80.0), ("meter", 1.0)]);
    let complete = registry.complete(d.id, &busy).unwrap();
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
    eprintln!("COST bad_hg2_plugin {best:.2} %");
}
