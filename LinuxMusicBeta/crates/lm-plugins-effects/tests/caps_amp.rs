//! CAPS amplifiers and preamps against the originals: the port renders each case of `CASES` and the reference (CAPS's own
//! C++, run by `tools/ladspa-ab/render` from the compiled caps library) is in `tests/data/caps/amp/`, its command lines
//! in the README there. The residue must be at least 90 dB under the reference's peak, on every case, for a mono
//! channel and for the left side of a stereo channel.
//!
//! Each case names its model by the original's label and gives its controls by the original's port names (every port
//! is given, the defaults of the renderer's hints under the case's own). `LM_CAPS_REFS_OUT=<dir>` writes the inputs and
//! the renderer's command lines (`commands.txt`) for the references to be made again:
//! `LM_CAPS_REFS_OUT=<dir> cargo test -p lm-plugins-effects --test caps_amp write_references_inputs`.

lm_plugin::contract_tests!(lm_plugins_effects::caps_amp::DESCRIPTOR, "capsamp");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::caps_amp::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (one channel, 4 bytes a sample; the cases well under 300 KB in all)
const FRAMES: usize = 4800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// A hash of the frame into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, seed: u64) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (seed + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence
fn burst(frame: u64) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, 1) } else { 0.0 }
}

/// A sweep from 20 Hz to 20 kHz over the piece
fn sweep(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = FRAMES as f64 / f64::from(RATE);
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// Continuous noise near full scale (a hot signal into the tube)
fn hot(frame: u64) -> f32 {
    0.9 * noise(frame, 2)
}

/// The defaults of each original, by its label: (its port name, the value the renderer's hints give it)
const AMP_III: &[(&str, &str)] = &[("gain", "1"), ("temperature", "0.5025"), ("drive", "1")];
const AMP_IV: &[(&str, &str)] =
    &[("gain", "1"), ("temperature", "0.5025"), ("bass", "0"), ("mid", "0"), ("treble", "0"), ("hi", "0"), ("drive", "1")];
const AMP_V: &[(&str, &str)] = &[("gain", "1"), ("bass", "0"), ("tone", "0"), ("drive", "0.750025"), ("watts", "77.5")];
const AMP_VTS: &[(&str, &str)] = &[
    ("model", "0"),
    ("gain", "2.25"),
    ("bass", "0.5"),
    ("mid", "1"),
    ("treble", "0.75"),
    ("drive", "0.250075"),
    ("watts", "0.750025"),
];
const PRE_III: &[(&str, &str)] = &[("gain", "1"), ("temperature", "0.25375")];
const PRE_IV: &[(&str, &str)] =
    &[("gain", "1"), ("temperature", "0.5025"), ("bass", "0"), ("mid", "0"), ("treble", "0"), ("hi", "0")];
const TONE_STACK: &[(&str, &str)] = &[("model", "0"), ("bass", "0.5"), ("mid", "0.5"), ("treble", "0.5")];

/// The state's key of each original's port (the `model` port is the stack choice, see `port`)
fn state_key(label: &str, port: &str) -> &'static str {
    match (label, port) {
        ("AmpIII", "gain") | ("AmpIV", "gain") | ("PreampIII", "gain") | ("PreampIV", "gain") => "gain",
        ("AmpIII", "temperature") | ("AmpIV", "temperature") | ("PreampIV", "temperature") => "temperature",
        ("PreampIII", "temperature") => "preTemperature",
        ("AmpIII", "drive") | ("AmpIV", "drive") => "drive",
        ("AmpIV", "bass") | ("PreampIV", "bass") => "bass",
        ("AmpIV", "mid") | ("PreampIV", "mid") => "mid",
        ("AmpIV", "treble") | ("PreampIV", "treble") => "treble",
        ("AmpIV", "hi") | ("PreampIV", "hi") => "hi",
        ("AmpV", "gain") => "vGain",
        ("AmpV", "bass") => "vBass",
        ("AmpV", "tone") => "tone",
        ("AmpV", "drive") => "vDrive",
        ("AmpV", "watts") => "watts",
        ("AmpVTS", "gain") => "vtsGain",
        ("AmpVTS", "bass") => "vtsBass",
        ("AmpVTS", "mid") => "vtsMid",
        ("AmpVTS", "treble") => "vtsTreble",
        ("AmpVTS", "drive") => "vtsDrive",
        ("AmpVTS", "watts") => "vtsWatts",
        ("ToneStack", "bass") => "tsBass",
        ("ToneStack", "mid") => "tsMid",
        ("ToneStack", "treble") => "tsTreble",
        _ => panic!("no key for {label} {port}"),
    }
}

