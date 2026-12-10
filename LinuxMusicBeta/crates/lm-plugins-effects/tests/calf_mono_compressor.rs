//! Calf Mono Compressor: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/monocompressor/`, their commands in its README). The original is one signal in and one out, so the
//! references are rendered from mono files: the inputs are made here, by the functions below;
//! `LM_CALF_REFS_OUT=<dir>` writes them and the renderer's command lines, for the references to be made again.
//!
//! The port is checked on a mono channel (one signal, both sides fed alike: the rack's path for a mono channel) and on a
//! stereo channel, where the left side carries the case's signal and the right side another one: each side is its own
//! computer, so the left side must match the reference whatever the right side does.
//!
//! The renderer restores the values it is given after connecting the ports (Calf writes its own defaults into them),
//! and the LADSPA hints differ from `metadata.cpp` for several ports (the Threshold, the Ratio, the Makeup Gain): so
//! every control is given explicitly, from `DEFAULTS` (the metadata.cpp defaults) with each case's changes on top.

lm_plugin::contract_tests!(lm_plugins_effects::calf::mono_compressor::DESCRIPTOR, "calf-monocompressor");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::mono_compressor::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (one channel, 4 bytes a sample; the cases well under 300 KB in all)
const FRAMES: usize = 4800;
/// 0.3 s, for the case whose release has to be heard
const FRAMES_LONG: usize = 14_400;

/// A hash of the frame into -1..1 (a fixed seed): the same noise for the port and for the file the renderer reads
fn noise(frame: u64, seed: u64) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (seed + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence (the attack shows, and the release)
fn burst(frame: u64) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, 0) } else { 0.0 }
}

/// Continuous noise near full scale (a hot signal, over every threshold)
fn hot(frame: u64) -> f32 {
    0.9 * noise(frame, 1)
}

/// A logarithmic sweep from 50 Hz to 8 kHz over the 0.1 s (the knee is crossed at every level of the sweep)
fn sweep(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let (f0, f1, dur) = (50.0f64, 8000.0f64, FRAMES as f64 / f64::from(RATE));
    let k = (f1 / f0).ln() / dur;
    let phase = std::f64::consts::TAU * f0 * ((k * t).exp() - 1.0) / k;
    (0.7 * phase.sin()) as f32
}

/// A 200 Hz sine for 0.15 s, then silence to 0.3 s (the attack and the release of the slow settings both show)
fn gated_sine(frame: u64) -> f32 {
    if frame < 7200 { 0.6 * (std::f32::consts::TAU * 200.0 * frame as f32 / RATE as f32).sin() } else { 0.0 }
}

/// What the right side carries in the stereo check: a noise of its own, at another level
fn other_side(frame: u64) -> f32 {
    0.6 * noise(frame, 7)
}

/// One A/B case: its input, its length, the settings that change from the defaults (the state's keys)
struct Case {
    name: &'static str,
    input: fn(u64) -> f32,
    frames: usize,
    params: &'static [(&'static str, f64)],
}

/// Every parameter, at the metadata.cpp defaults (the state's keys)
const DEFAULTS: &[(&str, f64)] = &[
    ("level_in", 1.0),
    ("threshold", 0.125),
    ("ratio", 2.0),
    ("attack", 20.0),
    ("release", 250.0),
    ("makeup", 1.0),
    ("knee", 2.828_427_125),
    ("mix", 1.0),
];

const CASES: &[Case] = &[
    Case { name: "defaults", input: burst, frames: FRAMES, params: &[] },
    Case {
        name: "hot_compress",
        input: hot,
        frames: FRAMES,
        params: &[("threshold", 0.05), ("ratio", 8.0), ("attack", 5.0), ("release", 80.0), ("makeup", 2.0)],
    },
    Case {
        name: "knee_sweep",
        input: sweep,
        frames: FRAMES,
        params: &[("threshold", 0.1), ("ratio", 4.0), ("knee", 8.0), ("attack", 1.0), ("release", 50.0)],
    },
    Case {
        name: "input_mix_hot",
        input: hot,
        frames: FRAMES,
        params: &[("level_in", 4.0), ("mix", 0.3), ("threshold", 0.1), ("ratio", 20.0), ("knee", 1.0)],
    },
    Case {
        name: "sine_slow",
        input: gated_sine,
        frames: FRAMES_LONG,
        params: &[("threshold", 0.3), ("ratio", 3.0), ("attack", 150.0), ("release", 300.0)],
    },
];

