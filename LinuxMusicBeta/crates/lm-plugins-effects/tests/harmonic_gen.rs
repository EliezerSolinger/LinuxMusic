//! Harmonic Generator against the originals: each mode is A/B'd with its own LADSPA plugin, run by `tools/ladspa-ab/render`
//! from the compiled plugins (`build/plugins/ladspa/`). The references are in `tests/data/harmonicgen/ab/`, their
//! command lines in the README there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_HARMONICGEN_REFS_OUT=<dir>` writes them (mono, as the
//! renderer reads them) and the renderer's command lines (`commands.txt`) for the references to be made again.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::harmonic_gen::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::harmonic_gen::DESCRIPTOR, "harmonicgen");

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (one channel, 4 bytes a sample; the sum of the cases under 300 KB)
const FRAMES: usize = 4800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// A hash of the frame into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xBF58_476D_1CE4_E5B9;
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence
fn burst(frame: u64) -> f32 {
    if frame < 2400 { 0.5 * noise(frame) } else { 0.0 }
}

/// A sine at 1 kHz, half scale
fn sine(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    (0.5 * (std::f64::consts::TAU * 1000.0 * t).sin()) as f32
}

/// A sweep from 20 Hz to 20 kHz over the piece, half scale
fn sweep(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = FRAMES as f64 / f64::from(RATE);
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// Continuous noise near full scale (a hot signal into the curves)
fn hot(frame: u64) -> f32 {
    0.9 * noise(frame)
}

/// One A/B case: its mode, its input, the port's settings (the state's keys, in the plugin's units), and the
/// renderer's settings (the LADSPA port names of that plugin), each given explicitly
struct Case {
    name: &'static str,
    /// the plugin's label in the renderer, and its shared object
    label: &'static str,
    so: &'static str,
    mode: &'static str,
    input: fn(u64) -> f32,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    Case {
        name: "harmonics_defaults",
        label: "harmonicGen",
        so: "harmonic_gen_1220.so",
        mode: "harmonics",
        input: burst,
        params: &[],
        ladspa: &[("Fundamental magnitude", "1"), ("2nd harmonic magnitude", "0.4"), ("3rd harmonic magnitude", "0.2")],
    },
    Case {
        name: "harmonics_sum_over_one",
        label: "harmonicGen",
        so: "harmonic_gen_1220.so",
        mode: "harmonics",
        input: sweep,
        params: &[("fundamental", 0.5), ("h2", -0.3), ("h3", 0.2), ("h5", 0.6), ("h7", 0.4)],
        ladspa: &[
            ("Fundamental magnitude", "0.5"),
            ("2nd harmonic magnitude", "-0.3"),
            ("3rd harmonic magnitude", "0.2"),
            ("5th harmonic magnitude", "0.6"),
            ("7th harmonic magnitude", "0.4"),
        ],
    },
    Case {
        name: "harmonics_sum_under_one",
        label: "harmonicGen",
        so: "harmonic_gen_1220.so",
        mode: "harmonics",
        input: sine,
        params: &[("fundamental", 0.3), ("h2", 0.0), ("h3", 0.0), ("h4", 0.2), ("h10", -0.1)],
        ladspa: &[
            ("Fundamental magnitude", "0.3"),
            ("2nd harmonic magnitude", "0"),
            ("3rd harmonic magnitude", "0"),
            ("4th harmonic magnitude", "0.2"),
            ("10th harmonic magnitude", "-0.1"),
        ],
    },
    Case {
        name: "harmonics_hot",
        label: "harmonicGen",
        so: "harmonic_gen_1220.so",
        mode: "harmonics",
        input: hot,
        params: &[("fundamental", 1.0), ("h2", 0.5), ("h3", 0.0), ("h10", 0.5)],
        ladspa: &[
            ("Fundamental magnitude", "1"),
            ("2nd harmonic magnitude", "0.5"),
            ("3rd harmonic magnitude", "0"),
            ("10th harmonic magnitude", "0.5"),
        ],
    },
    Case {
        name: "chebyshev_defaults",
        label: "chebstortion",
        so: "chebstortion_1430.so",
        mode: "chebyshev",
        input: sine,
        params: &[],
        ladspa: &[("Distortion", "1")],
    },
    Case {
        name: "chebyshev_hot",
        label: "chebstortion",
        so: "chebstortion_1430.so",
        mode: "chebyshev",
        input: hot,
        params: &[("distortion", 3.0)],
        ladspa: &[("Distortion", "3")],
    },
    Case {
        name: "chebyshev_low",
        label: "chebstortion",
        so: "chebstortion_1430.so",
        mode: "chebyshev",
        input: burst,
        params: &[("distortion", 0.5)],
        ladspa: &[("Distortion", "0.5")],
    },
];

/// The case's input as the renderer reads it: one channel of little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    (0..FRAMES as u64).flat_map(|frame| (case.input)(frame).to_le_bytes()).collect()
}

