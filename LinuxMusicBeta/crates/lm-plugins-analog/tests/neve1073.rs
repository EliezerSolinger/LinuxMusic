//! Neve 1073: the plugin contract, and what the plugin adds to lm-dsp's (the controls' mapping, the channels)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::neve1073::DESCRIPTOR, "neve1073");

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
    let d = &lm_plugins_analog::neve1073::DESCRIPTOR;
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

/// At rest (line, 0 dB, flat) it is unity
#[test]
fn unity_at_rest() {
    let g = db(peak(state(&[]), 1, -20.0)[0], -20.0);
    eprintln!("unity: {g:.2} dB");
    assert!(g.abs() < 0.3, "{g}");
}

/// The gain steps: mic 20 dB and line +10 dB at 1 kHz (the 1200 ohm input's loading of the microphone included)
#[test]
fn gain_steps_map() {
    let line = db(peak(state(&[("lineGain", 4.0)]), 1, -30.0)[0], -30.0);
    eprintln!("line +10: {line:.2} dB");
    assert!((line - 10.0).abs() < 0.3, "{line}");
    let mic = db(peak(state(&[("source", 0.0), ("micGain", 0.0)]), 1, -50.0)[0], -50.0);
    eprintln!("mic +20: {mic:.2} dB");
    assert!((mic - (20.0 + 20.0 * lm_dsp::math::log10(1200.0 / 1400.0))).abs() < 0.4, "{mic}");
}

/// The mid peak at 1.6 kHz takes the 1.6 kHz tone up by the knob; EQ out takes it away; the filter takes the lows down
#[test]
fn mid_boost_eq_out_and_filter() {
    let on = db(peak(state(&[("midFrequency", 2.0), ("midGain", 18.0)]), 1, -30.0)[0], -30.0);
    let out = db(peak(state(&[("midFrequency", 2.0), ("midGain", 18.0), ("eqIn", 0.0)]), 1, -30.0)[0], -30.0);
    eprintln!("1 kHz in a 1.6 kHz boost: {on:.2} dB; EQ out {out:.2} dB");
    assert!(on > 6.0, "{on}");
    assert!(out.abs() < 0.5, "{out}");
}

/// A stereo channel: a pair, channel 2 silent stays silent
#[test]
fn stereo() {
    let p = peak(state(&[]), 2, -6.0);
    assert_eq!(p.len(), 2);
    assert!(p[0] > 0.1 && p[1].abs() < 1e-3, "{p:?}");
}

