//! Calf Tape Simulator: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/tapesimulator/`, their commands in its README). The inputs are made here, by the functions below;
//! `LM_CALF_REFS_OUT=<dir>` writes them (and the renderer's command lines) for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::calf::tape_simulator::DESCRIPTOR, "calf-tapesimulator");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::tape_simulator::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence (the tape's decay shows)
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, ch) } else { 0.0 }
}

/// A sine on each side, a different pitch on each
fn sine(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let hz = if ch == 0 { 1000.0 } else { 1500.0 };
    0.5 * (std::f32::consts::TAU * hz * t + ch as f32).sin()
}

/// A sweep from 20 Hz to 4 kHz in 0.1 s, on each side with its own phase
fn sweep(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let (f0, f1, span) = (20.0f32, 4000.0f32, 0.1f32);
    let k = (f1 - f0) / span;
    0.5 * (std::f32::consts::TAU * (f0 * t + 0.5 * k * t * t) + ch as f32).sin()
}

/// Continuous noise near full scale (a hot signal into the drive)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// The burst on the left, the sine on the right
fn mixed(frame: u64, ch: usize) -> f32 {
    if ch == 0 { burst(frame, ch) } else { sine(frame, ch) }
}

/// One A/B case: its input and length, the port's settings (the state's keys; the speed by key; the two switches), the
/// renderer's settings (the LADSPA port names, the choices by index), each given explicitly
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    frames: usize,
    params: &'static [(&'static str, f64)],
    speed: &'static str,
    magnetical: bool,
    post: bool,
    ladspa: &'static [(&'static str, &'static str)],
}

/// Every port set explicitly, at Calf's metadata defaults, then the case's changes
const DEFAULTS: &[(&str, &str)] = &[
    ("Bypass", "0"),
    ("Input Gain", "0.5"),
    ("Output Gain", "1"),
    ("Mix", "1"),
    ("Filter", "12500"),
    ("Speed Simulation", "1"),
    ("Noise", "0.1"),
    ("Mechanical", "0.2"),
    ("Magnetical", "1"),
    ("Post-Filter", "0"),
];

/// The renderer's settings of a case: the defaults with the case's own on top (the last of a name wins)
fn ladspa_settings(case: &Case) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&str, &str)> = DEFAULTS.to_vec();
    for (k, v) in case.ladspa {
        out.retain(|(name, _)| name != k);
        out.push((k, v));
    }
    out
}

/// The first case is a 0.3 s piece (the LFO's first 0.3 of a cycle); the others 0.1 s. The references total ~262 KB.
const CASES: &[Case] = &[
    Case {
        name: "defaults",
        input: burst,
        frames: 14_400,
        params: &[],
        speed: "fast",
        magnetical: true,
        post: false,
        ladspa: &[],
    },
    Case {
        name: "slow_sweep_clean",
        input: sweep,
        frames: 4800,
        params: &[("lowpass", 3000.0), ("noise", 0.0), ("mechanical", 0.0)],
        speed: "slow",
        magnetical: false,
        post: false,
        ladspa: &[
            ("Filter", "3000"),
            ("Speed Simulation", "0"),
            ("Noise", "0"),
            ("Mechanical", "0"),
            ("Magnetical", "0"),
        ],
    },
    Case {
        name: "mech_noise_post",
        input: mixed,
        frames: 4800,
        params: &[("mechanical", 0.8), ("noise", 0.5), ("mix", 0.6)],
        speed: "fast",
        magnetical: false,
        post: true,
        ladspa: &[("Mechanical", "0.8"), ("Noise", "0.5"), ("Mix", "0.6"), ("Magnetical", "0"), ("Post-Filter", "1")],
    },
    Case {
        name: "hot_drive",
        input: hot,
        frames: 4800,
        params: &[("level_in", 4.0), ("level_out", 0.5), ("mechanical", 1.0), ("lowpass", 8000.0)],
        speed: "slow",
        magnetical: true,
        post: false,
        ladspa: &[
            ("Input Gain", "4"),
            ("Output Gain", "0.5"),
            ("Mechanical", "1"),
            ("Filter", "8000"),
            ("Speed Simulation", "0"),
        ],
    },
    Case {
        name: "sine_mix_post",
        input: sine,
        frames: 4800,
        params: &[("mix", 0.3), ("lowpass", 2000.0), ("noise", 0.3), ("mechanical", 0.5)],
        speed: "fast",
        magnetical: true,
        post: true,
        ladspa: &[("Mix", "0.3"), ("Filter", "2000"), ("Noise", "0.3"), ("Mechanical", "0.5"), ("Post-Filter", "1")],
    },
];

/// The case's input as the renderer reads it: interleaved little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(case.frames * 8);
    for frame in 0..case.frames as u64 {
        for ch in 0..2 {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
    }
    out
}

/// The port's output over the case's input, at the host's default tempo
fn port(case: &Case) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object()
        .with(PARAMS_KEY, p)
        .with("speed", Value::text(case.speed))
        .with("magnetical", Value::bool(case.magnetical))
        .with("post", Value::bool(case.post));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(case.input));
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| case_input_of(f, c));
    bench.render(case.frames, 256, &[], false)
}

thread_local! {
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(burst);
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The references, read as the renderer wrote them: interleaved f32
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/tapesimulator").join(format!("{name}.f32"));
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
        let mut line = format!("render <veal.so> TapeSimulator 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