thread_local! {
    static INPUT: Cell<fn(u64) -> f32> = Cell::new(burst);
}

/// The port's output over an input, with the state's params and mode, on both sides of a stereo channel
fn run(input: fn(u64) -> f32, mode: &str, params: &[(&str, f64)]) -> Vec<Vec<f32>> {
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
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, _c, _| INPUT.with(|i| i.get())(f));
    bench.render(FRAMES, 256, &[], false)
}

/// The reference, read as the renderer wrote it: one channel of f32
fn reference(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/harmonicgen/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// Every mode's A/B: the largest difference of the port and the renderer, under 90 dB below the reference's peak;
/// and both sides of the port carry the same sound
#[test]
fn it_matches_its_original_on_every_case() {
    for case in CASES {
        let ours = run(case.input, case.mode, case.params);
        assert_eq!(ours[0], ours[1], "{}: the two sides differ", case.name);
        let theirs = reference(case.name);
        let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        assert_eq!(ours[0].len(), theirs.len(), "{}", case.name);
        let worst = ours[0].iter().zip(&theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        let residue = 20.0 * (f64::from(worst) / f64::from(peak)).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -FLOOR_DB, "{}: residue {residue} dB", case.name);
    }
}

/// Each mode is audible at its defaults: the output differs from the input by a fifth of its level or more
#[test]
fn each_mode_is_audible_at_its_defaults() {
    for mode in ["harmonics", "chebyshev"] {
        let out = run(sine, mode, &[]);
        let (mut err, mut level) = (0.0f64, 0.0f64);
        for (frame, y) in out[0].iter().enumerate() {
            let x = f64::from(sine(frame as u64));
            err += (f64::from(*y) - x).powi(2);
            level += x * x;
        }
        let ratio = (err / level).sqrt();
        println!("{mode}: defaults change the sine by {ratio:.3} of its level");
        assert!(ratio > 0.2, "{mode}: inaudible at its defaults ({ratio})");
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_HARMONICGEN_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line = format!(
            "render /Users/castrot1/Desktop/LinuxMusic/build/plugins/ladspa/{so} {label} 48000 {name}.in.f32 {name}.f32",
            so = case.so,
            label = case.label,
            name = case.name
        );
        for (k, v) in case.ladspa {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The output of a stereo unit on an input, with the state's params and mode and parameter events
fn render_events(input: fn(u64) -> f32, mode: &str, params: &[(&str, f64)], events: &[Timed], frames: usize) -> Vec<Vec<f32>> {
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
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, _c, _| INPUT.with(|i| i.get())(f));
    bench.render(frames, 256, events, false)
}

/// The largest sample step of a signal, from frame `from` on
fn largest_step(x: &[f32], from: usize) -> f32 {
    x[from..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max)
}

/// A knob turned over a tone glides: the largest sample step after the turn is no more than the steady output's own
/// (on either setting, 10 % margin). Stepping the curve at the turn gives a step the tone does not have
#[test]
fn a_turned_knob_glides() {
    const AT: usize = 24_012;
    const FRAMES: usize = 36_000;
    const SETTLED: usize = 4_800;
    // (mode, the knob's index, its key, its new value)
    let turns: [(&str, usize, &str, f64); 5] = [
        ("harmonics", 0, "fundamental", 0.2),
        ("harmonics", 1, "h2", -0.6),
        ("harmonics", 2, "h3", 0.9),
        ("chebyshev", 10, "distortion", 3.0),
        ("chebyshev", 10, "distortion", 0.0),
    ];
    for (mode, index, key, value) in turns {
        let before = render_events(sine, mode, &[], &[], FRAMES);
        let after = render_events(sine, mode, &[(key, value)], &[], FRAMES);
        let turned = render_events(sine, mode, &[], &[Timed::new(AT as u64, EventKind::Param { index: index as u32, value: value as f32 })], FRAMES);
        let steady = largest_step(&before[0], SETTLED).max(largest_step(&after[0], SETTLED));
        let worst = largest_step(&turned[0], SETTLED);
        println!("{mode} {key}={value}: turned {worst:.5}, steady {steady:.5}");
        assert!(worst <= 1.1 * steady, "{mode} {key}={value}: a step of {worst} against the steady {steady}");
    }
}