/// The plugin's cost in real time (percent of one core, stereo, 48 kHz, a saw input): `cargo test --release -p
/// lm-plugins-analog --test neve1073 cost -- --ignored --nocapture`. (Not in `ALL`, so not in the session's cost list.)
#[test]
#[ignore]
fn cost() {
    use lm_plugin::testing::test_input;
    let d = &lm_plugins_analog::neve1073::DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    for (name, params) in [
        ("default", state(&[])),
        (
            "all in",
            state(&[
                ("source", 0.0),
                ("micGain", 8.0),
                ("highGain", 8.0),
                ("midGain", 9.0),
                ("lowGain", 8.0),
                ("highPass", 2.0),
            ]),
        ),
    ] {
        let complete = registry.complete(d.id, &params).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(d.id, &complete, &cx).unwrap();
        let mut bench = Bench::effect(processor, spec, 2, 0, test_input);
        let _ = bench.render(RATE as usize / 4, 256, &[], false);
        let frames = RATE as usize * 4;
        let t = std::time::Instant::now();
        let _ = bench.render(frames, 256, &[], false);
        eprintln!("COST {name}: {:.2} % of a core", 100.0 * t.elapsed().as_secs_f64() / 4.0);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// LOW LATENCY

use lm_plugin::testing::Bench as LlBench;
use lm_plugin::Descriptor;

fn ll_state(params: &[(&str, f64)], low: bool) -> Value {
    let s = state(params);
    if low { s.with("lowLatency", Value::text("on")) } else { s }
}

static LL_TONE: Mutex<(f64, f32)> = Mutex::new((1000.0, 0.5));

fn ll_tone(frame: u64, channel: usize, rate: u32) -> f32 {
    if channel > 0 {
        return 0.0;
    }
    let (f, a) = *LL_TONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    a * (2.0 * std::f64::consts::PI * f * frame as f64 / f64::from(rate)).sin() as f32
}

fn ll_impulse(frame: u64, channel: usize, _rate: u32) -> f32 {
    if channel == 0 && frame == 100 { 0.5 } else { 0.0 }
}

fn ll_render(d: &'static Descriptor, st: &Value, f: fn(u64, usize, u32) -> f32, seconds: f32) -> (Vec<f32>, u32) {
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, st).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
    let processor = registry.build(d.id, st, &cx).unwrap();
    let latency = processor.latency();
    let mut bench = LlBench::effect(processor, spec, 1, 1, f);
    (bench.render((RATE as f32 * seconds) as usize, 256, &[], false).remove(0), latency)
}

/// The gain (dB) and what is not the tone (dB under it) over the last second of a 2 s render
fn ll_tone_gain_and_residual(d: &'static Descriptor, st: &Value, f: f64, amplitude: f32) -> (f64, f64) {
    let _turn = BENCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *LL_TONE.lock().unwrap() = (f, amplitude);
    let (out, _) = ll_render(d, st, ll_tone, 2.0);
    let x = &out[RATE as usize..];
    let (mut i, mut q) = (0.0, 0.0);
    let w = |k: usize| 2.0 * std::f64::consts::PI * f * (k + RATE as usize) as f64 / f64::from(RATE);
    for (k, v) in x.iter().enumerate() {
        i += f64::from(*v) * w(k).sin();
        q += f64::from(*v) * w(k).cos();
    }
    let (i, q) = (2.0 * i / x.len() as f64, 2.0 * q / x.len() as f64);
    let amp = (i * i + q * q).sqrt();
    let residual: f64 = x.iter().enumerate().map(|(k, v)| (f64::from(*v) - i * w(k).sin() - q * w(k).cos()).powi(2)).sum();
    let residual = residual / x.len() as f64 / (amp * amp / 2.0);
    (20.0 * amp.log10(), 10.0 * residual.log10())
}

/// The latency reported is the impulse's peak, in both modes, and the low latency mode's is shorter
#[test]
fn low_latency_reports_the_delay_it_has() {
    let d = &lm_plugins_analog::neve1073::DESCRIPTOR;
    let _turn = BENCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut reported = Vec::new();
    for low in [false, true] {
        let (out, latency) = ll_render(d, &ll_state(&[], low), ll_impulse, 0.05);
        let peak = (0..out.len()).max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
        eprintln!("lowLatency {low}: reports {latency}, impulse peak +{}", peak - 100);
        assert_eq!(peak - 100, latency as usize);
        reported.push(latency);
    }
    assert!(reported[1] < reported[0]);
}

/// What the low latency mode costs in sound: the gain and the distortion and aliasing under a tone, clean and driven
#[test]
fn low_latency_deviation_is_measured_and_small() {
    let d = &lm_plugins_analog::neve1073::DESCRIPTOR;
    // clean (line at unity, half scale): the gain within 0.02 dB up to 10 kHz, 0.15 dB at 18 kHz, nothing added
    for (f, tolerance) in [(100.0, 0.02), (1000.0, 0.02), (5000.0, 0.02), (10000.0, 0.02), (15000.0, 0.08), (18000.0, 0.15)] {
        let (g_off, r_off) = ll_tone_gain_and_residual(d, &ll_state(&[], false), f, 0.5);
        let (g_on, r_on) = ll_tone_gain_and_residual(d, &ll_state(&[], true), f, 0.5);
        eprintln!("clean {f} Hz: gain {:+.3} dB, residual off {r_off:.1} on {r_on:.1} dB", g_on - g_off);
        assert!((g_on - g_off).abs() < tolerance, "{f}: {}", g_on - g_off);
        assert!(r_on < -85.0, "{f}: {r_on}");
    }
    // driven (+20 dB into the saturation, 15 kHz): the first overtones alias; the mode keeps them under -35 dB
    let driven = [("lineGain", 6.0)];
    for (f, floor) in [(10000.0, -30.0), (15000.0, -38.0)] {
        let (g_off, r_off) = ll_tone_gain_and_residual(d, &ll_state(&driven, false), f, 0.5);
        let (g_on, r_on) = ll_tone_gain_and_residual(d, &ll_state(&driven, true), f, 0.5);
        eprintln!("driven {f} Hz: gain {:+.3} dB, residual off {r_off:.1} on {r_on:.1} dB", g_on - g_off);
        assert!((g_on - g_off).abs() < 0.4, "{f}: {}", g_on - g_off);
        assert!(r_on < floor, "{f}: {r_on}");
    }
}
