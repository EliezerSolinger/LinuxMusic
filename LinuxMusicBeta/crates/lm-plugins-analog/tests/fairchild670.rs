//! Fairchild 670: the plugin contract, and what the plugin adds to lm-dsp's 670 (the knobs' mapping, the channels)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::fairchild670::DESCRIPTOR, "fairchild670");

mod common;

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
    let d = &lm_plugins_analog::fairchild670::DESCRIPTOR;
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

/// The defaults are the manual's "normal operation": unity gain below the threshold
#[test]
fn unity_by_default() {
    let g = db(peak(state(&[("thresholdL", 0.0)]), 1, -30.0)[0], -30.0);
    eprintln!("unity: {g:.2} dB");
    assert!(g.abs() < 0.6, "{g}");
}

/// THRESHOLD up: a loud signal held down; down: none
#[test]
fn threshold_limits() {
    let loud = -6.0;
    let off = db(peak(state(&[("thresholdL", 0.0)]), 1, loud)[0], loud);
    let on = db(peak(state(&[("thresholdL", 10.0)]), 1, loud)[0], loud);
    eprintln!("at {loud} dBFS: threshold 0 {off:.1} dB, 10 {on:.1} dB");
    assert!(off - on > 6.0, "{off} {on}");
}

/// A stereo channel: the left loud, the right silent; LAT-VERT spreads the left's limiting to both sum and difference
#[test]
fn stereo_modes() {
    for mode in [0.0, 1.0] {
        let p = peak(state(&[("mode", mode)]), 2, -6.0);
        eprintln!("mode {mode}: left {:.4}, right {:.6}", p[0], p[1]);
        assert_eq!(p.len(), 2);
        assert!(p[0].is_finite() && p[1].is_finite());
        assert!(p[1] < 0.01 * p[0], "{p:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// LOW LATENCY: the unit at the host's rate (1x instead of 2x)

fn d() -> &'static lm_plugin::Descriptor {
    &lm_plugins_analog::fairchild670::DESCRIPTOR
}

/// Off is the sound the plugin made before the switch existed (hashes of two renders, kept from then)
#[test]
fn low_latency_off_is_the_old_sound() {
    let st = Value::empty_object();
    let a = common::fnv(&common::render(d(), &common::low(&st, false), common::material, 96000));
    let b = common::fnv(&common::render(d(), &st, common::material, 96000));
    assert_eq!(a, b);
    assert_eq!(a, OLD_MATERIAL, "{a:016x}");
    let p = common::fnv(&common::render(d(), &st, common::phrase, 96000));
    assert_eq!(p, OLD_PHRASE, "{p:016x}");
}
const OLD_MATERIAL: u64 = 0x0e364d9366785706;
const OLD_PHRASE: u64 = 0x879c9a753687bd8c;

/// The latency reported is the real delay: the half-band filters' 5 samples off (two stages), 4 on (one stage), by an impulse's peak within a sample
#[test]
fn low_latency_reports_the_true_latency() {
    let off = common::low(&Value::empty_object(), false);
    let on = common::low(&Value::empty_object(), true);
    assert_eq!(common::latency(d(), &off), 5);
    assert_eq!(common::latency(d(), &on), 4);
    let (po, pn) = (common::impulse_peak(d(), &off), common::impulse_peak(d(), &on));
    assert!((po as i64 - pn as i64 - 1).abs() <= 1, "the modes' impulses are {po} and {pn} frames late");
}

/// What the mode costs: the sound stays within -24.0 dB (ESR, the delay aligned) of the full one, and the level
/// of tones across the band is measured
#[test]
fn low_latency_deviation() {
    let st = Value::empty_object();
    let off = common::low(&st, false);
    let on = common::low(&st, true);
    for input in [common::material, common::phrase] {
        let a = common::render(d(), &off, input, 96000);
        let b = common::render(d(), &on, input, 96000);
        let (esr, lag) = common::esr(&a, &b, 6);
        eprintln!("fairchild670 low latency: ESR {esr:.1} dB, lag {lag}");
        assert!(esr < -24.0 && lag == -1, "{esr} {lag}");
    }
    for hz in [200.0, 1000.0, 4000.0, 8000.0, 12000.0] {
        let a = common::render(d(), &off, tone(hz), 96000);
        let b = common::render(d(), &on, tone(hz), 96000);
        let dev = common::bin_db(&b[0], f64::from(hz)) - common::bin_db(&a[0], f64::from(hz));
        eprintln!("fairchild670 low latency: {hz} Hz: level {dev:+.2} dB");
        assert!(dev.abs() < 1.0, "{hz}: {dev}");
    }
}

fn tone(hz: f32) -> fn(u64, usize, u32) -> f32 {
    static HZ: AtomicU32 = AtomicU32::new(0);
    HZ.store(hz.to_bits(), Ordering::Relaxed);
    fn f(x: u64, _: usize, rate: u32) -> f32 {
        0.25 * lm_dsp::math::sinf(2.0 * std::f32::consts::PI * f32::from_bits(HZ.load(Ordering::Relaxed)) * x as f32 / rate as f32)
    }
    f
}

/// Changing the mode while playing: no click (the old units fade under the new ones for 15 ms)
#[test]
fn low_latency_switch_without_a_click() {
    use lm_plugin::testing::Bench;
    let st = Value::empty_object();
    let mut bench = {
        let (p, spec) = common::build(d(), &common::low(&st, false), 2);
        Bench::effect(p, spec, 2, 0, common::phrase)
    };
    let before = bench.render(24000, 256, &[], false);
    let (p, _) = common::build(d(), &common::low(&st, true), 2);
    let (adopted, _old) = bench.replace(p, true);
    assert_eq!(adopted, lm_render::Adopted::Yes);
    let after = bench.render(24000, 256, &[], false);
    let seam: Vec<f32> = before[0][23990..].iter().chain(&after[0][..64]).copied().collect();
    let worst = seam.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    let normal = before[0][12000..24000].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    eprintln!("fairchild670 switch: seam step {worst:.4}, normal step {normal:.4}");
    assert!(worst < 1.5 * normal + 0.01, "{worst} vs {normal}");
}

/// The compression and the aliasing: the level of a 1 kHz sine through the unit (the gain reduction at work) stays
/// within 0.25 dB at -30, -12 and -3 dBFS, and the harmonics of a 3.3 kHz sine that fold back (18.3 and 11.7 kHz) are
/// measured against the fundamental
#[test]
fn low_latency_compression_and_aliasing() {
    let st = Value::empty_object();
    let (off, on) = (common::low(&st, false), common::low(&st, true));
    for level in [-30.0f32, -12.0, -3.0] {
        let f = tone_at(1000.0, level);
        let (a, b) = (common::render(d(), &off, f, 96000), common::render(d(), &on, f, 96000));
        let dev = common::bin_db(&b[0], 1000.0) - common::bin_db(&a[0], 1000.0);
        eprintln!("fairchild670 low latency: 1 kHz at {level} dBFS: {dev:+.3} dB");
        assert!(dev.abs() < 0.25, "{level}: {dev}");
    }
    let f = tone_at(3300.0, -3.0);
    let (a, b) = (common::render(d(), &off, f, 96000), common::render(d(), &on, f, 96000));
    let fundamental = common::bin_db(&a[0], 3300.0);
    for hz in [18300.0, 11700.0] {
        let (alias_off, alias_on) = (common::bin_db(&a[0], hz) - fundamental, common::bin_db(&b[0], hz) - fundamental);
        eprintln!("fairchild670 low latency: alias at {hz}: off {alias_off:.1} dB, on {alias_on:.1} dB (re the fundamental)");
        assert!(alias_on < -50.0, "{hz}: {alias_on}");
    }
}

fn tone_at(hz: f32, level: f32) -> fn(u64, usize, u32) -> f32 {
    static HZ: AtomicU32 = AtomicU32::new(0);
    static LEVEL: AtomicU32 = AtomicU32::new(0);
    static TURN: Mutex<()> = Mutex::new(());
    let _t = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    HZ.store(hz.to_bits(), Ordering::Relaxed);
    LEVEL.store(lm_dsp::math::powf(10.0, level / 20.0).to_bits(), Ordering::Relaxed);
    fn f(x: u64, _: usize, rate: u32) -> f32 {
        f32::from_bits(LEVEL.load(Ordering::Relaxed))
            * lm_dsp::math::sinf(2.0 * std::f32::consts::PI * f32::from_bits(HZ.load(Ordering::Relaxed)) * x as f32 / rate as f32)
    }
    f
}
