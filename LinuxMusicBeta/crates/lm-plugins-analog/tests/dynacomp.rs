//! MXR Dyna Comp: the plugin contract, and what the plugin adds to lm-dsp's (the controls' mapping, the channels,
//! the footswitch)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::dynacomp::DESCRIPTOR, "dynacomp");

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
    let d = &lm_plugins_analog::dynacomp::DESCRIPTOR;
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
    let g = db(peak(state(&[("engaged", 0.0), ("sensitivity", 1.0)]), 1, -30.0)[0], -30.0);
    assert!(g.abs() < 0.01, "{g}");
}

/// SENSITIVITY raises the level of a quiet signal (the OTA's bias current, Iabc, grows as the pot's resistance falls),
/// and OUTPUT moves the output
#[test]
fn the_knobs_move_the_sound() {
    let quiet = |p: &[(&str, f64)]| peak(state(p), 1, -50.0)[0];
    assert!(quiet(&[("sensitivity", 0.8)]) > 1.5 * quiet(&[("sensitivity", 0.2)]));
    assert!(quiet(&[("output", 0.9)]) > 2.0 * quiet(&[("output", 0.4)]));
}

/// The compression: a signal 40 dB louder comes out much less than 40 dB louder
#[test]
fn it_compresses() {
    let quiet = peak(state(&[]), 1, -46.0)[0];
    let loud = peak(state(&[]), 1, -6.0)[0];
    let rise = 20.0 * lm_dsp::math::log10(f64::from(loud / quiet));
    assert!(rise > 6.0 && rise < 25.0, "{rise}");
}

/// Each channel is its own pedal, with the same controls: a signal on channel 0 alone leaves channel 1 silent
#[test]
fn channels_do_not_mix() {
    let p = peak(state(&[]), 2, -20.0);
    assert!(p[0] > 0.01 && p[1] < 1e-4, "{p:?}");
}

// ---------------------------------------------------------------------------------------------------------------
// LOW LATENCY: 1x instead of 2x

fn d() -> &'static lm_plugin::Descriptor {
    &lm_plugins_analog::dynacomp::DESCRIPTOR
}

/// A sine of 3.3 kHz at about -12 dBFS: the OTA's tanh and the diodes make harmonics at 9.9, 16.5, 23.1 kHz...; the
/// ones above 24 kHz fold back (29.7 -> 18.3 kHz, 36.3 -> 11.7 kHz)
fn probe(f: f32, x: u64, ch: usize, rate: u32) -> f32 {
    let _ = ch;
    0.25 * lm_dsp::math::sinf(2.0 * std::f32::consts::PI * f * x as f32 / rate as f32)
}
fn probe_3300(x: u64, ch: usize, rate: u32) -> f32 {
    probe(3300.0, x, ch, rate)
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
const OLD_MATERIAL: u64 = 0x1bb55a2d4b91abfa;
const OLD_PHRASE: u64 = 0xdb62aad4af24bb15;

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

/// What the mode costs: the sound stays within -24 dB (ESR, the delay aligned) of the full one, the compression curve
/// within 0.6 dB, and the aliasing the 1x makes is measured: the folded harmonics stay 40 dB under the fundamental
#[test]
fn low_latency_deviation() {
    let st = Value::empty_object();
    let off = common::low(&st, false);
    let on = common::low(&st, true);
    for input in [common::material, common::phrase] {
        let a = common::render(d(), &off, input, 96000);
        let b = common::render(d(), &on, input, 96000);
        let (esr, lag) = common::esr(&a, &b, 6);
        eprintln!("dynacomp low latency: ESR {esr:.1} dB, lag {lag}");
        assert!(esr < -24.0 && lag == -4, "{esr} {lag}");
    }
    // the compression curve: the peak of a 1 kHz sine at -46, -26, -6 dBFS
    for level in [-46.0f32, -26.0, -6.0] {
        let (p_off, p_on) = (peak(off.clone(), 1, level)[0], peak(on.clone(), 1, level)[0]);
        let dev = 20.0 * lm_dsp::math::log10(f64::from(p_on / p_off));
        eprintln!("dynacomp low latency: {level} dBFS: curve {dev:+.3} dB");
        assert!(dev.abs() < 0.6, "{level}: {dev}");
    }
    let a = common::render(d(), &off, probe_3300, 96000);
    let b = common::render(d(), &on, probe_3300, 96000);
    let fundamental = common::bin_db(&a[0], 3300.0);
    for hz in [18300.0, 11700.0] {
        let (alias_off, alias_on) = (common::bin_db(&a[0], hz) - fundamental, common::bin_db(&b[0], hz) - fundamental);
        eprintln!("dynacomp low latency: alias at {hz}: off {alias_off:.1} dB, on {alias_on:.1} dB (re the fundamental)");
        assert!(alias_on < -40.0, "{hz}: {alias_on}");
    }
}


/// Changing the mode while playing: no click (the old units fade under the new ones for 15 ms)
#[test]
fn low_latency_switch_without_a_click() {
    use lm_plugin::testing::{Bench, test_resources};
    let registry = Registry::new(&[d()]).unwrap();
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
    let mut worst = 0.0f32;
    let seam: Vec<f32> = before[0][23990..].iter().chain(&after[0][..64]).copied().collect();
    for w in seam.windows(2) {
        worst = worst.max((w[1] - w[0]).abs());
    }
    let normal = before[0][12000..24000].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    eprintln!("dynacomp switch: seam step {worst:.4}, normal step {normal:.4}");
    assert!(worst < 1.5 * normal + 0.01, "{worst} vs {normal}");
    let _ = (registry, test_resources);
}
