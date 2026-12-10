//! Calf Analyzer against the original: its audio passes untouched, so the port's output is bit-identical to its input,
//! and to the original's output (rendered by `tools/ladspa-ab/render` from the veal library, in
//! `tests/data/calf/analyzer/`, see its README). Its analysis (the frame) is proved in the unit's own tests
//! (`src/calf/analyzer.rs`), where the frame can be read.
//!
//! To write the input files and the renderer's command lines (for the references to be made again):
//! `LM_CALF_REFS_OUT=<dir> cargo test -p lm-plugins-effects --test calf_analyzer write_references_inputs`.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

use lm_plugins_effects::calf::analyzer::DESCRIPTOR;

lm_plugin::contract_tests!(lm_plugins_effects::calf::analyzer::DESCRIPTOR, "calf-analyzer");

const RATE: u32 = 48_000;
/// 0.1 s of stereo: the references stay small (38 KB a case)
const FRAMES: usize = 4_800;

/// The renderer's ports, in the order of the cases' settings (the renderer's name, the state's key, the default the
/// metadata gives). The renderer takes the values by name.
const PORTS: [(&str, &str, f64); 17] = [
    ("Analyzer Level", "analyzer_level", 1.25),
    ("Analyzer Mode", "analyzer_mode", 0.0),
    ("Analyzer Scale", "analyzer_scale", 0.0),
    ("Analyzer Post FFT", "analyzer_post", 0.0),
    ("Analyzer View", "analyzer_view", 1.0),
    ("Analyzer Smoothing", "analyzer_smoothing", 1.0),
    ("Analyzer Windowing", "analyzer_windowing", 2.0),
    ("Analyzer Accuracy", "analyzer_accuracy", 7.0),
    ("Analyzer Speed", "analyzer_speed", 15.0),
    ("Analyzer Display", "analyzer_display", 1.0),
    ("Analyzer Hold", "analyzer_hold", 0.0),
    ("Analyzer Freeze", "analyzer_freeze", 0.0),
    ("Gonio Mode", "gonio_mode", 1.0),
    ("Gonio Fade Active", "gonio_use_fade", 1.0),
    ("Gonio Fade", "gonio_fade", 0.5),
    ("Gonio Accuracy", "gonio_accuracy", 4.0),
    ("Gonio Display", "gonio_display", 1.0),
];

/// The test signals: fixed-seed noise and noise near full scale, a sweep
#[derive(Clone, Copy, Debug)]
enum Input {
    Noise,
    Hot,
    Sweep,
}

/// A case: its input and the settings it changes (the state's keys: a choice as its key, a number as its value)
struct Case {
    name: &'static str,
    input: Input,
    text: &'static [(&'static str, &'static str)],
    params: &'static [(&'static str, f64)],
}

