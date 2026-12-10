//! Hermes Filter: the contract, the A/B against its LADSPA plugin (the references in `tests/data/hermesfilter/ab/`, their
//! renderer command lines in its README), the audibility at its defaults, and the port's own check of the filter path
//! (the original never activates its filters: see the header of `src/hermes_filter.rs`). The inputs are made here, by
//! the functions below; `LM_HERMESFILTER_REFS_OUT=<dir>` writes them (and the commands) for the references to be made
//! again.
//!
//! The renderer is given every port of the plugin explicitly: the case's values, and the unit's defaults for the rest,
//! with the three filter types at none (the original's filters are never active, so the A/B needs them off).

lm_plugin::contract_tests!(lm_plugins_effects::hermes_filter::DESCRIPTOR, "hermesfilter");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::hermes_filter::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

mod measure;

const RATE: u32 = 48_000;
/// 0.1 s per case: the references stay small (the unit's references are under 300 KB in all)
const FRAMES: usize = 4800;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Continuous noise at half scale
fn half(frame: u64, ch: usize) -> f32 {
    0.5 * noise(frame, ch)
}

/// A tone and a little noise: pitched material for the oscillators' modulators and the crossover's bands
fn tone_noise(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    0.4 * (std::f32::consts::TAU * 330.0 * t).sin() + 0.2 * noise(frame, ch)
}

/// A 12 kHz tone: it is in the top band, the one the first filter works on
fn tone_12k(frame: u64, _ch: usize) -> f32 {
    0.5 * (std::f32::consts::TAU * 12_000.0 * frame as f32 / RATE as f32).sin()
}

/// One A/B case: its input, the port's values (the keys of the state) and fields; the renderer's settings are the unit's
/// defaults with these on top, and the filter types at none
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    // the defaults (with the filters off: the original has none), on a tone and noise
    Case { name: "hermes_defaults", input: tone_noise, params: &[], fields: &[] },
    // the oscillators and the ring modulators, with the three depths
    Case {
        name: "hermes_osc_rm",
        input: half,
        params: &[
            ("osc1Freq", 300.0),
            ("osc2Freq", 450.0),
            ("osc1Gain", -6.0),
            ("osc2Gain", -12.0),
            ("rm1Depth", 1.5),
            ("rm1Gain", -6.0),
            ("rm2Depth", 2.0),
            ("rm2Gain", -10.0),
            ("rm3Depth", 0.5),
            ("rm3Gain", -3.0),
        ],
        fields: &[("osc1Wave", "triangle"), ("osc2Wave", "saw")],
    },
    // the crossover, the delays, the input gain, the drives (equal, as the original's sum needs)
    Case {
        name: "hermes_delay_xover",
        input: tone_noise,
        params: &[
            ("delay1Length", 0.02),
            ("delay1Feedback", 0.5),
            ("delay1Wet", 0.6),
            ("delay2Length", 0.033),
            ("delay2Feedback", 0.3),
            ("delay2Wet", 0.4),
            ("xoverLow", 400.0),
            ("xoverHigh", 3000.0),
            ("band2Gain", -3.0),
            ("band3Gain", 2.0),
            ("drive1", 0.5),
            ("drive2", 0.5),
            ("drive3", 0.5),
            ("inGain", 3.0),
        ],
        fields: &[],
    },
    // the noise oscillator (the platform's generator) and a square
    Case {
        name: "hermes_noise",
        input: half,
        params: &[("osc1Gain", -6.0), ("osc2Gain", -10.0), ("osc2Freq", 110.0)],
        fields: &[("osc1Wave", "noise"), ("osc2Wave", "square")],
    },
    // the drives at a hot setting, the bands' gains
    Case {
        name: "hermes_drive",
        input: tone_noise,
        params: &[
            ("drive1", 1.8),
            ("drive2", 1.8),
            ("drive3", 1.8),
            ("band1Gain", -3.0),
            ("band2Gain", 0.0),
            ("band3Gain", 3.0),
            ("inGain", 6.0),
        ],
        fields: &[],
    },
];

