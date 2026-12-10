//! Calf Stereo Tools against the original: the port renders each case of `CASES` and the reference (the C++ run by
//! `tools/ladspa-ab/render`, from the veal library) is in `tests/data/calf/stereotools/`, see its README. The residue must
//! be at least 90 dB under the reference's peak, on every case.
//!
//! To write the input files and the renderer's command lines (for the references to be made again):
//! `LM_CALF_REFS_OUT=<dir> cargo test -p lm-plugins-effects --test calf_stereo_tools write_references_inputs`.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

use lm_plugins_effects::calf::stereo_tools::DESCRIPTOR;

lm_plugin::contract_tests!(lm_plugins_effects::calf::stereo_tools::DESCRIPTOR, "calf-stereotools");

const RATE: u32 = 48_000;
/// 0.1 s of stereo: the references stay small (38 KB a case)
const FRAMES: usize = 4_800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// Calf's Mode choices, in its order (the port's keys; the renderer takes the index)
const MODE_KEYS: [&str; 7] = [
    "lr_lr_stereo_default",
    "lr_ms_stereo_to_mid_side",
    "ms_lr_mid_side_to_stereo",
    "lr_ll_mono_left_channel",
    "lr_rr_mono_right_channel",
    "lr_l_r_mono_sum_l_r",
    "lr_rl_stereo_flip_channels",
];

/// The settings the renderer is given for every port, at Calf's metadata.cpp defaults, as (the state's key, the
/// renderer's port name). The renderer's "Mode" is the index of the choice.
const PORTS: [(&str, &str); 17] = [
    ("level_in", "Input Gain"),
    ("level_out", "Output Gain"),
    ("balance_in", "Balance In"),
    ("balance_out", "Balance Out"),
    ("softclip", "Softclip"),
    ("mutel", "Mute L"),
    ("muter", "Mute R"),
    ("phasel", "Phase L"),
    ("phaser", "Phase R"),
    ("slev", "S Level"),
    ("sbal", "S Bal"),
    ("mlev", "M Level"),
    ("mpan", "M Pan"),
    ("stereo_base", "Stereo Base"),
    ("delay", "Delay"),
    ("sc_level", "S/C Level"),
    ("stereo_phase", "Stereo Phase"),
];

/// The metadata.cpp defaults, by the state's key
const DEFAULTS: [(&str, f64); 17] = [
    ("level_in", 1.0),
    ("level_out", 1.0),
    ("balance_in", 0.0),
    ("balance_out", 0.0),
    ("softclip", 0.0),
    ("mutel", 0.0),
    ("muter", 0.0),
    ("phasel", 0.0),
    ("phaser", 0.0),
    ("slev", 1.0),
    ("sbal", 0.0),
    ("mlev", 1.0),
    ("mpan", 0.0),
    ("stereo_base", 0.0),
    ("delay", 0.0),
    ("sc_level", 1.0),
    ("stereo_phase", 0.0),
];

/// The test signals: a tone on each side, a sweep, fixed-seed noise, noise near full scale
#[derive(Clone, Copy, Debug)]
enum Input {
    Tone,
    Sweep,
    Noise,
    Hot,
}

/// A case: its input, its Mode (an index of `MODE_KEYS`), and the settings it changes from the defaults (the state's
/// keys, in the state's units)
struct Case {
    name: &'static str,
    input: Input,
    mode: usize,
    params: &'static [(&'static str, f64)],
}

