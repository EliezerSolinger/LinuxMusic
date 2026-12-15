//! Boss BD-2 Blues Driver: the plugin contract, and what the plugin adds to lm-dsp's (the controls' mapping, the channels,
//! the footswitch)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::bd2::DESCRIPTOR, "bd2");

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
    let d = &lm_plugins_analog::bd2::DESCRIPTOR;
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
    let g = db(peak(state(&[("engaged", 0.0), ("gain", 1.0)]), 1, -30.0)[0], -30.0);
    assert!(g.abs() < 0.01, "{g}");
}

/// GAIN raises the level of a quiet signal (more gain before the clipper), and LEVEL moves the output
#[test]
fn the_knobs_move_the_sound() {
    let quiet = |p: &[(&str, f64)]| peak(state(p), 1, -40.0)[0];
    assert!(quiet(&[("gain", 0.8)]) > 1.5 * quiet(&[("gain", 0.2)]));
    assert!(quiet(&[("level", 0.9)]) > 2.0 * quiet(&[("level", 0.4)]));
}

/// Each channel is its own pedal, with the same controls: a signal on channel 0 alone leaves channel 1 silent
#[test]
fn channels_do_not_mix() {
    let p = peak(state(&[]), 2, -20.0);
    assert!(p[0] > 0.01 && p[1] < 1e-4, "{p:?}");
}

fn d() -> &'static lm_plugin::Descriptor {
    &lm_plugins_analog::bd2::DESCRIPTOR
}

/// An instrument's phrase at about 0.14 V peak (a guitar's pickup) and at 0.4 V (a hot one)
fn guitar_quiet(frame: u64, ch: usize, rate: u32) -> f32 {
    0.15 * common::phrase(frame, ch, rate)
}
fn guitar_hot(frame: u64, ch: usize, rate: u32) -> f32 {
    0.45 * common::phrase(frame, ch, rate)
}

/// Off is the sound the plugin made before the switch existed (hashes of renders, kept from then)
#[test]
fn low_latency_off_is_the_old_sound() {
    let st = Value::empty_object();
    let off = common::low(&st, false);
    let hashes = [
        common::fnv(&common::render(d(), &off, common::material, 96000)),
        common::fnv(&common::render(d(), &off, common::phrase, 96000)),
        common::fnv(&common::render(d(), &off, guitar_quiet, 96000)),
        common::fnv(&common::render(d(), &off, guitar_hot, 96000)),
    ];
    let plain = [
        common::fnv(&common::render(d(), &st, common::material, 96000)),
        common::fnv(&common::render(d(), &st, common::phrase, 96000)),
        common::fnv(&common::render(d(), &st, guitar_quiet, 96000)),
        common::fnv(&common::render(d(), &st, guitar_hot, 96000)),
    ];
    assert_eq!(hashes, plain);
    assert_eq!(hashes, OLD, "{hashes:016x?}");
}
const OLD: [u64; 4] = [0xfb50d79bbb755df0, 0x9ed4f1810952bf22, 0x8304161a078c6537, 0x8f70ebbf9c0a2344];

/// The latency reported is the real delay in both modes: the half-band filters' 4 samples (an impulse's peak)
#[test]
fn low_latency_reports_the_true_latency() {
    let off = common::low(&Value::empty_object(), false);
    let on = common::low(&Value::empty_object(), true);
    assert_eq!(common::latency(d(), &off), 4);
    assert_eq!(common::latency(d(), &on), 4);
    for st in [&off, &on] {
        let p = common::impulse_peak(d(), st);
        assert!((p as i64 - 4).abs() <= 1, "the impulse comes out {p} frames late");
    }
}

/// What the mode costs: the fitted model's ESR against the circuit's at a guitar's levels and at the worst case (GAIN
/// at the top, a hot signal), and its level at 150 Hz in saturation
#[test]
fn low_latency_deviation() {
    let gain = |g: f64| state(&[("gain", g)]);
    for (label, st, input, limit) in [
        ("default, quiet", Value::empty_object(), guitar_quiet as fn(u64, usize, u32) -> f32, -25.0),
        ("default, hot", Value::empty_object(), guitar_hot, -20.0),
        ("gain 0, hot", gain(0.0), guitar_hot, -27.0),
        ("gain 1, quiet", gain(1.0), guitar_quiet, -15.0),
        ("gain 1, hot", gain(1.0), guitar_hot, -13.0),
    ] {
        let a = common::render(d(), &common::low(&st, false), input, 96000);
        let b = common::render(d(), &common::low(&st, true), input, 96000);
        let (esr, lag) = common::esr(&a, &b, 6);
        eprintln!("bd2 low latency: {label}: ESR {esr:.1} dB, lag {lag}");
        assert!(esr < limit && lag == 0, "{label}: {esr} {lag}");
    }
    // the level of a 1 kHz sine at -40, -26, -12 dBFS (the circuit's own is the exact model's)
    let (off, on) = (common::low(&Value::empty_object(), false), common::low(&Value::empty_object(), true));
    for level in [-40.0f32, -26.0, -12.0] {
        let (p_off, p_on) = (peak(off.clone(), 1, level)[0], peak(on.clone(), 1, level)[0]);
        let dev = 20.0 * lm_dsp::math::log10(f64::from(p_on / p_off));
        eprintln!("bd2 low latency: {level} dBFS at 1 kHz: level {dev:+.3} dB");
        assert!(dev.abs() < 0.7, "{level}: {dev}");
    }
}

/// Changing the mode while playing: no click (the old units fade under the new ones for 15 ms)
#[test]
fn low_latency_switch_without_a_click() {
    let st = Value::empty_object();
    let mut bench = {
        let (p, spec) = common::build(d(), &common::low(&st, false), 2);
        Bench::effect(p, spec, 2, 0, guitar_hot)
    };
    let before = bench.render(24000, 256, &[], false);
    let (p, _) = common::build(d(), &common::low(&st, true), 2);
    let (adopted, _old) = bench.replace(p, true);
    assert_eq!(adopted, lm_render::Adopted::Yes);
    let after = bench.render(24000, 256, &[], false);
    let seam: Vec<f32> = before[0][23990..].iter().chain(&after[0][..64]).copied().collect();
    let worst = seam.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    let normal = before[0][12000..24000].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    eprintln!("bd2 switch: seam step {worst:.4}, normal step {normal:.4}");
    assert!(worst < 1.5 * normal + 0.01, "{worst} vs {normal}");
}
