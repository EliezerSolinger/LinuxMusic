//! Calf Multiband Compressor: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/multibandcompressor/`, their commands in its README). The inputs are made here, by the functions
//! below; `LM_CALF_REFS_OUT=<dir>` writes them and the renderer's command lines, for the references to be made again.
//!
//! The renderer restores the values it is given after connecting the ports (Calf writes its own defaults into them),
//! and the LADSPA hints differ from `metadata.cpp` for several ports: so every control is given explicitly, to both
//! sides, from `DEFAULTS` (the metadata.cpp defaults) with each case's changes on top.

lm_plugin::contract_tests!(lm_plugins_effects::calf::multiband_compressor::DESCRIPTOR, "calf-multibandcompressor");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::multiband_compressor::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (two channels, 4 bytes a sample, the five cases well under 300 KB)
const FRAMES: usize = 4800;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence (the start-up of the crossover shows, and the release)
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, ch) } else { 0.0 }
}

/// A sine on each side, a different pitch on each
fn sine(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let hz = if ch == 0 { 1000.0 } else { 1500.0 };
    0.5 * (std::f32::consts::TAU * hz * t + ch as f32).sin()
}

/// Continuous noise near full scale (a hot signal, over every threshold)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// The burst on the left, the sine on the right
fn mixed(frame: u64, ch: usize) -> f32 {
    if ch == 0 { burst(frame, ch) } else { sine(frame, ch) }
}

/// One A/B case: its input, the settings that change from the defaults (the state's keys, the choices by key)
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
}

/// Every parameter, at the metadata.cpp defaults (the state's keys)
const DEFAULTS: &[(&str, f64)] = &[
    ("level_in", 1.0),
    ("level_out", 1.0),
    ("freq0", 120.0),
    ("freq1", 1000.0),
    ("freq2", 6000.0),
    ("notebook", 0.0),
    ("threshold0", 0.25),
    ("ratio0", 2.0),
    ("attack0", 150.0),
    ("release0", 300.0),
    ("makeup0", 1.0),
    ("knee0", 2.828_427_125),
    ("bypass0", 1.0),
    ("solo0", 0.0),
    ("threshold1", 0.25),
    ("ratio1", 2.0),
    ("attack1", 150.0),
    ("release1", 300.0),
    ("makeup1", 1.0),
    ("knee1", 2.828_427_125),
    ("bypass1", 1.0),
    ("solo1", 0.0),
    ("threshold2", 0.25),
    ("ratio2", 2.0),
    ("attack2", 150.0),
    ("release2", 300.0),
    ("makeup2", 1.0),
    ("knee2", 2.828_427_125),
    ("bypass2", 1.0),
    ("solo2", 0.0),
    ("threshold3", 0.25),
    ("ratio3", 2.0),
    ("attack3", 150.0),
    ("release3", 300.0),
    ("makeup3", 1.0),
    ("knee3", 2.828_427_125),
    ("bypass3", 1.0),
    ("solo3", 0.0),
];

/// The choices at their defaults (the state's keys, the choices by key)
const FIELD_DEFAULTS: &[(&str, &str)] =
    &[("mode", "lr8"), ("detection0", "rms"), ("detection1", "rms"), ("detection2", "rms"), ("detection3", "rms")];

const CASES: &[Case] = &[
    Case { name: "defaults", input: burst, params: &[], fields: &[] },
    Case {
        name: "compress_all",
        input: hot,
        params: &[
            ("bypass0", 0.0),
            ("bypass1", 0.0),
            ("bypass2", 0.0),
            ("bypass3", 0.0),
            ("threshold0", 0.1),
            ("threshold1", 0.05),
            ("threshold2", 0.02),
            ("threshold3", 0.2),
            ("ratio0", 4.0),
            ("ratio1", 4.0),
            ("ratio2", 4.0),
            ("ratio3", 4.0),
            ("attack0", 10.0),
            ("attack1", 10.0),
            ("attack2", 10.0),
            ("attack3", 10.0),
            ("release0", 100.0),
            ("release1", 100.0),
            ("release2", 100.0),
            ("release3", 100.0),
            ("makeup0", 2.0),
            ("makeup1", 2.0),
            ("makeup2", 2.0),
            ("makeup3", 2.0),
        ],
        fields: &[],
    },
    Case {
        name: "lr4_peak_solo",
        input: mixed,
        params: &[
            ("bypass0", 0.0),
            ("bypass1", 0.0),
            ("bypass2", 0.0),
            ("bypass3", 0.0),
            ("solo2", 1.0),
            ("threshold0", 0.1),
            ("threshold1", 0.1),
            ("threshold2", 0.1),
            ("threshold3", 0.1),
            ("ratio0", 8.0),
            ("ratio1", 8.0),
            ("ratio2", 8.0),
            ("ratio3", 8.0),
        ],
        fields: &[("mode", "lr4"), ("detection1", "peak"), ("detection2", "peak")],
    },
    Case {
        name: "knee_split_hot",
        input: hot,
        params: &[
            ("freq0", 300.0),
            ("freq1", 2000.0),
            ("freq2", 5000.0),
            ("level_in", 4.0),
            ("level_out", 0.5),
            ("bypass0", 1.0),
            ("bypass1", 0.0),
            ("bypass2", 1.0),
            ("bypass3", 0.0),
            ("threshold1", 0.02),
            ("ratio1", 20.0),
            ("knee1", 8.0),
            ("release1", 1000.0),
            ("threshold3", 0.05),
            ("ratio3", 3.0),
            ("knee3", 1.0),
            ("attack3", 1.0),
        ],
        fields: &[],
    },
    Case {
        name: "sine_bands",
        input: sine,
        params: &[
            ("bypass0", 0.0),
            ("bypass1", 0.0),
            ("bypass2", 0.0),
            ("bypass3", 0.0),
            ("threshold0", 0.3),
            ("threshold1", 0.15),
            ("threshold2", 0.3),
            ("threshold3", 0.3),
            ("makeup1", 4.0),
            ("solo1", 0.0),
        ],
        fields: &[("mode", "lr8"), ("detection0", "peak")],
    },
];

