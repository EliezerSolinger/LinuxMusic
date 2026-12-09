//! Calf Phaser against the original: the port renders each case of `CASES` and the reference (the C++ run by
//! `tools/ladspa-ab/render`, from the veal library) is in `tests/data/calf/phaser/`, see its README. The residue must be
//! at least 90 dB under the reference's peak, on every case.
//!
//! To write the input files and the renderer's command lines (for the references to be made again):
//! `LM_CALF_REFS_OUT=<dir> cargo test -p lm-plugins-effects --test calf_phaser write_references_inputs`.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

use lm_plugins_effects::calf::phaser::DESCRIPTOR;

lm_plugin::contract_tests!(lm_plugins_effects::calf::phaser::DESCRIPTOR, "calf-phaser");

const RATE: u32 = 48_000;
/// 0.1 s of stereo: the references stay small (38 KB a case, 300 KB a unit in all)
const FRAMES: usize = 4_800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// The settings the renderer is given for every port, at Calf's metadata.cpp defaults (the LADSPA hints differ), as
/// (the state's key, the renderer's port name). `Active` (Calf's switch, the rack's bypass here) is always 1, and
/// `Reset` is always 0 (the renderer keeps a value it is given, where a host clears a button).
const PORTS: [(&str, &str); 11] = [
    ("base_freq", "Center Freq"),
    ("mod_depth", "Mod depth"),
    ("mod_rate", "Mod rate"),
    ("feedback", "Feedback"),
    ("stages", "# Stages"),
    ("stereo", "Stereo phase"),
    ("amount", "Amount"),
    ("dry", "Dry Amount"),
    ("level_in", "Input Gain"),
    ("level_out", "Output Gain"),
    ("lfo", "LFO"),
];

/// The metadata.cpp defaults, by the state's key
const DEFAULTS: [(&str, f64); 12] = [
    ("base_freq", 1000.0),
    ("mod_depth", 4000.0),
    ("mod_rate", 0.1),
    ("feedback", 0.5),
    ("stages", 6.0),
    ("stereo", 180.0),
    ("reset", 0.0),
    ("amount", 0.5),
    ("dry", 1.0),
    ("level_in", 1.0),
    ("level_out", 1.0),
    ("lfo", 1.0),
];

/// The test signals: a tone on each side, a sweep, fixed-seed noise, noise near full scale
#[derive(Clone, Copy, Debug)]
enum Input {
    Tone,
    Sweep,
    Noise,
    Hot,
}

/// A case: its input, and the settings it changes from the defaults (the state's keys, in the state's units)
struct Case {
    name: &'static str,
    input: Input,
    params: &'static [(&'static str, f64)],
}

const CASES: [Case; 6] = [
    Case { name: "defaults", input: Input::Tone, params: &[] },
    Case {
        name: "sweep_lfo",
        input: Input::Sweep,
        params: &[
            ("base_freq", 400.0),
            ("mod_depth", 1200.0),
            ("mod_rate", 10.0),
            ("stages", 12.0),
            ("feedback", 0.9),
            ("amount", 1.0),
            ("dry", 0.5),
        ],
    },
    Case {
        name: "notch_stages",
        input: Input::Noise,
        params: &[
            ("stages", 4.0),
            ("feedback", -0.6),
            ("base_freq", 2000.0),
            ("mod_depth", 600.0),
            ("mod_rate", 3.0),
            ("amount", 2.0),
            ("dry", 1.0),
            ("stereo", 90.0),
            ("level_out", 0.5),
        ],
    },
    Case {
        name: "lfo_off",
        input: Input::Tone,
        params: &[("lfo", 0.0), ("stages", 2.0), ("stereo", 0.0), ("feedback", 0.0), ("base_freq", 2000.0)],
    },
    Case {
        name: "hot_full",
        input: Input::Hot,
        params: &[
            ("base_freq", 300.0),
            ("mod_depth", 2400.0),
            ("mod_rate", 3.0),
            ("stages", 8.0),
            ("feedback", 0.95),
            ("amount", 4.0),
            ("dry", 2.0),
            ("level_in", 4.0),
            ("level_out", 0.25),
            ("stereo", 270.0),
        ],
    },
    Case {
        name: "fast_min",
        input: Input::Tone,
        params: &[("mod_rate", 20.0), ("mod_depth", 50.0), ("stages", 1.0), ("stereo", 45.0)],
    },
];

