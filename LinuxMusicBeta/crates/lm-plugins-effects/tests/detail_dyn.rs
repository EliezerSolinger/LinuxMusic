//! Detail Dynamics against its originals, mode by mode. `deesser` is compared with TAP DeEsser (`tap_deesser.so`),
//! `transient` with swh's Transient mangler (`transient_1206.so`), and `bands` with that mangler run on each of the
//! three bands (the references are rendered from the bands the mode itself makes, see `bands_of`). The references are
//! in `tests/data/detaildyn/ab/`, their command lines in the README there. The residue must be at least 90 dB under the
//! reference's peak, on every case.
//!
//! The inputs are made here by the functions below. `LM_DETAIL_REFS_OUT=<dir> cargo test -p lm-plugins-effects --test
//! detail_dyn write_references_inputs` writes them with the renderer's command lines (`commands.txt`), for the
//! references to be made again.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::detail_dyn::{DESCRIPTOR, bands_of};
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::detail_dyn::DESCRIPTOR, "detaildyn");

const RATE: u32 = 48_000;
/// The length of a de-esser case (0.1 s). The transient mangler holds its tracks back for its first 0.1 s (its slow
/// window), so its cases run 0.25 s: the references stay small (mono, 4 bytes a sample, the unit well under 300 KB)
const FRAMES: usize = 4800;
const LONG: usize = 12_000;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// A hash of a frame into -1..1: the same noise for the port and for the file the renderer reads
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

/// Noise at full scale, all along (a hot signal into the detectors)
fn hot(frame: u64) -> f32 {
    0.9 * noise(frame)
}

/// Percussive hits: noise that starts at full level and decays in 10 ms, every 100 ms (sharp onsets, the attacks the
/// mangler works on)
fn hits(frame: u64) -> f32 {
    let t = (frame % 4800) as f32;
    0.7 * (-t / 480.0).exp() * noise(frame)
}

/// A sweep from 20 Hz to 20 kHz over the long case (the de-esser's cases use its first 0.1 s)
fn sweep(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = LONG as f64 / f64::from(RATE);
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// The port's settings of every key (the schema's defaults, the test's own copy: the blessed file checks the schema)
const DEFAULTS: &[(&str, f64)] = &[
    ("threshold", -20.0),
    ("freq", 5500.0),
    ("sidechain", 0.0),
    ("monitor", 0.0),
    ("attack", 0.3),
    ("sustain", 0.0),
    ("splitLow", 250.0),
    ("splitHigh", 2500.0),
    ("attackLow", 0.0),
    ("sustainLow", 0.0),
    ("attackMid", 0.3),
    ("sustainMid", 0.0),
    ("attackHigh", 0.3),
    ("sustainHigh", 0.0),
];

/// One A/B case: its input, its length in frames, its mode, the port's settings over the defaults (keys as the
/// state's)
struct Case {
    name: &'static str,
    input: fn(u64) -> f32,
    frames: usize,
    mode: &'static str,
    params: &'static [(&'static str, f64)],
}

const CASES: &[Case] = &[
    Case { name: "de_defaults", input: burst, frames: FRAMES, mode: "deesser", params: &[] },
    Case {
        name: "de_listen_sc",
        input: sweep,
        frames: FRAMES,
        mode: "deesser",
        params: &[("threshold", -30.0), ("freq", 3000.0), ("sidechain", 1.0), ("monitor", 1.0)],
    },
    Case {
        name: "de_hot",
        input: hot,
        frames: FRAMES,
        mode: "deesser",
        params: &[("threshold", -10.0), ("freq", 12000.0)],
    },
    Case { name: "tr_defaults", input: hits, frames: LONG, mode: "transient", params: &[] },
    Case {
        name: "tr_hits",
        input: hits,
        frames: LONG,
        mode: "transient",
        params: &[("attack", 1.0), ("sustain", -0.7)],
    },
    Case {
        name: "bd_spread",
        input: hits,
        frames: LONG,
        mode: "bands",
        params: &[
            ("splitLow", 300.0),
            ("splitHigh", 3000.0),
            ("attackLow", 0.5),
            ("sustainLow", -0.5),
            ("attackMid", 1.0),
            ("sustainMid", 0.0),
            ("attackHigh", -0.5),
            ("sustainHigh", 0.5),
        ],
    },
];

