//! Filter Bank: the contract, the A/B of each mode against its LADSPA plugin (the references in `tests/data/filterbank/
//! ab/`, their renderer commands in its README), the crossover's second output, the sweep, each mode audible at its
//! defaults, the extremes, the clicks (a knob moved, a change of slope, the sweep) and a non-finite sample.
//!
//! `LM_FB_REFS_OUT=<dir>` writes the two inputs (`noise.f32`, `sweep.f32`: mono, 48 kHz, 3000 frames) and `commands.txt`
//! (one renderer command per case, its output named `<mode>-<case>.f32` in the same directory) for the references to be
//! made again with `tools/ladspa-ab/render`.

lm_plugin::contract_tests!(lm_plugins_effects::filter_bank::DESCRIPTOR, "filterbank");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::filter_bank::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 62.5 ms: the references stay small (mono, 4 bytes a sample, the cases of a unit under 300 KB)
const FRAMES: usize = 3000;

/// A hash of the frame into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xBF58_476D_1CE4_E5B9u64;
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Half-scale noise (the "defaults" input)
fn noise_in(frame: u64, _ch: usize, _: u32) -> f32 {
    0.5 * noise(frame)
}

/// A linear chirp from 30 Hz to 20 kHz over the case, at 0.8 (sweeps through every filter's knee)
fn sweep_in(frame: u64, _ch: usize, _: u32) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let t_end = FRAMES as f64 / f64::from(RATE);
    let k = (20_000.0 - 30.0) / t_end;
    let phase = std::f64::consts::TAU * (30.0 * t + 0.5 * k * t * t);
    (0.8 * phase.sin()) as f32
}

/// One A/B case. `params` are the port's keys and values; `ladspa` the renderer's port indices and values (the same
/// settings in the original's units); `choices` the state's choice fields (the mode is `mode`); `split` for a plugin
/// with two outputs (the crossover's bands: the renderer writes them interleaved, the low band first)
struct Case {
    mode: &'static str,
    name: &'static str,
    lib: &'static str,
    label: &'static str,
    input: fn(u64, usize, u32) -> f32,
    input_file: &'static str,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(usize, f64)],
    choices: &'static [(&'static str, &'static str)],
    split: bool,
}

const GLAME_LP: &str = "lowpass_iir_1891.so";
const GLAME_HP: &str = "highpass_iir_1890.so";
const GLAME_BP: &str = "bandpass_iir_1892.so";
const GLAME_BPA: &str = "bandpass_a_iir_1893.so";
const GLAME_NOTCH: &str = "notch_iir_1894.so";
const BUTTER: &str = "butterworth_1902.so";
const SVF: &str = "svf_1214.so";
const CMT: &str = "cmt.so";