/// The renderer's name of each parameter (the LADSPA port's name as the plugin declares it)
fn ladspa_name(key: &str) -> &'static str {
    match key {
        "level_in" => "Input",
        "threshold" => "Threshold",
        "ratio" => "Ratio",
        "attack" => "Attack",
        "release" => "Release",
        "makeup" => "Makeup Gain",
        "knee" => "Knee",
        "mix" => "Mix",
        other => panic!("no port for {other}"),
    }
}

/// The complete settings of a case: the defaults with the case's own on top
fn settings(case: &Case) -> Vec<(&'static str, f64)> {
    let mut params: Vec<(&'static str, f64)> = DEFAULTS.to_vec();
    for &(k, v) in case.params {
        params.retain(|(name, _)| *name != k);
        params.push((k, v));
    }
    params
}

/// The renderer's settings of a case: every control (the Bypass is not ported: it is given at rest)
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    let mut out = vec![("Bypass".to_string(), "0".to_string())];
    for (key, value) in settings(case) {
        out.push((ladspa_name(key).to_string(), format!("{value}")));
    }
    out
}

/// The case's mono input as the renderer reads it: little-endian f32, one channel
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(case.frames * 4);
    for frame in 0..case.frames as u64 {
        out.extend_from_slice(&(case.input)(frame).to_le_bytes());
    }
    out
}

/// The port's output over the case's input on `channels` channels (1: a mono channel; 2: the case's signal on the left,
/// another on the right), with the settings of the case, every key given
fn port(case: &Case, channels: u16) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in settings(case) {
        p = p.with(key, Value::real(value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(case.input));
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, |f, c, _| {
        if c == 0 { INPUT.with(|i| i.get())(f) } else { other_side(f) }
    });
    bench.render(case.frames, 256, &[], false)
}

thread_local! {
    /// The case's signal for the bench's input (a plain function, as the bench takes it)
    static INPUT: std::cell::Cell<fn(u64) -> f32> = std::cell::Cell::new(burst);
}

/// The references, read as the renderer wrote them: little-endian f32, one channel
fn reference(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/monocompressor").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The residue of `ours` against `theirs`: the largest difference, in dB under the reference's peak
fn residue(name: &str, ours: &[f32], theirs: &[f32]) -> f32 {
    assert_eq!(ours.len(), theirs.len(), "{name}");
    let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.01, "{name}: the reference is silent");
    let worst = ours.iter().zip(theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    let db = 20.0 * (worst / peak).max(1e-12).log10();
    println!("{name}: residue {db:.1} dB (peak {peak:.4}, worst {worst:.3e})");
    db
}

/// The A/B of every case, on a mono channel and on the left side of a stereo channel: under 90 dB below the signal
#[test]
fn it_matches_calf_on_every_case() {
    for case in CASES {
        let theirs = reference(case.name);
        assert_eq!(theirs.len(), case.frames, "{}: the reference's length", case.name);
        let mono = port(case, 1);
        let db = residue(&format!("{} (mono)", case.name), &mono[0], &theirs);
        assert!(db < -90.0, "{}: mono residue {db} dB", case.name);
        let stereo = port(case, 2);
        let db = residue(&format!("{} (stereo, left)", case.name), &stereo[0], &theirs);
        assert!(db < -90.0, "{}: stereo residue {db} dB", case.name);
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_CALF_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line = format!("render <veal.so> MonoCompressor 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