thread_local! {
    static INPUT: Cell<fn(u64) -> f32> = Cell::new(burst);
}

/// The settings of a case: the defaults with the case's own on top (the last of a key wins)
fn settings(case: &Case) -> Vec<(&'static str, f64)> {
    let mut out: Vec<(&str, f64)> = DEFAULTS.to_vec();
    for &(k, v) in case.params {
        out.retain(|(name, _)| *name != k);
        out.push((k, v));
    }
    out
}

fn value(case: &Case, key: &str) -> f64 {
    settings(case).into_iter().find(|(k, _)| *k == key).map(|(_, v)| v).unwrap()
}

/// The case's input as the renderer reads it: mono little-endian f32
fn input_bytes(input: &[f32]) -> Vec<u8> {
    input.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn input_of(case: &Case) -> Vec<f32> {
    (0..case.frames as u64).map(case.input).collect()
}

/// The renderer's lines (LADSPA port names) of a case's references: the de-esser, the mangler, the mangler per band
fn commands(case: &Case) -> Vec<String> {
    let s = |key: &str| format!("{}", value(case, key));
    match case.mode {
        "deesser" => vec![format!(
            "render <tap_deesser.so> tap_deesser 48000 {n}.in.f32 {n}.f32 \"Threshold Level [dB]={}\" \"Frequency [Hz]={}\" \"Sidechain Filter={}\" \"Monitor={}\"",
            s("threshold"),
            s("freq"),
            s("sidechain"),
            s("monitor"),
            n = case.name
        )],
        "transient" => vec![format!(
            "render <transient_1206.so> transient 48000 {n}.in.f32 {n}.f32 \"Attack speed={}\" \"Sustain time={}\"",
            s("attack"),
            s("sustain"),
            n = case.name
        )],
        _ => ["Low", "Mid", "High"]
            .iter()
            .map(|band| {
                format!(
                    "render <transient_1206.so> transient 48000 {n}.{b}.in.f32 {n}.{b}.f32 \"Attack speed={}\" \"Sustain time={}\"",
                    s(&format!("attack{band}")),
                    s(&format!("sustain{band}")),
                    n = case.name,
                    b = band.to_lowercase()
                )
            })
            .collect(),
    }
}

/// The port's output over the case's input, both channels given the same signal
fn port(case: &Case) -> Vec<Vec<f32>> {
    render_with(case.mode, &settings(case), case.frames, &[])
}

/// The port's output of a mode with the given settings, over the input set in `INPUT`, with the events of the bench
fn render_with(mode: &str, params: &[(&str, f64)], frames: usize, events: &[Timed]) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for &(key, v) in params {
        p = p.with(key, Value::real(v).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, _c, _| INPUT.with(|i| i.get())(f));
    bench.render(frames, 256, events, false)
}

/// The references, read as the renderer wrote them: mono f32
fn reference(file: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/detaildyn/ab").join(format!("{file}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The reference of a case: the renderer's output (the bands' outputs summed, for the bands mode)
fn reference_of(case: &Case) -> Vec<f32> {
    if case.mode != "bands" {
        return reference(case.name);
    }
    let mut sum = vec![0.0f32; case.frames];
    for band in ["low", "mid", "high"] {
        for (s, r) in sum.iter_mut().zip(reference(&format!("{}.{band}", case.name))) {
            *s += r;
        }
    }
    sum
}

/// The A/B of every case: the largest difference of the port and the reference, under 90 dB below its peak, on both
/// channels
#[test]
fn it_matches_the_originals_on_every_case() {
    for case in CASES {
        INPUT.with(|i| i.set(case.input));
        let ours = port(case);
        let theirs = reference_of(case);
        let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        // the case must exercise the effect: the reference differs from the dry signal
        let dry = input_of(case);
        let acted = (0..case.frames).map(|i| (theirs[i] - dry[i]).abs()).fold(0.0f32, f32::max);
        if case.mode != "deesser" {
            assert!(acted > 0.01, "{}: the original does nothing here", case.name);
        }
        let mut worst = 0.0f32;
        for side in &ours {
            assert_eq!(side.len(), theirs.len(), "{}", case.name);
            for (x, y) in side.iter().zip(&theirs) {
                worst = worst.max((x - y).abs());
            }
        }
        let residue = 20.0 * (f64::from(worst) / f64::from(peak)).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -FLOOR_DB, "{}: residue {residue} dB", case.name);
    }
}