/// The LADSPA port of each parameter, and its default (the unit's own, as the renderer gets it explicitly)
const PORTS: &[(&str, usize, f64)] = &[
    ("lfo1Freq", 0, 2.0),
    ("lfo2Freq", 2, 0.5),
    ("osc1Freq", 4, 110.0),
    ("osc2Freq", 6, 55.0),
    ("rm1Depth", 8, 0.0),
    ("rm2Depth", 9, 0.0),
    ("rm3Depth", 10, 0.0),
    ("osc1Gain", 11, -70.0),
    ("rm1Gain", 12, -70.0),
    ("osc2Gain", 13, -70.0),
    ("rm2Gain", 14, -70.0),
    ("inGain", 15, 0.0),
    ("rm3Gain", 16, -70.0),
    ("xoverLow", 17, 400.0),
    ("xoverHigh", 18, 3000.0),
    ("drive1", 19, 0.3),
    ("drive2", 20, 0.3),
    ("drive3", 21, 0.3),
    ("filt1Freq", 23, 1200.0),
    ("filt1Q", 24, 0.5),
    ("filt1Res", 25, 0.2),
    ("filt1Lfo1", 26, 0.0),
    ("filt1Lfo2", 27, 0.0),
    ("filt2Freq", 29, 440.0),
    ("filt2Q", 30, 0.0),
    ("filt2Res", 31, 0.0),
    ("filt2Lfo1", 32, 0.0),
    ("filt2Lfo2", 33, 0.0),
    ("filt3Freq", 35, 440.0),
    ("filt3Q", 36, 0.0),
    ("filt3Res", 37, 0.0),
    ("filt3Lfo1", 38, 0.0),
    ("filt3Lfo2", 39, 0.0),
    ("delay1Length", 40, 0.25),
    ("delay1Feedback", 41, 0.35),
    ("delay1Wet", 42, 0.3),
    ("delay2Length", 43, 0.0),
    ("delay2Feedback", 44, 0.0),
    ("delay2Wet", 45, 0.0),
    ("delay3Length", 46, 0.0),
    ("delay3Feedback", 47, 0.0),
    ("delay3Wet", 48, 0.0),
    ("band1Gain", 49, 0.0),
    ("band2Gain", 50, 0.0),
    ("band3Gain", 51, 0.0),
];

/// The LADSPA port of each choice field, the renderer's value: the wave numbers and the filter types
const LFO_WAVES: &[&str] = &["sine", "triangle", "saw", "square", "sample_hold"];
const OSC_WAVES: &[&str] = &["sine", "triangle", "saw", "square", "noise"];
const FILTER_TYPES: &[&str] = &["none", "lowpass", "highpass", "bandpass", "notch", "allpass"];

fn index_of(choices: &[&str], key: &str) -> f64 {
    choices.iter().position(|c| *c == key).unwrap_or_else(|| panic!("no choice {key}")) as f64
}

/// The fields of a case: the unit's defaults with the case's on top; the filter types are at none for the A/B
fn fields_of(case: &Case) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![("filt1Type", "none"), ("filt2Type", "none"), ("filt3Type", "none")];
    for (field, value) in case.fields {
        out.retain(|(f, _)| f != field);
        out.push((field, value));
    }
    out
}

/// The renderer's settings of a case: every port, the case's values on top of the unit's defaults
fn ladspa_settings(case: &Case) -> Vec<(usize, f64)> {
    let mut out: Vec<(usize, f64)> = PORTS
        .iter()
        .map(|(key, port, default)| {
            let value = case.params.iter().find(|(k, _)| k == key).map_or(*default, |(_, v)| *v);
            (*port, value)
        })
        .collect();
    for (field, value) in fields_of(case) {
        let (port, index) = match field {
            "lfo1Wave" => (1, index_of(LFO_WAVES, value)),
            "lfo2Wave" => (3, index_of(LFO_WAVES, value)),
            "osc1Wave" => (5, index_of(OSC_WAVES, value)),
            "osc2Wave" => (7, index_of(OSC_WAVES, value)),
            "filt1Type" => (22, index_of(FILTER_TYPES, value)),
            "filt2Type" => (28, index_of(FILTER_TYPES, value)),
            "filt3Type" => (34, index_of(FILTER_TYPES, value)),
            other => panic!("no port for {other}"),
        };
        out.retain(|(p, _)| *p != port);
        out.push((port, index));
    }
    out
}

