//! Fender 6G15: the plugin contract, and what the plugin adds to lm-dsp's (the controls' mapping, the channels)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::fender6g15::DESCRIPTOR, "fender6g15");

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
    let d = &lm_plugins_analog::fender6g15::DESCRIPTOR;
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

/// MIXER at its dry end passes the guitar through V1B's follower (about unity)
#[test]
fn dry_end() {
    let g = db(peak(state(&[("mixer", 0.0)]), 1, -30.0)[0], -30.0);
    eprintln!("MIXER 0: {g:.2} dB");
    assert!(g.abs() < 1.5, "{g}");
}

/// At its wet end the springs come up loud (the 6G15's drip)
#[test]
fn wet_end() {
    let dry = peak(state(&[("mixer", 0.0)]), 1, -30.0)[0];
    let wet = peak(state(&[("mixer", 1.0), ("dwell", 0.7)]), 1, -30.0)[0];
    eprintln!("dry {dry:.4}, wet {wet:.4}");
    assert!(wet > dry, "{dry} {wet}");
}

// ---------------------------------------------------------------------------------------------------------------
// LOW LATENCY: the light spring tank (half the dispersion stages) and the driver at 2x instead of 4x

fn d() -> &'static lm_plugin::Descriptor {
    &lm_plugins_analog::fender6g15::DESCRIPTOR
}

/// The state the tests use: the defaults
fn base() -> Value {
    Value::empty_object()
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
const OLD_MATERIAL: u64 = 0xd0d187e9552b1fef;
const OLD_PHRASE: u64 = 0x16cda7783b6fb053;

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
    let off = common::impulse_response(d(), &common::low(&base(), false), 96000);
    let on = common::impulse_response(d(), &common::low(&base(), true), 96000);
    let (max, mean) = common::curve_distance(&common::smoothed_spectrum(&off, 2.0), &common::smoothed_spectrum(&on, 2.0));
    let (t_off, t_on) = (common::decay_time(&off), common::decay_time(&on));
    eprintln!("fender6g15 low latency: spectrum {mean:.2} dB mean, {max:.2} dB max; decay {t_off:.2} s -> {t_on:.2} s");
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
    eprintln!("fender6g15 switch: seam step {worst:.4}, normal step {normal:.4}");
    assert!(worst < 1.5 * normal + 0.01, "{worst} vs {normal}");
}

/// The driver's saturation at 2x instead of 4x: the coil's peak current for loud sines stays within 0.3 dB
#[test]
fn low_latency_driver_current() {
    use lm_dsp::analog::fender6g15::F6g15;
    let peak = |low: bool, hz: f32, amplitude: f32| {
        let mut unit = F6g15::with_low_latency(48000.0, low);
        for i in 0..24000 {
            let mut x = amplitude * lm_dsp::math::sinf(2.0 * std::f32::consts::PI * hz * i as f32 / 48000.0);
            unit.process(&mut x);
        }
        unit.take_drive()
    };
    for (hz, amplitude) in [(200.0, 0.5), (1000.0, 0.5), (1000.0, 2.0), (5000.0, 2.0), (9000.0, 2.0)] {
        let dev = 20.0 * lm_dsp::math::log10(peak(true, hz, amplitude) / peak(false, hz, amplitude));
        eprintln!("fender6g15 low latency: coil current at {hz} Hz, {amplitude}: {dev:+.3} dB");
        assert!(dev.abs() < 0.3, "{hz} {amplitude}: {dev}");
    }
}
