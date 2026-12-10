//! Calf PsyClipper against the original: the port renders each case of `CASES` and the reference (Calf's own C++, run by
//! `tools/ladspa-ab/render` from the veal library) is in `tests/data/calf/psyclipper/`, its command lines in the README
//! there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_CALF_REFS_OUT=<dir>` writes them and the renderer's command
//! lines (`commands.txt`) for the references to be made again.
//!
//! The renderer's ports are given by index (see `renderer_ports` below): 4 Bypass, 5 Input Gain, 6 Output Gain,
//! 15 Clip Level, 16 Hear Difference, 17 Adaptive Distortion, 18 Iterations, 19 Auto-level, 20 to 27 the Protection
//! points from 125 Hz to 16 kHz. Every port is given explicitly: the renderer's own LADSPA defaults are not Calf's
//! metadata defaults (Iterations and the Protection points differ).

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::psy_clipper::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::calf::psy_clipper::DESCRIPTOR, "calf-psyclipper");

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (two channels, 4 bytes a sample; the sum of the cases under 300 KB)
const FRAMES: usize = 4800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, ch) } else { 0.0 }
}

/// Three tones (110 Hz, 1 kHz, 5 kHz) that together go over full scale: the clipper has peaks to shape
fn tones(frame: u64, ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let phase = ch as f64 * 0.3;
    let s = 0.6 * (std::f64::consts::TAU * 110.0 * t + phase).sin()
        + 0.6 * (std::f64::consts::TAU * 1000.0 * t + 0.3 + phase).sin()
        + 0.5 * (std::f64::consts::TAU * 5000.0 * t + phase).sin();
    s as f32
}

/// A sweep from 20 Hz to 20 kHz over the piece, the same on both sides, a little under full scale
fn sweep(frame: u64, _ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = FRAMES as f64 / f64::from(RATE);
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.95 * phase.sin()) as f32
}

/// Continuous noise near full scale (a hot signal into the clipper)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// The renderer's port indices of the PsyClipper, in the order of Calf's metadata (for the README and the commands)
fn renderer_ports(setting: &str) -> &'static str {
    match setting {
        "bypass" => "4",
        "level_in" => "5",
        "level_out" => "6",
        "clip_level" => "15",
        "diff_only" => "16",
        "adaptive_distortion" => "17",
        "iterations" => "18",
        "auto_level" => "19",
        "protection125" => "20",
        "protection250" => "21",
        "protection500" => "22",
        "protection1000" => "23",
        "protection2000" => "24",
        "protection4000" => "25",
        "protection8000" => "26",
        "protection16000" => "27",
        other => panic!("no renderer port for {other}"),
    }
}

/// One A/B case: its input, the port's settings (the state's keys, in Calf's units), and the renderer's settings (the
/// port indices, see the header), each given explicitly
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
}

/// The metadata defaults (`metadata.cpp`, the psyclipper table), as state keys
const DEFAULTS: &[(&str, f64)] = &[
    ("level_in", 1.0),
    ("level_out", 1.0),
    ("clip_level", 1.0),
    ("diff_only", 0.0),
    ("adaptive_distortion", 0.5),
    ("iterations", 10.0),
    ("auto_level", 1.0),
    ("protection125", 14.0),
    ("protection250", 16.0),
    ("protection500", 18.0),
    ("protection1000", 20.0),
    ("protection2000", 20.0),
    ("protection4000", 20.0),
    ("protection8000", 15.0),
    ("protection16000", 5.0),
];

/// The state of a case: the defaults with the case's own on top (the last of a key wins)
fn settings_of(case: &Case) -> Vec<(&'static str, f64)> {
    let mut out: Vec<(&str, f64)> = DEFAULTS.to_vec();
    for (k, v) in case.params {
        out.retain(|(name, _)| name != k);
        out.push((k, *v));
    }
    out
}

const CASES: &[Case] = &[
    Case { name: "defaults", input: tones, params: &[] },
    Case {
        name: "clip_diff",
        input: sweep,
        params: &[("clip_level", 0.5), ("diff_only", 1.0), ("adaptive_distortion", 1.0), ("auto_level", 0.0)],
    },
    Case {
        name: "hot_protect",
        input: hot,
        params: &[
            ("level_in", 2.0),
            ("level_out", 0.5),
            ("iterations", 20.0),
            ("protection125", 20.0),
            ("protection250", 20.0),
            ("protection500", 20.0),
            ("protection1000", 20.0),
            ("protection2000", 20.0),
            ("protection4000", 20.0),
            ("protection8000", 20.0),
            ("protection16000", 20.0),
        ],
    },
    Case {
        name: "burst_low",
        input: burst,
        params: &[
            ("level_in", 4.0),
            ("iterations", 1.0),
            ("adaptive_distortion", 0.0),
            ("protection125", -10.0),
            ("protection250", -10.0),
            ("protection500", -10.0),
            ("protection1000", -10.0),
            ("protection2000", -10.0),
            ("protection4000", -10.0),
            ("protection8000", -10.0),
            ("protection16000", -10.0),
        ],
    },
];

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
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(burst);
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The port's output over the case's input
fn port(case: &Case) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in settings_of(case) {
        p = p.with(key, Value::real(value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| case_input_of(f, c));
    bench.render(FRAMES, 256, &[], false)
}

/// The renderer's settings of a case, as (port index, value): every port, the bypass off
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    let mut out = vec![("bypass".to_string(), "0".to_string())];
    for (k, v) in settings_of(case) {
        out.push((k.to_string(), format!("{v}")));
    }
    out.into_iter().map(|(k, v)| (renderer_ports(&k).to_string(), v)).collect()
}

/// The references, read as the renderer wrote them: interleaved f32, split into the two sides
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/psyclipper").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(), Vec::new()];
    for frame in floats.chunks_exact(2) {
        sides[0].push(frame[0]);
        sides[1].push(frame[1]);
    }
    sides
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the reference's peak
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
        let residue = 20.0 * (f64::from(worst) / f64::from(peak)).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -FLOOR_DB, "{}: residue {residue} dB", case.name);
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
        let mut line = format!("render <veal.so> PsyClipper 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (port, value) in ladspa_settings(case) {
            line.push_str(&format!(" \"{port}={value}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
