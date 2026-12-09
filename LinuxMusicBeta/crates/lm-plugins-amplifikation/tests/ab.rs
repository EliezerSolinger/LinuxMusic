//! The A/B of the port against the legacy C++ model: `ab/reference/<case>.f32` is what the legacy
//! `AmpLiteDsp.cpp` (and the convolver it uses), run with the effect wrapper's resampling and external cabinet copied
//! line for line (`ab/legacy-harness.cpp`, built by `ab/build-references.sh`), wrote for each case of
//! `ab/cases.json`. Here the same signal goes through the plugin built from the same knobs, by the contract's bench.
//! Each case is run in blocks of 32 and in blocks of 4096 (the legacy's), which must give the same audio.
//!
//! The rule: the difference from the legacy stays below -90 dBFS (relative to the reference's peak, or full scale).

#![allow(clippy::print_stderr)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lm_plugin::testing::Bench;
use lm_plugin::{BuildContext, Loaded, Registry, ResourceView};
use lm_plugins_amplifikation::DESCRIPTOR;
use lm_render::{ProcessSpec, SampleData};
use lm_state::{PARAMS_KEY, Resource, Value};
use serde_json::Value as Json;

/// -90 dBFS
const NULL: f32 = 3.162_277_7e-5;

fn ab() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("ab")
}

fn split_mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn noise(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    (split_mix(*state) >> 40) as f64 / 16_777_216.0 * 2.0 - 1.0
}

/// The harness's note signal (the same code as in `legacy-harness.cpp`)
fn signal(length: usize, rate: f64) -> Vec<f32> {
    let mut state = 12345u64;
    let freqs = [82.41, 123.47, 164.81, 659.26];
    let amps = [0.5, 0.35, 0.25, 0.1];
    (0..length)
        .map(|n| {
            let env = (-((n % 4096) as f64) / 3000.0).exp();
            let v: f64 =
                (0..4).map(|k| amps[k] * (2.0 * std::f64::consts::PI * freqs[k] * n as f64 / rate).sin()).sum();
            (0.8 * env * v + 0.02 * noise(&mut state)) as f32
        })
        .collect()
}