/// Every case: a noise input at the plugin's own knobs, and a sweep input with settings that exercise its character
const CASES: &[Case] = &[
    Case {
        mode: "lowpass",
        name: "a",
        lib: GLAME_LP,
        label: "lowpass_iir",
        input: noise_in,
        input_file: "noise.f32",
        params: &[("freq", 2637.24), ("stages", 1.0)],
        ladspa: &[(0, 2637.24), (1, 1.0)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "lowpass",
        name: "b",
        lib: GLAME_LP,
        label: "lowpass_iir",
        input: sweep_in,
        input_file: "sweep.f32",
        params: &[("freq", 1200.0), ("stages", 4.0)],
        ladspa: &[(0, 1200.0), (1, 4.0)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "highpass",
        name: "a",
        lib: GLAME_HP,
        label: "highpass_iir",
        input: noise_in,
        input_file: "noise.f32",
        params: &[("freq", 300.0), ("stages", 1.0)],
        ladspa: &[(0, 300.0), (1, 1.0)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "highpass",
        name: "b",
        lib: GLAME_HP,
        label: "highpass_iir",
        input: sweep_in,
        input_file: "sweep.f32",
        params: &[("freq", 2000.0), ("stages", 5.0)],
        ladspa: &[(0, 2000.0), (1, 5.0)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "bandpass",
        name: "a",
        lib: GLAME_BP,
        label: "bandpass_iir",
        input: noise_in,
        input_file: "noise.f32",
        params: &[("freq", 2637.24), ("width", 321.99), ("stages", 1.0)],
        ladspa: &[(0, 2637.24), (1, 321.99), (2, 1.0)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "bandpass",
        name: "b",
        lib: GLAME_BP,
        label: "bandpass_iir",
        input: sweep_in,
        input_file: "sweep.f32",
        params: &[("freq", 800.0), ("width", 150.0), ("stages", 3.0)],
        ladspa: &[(0, 800.0), (1, 150.0), (2, 3.0)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "bandpassAnalog",
        name: "a",
        lib: GLAME_BPA,
        label: "bandpass_a_iir",
        input: noise_in,
        input_file: "noise.f32",
        params: &[("freq", 2637.24), ("width", 321.99)],
        ladspa: &[(0, 2637.24), (1, 321.99)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "bandpassAnalog",
        name: "b",
        lib: GLAME_BPA,
        label: "bandpass_a_iir",
        input: sweep_in,
        input_file: "sweep.f32",
        params: &[("freq", 150.0), ("width", 40.0)],
        ladspa: &[(0, 150.0), (1, 40.0)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "notch",
        name: "a",
        lib: GLAME_NOTCH,
        label: "notch_iir",
        input: noise_in,
        input_file: "noise.f32",
        params: &[("freq", 2637.24), ("width", 321.99), ("stages", 1.0)],
        ladspa: &[(0, 2637.24), (1, 321.99), (2, 1.0)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "notch",
        name: "b",
        lib: GLAME_NOTCH,
        label: "notch_iir",
        input: sweep_in,
        input_file: "sweep.f32",
        params: &[("freq", 1000.0), ("width", 200.0), ("stages", 4.0)],
        ladspa: &[(0, 1000.0), (1, 200.0), (2, 4.0)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "butterLow",
        name: "a",
        lib: BUTTER,
        label: "buttlow_iir",
        input: noise_in,
        input_file: "noise.f32",
        params: &[("freq", 2637.24), ("reso", 0.755)],
        ladspa: &[(0, 2637.24), (1, 0.755)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "butterLow",
        name: "b",
        lib: BUTTER,
        label: "buttlow_iir",
        input: sweep_in,
        input_file: "sweep.f32",
        params: &[("freq", 300.0), ("reso", 1.3)],
        ladspa: &[(0, 300.0), (1, 1.3)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "butterHigh",
        name: "a",
        lib: BUTTER,
        label: "butthigh_iir",
        input: noise_in,
        input_file: "noise.f32",
        params: &[("freq", 300.0), ("reso", 0.755)],
        ladspa: &[(0, 300.0), (1, 0.755)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "butterHigh",
        name: "b",
        lib: BUTTER,
        label: "butthigh_iir",
        input: sweep_in,
        input_file: "sweep.f32",
        params: &[("freq", 3000.0), ("reso", 0.2)],
        ladspa: &[(0, 3000.0), (1, 0.2)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "butterCross",
        name: "a",
        lib: BUTTER,
        label: "bwxover_iir",
        input: noise_in,
        input_file: "noise.f32",
        params: &[("freq", 2637.24), ("reso", 0.755)],
        ladspa: &[(0, 2637.24), (1, 0.755)],
        choices: &[],
        split: true,
    },
    Case {
        mode: "butterCross",
        name: "b",
        lib: BUTTER,
        label: "bwxover_iir",
        input: sweep_in,
        input_file: "sweep.f32",
        params: &[("freq", 800.0), ("reso", 1.2)],
        ladspa: &[(0, 800.0), (1, 1.2)],
        choices: &[],
        split: true,
    },
    Case {
        mode: "svf",
        name: "a",
        lib: SVF,
        label: "svf",
        input: noise_in,
        input_file: "noise.f32",
        params: &[("freq", 2637.24), ("svfQ", 0.25), ("svfRes", 0.0)],
        ladspa: &[(2, 0.0), (3, 2637.24), (4, 0.25), (5, 0.0)],
        choices: &[("svfType", "none")],
        split: false,
    },
    Case {
        mode: "svf",
        name: "b",
        lib: SVF,
        label: "svf",
        input: sweep_in,
        input_file: "sweep.f32",
        params: &[("freq", 1000.0), ("svfQ", 0.7), ("svfRes", 0.4)],
        ladspa: &[(2, 3.0), (3, 1000.0), (4, 0.7), (5, 0.4)],
        choices: &[("svfType", "bandpass")],
        split: false,
    },
    Case {
        mode: "onePoleLow",
        name: "a",
        lib: CMT,
        label: "lpf",
        input: noise_in,
        input_file: "noise.f32",
        params: &[("freq", 2637.24)],
        ladspa: &[(0, 2637.24)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "onePoleLow",
        name: "b",
        lib: CMT,
        label: "lpf",
        input: sweep_in,
        input_file: "sweep.f32",
        params: &[("freq", 400.0)],
        ladspa: &[(0, 400.0)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "onePoleHigh",
        name: "a",
        lib: CMT,
        label: "hpf",
        input: noise_in,
        input_file: "noise.f32",
        params: &[("freq", 2637.24)],
        ladspa: &[(0, 2637.24)],
        choices: &[],
        split: false,
    },
    Case {
        mode: "onePoleHigh",
        name: "b",
        lib: CMT,
        label: "hpf",
        input: sweep_in,
        input_file: "sweep.f32",
        params: &[("freq", 400.0)],
        ladspa: &[(0, 400.0)],
        choices: &[],
        split: false,
    },
];

/// The unit's state for a case: its mode, its choices, its params over the defaults, plus `extra` params
fn state_of(mode: &str, choices: &[(&str, &str)], params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
    for (key, value) in choices {
        state = state.with(key, Value::text(*value));
    }
    state
}

/// The port's output over `FRAMES` of `input` on two channels: `[left, right, band left, band right]`
fn render(mode: &str, choices: &[(&str, &str)], params: &[(&str, f64)], input: fn(u64, usize, u32) -> f32, frames: usize) -> Vec<Vec<f32>> {
    render_with(mode, choices, params, input, frames, &[])
}

/// [`render`] with parameters changing while it plays: `(key, value, frame)`, in the order of their frames
fn render_with(
    mode: &str,
    choices: &[(&str, &str)],
    params: &[(&str, f64)],
    input: fn(u64, usize, u32) -> f32,
    frames: usize,
    changes: &[(&str, f32, u64)],
) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state_of(mode, choices, params);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let events: Vec<Timed> = changes
        .iter()
        .map(|(key, value, at)| {
            let index = d.schema().params.iter().position(|p| p.key == *key).unwrap();
            Timed::new(*at, EventKind::Param { index: index as u32, value: *value })
        })
        .collect();
    let mut bench = Bench::effect_split(processor, spec, 2, 1, 0, input);
    bench.render(frames, 256, &events, false)
}

/// The references, as the renderer wrote them: interleaved f32 with `channels` channels; the channels separated
fn reference(file: &str, channels: usize) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/filterbank/ab").join(file);
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(); channels];
    for frame in floats.chunks_exact(channels) {
        for (side, x) in sides.iter_mut().zip(frame) {
            side.push(*x);
        }
    }
    sides
}

/// The residue of `ours` against `theirs` in dB under the reference's peak
fn residue(ours: &[f32], theirs: &[f32]) -> (f32, f32) {
    assert_eq!(ours.len(), theirs.len());
    let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let worst = ours.iter().zip(theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    (peak, 20.0 * (worst / peak.max(1e-12)).max(1e-12).log10())
}

/// The A/B: each mode, each case, against its LADSPA plugin: the main output and (for the crossover) the band
#[test]
fn it_matches_each_plugin_on_every_case() {
    for case in CASES {
        let ours = render(case.mode, case.choices, case.params, case.input, FRAMES);
        let file = format!("{}-{}.f32", case.mode, case.name);
        let channels = if case.split { 2 } else { 1 };
        let theirs = reference(&file, channels);
        let (peak, db) = residue(&ours[0], &theirs[0]);
        println!("{} {}: residue {db:.1} dB (peak {peak:.4})", case.mode, case.name);
        assert!(peak > 0.01, "{} {}: the reference is silent", case.mode, case.name);
        assert!(db < -90.0, "{} {}: residue {db} dB", case.mode, case.name);
        if case.split {
            let (peak, db) = residue(&ours[2], &theirs[1]);
            println!("{} {} (high band): residue {db:.1} dB (peak {peak:.4})", case.mode, case.name);
            assert!(db < -90.0, "{} {} high band: residue {db} dB", case.mode, case.name);
        }
    }
}

/// Every mode is heard at its defaults: its output differs from the input by more than -26 dB (a filter that does
/// nothing at its defaults would be a wire)
#[test]
fn each_mode_is_audible_at_its_defaults() {
    let modes = [
        "lowpass",
        "highpass",
        "bandpass",
        "bandpassAnalog",
        "notch",
        "butterLow",
        "butterHigh",
        "butterCross",
        "svf",
        "onePoleLow",
        "onePoleHigh",
    ];
    for mode in modes {
        let out = render(mode, &[], &[], noise_in, FRAMES);
        let input: Vec<f32> = (0..FRAMES as u64).map(|f| noise_in(f, 0, 0)).collect();
        let diff: Vec<f32> = out[0].iter().zip(&input).map(|(y, x)| y - x).collect();
        let ratio = rms(&diff) / rms(&input);
        println!("{mode} at its defaults: {ratio:.3} of the input is changed");
        assert!(ratio > 0.05, "{mode} is inert at its defaults: {ratio}");
    }
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// The crossover's two bands add back to the input: the low-pass (the main output) and the high-pass (the second
/// output) sum to what came in
#[test]
fn the_crossover_bands_add_back_to_the_input() {
    let out = render("butterCross", &[], &[("freq", 800.0), ("reso", 0.755)], noise_in, FRAMES);
    for i in 0..FRAMES {
        let x = noise_in(i as u64, 0, 0);
        assert!((out[0][i] + out[2][i] - x).abs() < 1e-6, "frame {i}: {} + {} != {x}", out[0][i], out[2][i]);
    }
}

/// The sweep moves the filter: with a depth of two octaves at 5 Hz the output differs from the still filter, and with the
/// depth at zero the shape changes nothing
#[test]
fn the_sweep_moves_the_filter_and_a_still_one_does_not() {
    let base = [("freq", 1000.0), ("stages", 2.0)];
    let still = render("lowpass", &[("sweepShape", "sine")], &base, sweep_in, FRAMES);
    let still_tri = render("lowpass", &[("sweepShape", "triangle")], &base, sweep_in, FRAMES);
    assert!(still[0].iter().zip(&still_tri[0]).all(|(a, b)| a == b), "depth 0: the shape must change nothing");
    let swept_params = [("freq", 1000.0), ("stages", 2.0), ("sweepDepth", 2.0), ("sweepRate", 5.0)];
    let swept = render("lowpass", &[("sweepShape", "sine")], &swept_params, sweep_in, FRAMES);
    let diff: Vec<f32> = swept[0].iter().zip(&still[0]).map(|(a, b)| a - b).collect();
    let ratio = rms(&diff) / rms(&still[0]);
    println!("the sweep changes the output by {ratio:.3}");
    assert!(ratio > 0.05, "the sweep did nothing: {ratio}");
    assert!(swept[0].iter().all(|x| x.is_finite()));
}

/// At the extremes nothing breaks, on one channel and on two, in every mode
#[test]
fn it_holds_at_the_extremes() {
    let modes = [
        "lowpass",
        "highpass",
        "bandpass",
        "bandpassAnalog",
        "notch",
        "butterLow",
        "butterHigh",
        "butterCross",
        "svf",
        "onePoleLow",
        "onePoleHigh",
    ];
    let max = [
        ("freq", 20_000.0),
        ("width", 20_000.0),
        ("stages", 10.0),
        ("reso", 1.41),
        ("svfQ", 1.0),
        ("svfRes", 1.0),
        ("sweepDepth", 4.0),
        ("sweepRate", 20.0),
        ("sweepBeats", 16.0),
        ("sweepSync", 1.0),
    ];
    for mode in modes {
        for shape in ["sine", "triangle", "envelope"] {
            let out = render(mode, &[("sweepShape", shape)], &max, sweep_in, FRAMES);
            for (c, channel) in out.iter().enumerate() {
                assert!(channel.iter().all(|x| x.is_finite() && x.abs() < 100.0), "{mode} {shape} channel {c}");
            }
        }
    }
}

/// Writes the inputs and the renderer's commands, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_FB_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    for (file, input) in [("noise.f32", noise_in as fn(u64, usize, u32) -> f32), ("sweep.f32", sweep_in)] {
        let bytes: Vec<u8> = (0..FRAMES as u64).flat_map(|f| input(f, 0, 0).to_le_bytes()).collect();
        fs::write(dir.join(file), bytes).unwrap();
    }
    let mut commands = String::new();
    for case in CASES {
        let mut line = format!(
            "/private/tmp/claude-501/wt/ladspa-ab/render /Users/castrot1/Desktop/LinuxMusic/build/plugins/ladspa/{} {} 48000 {} {} ",
            case.lib,
            case.label,
            dir.join(case.input_file).display(),
            dir.join(format!("{}-{}.f32", case.mode, case.name)).display(),
        );
        for (index, value) in case.ladspa {
            line.push_str(&format!("{index}={value} "));
        }
        commands.push_str(line.trim_end());
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}


/// A steady sine at 300 Hz, half scale: the test tone of the click tests
fn tone(frame: u64, _ch: usize, _: u32) -> f32 {
    0.5 * (std::f64::consts::TAU * 300.0 * frame as f64 / f64::from(RATE)).sin() as f32
}

/// The largest step of `x` in `from..to` and the peak of `x` over the same stretch
fn step_and_peak(x: &[f32], from: usize, to: usize) -> (f32, f32) {
    let step = x[from..to].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let peak = x[from..to].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    (step, peak)
}

/// A change while the tone plays must not click: the largest step at the change is no more than twice the tone's own
/// step at the output's level (a sine of peak `p` at 300 Hz steps by `p` times 2 pi 300 / 48 kHz at most)
fn assert_no_step(label: &str, out: &[f32], change: usize) {
    let (before, peak_before) = step_and_peak(out, 30_000, change - 10);
    let (after, peak_after) = step_and_peak(out, change + 4000, out.len() - 10);
    let (at, peak_at) = step_and_peak(out, change, change + 4000);
    let own = (std::f32::consts::TAU * 300.0 / RATE as f32) * peak_before.max(peak_after).max(peak_at);
    assert!(at <= 2.0 * own + 1e-4, "{label}: step {at} at the change against the tone's own {own} (steps {before} / {after})");
}

/// Every knob that moves the sound glides: a move while the tone plays does not click, in every mode
#[test]
fn a_turned_knob_does_not_click() {
    let change = 48_040;
    let cases: &[(&str, &[(&str, f64)], &str, f32)] = &[
        ("lowpass", &[("freq", 300.0), ("stages", 2.0)], "freq", 3000.0),
        ("highpass", &[("freq", 300.0)], "freq", 3000.0),
        ("bandpass", &[("freq", 300.0), ("width", 100.0)], "width", 3000.0),
        ("bandpassAnalog", &[("freq", 300.0), ("width", 100.0)], "freq", 3000.0),
        ("notch", &[("freq", 300.0), ("width", 100.0)], "freq", 3000.0),
        ("butterLow", &[("freq", 300.0)], "freq", 3000.0),
        ("butterHigh", &[("freq", 300.0)], "reso", 1.4),
        ("butterCross", &[("freq", 300.0)], "freq", 3000.0),
        ("svf", &[("freq", 300.0)], "freq", 3000.0),
        ("onePoleLow", &[("freq", 300.0)], "freq", 3000.0),
        ("onePoleHigh", &[("freq", 300.0)], "freq", 3000.0),
    ];
    for (mode, params, key, to) in cases {
        let out = render_with(mode, &[], params, tone, 96_000, &[(key, *to, change as u64)]);
        assert_no_step(&format!("{mode} {key} -> {to}"), &out[0], change);
    }
}

/// A change of the slope (the number of sections) fades from the old chain to the new: no step in the output
#[test]
fn a_change_of_slope_does_not_click() {
    let change = 48_040;
    let cases: &[(&str, &[(&str, f64)], f32)] = &[
        ("lowpass", &[("freq", 300.0), ("stages", 1.0)], 4.0),
        ("highpass", &[("freq", 300.0), ("stages", 4.0)], 1.0),
        ("notch", &[("freq", 300.0), ("width", 100.0), ("stages", 1.0)], 4.0),
        ("bandpass", &[("freq", 300.0), ("width", 200.0), ("stages", 3.0)], 1.0),
        ("bandpass", &[("freq", 300.0), ("width", 200.0), ("stages", 1.0)], 3.0),
    ];
    for (mode, params, to) in cases {
        let out = render_with(mode, &[], params, tone, 96_000, &[("stages", *to, change as u64)]);
        assert_no_step(&format!("{mode} stages -> {to}"), &out[0], change);
    }
}

/// The sweep moves the frequency with its LFO, on the grid: no step in the output (the sweep is slow next to the grid)
#[test]
fn a_sweep_does_not_click() {
    let swept = [("freq", 1000.0), ("stages", 2.0), ("sweepDepth", 2.0), ("sweepRate", 5.0), ("width", 300.0)];
    for mode in ["lowpass", "bandpass", "svf", "onePoleLow"] {
        let out = render(mode, &[("sweepShape", "sine")], &swept, tone, 96_000);
        let (step, peak) = step_and_peak(&out[0], 30_000, 95_990);
        let own = (std::f32::consts::TAU * 300.0 / RATE as f32) * peak;
        assert!(step <= 2.0 * own + 1e-4, "{mode}: the sweep's largest step {step} against the tone's own {own}");
    }
}

/// A non-finite sample from the host does not stay in the unit: silence for that sample, and the output is finite
#[test]
fn a_non_finite_sample_does_not_stay() {
    fn poisoned(frame: u64, ch: usize, rate: u32) -> f32 {
        if frame == 100 { f32::NAN } else if frame == 200 { f32::INFINITY } else { tone(frame, ch, rate) }
    }
    let modes = [
        "lowpass",
        "highpass",
        "bandpass",
        "bandpassAnalog",
        "notch",
        "butterLow",
        "butterHigh",
        "butterCross",
        "svf",
        "onePoleLow",
        "onePoleHigh",
    ];
    for mode in modes {
        let out = render(mode, &[], &[], poisoned, 9600);
        let clean = render(mode, &[], &[], tone, 9600);
        for (channel, reference) in out.iter().zip(&clean) {
            assert!(channel.iter().all(|x| x.is_finite() && x.abs() < 10.0), "{mode}: the output is not sane after a non-finite sample");
            // the sample that was not is silence for one sample; after the filter has rung down, the output is the clean one
            let late = channel[5000..].iter().zip(&reference[5000..]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
            assert!(late < 1e-4, "{mode}: the non-finite sample stays in the unit: {late} after 5000 frames");
        }
    }
}
