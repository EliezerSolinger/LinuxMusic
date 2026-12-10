//! Calf Equalizer 30 Band against the original: the port renders each case of `CASES` and the reference (Calf's own C++,
//! run by `tools/ladspa-ab/render` from the veal library) is in `tests/data/calf/equalizer30band/`, its command lines in
//! the README there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_CALF_REFS_OUT=<dir>` writes them and the renderer's command
//! lines (`commands.txt`) for the references to be made again.
//!
//! The filter type of a case changes the sound from the switcher's crossfade on: the previous type runs for the first
//! 5000 samples (the ramp down), the chosen one after it. The Butterworth case runs the whole crossfade (12032 frames);
//! the others run it to its middle and a little past, so the chosen filter sounds at the end of their cases.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::equalizer30::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::calf::equalizer30::DESCRIPTOR, "calf-equalizer30band");

const RATE: u32 = 48_000;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// The filters' keys, in Calf's order (the renderer's index of a choice is its place here)
const FILTER_KEYS: [&str; 4] = ["butterworth", "chebyshev_1", "chebyshev_2", "elliptic"];
/// The link modes' keys, in Calf's order
const LINK_KEYS: [&str; 3] = ["individual_stereo", "linked_l_l_r", "linked_r_l_r"];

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

/// A sweep from 20 Hz to 20 kHz over 0.25 s, the same on both sides
fn sweep(frame: u64, _ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = 0.25;
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// Continuous noise at 0.4 of full scale
fn moderate_noise(frame: u64, ch: usize) -> f32 {
    0.4 * noise(frame, ch)
}

/// Continuous noise near full scale (a hot signal into the bands)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// One A/B case: its input and length, the port's settings (the state's keys, in Calf's units), the choice fields by
/// key. The renderer takes the same settings by the LADSPA names (see [`ladspa_name`]); what a case does not set is at
/// the metadata.cpp defaults, which the renderer's hints also give.
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    frames: usize,
    params: &'static [(&'static str, f64)],
    choices: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    // the default type, every band's gain and the whole crossfade (its ramp down to zero, then up to one)
    Case {
        name: "butterworth_ramp",
        input: sweep,
        frames: 12_032,
        params: &[
            ("gain11", 0.5),
            ("gain15", -0.5),
            ("gain120", 1.0),
            ("gain130", -1.0),
            ("gain21", 0.25),
            ("gain25", -0.75),
            ("gainscale2", 12.0),
            ("level_out", 0.8),
        ],
        choices: &[],
    },
    Case {
        name: "chebyshev1_linked_left",
        input: moderate_noise,
        frames: 7_680,
        params: &[("gain13", 0.8), ("gain18", -0.4), ("gain22", 0.9), ("gainscale1", 24.0), ("level_out", 0.7)],
        choices: &[("filters", "chebyshev_1"), ("linked", "linked_l_l_r")],
    },
    Case {
        name: "elliptic_individual",
        input: moderate_noise,
        frames: 7_680,
        params: &[
            ("level_in", 2.0),
            ("gain15", 0.6),
            ("gain16", -0.6),
            ("gain21", 0.9),
            ("gain225", -0.9),
            ("gainscale2", 30.0),
        ],
        choices: &[("filters", "elliptic"), ("linked", "individual_stereo")],
    },
    Case {
        name: "chebyshev2_linked_right",
        input: hot,
        frames: 7_680,
        params: &[("gain24", 1.0), ("gain226", -1.0), ("gainscale2", 12.0)],
        choices: &[("filters", "chebyshev_2"), ("linked", "linked_r_l_r")],
    },
];

/// The renderer's name of a knob (the LADSPA port names of Calf's metadata)
fn ladspa_name(key: &str) -> String {
    match key {
        "level_in" => "In Level".to_owned(),
        "level_out" => "Out Level".to_owned(),
        "gainscale1" => "Gain scale 1".to_owned(),
        "gainscale2" => "Gain scale 2".to_owned(),
        _ => format!("Gain {}", &key[4..]),
    }
}

fn index_of(keys: &[&str], key: &str) -> usize {
    keys.iter().position(|k| *k == key).unwrap_or_else(|| panic!("no choice {key}"))
}

/// The renderer's settings of a case: the bypass off, the choices by their index, and the case's own values
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    let mut out = vec![("Bypass".to_owned(), "0".to_owned())];
    for (key, choice) in case.choices {
        let (name, index) = match *key {
            "filters" => ("Filters Type", index_of(&FILTER_KEYS, choice)),
            _ => ("Link Mode", index_of(&LINK_KEYS, choice)),
        };
        out.push((name.to_owned(), index.to_string()));
    }
    for (key, value) in case.params {
        out.push((ladspa_name(key), format!("{value}")));
    }
    out
}

thread_local! {
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(burst);
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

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

/// The port's output over the case's input
fn port(case: &Case) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, choice) in case.choices {
        state = state.with(key, Value::text(*choice));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| case_input_of(f, c));
    bench.render(case.frames, 256, &[], false)
}

/// The references, read as the renderer wrote them: interleaved f32, split into the two sides
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/equalizer30band").join(format!("{name}.f32"));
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
        let mut line = format!("render <veal.so> Equalizer30Band 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