const CASES: [Case; 6] = [
    Case { name: "defaults", input: Input::Tone, mode: 0, params: &[] },
    Case {
        name: "mid_side",
        input: Input::Noise,
        mode: 1,
        params: &[("slev", 0.5), ("sbal", 0.25), ("mlev", 2.0), ("mpan", -0.3)],
    },
    Case {
        name: "ms_to_lr",
        input: Input::Noise,
        mode: 2,
        params: &[("slev", 3.0), ("mlev", 0.5), ("sbal", -0.5), ("mpan", 0.4)],
    },
    Case {
        name: "delay_base_phase",
        input: Input::Noise,
        mode: 0,
        params: &[
            ("delay", 5.0),
            ("stereo_base", -0.7),
            ("stereo_phase", 73.0),
            ("balance_in", -0.4),
            ("balance_out", 0.3),
            ("sbal", 0.2),
            ("mpan", -0.5),
        ],
    },
    Case {
        name: "softclip_hot",
        input: Input::Hot,
        mode: 6,
        params: &[
            ("delay", -6.685),
            ("softclip", 1.0),
            ("sc_level", 10.0),
            ("phaser", 1.0),
            ("level_in", 4.0),
            ("level_out", 0.5),
            ("mpan", 0.5),
        ],
    },
    Case {
        name: "sweep_mono_sum",
        input: Input::Sweep,
        mode: 5,
        params: &[("delay", 10.0), ("stereo_base", 1.0), ("mutel", 1.0), ("phasel", 1.0), ("level_out", 2.0)],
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
                    // 20 Hz to 8 kHz over the case, the phase integrated; the right side a little lower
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
fn render(case: &Case, input: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(MODE_KEYS[case.mode]));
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
    let mut out = vec![("Mode", case.mode.to_string())];
    for ((key, port), (dkey, dval)) in PORTS.iter().zip(DEFAULTS.iter()) {
        assert_eq!(key, dkey);
        let value = case.params.iter().rev().find(|(k, _)| k == key).map_or(*dval, |(_, v)| *v);
        // Calf reads its delay line back half the frames its milliseconds say: its Delay is set to twice the port's
        // value, which gives the port's delay of the milliseconds shown (see the header of stereo_tools.rs)
        let value = if *key == "delay" { 2.0 * value } else { value };
        out.push((*port, format!("{value}")));
    }
    out
}

fn reference_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/stereotools").join(format!("{name}.f32"))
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
        let port = render(case, make_input(case.input));
        let reference = read_f32(&reference_path(case.name));
        let peak = reference.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let db = residue_db(&port, &reference);
        eprintln!("stereotools {}: residue {db:.1} dB (peak {peak:.4})", case.name);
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
        let mut line = format!("render <veal.so> StereoTools 48000 {0}.in.f32 {0}.f32", case.name);
        for (port, value) in renderer_settings(case) {
            line.push_str(&format!(" \"{port}={value}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The mono channel (one signal in and out, the sides the same, the knobs that set them apart at rest) is the mean of
/// the stereo channel with the same signal on both sides, at the defaults and on a matrix mode; and a mono channel
/// rests the knobs that set the sides apart, whatever they are set to (what the mono test asserts for every effect, run
/// here for this unit alone)
#[test]
fn the_mono_channel_is_the_fold_of_the_stereo_one() {
    fn run(channels: u16, mode: &str, params: &[(&str, f64)]) -> Vec<Vec<f32>> {
        let d = &DESCRIPTOR;
        let registry = Registry::new(&[d]).unwrap();
        let mut p = Value::empty_object();
        for (key, value) in params {
            p = p.with(key, Value::real(*value).unwrap());
        }
        let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
        let complete = registry.complete(d.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels, offline: false };
        let processor = registry.build(d.id, &state, &cx).unwrap();
        let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, |frame, _ch, rate| {
            let t = frame as f32 / rate as f32;
            0.5 * (t * 440.0 * std::f32::consts::TAU).sin() * (0.6 + 0.4 * (t * 7.0 * std::f32::consts::TAU).sin())
        });
        bench.render(2048, 256, &[], false)
    }
    // (the mode, the mono channel's settings, the stereo channel's settings): on the mono channel the knobs that set
    // the sides apart are at rest, so the stereo channel that is compared with it has them at rest too
    let cases: [(&str, &[(&str, f64)], &[(&str, f64)]); 3] = [
        ("lr_lr_stereo_default", &[], &[]),
        ("lr_ms_stereo_to_mid_side", &[("slev", 0.5), ("mlev", 2.0)], &[("slev", 0.5), ("mlev", 2.0)]),
        (
            "lr_lr_stereo_default",
            &[("balance_in", 0.5), ("stereo_phase", 90.0), ("delay", 4.0), ("mpan", 0.5), ("stereo_base", 0.6)],
            &[],
        ),
    ];
    for (mode, mono_params, stereo_params) in cases {
        let mono = run(1, mode, mono_params);
        let stereo = run(2, mode, stereo_params);
        let fold: Vec<f32> = stereo[0].iter().zip(&stereo[1]).map(|(l, r)| 0.5 * (l + r)).collect();
        let (a, b) = (
            (mono[0].iter().map(|x| x * x).sum::<f32>() / 2048.0).sqrt(),
            (fold.iter().map(|x| x * x).sum::<f32>() / 2048.0).sqrt(),
        );
        assert!((a - b).abs() <= 0.1 * b.max(1e-3), "{mode} {mono_params:?}: mono {a}, the stereo fold {b}");
        let worst = mono[0].iter().zip(&fold).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        assert!(worst < 0.02, "{mode} {mono_params:?}: {worst}");
    }
}