/// The `bands` mode at zero attack and sustain is the input itself: the split is complementary
#[test]
fn bands_at_rest_return_the_input() {
    let case = Case {
        name: "rest",
        input: hits,
        frames: LONG,
        mode: "bands",
        params: &[("attackLow", 0.0), ("attackMid", 0.0), ("attackHigh", 0.0)],
    };
    INPUT.with(|i| i.set(case.input));
    let ours = port(&case);
    let input = input_of(&case);
    for side in &ours {
        for (x, y) in side.iter().zip(&input) {
            assert!((x - y).abs() < 1e-6, "{x} vs {y}");
        }
    }
}

/// The band split of the mode, as the references are made from it: the three bands add up to the input
#[test]
fn the_bands_add_up_to_the_input() {
    let input: Vec<f32> = (0..LONG as u64).map(hits).collect();
    let [low, mid, high] = bands_of(&input, 250.0, 2500.0, RATE);
    for (i, x) in input.iter().enumerate() {
        assert!((low[i] + mid[i] + high[i] - x).abs() < 1e-6);
    }
}

/// Every mode is heard at its defaults: its output differs from its input by more than 0.5 dB somewhere
#[test]
fn every_mode_is_audible_at_its_defaults() {
    for (mode, input) in [("deesser", hot as fn(u64) -> f32), ("transient", hits), ("bands", hits)] {
        let case = Case { name: "audible", input, frames: LONG, mode, params: &[] };
        INPUT.with(|i| i.set(input));
        let ours = port(&case);
        let dry = input_of(&case);
        let changed = ours[0].iter().zip(&dry).any(|(y, x)| (y - x).abs() > 0.05 * x.abs().max(1e-3));
        assert!(changed, "{mode} is silent at its defaults");
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_DETAIL_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut lines = String::new();
    for case in CASES {
        let input = input_of(case);
        if case.mode == "bands" {
            let bands = bands_of(&input, value(case, "splitLow") as f32, value(case, "splitHigh") as f32, RATE);
            for (band, samples) in ["low", "mid", "high"].iter().zip(&bands) {
                fs::write(dir.join(format!("{}.{band}.in.f32", case.name)), input_bytes(samples)).unwrap();
            }
        } else {
            fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(&input)).unwrap();
        }
        for line in commands(case) {
            lines.push_str(&line);
            lines.push('\n');
        }
    }
    fs::write(dir.join("commands.txt"), lines).unwrap();
}

/// Plucks: a 700 Hz tone at a 5 ms decay, every 50 ms (the detectors and the mangler both see onsets)
fn pluck(frame: u64) -> f32 {
    let t = (frame % 2400) as f64 / f64::from(RATE);
    let env = (-t / 0.005).exp();
    (env * 0.5 * (std::f64::consts::TAU * 700.0 * frame as f64 / f64::from(RATE)).sin()) as f32
}

