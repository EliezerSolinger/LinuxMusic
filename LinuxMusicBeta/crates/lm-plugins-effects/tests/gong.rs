//! The gong against the originals: the port renders each case of `CASES` and the reference (swh's gong model, or the gong
//! beater in front of it, run by `tools/ladspa-ab/render` from the swh library) is in `tests/data/gong/ab/`, its command
//! lines in the README there. The residue must be at least 90 dB under the reference's peak, on every case, on both
//! sides of a stereo channel (the reference is mono: the same input on both sides, each side compared with it).
//!
//! Each case names its settings by the port's keys; the renderer's settings are the same values under the LADSPA port
//! names, every port given (the originals' defaults for the rest). `LM_GONG_REFS_OUT=<dir>` writes the inputs and the
//! renderer's command lines (`commands.txt`) for the references to be made again:
//! `LM_GONG_REFS_OUT=<dir> cargo test -p lm-plugins-effects --test gong write_references_inputs`.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, note_on, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::gong::{DESCRIPTOR, KEYS};
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::gong::DESCRIPTOR, "gong");

const RATE: u32 = 48_000;
/// A quarter second: the references stay small (one side, 4 bytes a sample; the cases at 48 KB each)
const FRAMES: usize = 12_000;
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

/// A sine near full scale (a hot excitation)
fn hot_sine(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    (0.8 * (std::f64::consts::TAU * 330.0 * t).sin()) as f32
}

/// A sweep from 40 Hz to 4 kHz over the piece
fn sweep(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = FRAMES as f64 / f64::from(RATE);
    let (f0, f1) = (40.0, 4000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// A single full-scale sample at the start
fn impulse(frame: u64) -> f32 {
    if frame == 0 { 1.0 } else { 0.0 }
}

/// A single full-scale sample at frame 99: the beater's trigger there starts the strike at frame 100, as a note at 100 does
fn impulse_99(frame: u64) -> f32 {
    if frame == 99 { 1.0 } else { 0.0 }
}

/// Two hits: noise bursts at 0.6 and 0.9 of full scale, the second at 0.125 s (the beater's trigger is above 0.05)
fn hits(frame: u64) -> f32 {
    if frame < 1920 {
        0.6 * noise(frame, 2)
    } else if (6000..7920).contains(&frame) {
        0.9 * noise(frame, 3)
    } else {
        0.0
    }
}

/// One A/B case: its input, the exciter, the port's settings by key (the others at the originals' defaults), and the
/// renderer's settings are the same values under the LADSPA port names
struct Case {
    name: &'static str,
    input: fn(u64) -> f32,
    exciter: &'static str,
    params: &'static [(&'static str, f64)],
}

const CASES: &[Case] = &[
    Case { name: "defaults", input: burst, exciter: "input", params: &[] },
    Case {
        name: "hot_sine_tuned",
        input: hot_sine,
        exciter: "input",
        params: &[
            ("dampInner", 0.1),
            ("dampOuter", 0.9),
            ("micPos", 0.8),
            ("innerSize1", 0.8),
            ("innerStiffPlus1", 0.9),
            ("innerStiffMinus1", 0.2),
            ("outerSize2", 0.3),
            ("outerStiffPlus2", 0.1),
            ("outerStiffMinus2", 0.7),
        ],
    },
    Case {
        name: "sweep_centre",
        input: sweep,
        exciter: "input",
        params: &[("dampInner", 0.9), ("micPos", 0.0), ("innerSize2", 0.9), ("innerSize3", 0.1), ("outerSize1", 0.7)],
    },
    Case {
        name: "impulse_stiff",
        input: impulse,
        exciter: "input",
        params: &[
            ("micPos", 0.5),
            ("innerStiffPlus1", 0.9),
            ("innerStiffMinus1", 0.1),
            ("innerStiffPlus2", 0.9),
            ("innerStiffMinus2", 0.1),
            ("innerStiffPlus3", 0.9),
            ("innerStiffMinus3", 0.1),
            ("innerStiffPlus4", 0.9),
            ("innerStiffMinus4", 0.1),
            ("outerStiffPlus1", 0.9),
            ("outerStiffMinus1", 0.1),
            ("outerStiffPlus2", 0.9),
            ("outerStiffMinus2", 0.1),
            ("outerStiffPlus3", 0.9),
            ("outerStiffMinus3", 0.1),
            ("outerStiffPlus4", 0.9),
            ("outerStiffMinus4", 0.1),
        ],
    },
    Case {
        name: "beater_hits",
        input: hits,
        exciter: "beater",
        params: &[
            ("impGain", -30.0),
            ("strikeGain", -6.0),
            ("strikeDuration", 0.05),
            ("dampInner", 0.3),
            ("dampOuter", 0.6),
            ("micPos", 0.4),
        ],
    },
];

