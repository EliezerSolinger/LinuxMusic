//! Black Box Analog Design HG-2 MS: the plugin contract, and what the plugin adds to lm-dsp's unit (the dials' mapping,
//! the stereo-only channels, the meters' frame)

lm_plugin::contract_tests!(lm_plugins_analog::bad_hg2ms::DESCRIPTOR, "bad-hg2ms");

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

const RATE: u32 = 48000;

static AMP: AtomicU32 = AtomicU32::new(0);
static AMP_LOCK: Mutex<()> = Mutex::new(());

fn sine(frame: u64, _channel: usize, rate: u32) -> f32 {
    f32::from_bits(AMP.load(Ordering::SeqCst)) * lm_dsp::math::sinf(2.0 * std::f32::consts::PI * 1000.0 * frame as f32 / rate as f32)
}

/// A 1 kHz sine of peak @p amp on every channel: the output's peak over its last 50 ms, per channel
fn peak(state: Value, channels: u16, amp: f32) -> Vec<f32> {
    let d = &lm_plugins_analog::bad_hg2ms::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let _guard = AMP_LOCK.lock().unwrap();
    AMP.store(amp.to_bits(), Ordering::SeqCst);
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

/// The Mid's PENTODE is gain on the mono signal; the Side's is not heard on it
#[test]
fn m_pentode_is_the_mid_gain_and_s_pentode_is_silent_on_mono() {
    let low = peak(state(&[("m_pentode", 0.0)]), 2, 0.001)[0];
    let high = peak(state(&[("m_pentode", 10.0)]), 2, 0.001)[0];
    assert!((db(high, low) - 14.0).abs() < 1.0);
    let s_low = peak(state(&[("s_pentode", 0.0)]), 2, 0.001)[0];
    let s_high = peak(state(&[("s_pentode", 10.0)]), 2, 0.001)[0];
    assert!((s_high - s_low).abs() < 1e-6);
}

/// M/S off: Left and Right are the channels (the "s" ones process the right channel)
#[test]
fn with_ms_off_the_channels_are_left_and_right() {
    let p = peak(state(&[("ms", 0.0), ("s_output", 0.0)]), 2, 0.01);
    assert!(db(p[0], p[1]) > 10.0, "{p:?}");
}

/// OUT is the level, -12 to +12 dB
#[test]
fn out_is_the_level() {
    let lo = peak(state(&[("out", -12.0)]), 2, 0.01)[0];
    let hi = peak(state(&[("out", 12.0)]), 2, 0.01)[0];
    assert!((db(hi, lo) - 24.0).abs() < 0.2);
}

/// MIX at 0 is the dry input
#[test]
fn mix_zero_is_dry() {
    let p = peak(state(&[("mix", 0.0), ("m_pentode", 10.0)]), 2, 0.01);
    assert!((p[0] - 0.01).abs() < 1e-4, "{p:?}");
}

/// WIDTH 0 % makes a side-only signal vanish: here a mono one is untouched
#[test]
fn width_leaves_the_mono_centre_alone() {
    let a = peak(state(&[("width", 400.0)]), 2, 0.01);
    let b = peak(state(&[("width", 0.0)]), 2, 0.01);
    assert!((a[0] - b[0]).abs() < 1e-5);
}

/// SOLO hears only the parallel path: with the saturation out it is silent
#[test]
fn solo_is_only_the_saturation() {
    let silent = peak(state(&[("m_solo", 1.0), ("s_solo", 1.0)]), 2, 0.01)[0];
    assert!(silent < 1e-6);
    let heard = peak(state(&[("m_solo", 1.0), ("m_in", 1.0), ("m_sat", 10.0)]), 2, 0.01)[0];
    assert!(heard > 1e-3);
}

/// BYPASS on the Mid passes the mono signal through
#[test]
fn bypass_passes_it() {
    let p = peak(state(&[("m_bypass", 1.0), ("m_pentode", 10.0)]), 2, 0.01);
    assert!((p[0] - 0.01).abs() < 1e-4);
}

/// DENSITY keeps the small signal's level
#[test]
fn density_keeps_loudness() {
    let a = peak(state(&[("density", 100.0)]), 2, 0.0005)[0];
    let b = peak(state(&[]), 2, 0.0005)[0];
    assert!(db(a, b).abs() < 1.0);
}

/// The channels: stereo only: a mono track passes through, and more channels leave the others alone
#[test]
fn stereo_only() {
    let mono = peak(state(&[("m_pentode", 10.0)]), 1, 0.01)[0];
    assert!((mono - 0.01).abs() < 1e-6, "{mono}");
    let p3 = peak(state(&[("m_pentode", 10.0)]), 3, 0.01);
    assert!((p3[2] - 0.01).abs() < 1e-6);
    assert!(p3[0] > 0.02);
}

/// TMT: channel 1 is flat; channel 7 differs (a different, fixed character)
#[test]
fn tmt_channels_differ() {
    let a = peak(state(&[("tmt", 1.0)]), 2, 0.01)[0];
    let b = peak(state(&[("tmt", 7.0)]), 2, 0.01)[0];
    let c = peak(state(&[("tmt", 7.0)]), 2, 0.01)[0];
    assert!(a != b);
    assert_eq!(b, c);
    assert!(db(a, b).abs() < 1.5);
}

/// The cost, percent of a core, stereo, 48 kHz, a saw in: `cargo test --release -p lm-plugins-analog --test bad_hg2ms
/// -- --ignored --nocapture`; the target is under 3 %
#[test]
#[ignore]
fn cost() {
    use lm_plugin::testing::test_input;
    let d = &lm_plugins_analog::bad_hg2ms::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let busy = state(&[("m_in", 1.0), ("m_sat", 8.0), ("m_type", 0.0), ("s_in", 1.0), ("s_sat", 8.0), ("s_type", 1.0), ("m_air", 1.0), ("mono", 200.0), ("width", 150.0), ("analog", 1.0), ("tmt", 5.0)]);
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
    eprintln!("COST bad_hg2ms {best:.2} %");
}