/// The case's input as the renderer reads it: one channel, interleaved little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 4);
    for frame in 0..FRAMES as u64 {
        out.extend_from_slice(&(case.input)(frame, 0).to_le_bytes());
    }
    out
}

/// The state of a port: the parameters and fields given, on top of the unit's defaults
fn state_of(params: &[(&str, f64)], fields: &[(&str, &str)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object();
    for (field, choice) in fields {
        state = state.with(field, Value::text(*choice));
    }
    if !params.is_empty() {
        state = state.with(PARAMS_KEY, p);
    }
    state
}

thread_local! {
    /// The input of the run in progress (the bench takes a plain function)
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(half);
}

fn current_input(frame: u64, _ch: usize, _: u32) -> f32 {
    // a mono case: the same input on both sides of the port (the renderer's one channel)
    INPUT.with(|i| i.get())(frame, 0)
}

/// The port's output over an input at a rate, the host's tempo; both sides (the same input on each)
fn run(state: &Value, input: fn(u64, usize) -> f32, frames: usize) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 2, 0, current_input);
    bench.set_tempo(120.0);
    bench.render(frames, 256, &[], false)
}

/// The reference of a case, as the renderer wrote it
fn reference(case: &Case) -> Vec<f32> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hermesfilter/ab").join(format!("{}.f32", case.name));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the reference's peak
#[test]
fn it_matches_its_ladspa_plugin_on_every_case() {
    for case in CASES {
        let state = state_of(case.params, &fields_of(case));
        let ours = run(&state, case.input, FRAMES).remove(0);
        let theirs = reference(case);
        assert_eq!(ours.len(), theirs.len(), "{}", case.name);
        let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let worst = ours.iter().zip(&theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        if peak <= 0.01 {
            assert_eq!(worst, 0.0, "{}: the reference is silent and the port is not", case.name);
            continue;
        }
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

/// At its defaults (the musical ones, the top band's low-pass on), the unit is heard: the output is neither silent nor
/// the input
#[test]
fn it_is_audible_at_its_defaults() {
    let input: Vec<f32> = (0..FRAMES as u64).map(|f| half(f, 0)).collect();
    let out = run(&state_of(&[], &[]), half, FRAMES).remove(0);
    let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
    let (level, input_level) = (rms(&out[FRAMES / 2..]), rms(&input[FRAMES / 2..]));
    let diff: Vec<f32> = out.iter().zip(&input).map(|(o, i)| o - i).collect();
    let change = rms(&diff[FRAMES / 2..]) / input_level;
    println!("defaults: output {:.1} dBFS, {:.2} of the input's level changed", 20.0 * level.log10(), change);
    assert!(level > 1e-2, "silent at its defaults ({level})");
    assert!(change > 0.1, "the output is the input at its defaults");
}

/// The filter path is active when a type is set: the output through the first filter (a low-pass) differs from the
/// output without it. The A/B's cases have the types at none, so this is the port's own check of the filter path (the
/// filter's equations are those of the original's `run_svf`); the level need not fall, since the crossover's top band
/// cancels the middle band in the original's sum and the filter takes the top band away from that cancellation.
#[test]
fn a_filter_type_changes_the_sound() {
    let open = run(&state_of(&[], &[("filt1Type", "none")]), tone_12k, FRAMES).remove(0);
    let closed =
        run(&state_of(&[("filt1Freq", 500.0), ("filt1Res", 0.3)], &[("filt1Type", "lowpass")]), tone_12k, FRAMES)
            .remove(0);
    let level = |out: &[f32]| (out.iter().map(|x| x * x).sum::<f32>() / out.len() as f32).sqrt();
    let diff: Vec<f32> = open.iter().zip(&closed).map(|(a, b)| a - b).collect();
    let (d, o) = (level(&diff[FRAMES / 2..]), level(&open[FRAMES / 2..]));
    println!(
        "12 kHz tone: the difference through the low-pass is {:.1} dB against the open output",
        20.0 * (d / o).log10()
    );
    assert!(d > 0.1 * o, "the filter does not change the sound");
}

/// Writes the references' inputs and the renderer's command lines (`LM_HERMESFILTER_REFS_OUT=<dir>`)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_HERMESFILTER_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line =
            format!("render hermes_filter_1200.so hermesFilter 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (port, value) in ladspa_settings(case) {
            line.push_str(&format!(" \"{port}={value}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The largest sample step of `x` over `from..to`
fn step_in(x: &[f32], from: usize, to: usize) -> f32 {
    x[from..to].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

/// A control that moves while the tone plays glides over the piece in which it moved: the output takes no step larger
/// than it does with the control held (a click is what a step of the level, the delay or the frequency would make). The
/// window is the change and the piece after it; each control moves from its start to its target in one event
#[test]
fn a_swept_control_glides() {
    const AT: u64 = 8192;
    const FRAMES: usize = 16_384;
    let tone = measure::Signal::at(1000.0, 6.0);
    let base: Vec<(&str, f64)> = vec![
        ("delay1Length", 0.02),
        ("delay1Wet", 0.5),
        ("delay1Feedback", 0.4),
        ("osc1Gain", -6.0),
        ("osc2Gain", -12.0),
        ("rm1Gain", -6.0),
        ("rm1Depth", 1.0),
    ];
    let cases: &[(&str, f64, f64)] = &[
        ("inGain", 0.0, -20.0),
        ("osc1Gain", -70.0, -6.0),
        ("rm1Depth", 0.0, 2.0),
        ("drive1", 0.3, 2.5),
        ("band1Gain", 0.0, -30.0),
        ("delay1Wet", 0.0, 0.9),
        ("delay1Feedback", 0.1, 0.9),
        ("delay1Length", 0.02, 0.05),
        ("osc1Freq", 110.0, 330.0),
        ("xoverLow", 400.0, 900.0),
        ("filt1Freq", 1200.0, 300.0),
    ];
    for (key, from, to) in cases {
        let mut params = base.clone();
        params.retain(|(k, _)| k != key);
        params.push((key, *from));
        let held = measure::render(&DESCRIPTOR, 2, &params, tone, FRAMES);
        let event = measure::change(&DESCRIPTOR, key, *to as f32, AT);
        let moved = measure::render_with(&DESCRIPTOR, 2, &params, tone, FRAMES, &[event]);
        let window = (AT as usize - 64, AT as usize + 4096);
        let (own, step) = (step_in(&held[0], window.0, window.1), step_in(&moved[0], window.0, window.1));
        println!("{key} {from} -> {to}: largest step {step:.4} (held {own:.4})");
        assert!(step.is_finite() && step <= 1.5 * own + 2e-3, "{key} {from} -> {to}: a step of {step} (held {own})");
    }
}

/// A non-finite input is taken as silence: a NaN left in would stay in the delay lines and the filters, and the output
/// would be NaN from then on
#[test]
fn a_non_finite_input_does_not_poison_the_unit() {
    fn poisoned(frame: u64, ch: usize) -> f32 {
        if frame < 200 { f32::NAN } else { tone_noise(frame, ch) }
    }
    let out = run(&state_of(&[], &[]), poisoned, FRAMES).remove(0);
    assert!(out.iter().all(|x| x.is_finite()), "the output is not finite");
    let level = (out[FRAMES - 2048..].iter().map(|x| x * x).sum::<f32>() / 2048.0).sqrt();
    assert!(level > 1e-2, "the unit is silent after a non-finite input ({level})");
}

/// The unit reports no latency (its header says so): an impulse at the first frame comes out in the first frame
#[test]
fn it_has_no_latency() {
    fn impulse(frame: u64, _ch: usize) -> f32 {
        if frame == 0 { 0.5 } else { 0.0 }
    }
    let out = run(&state_of(&[], &[]), impulse, 64).remove(0);
    assert!(out[0].abs() > 1e-3, "the first frame is silent: {}", out[0]);
}
