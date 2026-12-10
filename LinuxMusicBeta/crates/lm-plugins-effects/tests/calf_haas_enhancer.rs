//! Calf Haas Stereo Enhancer against the original: the port renders each case of `CASES` and the reference (Calf's own
//! C++, run by `tools/ladspa-ab/render` from the veal library) is in `tests/data/calf/haasenhancer/`, its command lines
//! in the README there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_CALF_REFS_OUT=<dir> cargo test -p lm-plugins-effects --test
//! calf_haas_enhancer write_references_inputs` writes them and the renderer's command lines (`commands.txt`) for the
//! references to be made again.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::haas_enhancer::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::calf::haas_enhancer::DESCRIPTOR, "calf-haasenhancer");

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (two channels, 4 bytes a sample, the cases well under 300 KB)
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

/// A sweep from 20 Hz to 20 kHz over the piece, the same on both sides (the sides differ only by what the unit adds)
fn sweep(frame: u64, _ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = FRAMES as f64 / f64::from(RATE);
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// Continuous noise near full scale (a hot signal into the delay line)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// A sine on each side, a different pitch on each (so the sides differ and the side signal is never zero)
fn sine(frame: u64, ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let hz = if ch == 0 { 1000.0 } else { 1500.0 };
    (0.5 * (std::f64::consts::TAU * hz * t + ch as f64).sin()) as f32
}

/// One A/B case: its input, the port's settings (the state's keys, in Calf's units), the choices by key, and the
/// renderer's settings (the LADSPA port names, each given explicitly)
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
    ladspa: &'static [(&'static str, &'static str)],
}

/// Every port set explicitly, at Calf's metadata defaults (the choice as the renderer's index)
const DEFAULTS: &[(&str, &str)] = &[
    ("Bypass", "0"),
    ("Input Gain", "1"),
    ("Output Gain", "1"),
    ("Side Gain", "1"),
    ("Middle source", "2"),
    ("Middle phase", "0"),
    ("Left Delay", "2.05"),
    ("Left Balance", "-1"),
    ("Left Gain", "1"),
    ("Left Phase", "0"),
    ("Right Delay", "2.12"),
    ("Right Balance", "1"),
    ("Right Gain", "1"),
    ("Right Phase", "1"),
];

/// The choice at its default (the state's key)
const FIELD_DEFAULTS: &[(&str, &str)] = &[("m_source", "mid_l_r")];

/// The renderer's settings of a case: the defaults with the case's own on top (the last of a name wins)
fn ladspa_settings(case: &Case) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&str, &str)> = DEFAULTS.to_vec();
    for (k, v) in case.ladspa {
        out.retain(|(name, _)| name != k);
        out.push((k, v));
    }
    out
}

/// The port's settings of a case: the state's numbers and the choice (the defaults with the case's own on top)
fn settings(case: &Case) -> (Vec<(&'static str, f64)>, Vec<(&'static str, &'static str)>) {
    let mut fields: Vec<(&'static str, &'static str)> = FIELD_DEFAULTS.to_vec();
    for &(k, v) in case.fields {
        fields.retain(|(name, _)| *name != k);
        fields.push((k, v));
    }
    (case.params.to_vec(), fields)
}

const CASES: &[Case] = &[
    Case { name: "defaults", input: burst, params: &[], fields: &[], ladspa: &[] },
    Case {
        name: "left_source_phased",
        input: sweep,
        params: &[
            ("level_in", 0.5),
            ("level_out", 2.0),
            ("s_gain", 3.0),
            ("m_phase", 1.0),
            ("s_delay1", 0.5),
            ("s_balance1", 0.3),
            ("s_gain1", 0.5),
            ("s_phase1", 1.0),
            ("s_delay2", 5.0),
            ("s_balance2", -0.6),
            ("s_gain2", 2.0),
            ("s_phase2", 0.0),
        ],
        fields: &[("m_source", "left")],
        ladspa: &[
            ("Input Gain", "0.5"),
            ("Output Gain", "2"),
            ("Side Gain", "3"),
            ("Middle source", "0"),
            ("Middle phase", "1"),
            ("Left Delay", "0.5"),
            ("Left Balance", "0.3"),
            ("Left Gain", "0.5"),
            ("Left Phase", "1"),
            ("Right Delay", "5"),
            ("Right Balance", "-0.6"),
            ("Right Gain", "2"),
            ("Right Phase", "0"),
        ],
    },
    Case {
        name: "hot_right_10ms",
        input: hot,
        params: &[
            ("level_in", 4.0),
            ("level_out", 0.5),
            ("s_gain", 8.0),
            ("s_delay1", 10.0),
            ("s_delay2", 0.0),
        ],
        fields: &[("m_source", "right")],
        ladspa: &[
            ("Input Gain", "4"),
            ("Output Gain", "0.5"),
            ("Side Gain", "8"),
            ("Middle source", "1"),
            ("Left Delay", "10"),
            ("Right Delay", "0"),
        ],
    },
    Case {
        name: "sine_side_equal_taps",
        input: sine,
        params: &[("s_delay1", 1.0), ("s_delay2", 1.0), ("s_balance1", 0.0), ("s_balance2", 0.0), ("s_gain1", 0.25)],
        fields: &[("m_source", "side_l_r")],
        ladspa: &[
            ("Middle source", "3"),
            ("Left Delay", "1"),
            ("Right Delay", "1"),
            ("Left Balance", "0"),
            ("Right Balance", "0"),
            ("Left Gain", "0.25"),
        ],
    },
];

thread_local! {
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(burst);
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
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

/// The port's output over the case's input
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

/// The references, read as the renderer wrote them: interleaved f32, split into the two sides
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/haasenhancer").join(format!("{name}.f32"));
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
        let mut line = format!("render <veal.so> HaasEnhancer 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