thread_local! {
    static INPUT: Cell<fn(u64) -> f32> = Cell::new(burst);
}

fn case_input(frame: u64, _ch: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.get())(frame)
}

/// The LADSPA port name of a key (the renderer's `name=value`)
fn ladspa_name(key: &str) -> String {
    let waveguide = |side: &str, rest: &str| {
        if let Some(n) = rest.strip_prefix("Size") {
            format!("{side} size {n}")
        } else if let Some(n) = rest.strip_prefix("StiffPlus") {
            format!("{side} stiffness {n} +")
        } else if let Some(n) = rest.strip_prefix("StiffMinus") {
            format!("{side} stiffness {n} -")
        } else {
            panic!("no LADSPA name for {key}")
        }
    };
    if let Some(rest) = key.strip_prefix("inner") {
        return waveguide("Inner", &rest[..1].to_uppercase().chars().chain(rest[1..].chars()).collect::<String>());
    }
    if let Some(rest) = key.strip_prefix("outer") {
        return waveguide("Outer", &rest[..1].to_uppercase().chars().chain(rest[1..].chars()).collect::<String>());
    }
    match key {
        "dampInner" => "Inner damping".into(),
        "dampOuter" => "Outer damping".into(),
        "micPos" => "Mic position".into(),
        "impGain" => "Impulse gain (dB)".into(),
        "strikeGain" => "Strike gain (dB)".into(),
        "strikeDuration" => "Strike duration (s)".into(),
        other => panic!("no LADSPA name for {other}"),
    }
}

/// The originals' defaults of a key (the hints' middles; the mic a quarter; the beater as the renderer prints them)
fn default_of(key: &str) -> f64 {
    match key {
        "micPos" => 0.25,
        "impGain" => -70.0,
        "strikeGain" => 0.0,
        "strikeDuration" => 0.1005,
        _ => 0.5,
    }
}

/// Every setting of a case as the renderer takes it: the value of each key the case gives, else the default
fn ladspa_settings(case: &Case, keys: &[&str]) -> Vec<(String, String)> {
    keys.iter()
        .map(|k| {
            let v = case.params.iter().find(|(name, _)| name == k).map_or(default_of(k), |(_, v)| *v);
            (ladspa_name(k), format!("{v}"))
        })
        .collect()
}

/// The input of a case as the renderer reads it: one little-endian f32 a frame
fn input_bytes(case: &Case) -> Vec<u8> {
    (0..FRAMES as u64).flat_map(|f| (case.input)(f).to_le_bytes()).collect()
}

/// The port's output over a case's input (both sides carry the input), with its events
fn port(case: &Case, events: &[Timed]) -> Vec<Vec<f32>> {
    port_frames(case, events, FRAMES)
}

/// The port's output over `frames` frames of a case's input
fn port_frames(case: &Case, events: &[Timed], frames: usize) -> Vec<Vec<f32>> {
    INPUT.with(|i| i.set(case.input));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("exciter", Value::text(case.exciter));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, case_input);
    bench.render(frames, 256, events, false)
}

/// The reference, read as the renderer wrote it: one side of f32
fn reference(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/gong/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The residue of the port against a reference, dB under the reference's peak (the worst of both sides)
fn residue(ours: &[Vec<f32>], theirs: &[f32], name: &str) -> f64 {
    let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.01, "{name}: the reference is silent");
    let mut worst = 0.0f32;
    for side in ours {
        assert_eq!(side.len(), theirs.len(), "{name}");
        for (x, y) in side.iter().zip(theirs) {
            worst = worst.max((x - y).abs());
        }
    }
    20.0 * (f64::from(worst) / f64::from(peak)).max(1e-12).log10()
}

/// The A/B of every case: the port's two sides against the renderer's output, 90 dB under the reference's peak
#[test]
fn it_matches_the_originals_on_every_case() {
    for case in CASES {
        let ours = port(case, &[]);
        let theirs = reference(case.name);
        let db = residue(&ours, &theirs, case.name);
        println!("{}: residue {db:.1} dB", case.name);
        assert!(db < -FLOOR_DB, "{}: residue {db} dB", case.name);
    }
}