/// The contract tests' input (`lm_plugin::testing::test_input`, channel 0)
fn contract_signal(length: usize, rate: f64) -> Vec<f32> {
    (0..length)
        .map(|n| {
            let t = n as f64 / rate;
            let f = 110.0;
            let saw = 2.0 * (t * f).fract() - 1.0;
            let sine = (t * f * 3.0 * std::f64::consts::TAU).sin();
            let mut z = (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            z = (z ^ (z >> 31)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let noise = (z >> 40) as f64 / 16_777_216.0 * 2.0 - 1.0;
            (0.3 * saw + 0.2 * sine + 0.02 * noise) as f32
        })
        .collect()
}

/// A small-signal chirp, 50 Hz to 18 kHz (log), 0.002 peak: the model's linear response
fn chirp_signal(length: usize, rate: f64) -> Vec<f32> {
    let (f0, f1) = (50.0f64, 18_000.0f64);
    let total = length as f64 / rate;
    let r = f1 / f0;
    (0..length)
        .map(|n| {
            let phase = 2.0 * std::f64::consts::PI * f0 * total * (r.powf(n as f64 / length as f64) - 1.0) / r.ln();
            (0.002 * phase.sin()) as f32
        })
        .collect()
}

fn impulse(length: usize) -> Vec<f32> {
    let mut state = 777u64;
    let ir: Vec<f32> = (0..length).map(|n| (noise(&mut state) * (-(n as f64) / 120.0).exp()) as f32).collect();
    let energy: f64 = ir.iter().map(|&v| f64::from(v) * f64::from(v)).sum();
    let scale = (1.0 / energy.sqrt()) as f32;
    ir.iter().map(|v| v * scale).collect()
}

thread_local! {
    static INPUT: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

fn input(frame: u64, _channel: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.borrow().get(frame as usize).copied().unwrap_or(0.0))
}

fn reference(name: &str) -> Vec<f32> {
    let bytes = std::fs::read(ab().join("reference").join(format!("{name}.f32"))).unwrap();
    bytes.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
}

fn build(case: &Json, ir_length: usize, rate: u32) -> Box<dyn lm_render::Processor> {
    let knobs = &case["knobs"];
    let mut params = Value::empty_object();
    for (key, default) in [
        ("input", 0.2),
        ("gain", 0.5),
        ("bass", 0.5),
        ("middle", 0.5),
        ("treble", 0.5),
        ("presence", 0.5),
        ("volume", 0.5),
    ] {
        params = params.with(key, Value::real(knobs[key].as_f64().unwrap_or(default)).unwrap());
    }
    let channel = ["clean", "rhythm", "lead"][case["channel"].as_u64().unwrap() as usize];
    let cabinet = case["cabinet"].as_str().unwrap();
    let mut state = Value::empty_object()
        .with(PARAMS_KEY, params)
        .with("channel", Value::text(channel))
        .with("cabinet", Value::text(cabinet))
        .with("ir", Value::NULL);
    let mut resources = ResourceView::new();
    if cabinet == "ext" {
        let key = Resource::of_content("audio", b"ab-ir").unwrap();
        let data = SampleData::from_channels(rate, vec![impulse(ir_length)]).unwrap();
        resources = resources.with(key.clone(), Loaded::Audio(Arc::new(data)));
        state = state.with("ir", Value::resource(key));
    }
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let spec = ProcessSpec { sample_rate: rate, max_block: 4096 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    registry.build(DESCRIPTOR.id, &state, &cx).unwrap()
}

/// The worst difference of the case through the plugin (in blocks of `block`), relative to the reference's peak
fn run(name: &str, block: usize) -> f32 {
    let text = std::fs::read_to_string(ab().join("cases.json")).unwrap();
    let cases: Json = serde_json::from_str(&text).unwrap();
    let length = cases["length"].as_u64().unwrap() as usize;
    let ir_length = cases["ir_length"].as_u64().unwrap() as usize;
    let case = cases["cases"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap().clone();
    let rate = case["rate"].as_u64().unwrap() as u32;
    let source = if case["signal"] == "contract" {
        contract_signal(length, f64::from(rate))
    } else if case["signal"] == "chirp" {
        chirp_signal(length, f64::from(rate))
    } else {
        signal(length, f64::from(rate))
    };
    INPUT.with(|i| *i.borrow_mut() = source);

    let processor = build(&case, ir_length, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 4096 };
    let out = Bench::effect(processor, spec, 2, 0, input).render(length, block, &[], true);
    let expected = reference(name);
    assert_eq!(expected.len(), length);
    let scale = expected.iter().fold(1.0f32, |m, v| m.max(v.abs()));
    let (mut worst, mut worst_at) = (0.0f32, 0);
    for (n, want) in expected.iter().enumerate() {
        // (the amp is mono: both sides are the same)
        assert_eq!(out[0][n].to_bits(), out[1][n].to_bits(), "{name}: the sides differ at {n}");
        let d = (out[0][n] - want).abs() / scale;
        if d > worst || d.is_nan() {
            worst = d;
            worst_at = n;
        }
    }
    let db = if worst > 0.0 { 20.0 * worst.log10() } else { -400.0 };
    eprintln!("{name:<22} blocks of {block:<4} worst {db:7.1} dB at frame {worst_at}");
    worst
}

macro_rules! case {
    ($test:ident, $name:literal) => {
        #[test]
        fn $test() {
            for block in [32, 4096] {
                let worst = run($name, block);
                assert!(worst <= NULL, "{}: the port differs from the legacy by {worst} (blocks of {block})", $name);
            }
        }
    };
}

case!(clean_default, "clean-default");
case!(clean_hot, "clean-hot");
case!(rhythm_default, "rhythm-default");
case!(rhythm_cabinet_off, "rhythm-off");
case!(lead_default, "lead-default");
case!(lead_scooped, "lead-scoop");
case!(lead_with_an_external_cabinet, "lead-ext");
case!(rhythm_on_the_contract_signal, "rhythm-contract-saw");
case!(lead_on_the_contract_signal, "lead-contract-saw");
case!(rhythm_at_44100, "rhythm-44100");
case!(lead_at_96000, "lead-96000");
case!(clean_with_every_knob_at_maximum, "clean-max");
case!(rhythm_with_every_knob_at_maximum, "rhythm-max");
case!(lead_with_every_knob_at_maximum, "lead-max");
case!(clean_small_signal_chirp, "clean-chirp");
case!(rhythm_small_signal_chirp, "rhythm-chirp");
case!(lead_small_signal_chirp, "lead-chirp");
