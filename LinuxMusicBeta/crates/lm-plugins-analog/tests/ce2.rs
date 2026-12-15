//! Boss CE-2: the plugin contract, and what the plugin adds to lm-dsp's (the controls' mapping, the channels,
//! the footswitch)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::ce2::DESCRIPTOR, "ce2");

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
    let d = &lm_plugins_analog::ce2::DESCRIPTOR;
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
    Value::empty_object().with("params", p)
}

fn db(x: f32, level: f32) -> f64 {
    20.0 * lm_dsp::math::log10(f64::from(x) / f64::from(lm_dsp::math::powf(10.0, level / 20.0)))
}

/// The footswitch out: the input as it is
#[test]
fn bypassed() {
    let g = db(peak(state(&[("engaged", 0.0), ("depth", 1.0)]), 1, -30.0)[0], -30.0);
    assert!(g.abs() < 0.01, "{g}");
}

/// The sine's peak in each 50 ms window of the last second and a half of 2 s, for the state's pedal
fn windows(state: Value) -> Vec<f32> {
    let d = &lm_plugins_analog::ce2::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let _turn = BENCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    AMPLITUDE.store(lm_dsp::math::powf(10.0, -30.0f32 / 20.0).to_bits(), Ordering::Relaxed);
    let mut bench = Bench::effect(processor, ProcessSpec { sample_rate: RATE, max_block: 256 }, 1, 1, sine);
    let out = bench.render(2 * RATE as usize, 256, &[], false);
    let step = RATE as usize / 20;
    out[0][RATE as usize / 2..].chunks(step).map(|w| w.iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect()
}

/// The spread of the windows' peaks (dB, highest over lowest)
fn spread(w: &[f32]) -> f64 {
    let hi = w.iter().fold(0.0f32, |m, v| m.max(*v));
    let lo = w.iter().fold(f32::MAX, |m, v| m.min(*v));
    20.0 * lm_dsp::math::log10(f64::from(hi / lo))
}

/// DEPTH moves the BBD's clock, so the wet path's delay sweeps and, against the dry path, the comb sweeps with it (the
/// sine's level goes up and down); with DEPTH at 0 the delay stands and the level with it. RATE sets how fast: a slow
/// LFO leaves a window the same as the next, a fast one does not
#[test]
fn depth_sweeps_the_comb() {
    let still = spread(&windows(state(&[("depth", 0.0), ("rate", 1.0)])));
    let swept = spread(&windows(state(&[("depth", 1.0), ("rate", 1.0)])));
    eprintln!("depth 0: {still:.2} dB, depth 1: {swept:.2} dB");
    assert!(still < 0.3, "{still}");
    assert!(swept > 3.0, "{swept}");
}

/// RATE: the fast LFO changes the level between neighbouring windows more than the slow one
#[test]
fn rate_sets_the_speed() {
    let change = |rate: f64| {
        let w = windows(state(&[("depth", 1.0), ("rate", rate)]));
        w.windows(2).map(|p| (20.0 * lm_dsp::math::log10(f64::from(p[1] / p[0]))).abs()).fold(0.0f64, f64::max)
    };
    let (slow, fast) = (change(0.0), change(1.0));
    eprintln!("largest step between windows: slow {slow:.2} dB, fast {fast:.2} dB");
    assert!(fast > 2.0 * slow, "{slow} {fast}");
}

/// Each channel is its own pedal, with the same controls: a signal on channel 0 alone leaves channel 1 silent
#[test]
fn channels_do_not_mix() {
    let p = peak(state(&[]), 2, -20.0);
    assert!(p[0] > 0.01 && p[1] < 1e-4, "{p:?}");
}

// ---------------------------------------------------------------------------------------------------------------
// LOW LATENCY: the unit at the host's rate (1x instead of 2x)

fn d() -> &'static lm_plugin::Descriptor {
    &lm_plugins_analog::ce2::DESCRIPTOR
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
const OLD_MATERIAL: u64 = 0xd61ccf888dba504f;
const OLD_PHRASE: u64 = 0xca06a228af0a080d;

/// The latency reported is the real delay: the half-band filters' 4 samples off, none on (an impulse's peak)
#[test]
fn low_latency_reports_the_true_latency() {
    let off = common::low(&Value::empty_object(), false);
    let on = common::low(&Value::empty_object(), true);
    assert_eq!(common::latency(d(), &off), 4);
    assert_eq!(common::latency(d(), &on), 0);
    let (po, pn) = (common::impulse_peak(d(), &off), common::impulse_peak(d(), &on));
    assert!((po as i64 - pn as i64 - 4).abs() <= 1, "the modes' impulses are {po} and {pn} frames late");
}

/// What the mode costs: the sound stays within -22.0 dB (ESR, the delay aligned) of the full one, and the level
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
        eprintln!("ce2 low latency: ESR {esr:.1} dB, lag {lag}");
        assert!(esr < -22.0 && lag == -4, "{esr} {lag}");
    }
    for hz in [200.0, 1000.0, 4000.0, 8000.0, 12000.0] {
        let a = common::render(d(), &off, tone(hz), 96000);
        let b = common::render(d(), &on, tone(hz), 96000);
        let dev = common::bin_db(&b[0], f64::from(hz)) - common::bin_db(&a[0], f64::from(hz));
        eprintln!("ce2 low latency: {hz} Hz: level {dev:+.2} dB");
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
    eprintln!("ce2 switch: seam step {worst:.4}, normal step {normal:.4}");
    assert!(worst < 1.5 * normal + 0.01, "{worst} vs {normal}");
}