/// The defaults are audible in both exciters: the input excites the gong at its defaults, and the beater strikes it
/// from the input's transients (the output's level is the gong's, not a hiss)
#[test]
fn the_defaults_are_audible_in_both_exciters() {
    let input = port(&CASES[0], &[]);
    let level = input[0][3000..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(level > 0.01, "the input exciter at its defaults: peak {level}");
    let beaten = Case { name: "beater_defaults", input: burst, exciter: "beater", params: &[] };
    let out = port(&beaten, &[]);
    let peak = out[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.01, "the beater at its defaults: peak {peak}");
}

/// A note on the track strikes the beater (only in the beater's exciter): from the note's sample on, the same sound as
/// the input's transient that starts the strike one sample before it (the impulse's own gain at -70 dB, 0.0003, is the
/// only difference)
#[test]
fn a_note_strikes_the_beater_and_is_ignored_by_the_input_exciter() {
    let note = Case { name: "note", input: |_| 0.0, exciter: "beater", params: &[] };
    let struck = port(&note, &[note_on(100, 1, 60, 1.0)]);
    assert!(struck[0][..100].iter().all(|x| *x == 0.0), "sound before the note");
    let peak = struck[0][100..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.01, "the note did not strike: {peak}");
    let hit = Case { name: "hit", input: impulse_99, exciter: "beater", params: &[] };
    let transient = port(&hit, &[]);
    let peak_t = transient[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let worst = struck[0][100..]
        .iter()
        .zip(&transient[0][100..])
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    let db = 20.0 * (f64::from(worst) / f64::from(peak_t)).log10();
    println!("note against transient: {db:.1} dB");
    assert!(db < -60.0, "the note's strike differs from the transient's: {db} dB");
    let ignored = Case { name: "ignored", input: |_| 0.0, exciter: "input", params: &[] };
    let with_notes = port(&ignored, &[note_on(100, 1, 60, 1.0)]);
    let without = port(&ignored, &[]);
    assert_eq!(with_notes, without, "a note moved the input exciter");
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_GONG_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let beater_keys = ["impGain", "strikeGain", "strikeDuration"];
    let gong_keys: Vec<&str> = KEYS.iter().copied().filter(|k| !beater_keys.contains(k)).collect();
    let mut commands = String::new();
    for case in CASES {
        let name = case.name;
        fs::write(dir.join(format!("{name}.in.f32")), input_bytes(case)).unwrap();
        let fmt = |pairs: Vec<(String, String)>| -> String {
            pairs.iter().map(|(k, v)| format!(" \"{k}={v}\"")).collect()
        };
        if case.exciter == "beater" {
            let b = fmt(ladspa_settings(case, &beater_keys));
            commands.push_str(&format!(
                "render <gong_beater_1439.so> gongBeater 48000 {name}.in.f32 {name}.mid.f32{b}\n"
            ));
            let g = fmt(ladspa_settings(case, &gong_keys));
            commands.push_str(&format!("render <gong_1424.so> gong 48000 {name}.mid.f32 {name}.f32{g}\n"));
        } else {
            let g = fmt(ladspa_settings(case, &gong_keys));
            commands.push_str(&format!("render <gong_1424.so> gong 48000 {name}.in.f32 {name}.f32{g}\n"));
        }
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// No click on a control move: the largest step of the output around a change of each continuous control, to either
/// end of its range, is no bigger than the largest step the tone itself makes before and after
#[test]
fn no_control_clicks() {
    let case = Case { name: "clicks", input: hot_sine, exciter: "input", params: &[] };
    let keys = [
        "dampInner",
        "dampOuter",
        "micPos",
        "innerSize1",
        "innerStiffPlus1",
        "innerStiffMinus1",
        "outerSize2",
        "outerStiffPlus2",
    ];
    let mut worst = 0.0f32;
    for key in keys {
        let index = DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap();
        for value in [0.05f64, 0.95] {
            let events = [Timed::new(6_000, EventKind::Param { index: index as u32, value: value as f32 })];
            let out = port(&case, &events);
            let step = |a: usize, b: usize| out[0][a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
            let (before, after, at) = (step(3_000, 5_990), step(6_010, 11_990), step(6_000, 6_010));
            let ratio = at / before.max(after);
            println!("{key} -> {value}: step {at} against the tone's own {before} / {after}: {ratio:.2}x");
            worst = worst.max(ratio);
            assert!(at <= before.max(after), "{key} -> {value}: step {at}, the tone's own {before} / {after}");
        }
    }
    println!("largest step around a control move, against the tone's own: {worst}x");
}

/// The decay of a long tail stays out of the denormals: after a strike, 20 seconds of ringing never produces a
/// subnormal sample (the slow decay of the waveguides would otherwise pass through them and cost time)
#[test]
fn a_long_decay_has_no_subnormals() {
    let case = Case { name: "tail", input: impulse, exciter: "input", params: &[("dampInner", 0.0), ("dampOuter", 0.0)] };
    let out = port_frames(&case, &[], 20 * RATE as usize);
    let subnormals = out.iter().flatten().filter(|x| **x != 0.0 && !x.is_normal()).count();
    let last = out[0].iter().rposition(|x| *x != 0.0).unwrap_or(0);
    println!("tail: {subnormals} subnormal samples, last non-zero frame {last}");
    assert!(out.iter().flatten().all(|x| x.is_finite()), "a non-finite sample in the tail");
    assert_eq!(subnormals, 0, "{subnormals} subnormal samples in a 20 s tail");
}