const CASES: [Case; 3] = [
    Case { name: "defaults", input: Input::Noise, text: &[], params: &[] },
    Case {
        name: "spectralizer_hold",
        input: Input::Hot,
        text: &[("analyzer_mode", "spectralizer_colored_stereo"), ("analyzer_smoothing", "transition")],
        params: &[("analyzer_hold", 1.0), ("analyzer_speed", 4.0), ("analyzer_accuracy", 8.0)],
    },
    Case {
        name: "difference_freeze",
        input: Input::Sweep,
        text: &[("analyzer_mode", "stereo_difference"), ("analyzer_view", "cubic_splines"), ("gonio_mode", "fields")],
        params: &[("analyzer_freeze", 1.0), ("analyzer_level", 1.9), ("gonio_fade", 0.2)],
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
        .map(|n| match input {
            Input::Noise => [0.3 * noise.0.next(), 0.3 * noise.1.next()],
            Input::Hot => [0.95 * noise.0.next(), 1.6 * noise.1.next()],
            Input::Sweep => {
                let tf = n as f64 / f64::from(RATE);
                let total = FRAMES as f64 / f64::from(RATE);
                let phase = std::f64::consts::TAU * (20.0 * tf + (8_000.0 - 20.0) * tf * tf / (2.0 * total));
                let s = (0.5 * phase.sin()) as f32;
                [s, 0.6 * s]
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

/// The state of a case: its choices and its numbers on top of the defaults
fn state_of(text: &[(&str, &str)], params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(*key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, value) in text {
        state = state.with(key, Value::text(*value));
    }
    state
}

/// The port's output for `input` with the case's settings, on a channel of `channels` (interleaved as the outputs)
fn render(
    text: &[(&str, &str)],
    params: &[(&str, f64)],
    channels: u16,
    input: Vec<[f32; 2]>,
    block: usize,
) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state_of(text, params);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let frames = input.len();
    INPUT.with(|i| *i.borrow_mut() = input);
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input_fn);
    bench.render(frames, block, &[], false)
}

fn reference_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/analyzer").join(format!("{name}.f32"))
}

fn read_f32(path: &Path) -> Vec<[f32; 2]> {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let flat: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    flat.chunks_exact(2).map(|c| [c[0], c[1]]).collect()
}

/// Each case: the port's audio is the input bit for bit, and the original's (the reference) too, at every block size
#[test]
fn the_audio_passes_bit_for_bit_as_the_original_passes_it() {
    for case in &CASES {
        let input = make_input(case.input);
        let reference = read_f32(&reference_path(case.name));
        assert_eq!(reference.len(), input.len(), "{}", case.name);
        assert!(reference.iter().zip(&input).all(|(r, i)| r == i), "{}: the reference is not the input", case.name);
        for block in [1usize, 7, 256, 1000] {
            let out = render(case.text, case.params, 2, input.clone(), block);
            let port: Vec<[f32; 2]> = out[0].iter().zip(&out[1]).map(|(l, r)| [*l, *r]).collect();
            assert!(port.len() == input.len(), "{}: {} frames", case.name, port.len());
            for (n, (p, i)) in port.iter().zip(&input).enumerate() {
                assert!(
                    p[0].to_bits() == i[0].to_bits() && p[1].to_bits() == i[1].to_bits(),
                    "{} block {block} frame {n}: {p:?} against {i:?}",
                    case.name
                );
            }
        }
    }
}

/// The mono channel: one signal in and out, the same as the mean of the sides of a stereo channel that carries it
#[test]
fn a_mono_channel_passes_the_signal_untouched() {
    let input: Vec<[f32; 2]> = make_input(Input::Noise).iter().map(|f| [f[0], f[0]]).collect();
    let out = render(&[], &[], 1, input.clone(), 256);
    assert_eq!(out.len(), 1);
    // (the signal on both sides: its mean is the signal, bit for bit)
    for (n, (p, i)) in out[0].iter().zip(&input).enumerate() {
        assert_eq!(p.to_bits(), i[0].to_bits(), "frame {n}");
    }
}

/// Writes the inputs (stereo, interleaved little-endian f32) and the renderer's command lines, behind an env var
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_CALF_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in &CASES {
        let bytes: Vec<u8> = make_input(case.input).iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
        fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
        let mut line = format!("render <veal.so> Analyzer 48000 {0}.in.f32 {0}.f32", case.name);
        for (port, key, default) in PORTS {
            let text = case.text.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
            let value = match text {
                Some(v) => choice_index(key, v).to_string(),
                None => {
                    let v = case.params.iter().rev().find(|(k, _)| *k == key).map_or(default, |(_, v)| *v);
                    format!("{v}")
                }
            };
            line.push_str(&format!(" \"{port}={value}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The index of a choice's key, as the renderer's port takes it (Calf's order of the choices)
fn choice_index(key: &str, value: &str) -> usize {
    let list: &[&str] = match key {
        "analyzer_mode" => &[
            "analyzer_average",
            "analyzer_left",
            "analyzer_right",
            "analyzer_stereo",
            "stereo_image",
            "stereo_difference",
            "spectralizer_average",
            "spectralizer_left",
            "spectralizer_right",
            "spectralizer_colored_stereo",
            "spectralizer_parallel_stereo",
        ],
        "analyzer_view" => &["bars", "lines", "cubic_splines"],
        "analyzer_smoothing" => &["off", "falling", "transition"],
        "gonio_mode" => &["small_dots", "medium_dots", "big_dots", "fields", "lines_high_cpu"],
        _ => &[],
    };
    list.iter().position(|k| *k == value).expect("a choice of the port")
}