/// The unit's model key of each original's label
fn model_key(label: &str) -> &'static str {
    match label {
        "PreampIII" => "preampIII",
        "PreampIV" => "preampIV",
        "AmpIII" => "ampIII",
        "AmpIV" => "ampIV",
        "AmpV" => "ampV",
        "AmpVTS" => "ampVTS",
        "ToneStack" => "toneStack",
        _ => panic!("no model for {label}"),
    }
}

/// The original's defaults for a label
fn defaults(label: &str) -> &'static [(&'static str, &'static str)] {
    match label {
        "AmpIII" => AMP_III,
        "AmpIV" => AMP_IV,
        "AmpV" => AMP_V,
        "AmpVTS" => AMP_VTS,
        "PreampIII" => PRE_III,
        "PreampIV" => PRE_IV,
        "ToneStack" => TONE_STACK,
        _ => panic!("no defaults for {label}"),
    }
}

/// The stacks by the original's `model` index (the presets of `ToneStack.cc`)
const STACK_BY_INDEX: [&str; 6] = ["bassman59", "twin69", "princeton64", "jcm800", "lead2000", "ac30"];

/// One A/B case: the original's label, its input, and its controls (the case's own, on top of the defaults)
struct Case {
    name: &'static str,
    label: &'static str,
    input: fn(u64) -> f32,
    controls: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    Case { name: "ampiii_defaults", label: "AmpIII", input: burst, controls: &[] },
    Case {
        name: "ampiii_hot",
        label: "AmpIII",
        input: hot,
        controls: &[("gain", "6"), ("drive", "0.2"), ("temperature", "0.9")],
    },
    Case { name: "ampiv_defaults", label: "AmpIV", input: burst, controls: &[] },
    Case {
        name: "ampiv_tone",
        label: "AmpIV",
        input: sweep,
        controls: &[("gain", "4"), ("bass", "6"), ("mid", "-10"), ("treble", "8"), ("hi", "4"), ("temperature", "0.9")],
    },
    Case { name: "ampv_defaults", label: "AmpV", input: burst, controls: &[] },
    Case {
        name: "ampv_tone",
        label: "AmpV",
        input: hot,
        controls: &[("gain", "2"), ("bass", "-6"), ("tone", "0.8"), ("watts", "150"), ("drive", "0.2")],
    },
    Case { name: "ampvts_defaults", label: "AmpVTS", input: burst, controls: &[] },
    Case {
        name: "ampvts_ac30",
        label: "AmpVTS",
        input: sweep,
        controls: &[
            ("model", "5"),
            ("gain", "3"),
            ("bass", "0.2"),
            ("mid", "0.9"),
            ("treble", "0.4"),
            ("drive", "0.8"),
            ("watts", "1"),
        ],
    },
    Case {
        name: "ampvts_sag",
        label: "AmpVTS",
        input: hot,
        controls: &[("model", "1"), ("gain", "2.5"), ("watts", "0.3")],
    },
    Case { name: "pre3_defaults", label: "PreampIII", input: sweep, controls: &[] },
    Case {
        name: "pre3_hot",
        label: "PreampIII",
        input: hot,
        controls: &[("gain", "8"), ("temperature", "1")],
    },
    Case {
        name: "pre4_tone",
        label: "PreampIV",
        input: sweep,
        controls: &[("gain", "1"), ("bass", "-8"), ("mid", "5"), ("treble", "10"), ("hi", "-6")],
    },
    Case { name: "tonestack_defaults", label: "ToneStack", input: sweep, controls: &[] },
    Case {
        name: "tonestack_jcm",
        label: "ToneStack",
        input: hot,
        controls: &[("model", "3"), ("bass", "0.9"), ("mid", "0.1"), ("treble", "0.7")],
    },
];

/// The controls of a case: the original's defaults with the case's own on top (the last of a name wins)
fn controls_of(case: &Case) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&str, &str)> = defaults(case.label).to_vec();
    for &(k, v) in case.controls {
        out.retain(|(name, _)| *name != k);
        out.push((k, v));
    }
    out
}

