//! Calf Rotary Speaker: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/rotaryspeaker/`, their commands in its README). The inputs are made here, by the functions below;
//! `LM_CALF_REFS_OUT=<dir>` writes them (and the renderer's command lines) for the references to be made again.
//!
//! The rotors move over time (their speeds ramp from rest, or from the automatic targets), so each case is a quarter
//! second of stereo: long enough for the ramps and for a turn of the fast rotor, short enough for the references to
//! stay small (three cases, 288 KB in all).

lm_plugin::contract_tests!(lm_plugins_effects::calf::rotary_speaker::DESCRIPTOR, "calf-rotaryspeaker");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::rotary_speaker::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.25 s: the rotors' ramps (the manual speeds take 0.18 s to get up) and more than a turn of the fast rotor
const FRAMES: usize = 12_000;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Continuous noise at half scale (broadband: every part of the crossover, every tap)
fn half_noise(frame: u64, ch: usize) -> f32 {
    0.5 * noise(frame, ch)
}

/// A sine on each side, a different pitch on each
fn tones(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let hz = if ch == 0 { 1000.0 } else { 1500.0 };
    0.5 * (std::f32::consts::TAU * hz * t + ch as f32).sin()
}

/// Continuous noise near full scale (a hot signal through the atan of the input and the taps' sums)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// One A/B case: its input, the port's settings (the state's keys, the choices by key), and the renderer's settings
/// (the LADSPA port names, the choices by index), each given explicitly
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
    ladspa: &'static [(&'static str, &'static str)],
}

/// Every port set explicitly, at Calf's metadata defaults (Speed Mode 5 = Manual), then the case's changes
const DEFAULTS: &[(&str, &str)] = &[
    ("Speed Mode", "5"),
    ("Tap Spacing", "0.5"),
    ("Tap Offset", "0.5"),
    ("FM Depth", "0.6"),
    ("Treble Motor", "36"),
    ("Bass Motor", "30"),
    ("Mic Distance", "0.7"),
    ("Reflection", "0.3"),
    ("AM Depth", "0.6"),
    ("Test", "0"),
    ("Bypass", "0"),
    ("Input Gain", "1"),
    ("Output Gain", "1"),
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

const CASES: &[Case] = &[
    // the defaults: Manual, the rotors ramp from rest to 36 and 30 rpm
    Case { name: "defaults", input: half_noise, params: &[], fields: &[], ladspa: &[] },
    // Chorale: the automatic speeds, the rotors slow down from the fast speed; a sine (tonal, the taps' motion shows)
    Case {
        name: "chorale_tones",
        input: tones,
        params: &[("spacing", 0.3), ("shift", 0.4), ("am_depth", 0.9)],
        fields: &[("vib_speed", "chorale")],
        ladspa: &[("Speed Mode", "1"), ("Tap Spacing", "0.3"), ("Tap Offset", "0.4"), ("AM Depth", "0.9")],
    },
    // Tremolo at the fast speed, a hot signal, the sides apart through Reflection, the Test band moved, a deep FM
    Case {
        name: "tremolo_hot",
        input: hot,
        params: &[
            ("mod_depth", 1.0),
            ("mic_distance", 0.2),
            ("reflection", 0.9),
            ("test", 0.6),
            ("spacing", 0.9),
            ("shift", 0.2),
            ("level_in", 4.0),
            ("level_out", 0.5),
        ],
        fields: &[("vib_speed", "tremolo")],
        ladspa: &[
            ("Speed Mode", "2"),
            ("FM Depth", "1"),
            ("Mic Distance", "0.2"),
            ("Reflection", "0.9"),
            ("Test", "0.6"),
            ("Tap Spacing", "0.9"),
            ("Tap Offset", "0.2"),
            ("Input Gain", "4"),
            ("Output Gain", "0.5"),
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
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(half_noise);
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The port's output over the case's input
fn port(case: &Case) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, value) in case.fields {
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
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/rotaryspeaker").join(format!("{name}.f32"));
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
        let mut line = format!("render <veal.so> RotarySpeaker 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
