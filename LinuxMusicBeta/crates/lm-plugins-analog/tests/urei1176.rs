//! 1176LN: the plugin contract, and what the plugin adds to lm-dsp's 1176 (the knobs' mapping, the units, the channels)

#![allow(clippy::print_stderr)]

lm_plugin::contract_tests!(lm_plugins_analog::urei1176::DESCRIPTOR, "urei1176");

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_analog::urei1176::NOON_GAIN_DB;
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
    let d = &lm_plugins_analog::urei1176::DESCRIPTOR;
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

/// Both knobs at twelve o'clock, below the threshold: the gain the module's documentation gives
#[test]
fn noon_gain() {
    let g = db(peak(state(&[("attack", 0.0)]), 1, -40.0, false)[0], -40.0);
    eprintln!("noon gain {g:.2} dB");
    assert!((g - NOON_GAIN_DB).abs() < 0.5, "{g}");
}

/// ATTACK at OFF: no limiting; on: a loud signal held down
#[test]
fn attack_off_and_on() {
    let loud = -6.0;
    let off = db(peak(state(&[("attack", 0.0)]), 1, loud, false)[0], loud);
    let on = db(peak(state(&[("attack", 4.0)]), 1, loud, false)[0], loud);
    eprintln!("at {loud} dBFS: off {off:.1} dB, on {on:.1} dB");
    assert!(off - on > 6.0, "{off} {on}");
}

/// A stereo channel is a pair on the 1176SA: the loud left holds the quiet right down when linked
#[test]
fn stereo_pair_links() {
    let level = -10.0;
    let right = |link: f64| {
        let peaks = peak(state(&[("link", link)]), 2, level, false);
        assert_eq!(peaks.len(), 2);
        peaks[1]
    };
    let (linked, free) = (right(1.0), right(0.0));
    let held = 20.0 * lm_dsp::math::log10(f64::from(free / linked));
    eprintln!("the right held down {held:.1} dB by the link");
    assert!(held > 6.0, "{held}");
}