thread_local! {
    /// The case's signal for the bench's input (a plain function, as the bench takes it)
    static INPUT: std::cell::Cell<fn(u64) -> f32> = std::cell::Cell::new(burst);
}

/// The input as the renderer reads it: little-endian f32, one channel
fn input_bytes(case: &Case) -> Vec<u8> {
    (0..FRAMES as u64).flat_map(|f| (case.input)(f).to_le_bytes()).collect()
}

/// The port's output over the case's input, on `channels` channels (1: a mono channel; 2: the case's signal on the left
/// and another on the right), with the case's controls in the unit's keys
fn port(case: &Case, channels: u16) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut params = Value::empty_object();
    let mut stack = "bassman59";
    for (port, value) in controls_of(case) {
        if port == "model" {
            // the original's model index is the unit's stack choice (AmpVTS and ToneStack)
            stack = STACK_BY_INDEX[value.parse::<usize>().unwrap()];
            continue;
        }
        let mut value = value.parse::<f64>().unwrap();
        if case.label == "AmpVTS" && port == "watts" && value < 1.0 {
            // the original's `min (1, Watts)` is an int: any Watts under 1 is its minimum (the port's Watts works)
            value = 0.0001;
        }
        params = params.with(state_key(case.label, port), Value::real(value).unwrap());
    }
    let state = Value::empty_object()
        .with(PARAMS_KEY, params)
        .with("model", Value::text(model_key(case.label)))
        .with("stack", Value::text(stack));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(case.input));
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, |f, c, _| {
        if c == 0 { INPUT.with(|i| i.get())(f) } else { hot(f + 7) }
    });
    bench.render(FRAMES, 256, &[], false)
}