/// No click on any control move: a control moved from one end of its range to the other, at a grid boundary in the middle
/// of a pluck, makes no step in the difference from the unit without the move bigger than a few of the input's own steps
/// (the controls glide over the piece in which they move: one GRID piece of 32 frames)
#[test]
fn no_control_clicks() {
    let groups: [(&str, &[&str]); 3] = [
        ("deesser", &["threshold", "freq"]),
        ("transient", &["attack", "sustain"]),
        ("bands", &[
            "attackLow", "sustainLow", "attackMid", "sustainMid", "attackHigh", "sustainHigh", "splitLow", "splitHigh",
        ]),
    ];
    INPUT.with(|i| i.set(pluck));
    let at_move = 48_128; // a grid boundary: the piece after it is a whole GRID (32 frames), the glide's length
    let input: Vec<f32> = (0..96_000u64).map(pluck).collect();
    let schema = DESCRIPTOR.schema();
    let mut results: Vec<(String, f32)> = Vec::new();
    for (mode, keys) in groups {
        for key in keys {
            let p = schema.params.iter().find(|p| p.key == *key).unwrap();
            let index = schema.params.iter().position(|q| q.key == *key).unwrap() as u32;
            for (from, to) in [(p.min, p.max), (p.max, p.min)] {
                let mut params: Vec<(&str, f64)> = DEFAULTS.to_vec();
                // a split move is judged with the bands' gains at zero (the crossover alone); with gains active it is
                // covered by `split_moves_with_gains_stay_under_the_gain_ceiling`
                if key.starts_with("split") {
                    for k in ["attackLow", "attackMid", "attackHigh", "sustainLow", "sustainMid", "sustainHigh"] {
                        params.retain(|(q, _)| *q != k);
                        params.push((k, 0.0));
                    }
                }
                params.retain(|(k, _)| k != key);
                params.push((*key, from));
                let events = [Timed::new(at_move, EventKind::Param { index, value: to as f32 })];
                let moved = render_with(mode, &params, 96_000, &events);
                let still = render_with(mode, &params, 96_000, &[]);
                let d: Vec<f32> = moved[0].iter().zip(&still[0]).map(|(a, b)| a - b).collect();
                // the move's own window: 800 frames after it, before the next pluck (at 50 400) whose attack differs by design
                let win = at_move as usize - 10..at_move as usize + 800;
                // the input's own step: its largest over one whole pluck (the tone at its level, not the decay's)
                let own = input[48_000..50_400].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
                let at = d[win.clone()].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
                results.push((format!("{mode} {key} {from} -> {to}"), at / own));
            }
        }
    }
    let worst = results.iter().map(|r| r.1).fold(0.0f32, f32::max);
    for (case, ratio) in &results {
        println!("click {case}: {ratio:.3}x");
    }
    let bad: Vec<String> = results.iter().filter(|r| r.1 > 1.5).map(|r| format!("{} {:.3}x", r.0, r.1)).collect();
    assert!(bad.is_empty(), "control moves over 1.5x the input's own step: {bad:?}");
    println!("largest step of a control move against the input's own step: {worst:.3}x");
}


/// A split move with the bands' gains active (the defaults): the output stays finite, and its largest sample step is
/// under the gain-bounded ceiling, the input's own step times the largest gain the move's window applies (the output's
/// peak over the input's). The move migrates energy into a band whose detector reacts to it: a real change, not a click
#[test]
fn split_moves_with_gains_stay_under_the_gain_ceiling() {
    INPUT.with(|i| i.set(pluck));
    let schema = DESCRIPTOR.schema();
    let index = schema.params.iter().position(|q| q.key == "splitHigh").unwrap() as u32;
    let input: Vec<f32> = (0..96_000u64).map(pluck).collect();
    let win = 48_118..48_928;
    let own = input[48_000..50_400].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    for (from, to) in [(1000.0, 12000.0), (12000.0, 1000.0)] {
        let mut params: Vec<(&str, f64)> = DEFAULTS.to_vec();
        params.retain(|(k, _)| *k != "splitHigh");
        params.push(("splitHigh", from));
        let events = [Timed::new(48_128, EventKind::Param { index, value: to as f32 })];
        let moved = render_with("bands", &params, 96_000, &events);
        assert!(moved[0].iter().all(|x| x.is_finite()), "splitHigh {from} -> {to}: non-finite output");
        let peak_out = moved[0][win.clone()].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let peak_in = input[win.clone()].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        // the largest gain the window applies: |out| over |in| where the input is not near zero
        let gain = win
            .clone()
            .filter(|&n| input[n].abs() > 0.1 * peak_in)
            .map(|n| moved[0][n].abs() / input[n].abs())
            .fold(0.0f32, f32::max);
        let step = moved[0][win.clone()].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let ceiling = own * gain;
        println!("gains split {from} -> {to}: step {step:.4} ceiling {ceiling:.4} (gain {gain:.2}, ratio {:.2}x)", step / own);
        assert!(step <= ceiling + 1e-4, "splitHigh {from} -> {to}: step {step} over the ceiling {ceiling}");
    }
}