/// The renderer's name of each parameter (the LADSPA port's name as the plugin declares it)
fn ladspa_name(key: &str) -> String {
    match key {
        "level_in" => "Input Gain".to_string(),
        "level_out" => "Output Gain".to_string(),
        "freq0" => "Split 1/2".to_string(),
        "freq1" => "Split 2/3".to_string(),
        "freq2" => "Split 3/4".to_string(),
        "notebook" => "Notebook".to_string(),
        _ => {
            let (base, band) = key.split_at(key.len() - 1);
            let band: usize = band.parse().expect("a band index");
            let name = match base {
                "threshold" => "Threshold",
                "ratio" => "Ratio",
                "attack" => "Attack",
                "release" => "Release",
                "makeup" => "Makeup",
                "knee" => "Knee",
                "bypass" => "Bypass",
                "solo" => "Solo",
                other => panic!("no port for {other}"),
            };
            format!("{name} {}", band + 1)
        }
    }
}

/// The complete settings of a case: the defaults with the case's own on top
fn settings(case: &Case) -> (Vec<(&'static str, f64)>, Vec<(&'static str, &'static str)>) {
    let mut params: Vec<(&'static str, f64)> = DEFAULTS.to_vec();
    for &(k, v) in case.params {
        params.retain(|(name, _)| *name != k);
        params.push((k, v));
    }
    let mut fields: Vec<(&'static str, &'static str)> = FIELD_DEFAULTS.to_vec();
    for &(k, v) in case.fields {
        fields.retain(|(name, _)| *name != k);
        fields.push((k, v));
    }
    (params, fields)
}

/// The renderer's settings of a case: every control, with the choices as the renderer's indices (the global Bypass
/// is not ported: it is given at rest)
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    let (params, fields) = settings(case);
    let mut out = vec![("Bypass".to_string(), "0".to_string())];
    for (key, value) in params {
        out.push((ladspa_name(key), format!("{value}")));
    }
    for (key, choice) in fields {
        let index = match (key, choice) {
            ("mode", "lr4") => 0,
            ("mode", "lr8") => 1,
            (_, "rms") => 0,
            (_, "peak") => 1,
            other => panic!("no choice {other:?}"),
        };
        let name = if key == "mode" {
            "Filter Mode".to_string()
        } else {
            let band: usize = key["detection".len()..].parse().expect("a band");
            format!("Detection {}", band + 1)
        };
        out.push((name, index.to_string()));
    }
    out
}

/// The case's input as the renderer reads it: interleaved little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 8);
    for frame in 0..FRAMES as u64 {
        for ch in 0..2 {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
    }
    out
}

thread_local! {
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(burst);
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The port's output over the case's input (the settings of the case, every key given)
fn port(case: &Case) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let (params, fields) = settings(case);
    let mut p = Value::empty_object();
    for (key, value) in &params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, value) in &fields {
        state = state.with(*key, Value::text(*value));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| case_input_of(f, c));
    bench.render(FRAMES, 256, &[], false)
}

/// The references, read as the renderer wrote them: interleaved f32
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/multibandcompressor").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(), Vec::new()];
    for frame in floats.chunks_exact(2) {
        sides[0].push(frame[0]);
        sides[1].push(frame[1]);
    }
    sides
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the signal's peak
#[test]
fn it_matches_calf_on_every_case() {
    for case in CASES {
        INPUT.with(|i| i.set(case.input));
        let ours = port(case);
        let theirs = reference(case.name);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let mut worst = 0.0f32;
        for (a, b) in ours.iter().zip(&theirs) {
            assert_eq!(a.len(), b.len(), "{}", case.name);
            for (x, y) in a.iter().zip(b) {
                worst = worst.max((x - y).abs());
            }
        }
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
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
        let mut line = format!("render <veal.so> MultibandCompressor 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