/// The references, read as the renderer wrote them: little-endian f32, one channel
fn reference(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/caps/amp").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The residue of `ours` against `theirs`: the largest difference, in dB under the reference's peak
fn residue(name: &str, ours: &[f32], theirs: &[f32]) -> f64 {
    assert_eq!(ours.len(), theirs.len(), "{name}");
    let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.001, "{name}: the reference is silent");
    let worst = ours.iter().zip(theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    let db = 20.0 * f64::from(worst / peak).max(1e-12).log10();
    println!("{name}: residue {db:.1} dB (peak {peak:.4}, worst {worst:.3e})");
    db
}

/// The A/B of every case, on a mono channel and on the left side of a stereo channel: under 90 dB below the reference
#[test]
fn it_matches_caps_on_every_case() {
    for case in CASES {
        let theirs = reference(case.name);
        assert_eq!(theirs.len(), FRAMES, "{}: the reference's length", case.name);
        let mono = port(case, 1);
        let db = residue(&format!("{} (mono)", case.name), &mono[0], &theirs);
        assert!(db < -FLOOR_DB, "{}: mono residue {db} dB", case.name);
        let stereo = port(case, 2);
        let db = residue(&format!("{} (stereo, left)", case.name), &stereo[0], &theirs);
        assert!(db < -FLOOR_DB, "{}: stereo residue {db} dB", case.name);
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_CAPS_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line = format!("render <caps.so> {} 48000 {name}.in.f32 {name}.f32", case.label, name = case.name);
        for (k, v) in controls_of(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The unit's output (mono) over `input` for a state of the given model and the defaults for the rest, and the latency
/// the unit reports
fn run_default_model(model: &str, input: fn(u64) -> f32, frames: usize) -> (u32, Vec<f32>) {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object().with("model", Value::text(model));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let latency = processor.latency();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 1, 0, |f, _, _| INPUT.with(|i| i.get())(f));
    (latency, bench.render(frames, 256, &[], false).remove(0))
}

/// Every model is audible at its defaults: the noise comes out shaped (not silent, not the input untouched)
#[test]
fn every_model_is_audible_at_its_defaults() {
    for model in ["preampIII", "preampIV", "ampIII", "ampIV", "ampV", "ampVTS", "toneStack"] {
        let (_, out) = run_default_model(model, burst, 4800);
        let (mut diff, mut input, mut output) = (0.0f64, 0.0f64, 0.0f64);
        for (f, y) in out.iter().enumerate() {
            let x = burst(f as u64);
            diff += f64::from((y - x) * (y - x));
            input += f64::from(x * x);
            output += f64::from(y * y);
        }
        assert!(output > 0.01 * input, "{model}: the default sound is silent ({output} against {input})");
        assert!(diff > 0.05 * input, "{model}: the default sound is the input untouched ({diff} against {input})");
    }
}

/// The latency: a small click comes out 8 samples late through the oversampled models (the original's `latency` port,
/// checked against the original's own click response, the peak at +8), none through the tone stack
#[test]
fn the_latency_is_the_oversamplers_group_delay() {
    fn click(frame: u64) -> f32 {
        if frame == 100 { 0.01 } else { 0.0 }
    }
    // (model, the reported latency, the click's peak: the original's own, measured with the renderer; the tone controls'
    // filters of PreampIV put it one sample later, as they do in the original)
    for (model, expected, peak_at) in [
        ("preampIII", 8usize, 8usize),
        ("preampIV", 8, 9),
        ("ampIII", 8, 8),
        ("ampIV", 8, 9),
        ("ampV", 8, 8),
        ("ampVTS", 8, 8),
        ("toneStack", 0, 0),
    ] {
        let (latency, out) = run_default_model(model, click, 512);
        assert_eq!(latency as usize, expected, "{model}: the reported latency");
        if model == "toneStack" {
            continue;
        }
        let peak = (0..out.len()).max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
        assert_eq!(peak - 100, peak_at, "{model}: the click's peak");
    }
}

/// A 1 kHz tone at 0.3 for the glide test
fn tone_input(frame: u64, _ch: usize, rate: u32) -> f32 {
    0.3 * (frame as f64 * 1000.0 * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

/// The left output of a model (defaults for the rest) over `frames`, with parameter events
fn render_model(model: &str, events: &[Timed], frames: usize) -> Vec<f32> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object().with("model", Value::text(model));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, tone_input);
    bench.render(frames, 256, events, false).remove(0)
}

/// The largest sample step (first difference) of a window
fn max_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max)
}

/// A control turned during a tone glides: the sample step around the turn is within 1.1 times the tone's own step (the
/// steps before and after it, at the same tone). Every continuous control of every model is swept by a small move
#[test]
fn a_turned_control_glides_during_a_tone() {
    const EVENT: usize = 24_000;
    const WIN: usize = 2048;
    // (model, the parameter's index in KEYS, the new value; the defaults are those of the model)
    let cases: [(&str, u32, f32); 33] = [
        ("ampIII", 0, 1.2),
        ("ampIII", 1, 0.6),
        ("ampIII", 3, 0.8),
        ("preampIII", 0, 1.2),
        ("preampIII", 2, 0.3),
        ("ampIV", 0, 1.2),
        ("ampIV", 1, 0.6),
        ("ampIV", 3, 0.8),
        ("ampIV", 4, 3.0),
        ("ampIV", 5, -3.0),
        ("ampIV", 6, 3.0),
        ("ampIV", 7, 3.0),
        ("preampIV", 0, 1.2),
        ("preampIV", 1, 0.6),
        ("preampIV", 4, 3.0),
        ("ampV", 8, 1.2),
        ("ampV", 9, 3.0),
        ("ampV", 10, 0.3),
        ("ampV", 11, 0.6),
        ("ampV", 12, 60.0),
        ("ampVTS", 13, 2.0),
        ("ampVTS", 14, 0.6),
        ("ampVTS", 15, 0.9),
        ("ampVTS", 16, 0.6),
        ("ampVTS", 17, 0.2),
        ("ampVTS", 18, 0.6),
        ("toneStack", 19, 0.6),
        // bigger moves of the drives and the temperature
        ("ampIII", 3, 0.2),
        ("ampIII", 1, 1.0),
        ("ampIV", 3, 0.2),
        ("ampV", 11, 0.1),
        ("ampVTS", 17, 0.05),
        ("preampIII", 2, 0.4),
    ];
    let mut failed = Vec::new();
    for (model, index, value) in cases {
        let events = [Timed::new(EVENT as u64, EventKind::Param { index, value })];
        let out = render_model(model, &events, EVENT + 3 * WIN);
        let own = max_step(&out[EVENT - WIN..EVENT]).max(max_step(&out[EVENT + WIN..EVENT + 2 * WIN]));
        let turn = max_step(&out[EVENT - 1..EVENT + WIN]);
        if turn > 1.1 * own {
            failed.push(format!("{model}, parameter {index} to {value}: a step of {turn}, the tone's own {own}"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
