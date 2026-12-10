//! Valve Warmth against the originals: each mode is A/B'd with its own LADSPA plugin, run by `tools/ladspa-ab/render`
//! from the compiled plugins (`build/plugins/ladspa/`). The references are in `tests/data/valvewarmth/ab/`, their
//! command lines in the README there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_VALVEWARMTH_REFS_OUT=<dir>` writes them (mono, as the
//! renderer reads them) and the renderer's command lines (`commands.txt`) for the references to be made again.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::valve_warmth::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::valve_warmth::DESCRIPTOR, "valvewarmth");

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
        name: "overdrive_defaults",
        label: "foverdrive",
        so: "foverdrive_1196.so",
        mode: "overdrive",
        input: burst,
        params: &[],
        ladspa: &[],
    },
    Case {
        name: "overdrive_drive3",
        label: "foverdrive",
        so: "foverdrive_1196.so",
        mode: "overdrive",
        input: sweep,
        params: &[("drive", 3.0)],
        ladspa: &[("Drive level", "3")],
    },
    Case {
        name: "sigmoid_defaults",
        label: "tap_sigmoid",
        so: "tap_sigmoid.so",
        mode: "sigmoid",
        input: burst,
        params: &[],
        ladspa: &[],
    },
    Case {
        name: "sigmoid_gains",
        label: "tap_sigmoid",
        so: "tap_sigmoid.so",
        mode: "sigmoid",
        input: hot,
        params: &[("preGain", 12.0), ("postGain", -6.0)],
        ladspa: &[("Pre Gain [dB]", "12"), ("Post Gain [dB]", "-6")],
    },
    Case {
        name: "sigmoid_quiet",
        label: "tap_sigmoid",
        so: "tap_sigmoid.so",
        mode: "sigmoid",
        input: sine,
        params: &[("preGain", -20.0), ("postGain", 6.0)],
        ladspa: &[("Pre Gain [dB]", "-20"), ("Post Gain [dB]", "6")],
    },
    Case {
        name: "tube_defaults",
        label: "tap_tubewarmth",
        so: "tap_tubewarmth.so",
        mode: "tubeWarmth",
        input: sine,
        params: &[],
        ladspa: &[],
    },
    Case {
        name: "tube_hot",
        label: "tap_tubewarmth",
        so: "tap_tubewarmth.so",
        mode: "tubeWarmth",
        input: hot,
        params: &[("tubeDrive", 10.0), ("tubeBlend", -10.0)],
        ladspa: &[("Drive", "10"), ("Tape--Tube Blend", "-10")],
    },
    Case {
        name: "tube_low",
        label: "tap_tubewarmth",
        so: "tap_tubewarmth.so",
        mode: "tubeWarmth",
        input: burst,
        params: &[("tubeDrive", 0.5), ("tubeBlend", 0.0)],
        ladspa: &[("Drive", "0.5"), ("Tape--Tube Blend", "0")],
    },
    Case {
        name: "valve_defaults",
        label: "valve",
        so: "valve_1209.so",
        mode: "valve",
        input: burst,
        params: &[],
        ladspa: &[],
    },
    Case {
        name: "valve_driven",
        label: "valve",
        so: "valve_1209.so",
        mode: "valve",
        input: sine,
        params: &[("valveLevel", 0.5), ("valveCharacter", 0.8)],
        ladspa: &[("Distortion level", "0.5"), ("Distortion character", "0.8")],
    },
    Case {
        name: "valve_hot",
        label: "valve",
        so: "valve_1209.so",
        mode: "valve",
        input: hot,
        params: &[("valveLevel", 0.2), ("valveCharacter", 1.0)],
        ladspa: &[("Distortion level", "0.2"), ("Distortion character", "1")],
    },
    Case {
        name: "rect_defaults",
        label: "valveRect",
        so: "valve_rect_1405.so",
        mode: "valveRect",
        input: sweep,
        params: &[],
        ladspa: &[],
    },
    Case {
        name: "rect_sag",
        label: "valveRect",
        so: "valve_rect_1405.so",
        mode: "valveRect",
        input: hot,
        params: &[("sag", 1.0), ("rectDistortion", 1.0)],
        ladspa: &[("Sag level", "1"), ("Distortion", "1")],
    },
    Case {
        name: "rect_mid",
        label: "valveRect",
        so: "valve_rect_1405.so",
        mode: "valveRect",
        input: burst,
        params: &[("sag", 0.5), ("rectDistortion", 0.3)],
        ladspa: &[("Sag level", "0.5"), ("Distortion", "0.3")],
    },
];

/// The case's input as the renderer reads it: one channel of little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    (0..FRAMES as u64).flat_map(|frame| (case.input)(frame).to_le_bytes()).collect()
}

thread_local! {
    static INPUT: Cell<fn(u64) -> f32> = Cell::new(burst);
}

/// The port's output over the case's input, on both sides of a stereo channel (the same signal on each)
fn port(case: &Case) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(case.mode));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, _c, _| INPUT.with(|i| i.get())(f));
    bench.render(FRAMES, 256, &[], false)
}

/// The reference, read as the renderer wrote it: one channel of f32
fn reference(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/valvewarmth/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// Every mode's A/B: the largest difference of the port and the renderer, under 90 dB below the reference's peak;
/// and both sides of the port carry the same sound
#[test]
fn it_matches_its_original_on_every_case() {
    for case in CASES {
        INPUT.with(|i| i.set(case.input));
        let ours = port(case);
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

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_VALVEWARMTH_REFS_OUT") else { return };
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