/// Fixed-seed noise in [-1, 1)
struct Xorshift(u32);

impl Xorshift {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / 2_147_483_648.0 - 1.0
    }
}

/// The input of a case, stereo, `FRAMES` frames: the same on every run
fn make_input(input: Input) -> Vec<[f32; 2]> {
    let mut noise = (Xorshift(0x2468_ACE1), Xorshift(0x1357_9BDF));
    (0..FRAMES)
        .map(|n| {
            let t = n as f32 / RATE as f32;
            match input {
                Input::Tone => {
                    let l = 0.5 * (std::f32::consts::TAU * 1000.0 * t).sin();
                    let r = 0.5 * (std::f32::consts::TAU * 1500.0 * t + 1.0).sin();
                    [l, r]
                }
                Input::Sweep => {
                    // 20 Hz to 8 kHz over the case, the phase integrated
                    let tf = f64::from(t);
                    let total = FRAMES as f64 / f64::from(RATE);
                    let phase = std::f64::consts::TAU * (20.0 * tf + (8_000.0 - 20.0) * tf * tf / (2.0 * total));
                    let s = (0.5 * phase.sin()) as f32;
                    [s, 0.6 * s]
                }
                Input::Noise => [0.3 * noise.0.next(), 0.3 * noise.1.next()],
                Input::Hot => [0.9 * noise.0.next(), 0.9 * noise.1.next()],
            }
        })
        .collect()
}

thread_local! {
    static INPUT: RefCell<Vec<[f32; 2]>> = const { RefCell::new(Vec::new()) };
}

fn input_fn(frame: u64, ch: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.borrow().get(frame as usize).map_or(0.0, |f| f[ch.min(1)]))
}

/// The port's output for `input` with the case's settings (interleaved, stereo)
fn render(params: &[(&str, f64)], input: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let frames = input.len();
    INPUT.with(|i| *i.borrow_mut() = input);
    let mut bench = Bench::effect(processor, spec, 2, 0, input_fn);
    let out = bench.render(frames, 256, &[], false);
    out[0].iter().zip(&out[1]).map(|(l, r)| [*l, *r]).collect()
}

/// The renderer's settings of a case: every port, the defaults with the case's own on top
fn renderer_settings(case: &Case) -> Vec<(&'static str, String)> {
    let mut out = vec![("Active", "1".to_string()), ("Reset", "0".to_string())];
    for ((key, port), (dkey, dval)) in PORTS.iter().zip(DEFAULTS.iter().filter(|(k, _)| *k != "reset")) {
        assert_eq!(key, dkey);
        let value = case.params.iter().rev().find(|(k, _)| k == key).map_or(*dval, |(_, v)| *v);
        out.push((*port, format!("{value}")));
    }
    out
}

fn reference_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/phaser").join(format!("{name}.f32"))
}

fn read_f32(path: &Path) -> Vec<[f32; 2]> {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let flat: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    flat.chunks_exact(2).map(|c| [c[0], c[1]]).collect()
}

/// The residue of the port against the reference, in dB under the reference's peak
fn residue_db(port: &[[f32; 2]], reference: &[[f32; 2]]) -> f64 {
    assert_eq!(port.len(), reference.len());
    let peak = reference.iter().flatten().fold(0.0f64, |m, x| m.max(f64::from(x.abs())));
    let diff = port
        .iter()
        .zip(reference)
        .flat_map(|(p, r)| [(p[0] - r[0]).abs(), (p[1] - r[1]).abs()])
        .fold(0.0f64, |m, x| m.max(f64::from(x)));
    20.0 * (diff.max(1e-30) / peak).log10()
}

/// Each case, sample against sample, with the reference's residue at least 90 dB under its peak
#[test]
fn the_port_matches_the_original_on_every_case() {
    for case in &CASES {
        let port = render(case.params, make_input(case.input));
        let reference = read_f32(&reference_path(case.name));
        let peak = reference.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let db = residue_db(&port, &reference);
        eprintln!("phaser {}: residue {db:.1} dB (peak {peak:.4})", case.name);
        assert!(db <= -FLOOR_DB, "{}: residue {db:.1} dB", case.name);
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_CALF_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in &CASES {
        let bytes: Vec<u8> = make_input(case.input).iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
        fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
        let mut line = format!("render <veal.so> Phaser 48000 {0}.in.f32 {0}.f32", case.name);
        for (port, value) in renderer_settings(case) {
            line.push_str(&format!(" \"{port}={value}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
