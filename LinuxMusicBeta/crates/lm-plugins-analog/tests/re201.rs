//! Roland RE-201: the plugin contract, and what the plugin adds to lm-dsp's (the controls' mapping, the channels)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::re201::DESCRIPTOR, "re201");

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
    let d = &lm_plugins_analog::re201::DESCRIPTOR;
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

/// With ECHO and REVERB down and the volume at its middle, the dry signal passes at unity
#[test]
fn dry_at_unity() {
    let g = db(peak(state(&[("echo", 0.0), ("reverb", 0.0)]), 1, -20.0)[0], -20.0);
    assert!(g.abs() < 0.1, "{g}");
}

/// The echo adds to the dry signal
#[test]
fn echo_adds() {
    let dry = peak(state(&[("echo", 0.0), ("reverb", 0.0)]), 1, -20.0)[0];
    let wet = peak(state(&[("echo", 1.0), ("intensity", 0.5)]), 1, -20.0)[0];
    eprintln!("dry {dry:.4}, with the echo {wet:.4}");
    assert!(wet > dry * 1.1, "{dry} {wet}");
}

// ---------------------------------------------------------------------------------------------------------------
// LOW LATENCY: the light spring tank (half the dispersion stages)

fn d() -> &'static lm_plugin::Descriptor {
    &lm_plugins_analog::re201::DESCRIPTOR
}

/// The state the tests use: the reverb on (mode 11: all heads and the reverb)
fn base() -> Value {
    Value::empty_object().with("params", Value::empty_object().with("mode", Value::real(10.0).unwrap()))
}

/// Off is the sound the plugin made before the switch existed (hashes of two renders, kept from then)
#[test]
fn low_latency_off_is_the_old_sound() {
    let st = base();
    let a = common::fnv(&common::render(d(), &common::low(&st, false), common::material, 96000));
    let b = common::fnv(&common::render(d(), &st, common::material, 96000));
    assert_eq!(a, b);
    assert_eq!(a, OLD_MATERIAL, "{a:016x}");
    let p = common::fnv(&common::render(d(), &st, common::phrase, 96000));
    assert_eq!(p, OLD_PHRASE, "{p:016x}");
}
const OLD_MATERIAL: u64 = 0x62c491e49510f67c;
const OLD_PHRASE: u64 = 0x0276093526216002;

/// The latency is 0 in both modes: the dry signal goes straight and the reverb is a tail, not a delay of the signal
#[test]
fn low_latency_reports_no_latency() {
    assert_eq!(common::latency(d(), &common::low(&base(), false)), 0);
    assert_eq!(common::latency(d(), &common::low(&base(), true)), 0);
}

/// What the mode costs, measured on the response to an impulse: the smoothed spectrum (a third of an octave, 100 Hz to
/// 10 kHz) stays within 2.5 dB on average of the full tank's, and the decay time within 20 %
#[test]
fn low_latency_deviation() {
    // (the reverb alone: the echo down, the reverb up)
    let tank = Value::empty_object().with(
        "params",
        Value::empty_object()
            .with("mode", Value::real(10.0).unwrap())
            .with("echo", Value::real(0.0).unwrap())
            .with("reverb", Value::real(1.0).unwrap()),
    );
    let off = common::impulse_response(d(), &common::low(&tank, false), 96000);
    let on = common::impulse_response(d(), &common::low(&tank, true), 96000);
    let (max, mean) = common::curve_distance(&common::smoothed_spectrum(&off, 2.0), &common::smoothed_spectrum(&on, 2.0));
    let (t_off, t_on) = (common::decay_time(&off), common::decay_time(&on));
    eprintln!("re201 low latency: spectrum {mean:.2} dB mean, {max:.2} dB max; decay {t_off:.2} s -> {t_on:.2} s");
    assert!(mean < 2.5, "{mean}");
    assert!((t_on / t_off - 1.0).abs() < 0.2, "{t_off} {t_on}");
}

/// Changing the mode while playing: no click (the old units fade under the new ones for 15 ms)
#[test]
fn low_latency_switch_without_a_click() {
    use lm_plugin::testing::Bench;
    let st = base();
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
    eprintln!("re201 switch: seam step {worst:.4}, normal step {normal:.4}");
    assert!(worst < 1.5 * normal + 0.01, "{worst} vs {normal}");
}
