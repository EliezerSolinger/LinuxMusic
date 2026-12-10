//! Calf Filterclavier: the contract, the A/B against Calf's own code for the filter path, and the note path against
//! what the notes are meant to do.
//!
//! **What the reference can and cannot say.** The renderer (`tools/ladspa-ab/render`) runs the library's LADSPA build,
//! and its wrapper has no MIDI: the unit never gets a `note_on`, and `render --list` shows no port for a note. So the
//! original always runs at its start-up state, last note -1 and last velocity -1: the cutoff is `note_to_hz(-1 +
//! TRANSPOSE, DETUNE)`, the resonance a hair under the lowest, the band-pass gain a hair under 1. The references
//! (`tests/data/calf/filterclavier/`, their commands in its README) therefore prove the filter path (the glides, the
//! recalculation, every mode, the gains and the meters) at the notes the knobs can reach without a keyboard
//! (TRANSPOSE moves that cutoff up to note 47, 123 Hz). The note path (`note_on` / `note_off`) has no reference: it is
//! proven against the Calf Filter unit, itself proven against the original: after a note, once the glides have settled,
//! the filter must be that unit's at the note's pitch and the velocity's resonance, and so on (the tests below).
//!
//! The inputs are made here (`write_references_inputs`, behind `LM_CALF_REFS_OUT=<dir>`: it writes them and the
//! renderer's command lines).

lm_plugin::contract_tests!(lm_plugins_effects::calf::filterclavier::DESCRIPTOR, "calf-filterclavier");

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, note_off, note_on, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_plugins_effects::calf::filter;
use lm_plugins_effects::calf::filterclavier::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.125 s: the six references stay under 300 KB
const FRAMES: usize = 6000;

/// A hash of (frame, channel) into -1..1
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

fn steady(frame: u64, ch: usize) -> f32 {
    0.3 * noise(frame, ch)
}

/// Bursts of a tone decaying over a steady body
fn hits(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let k = frame % 2400;
    let burst = 0.5 * (-(k as f32) / 400.0).exp() * (t * 1000.0 * std::f32::consts::TAU).sin();
    let body = 0.2 * (t * 200.0 * std::f32::consts::TAU).sin();
    (burst + body) * if ch == 0 { 1.0 } else { 0.7 }
}

fn hot(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    (2.0 * (t * 2000.0 * std::f32::consts::TAU).sin() * 0.5 + hits(frame, 0)) * if ch == 0 { 1.0 } else { 0.9 }
}

fn sweep(frame: u64, ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let total = FRAMES as f64 / f64::from(RATE);
    let phase = std::f64::consts::TAU * (20.0 * t + (20_000.0 - 20.0) * t * t / (2.0 * total));
    (if ch == 0 { 0.5 } else { 0.25 } * phase.sin()) as f32
}

struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    mode: &'static str,
}

const CASES: &[Case] = &[
    Case { name: "defaults", input: hits, params: &[], mode: "6db_oct_bandpass" },
    Case {
        name: "lp24_t48",
        input: steady,
        params: &[("transpose", 48.0), ("maxres", 8.0), ("inertia", 100.0)],
        mode: "24db_oct_lowpass",
    },
    Case {
        name: "bp12_detune_hot",
        input: hot,
        params: &[("transpose", 40.0), ("detune", 37.0), ("inertia", 5.0)],
        mode: "12db_oct_bandpass",
    },
    Case {
        name: "br18_levels_slow",
        input: sweep,
        params: &[("transpose", 48.0), ("detune", -100.0), ("level_in", 2.0), ("level_out", 0.5), ("inertia", 2000.0)],
        mode: "18db_oct_bandreject",
    },
    Case {
        name: "hp36_t35",
        input: hits,
        params: &[("transpose", 35.0), ("maxres", 1.5), ("inertia", 50.0)],
        mode: "36db_oct_highpass",
    },
    Case {
        name: "bp18_t45",
        input: steady,
        params: &[("transpose", 45.0), ("maxres", 20.0), ("inertia", 30.0), ("level_in", 0.5)],
        mode: "18db_oct_bandpass",
    },
];

/// Calf's mode keys as the face derives them, for the renderer's index
const MODES: [&str; 13] = [
    "12db_oct_lowpass",
    "24db_oct_lowpass",
    "36db_oct_lowpass",
    "12db_oct_highpass",
    "24db_oct_highpass",
    "36db_oct_highpass",
    "6db_oct_bandpass",
    "12db_oct_bandpass",
    "18db_oct_bandpass",
    "6db_oct_bandreject",
    "12db_oct_bandreject",
    "18db_oct_bandreject",
    "allpass",
];

thread_local! {
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(steady);
}

fn input_fn(frame: u64, ch: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The output of a descriptor over `input` with the settings and the events given (two channels)
fn run(
    d: &'static Descriptor,
    params: &[(&str, f64)],
    mode: &str,
    input: fn(u64, usize) -> f32,
    frames: usize,
    events: &[Timed],
) -> Vec<Vec<f32>> {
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
    let mut bench = Bench::effect(processor, spec, 2, 0, input_fn);
    bench.render(frames, 256, events, false)
}

fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/filterclavier").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(), Vec::new()];
    for frame in floats.chunks_exact(2) {
        sides[0].push(frame[0]);
        sides[1].push(frame[1]);
    }
    sides
}

fn residue_db(a: &[Vec<f32>], b: &[Vec<f32>], from: usize) -> f64 {
    let peak = b.iter().flat_map(|c| &c[from..]).fold(0.0f32, |m, x| m.max(x.abs()));
    let mut worst = 0.0f32;
    for (x, y) in a.iter().zip(b) {
        for (p, q) in x[from..].iter().zip(&y[from..]) {
            worst = worst.max((p - q).abs());
        }
    }
    20.0 * f64::from(worst / peak).max(1e-12).log10()
}

/// The A/B of every case: the filter path at the start-up state (no notes), under 90 dB below the reference's peak
#[test]
fn it_matches_calf_on_every_case_without_notes() {
    let mut failed = Vec::new();
    for case in CASES {
        let ours = run(&DESCRIPTOR, case.params, case.mode, case.input, FRAMES, &[]);
        let theirs = reference(case.name);
        assert_eq!(ours[0].len(), theirs[0].len(), "{}", case.name);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.001, "{}: the reference is silent", case.name);
        let db = residue_db(&ours, &theirs, 0);
        println!("filterclavier {}: residue {db:.1} dB (peak {peak:.4})", case.name);
        if db >= -90.0 {
            failed.push(format!("{}: {db:.1} dB", case.name));
        }
    }
    assert!(failed.is_empty(), "residues over -90 dB: {failed:?}");
}

/// `note_to_hz` as the original has it
fn hz(note: i32, transpose: f64, detune: f64) -> f64 {
    440.0 * 2.0f64.powf((f64::from(note) + transpose - 69.0 + detune / 100.0) / 12.0)
}

fn resonance(velocity: i32, maxres: f64) -> f64 {
    f64::from(velocity) / 127.0 * (maxres - 0.707 + 0.001) + 0.707
}

/// The same signal through the Calf Filter unit at a cutoff and a resonance (the unit's inertia is the glide's)
fn filter_unit(freq: f64, res: f64, mode: &str, input: fn(u64, usize) -> f32, frames: usize) -> Vec<Vec<f32>> {
    run(&filter::DESCRIPTOR, &[("freq", freq), ("res", res), ("inertia", 20.0)], mode, input, frames, &[])
}

/// Settled for this long (frames): the glides of 20 ms are over and the filters' memories are of the new settings
const SETTLED: usize = 14_400;
const LONG: usize = 24_000;

/// After a note-on the filter is the Filter unit's at the note's pitch and the velocity's resonance (a low-pass: the
/// gain stays at 1), transposed and detuned as the knobs say
#[test]
fn a_note_sets_the_cutoff_and_the_resonance() {
    for (note, velocity, transpose, detune, maxres) in [(60, 100, 0.0, 0.0, 32.0), (48, 40, 7.0, 25.0, 12.0)] {
        let params = [("transpose", transpose), ("detune", detune), ("maxres", maxres), ("inertia", 20.0)];
        let events = [note_on(0, 1, note as u8, velocity as f32 / 127.0)];
        let clavier = run(&DESCRIPTOR, &params, "24db_oct_lowpass", steady, LONG, &events);
        let expected =
            filter_unit(hz(note, transpose, detune), resonance(velocity, maxres), "24db_oct_lowpass", steady, LONG);
        let db = residue_db(&clavier, &expected, SETTLED);
        println!("note {note} velocity {velocity}: residue {db:.1} dB");
        assert!(db < -80.0, "note {note}: residue {db} dB against the Filter unit");
    }
}

/// A band-pass's gain rises with the velocity: the gain of each section goes from 1 at velocity 0 to 32 (6 dB/oct, one
/// section), 32/6 (12 dB/oct, two sections: 28 in all) or 32/10.5 (18 dB/oct, three: 28 in all) at 127
#[test]
fn the_band_pass_gain_follows_the_velocity() {
    for (mode, unit_mode, max_gain, sections) in [
        ("6db_oct_bandpass", "6db_oct_bandpass", 32.0f64, 1),
        ("12db_oct_bandpass", "12db_oct_bandpass", 32.0 / 6.0, 2),
        ("18db_oct_bandpass", "18db_oct_bandpass", 32.0 / 10.5, 3),
    ] {
        let params = [("maxres", 4.0), ("inertia", 20.0)];
        let velocity = 90;
        let events = [note_on(0, 1, 62, velocity as f32 / 127.0)];
        let clavier = run(&DESCRIPTOR, &params, mode, steady, LONG, &events);
        let unit = filter_unit(hz(62, 0.0, 0.0), resonance(velocity, 4.0), unit_mode, steady, LONG);
        let gain = (f64::from(velocity) / 127.0 * (max_gain - 1.0) + 1.0).powi(sections);
        let scaled: Vec<Vec<f32>> =
            unit.iter().map(|c| c.iter().map(|x| (f64::from(*x) * gain) as f32).collect()).collect();
        let db = residue_db(&clavier, &scaled, SETTLED);
        println!("{mode}: gain {gain:.3}, residue {db:.1} dB");
        assert!(db < -80.0, "{mode}: residue {db} dB");
    }
}

/// The note-off of the last note lets the resonance fall to its lowest and the gain to 1, the cutoff staying at the
/// note's pitch: the filter is the Filter unit's at that pitch with the lowest resonance
#[test]
fn the_note_off_lets_the_resonance_fall_and_the_cutoff_stay() {
    let params = [("maxres", 20.0), ("inertia", 20.0)];
    let events = [note_on(0, 1, 55, 1.0), note_off(6000, 1, 55)];
    let clavier = run(&DESCRIPTOR, &params, "6db_oct_bandpass", steady, LONG * 2, &events);
    let unit = filter_unit(hz(55, 0.0, 0.0), 0.707, "6db_oct_bandpass", steady, LONG * 2);
    let db = residue_db(&clavier, &unit, 6000 + SETTLED);
    println!("after the note-off: residue {db:.1} dB");
    assert!(db < -80.0, "residue {db} dB");
}

/// A note-off of another note than the last one changes nothing; a second note takes over; and every note released
/// (stop, locate) is the last note's end
#[test]
fn only_the_last_notes_end_counts() {
    let params = [("maxres", 20.0)];
    let held = [note_on(0, 1, 50, 0.8), note_on(2000, 2, 64, 0.6)];
    let a = run(&DESCRIPTOR, &params, "24db_oct_lowpass", steady, LONG, &held);
    let mut with_off = held.to_vec();
    with_off.push(note_off(4000, 1, 50));
    let b = run(&DESCRIPTOR, &params, "24db_oct_lowpass", steady, LONG, &with_off);
    assert_eq!(a, b, "the end of a note under the last one changes nothing");
    // the second note is the one followed
    let unit = filter_unit(hz(64, 0.0, 0.0), resonance(76, 20.0), "24db_oct_lowpass", steady, LONG);
    assert!(residue_db(&a, &unit, SETTLED) < -75.0, "the second note's pitch");
    // the last note's end lets the resonance go
    let mut ended = held.to_vec();
    ended.push(note_off(4000, 2, 64));
    let c = run(&DESCRIPTOR, &params, "24db_oct_lowpass", steady, LONG, &ended);
    assert_ne!(a, c);
    // every note released does the same as that note-off
    let mut released = held.to_vec();
    released.push(Timed::new(4000, EventKind::AllNotesRelease));
    let d = run(&DESCRIPTOR, &params, "24db_oct_lowpass", steady, LONG, &released);
    assert_eq!(c, d, "AllNotesRelease is the last note's end");
}

/// The notes land at their sample: the same notes through blocks of other sizes give the same audio
#[test]
fn the_notes_are_the_same_for_any_block_size() {
    let params = [("maxres", 12.0), ("inertia", 7.0)];
    let events = [note_on(300, 1, 57, 0.7), note_on(5000, 2, 69, 1.0), note_off(9000, 2, 69)];
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    INPUT.with(|i| i.set(steady));
    let mut outs = Vec::new();
    for block in [32usize, 64, 256] {
        let mut bench = Bench::effect(registry.build(DESCRIPTOR.id, &state, &cx).unwrap(), spec, 2, 0, input_fn);
        outs.push(bench.render(12_000, block, &events, false));
    }
    assert_eq!(outs[0], outs[1]);
    assert_eq!(outs[1], outs[2]);
}

/// Writes the inputs and the renderer's command lines (behind `LM_CALF_REFS_OUT`)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_CALF_REFS_OUT") else { return };
    let dir = Path::new(&dir).join("filterclavier");
    fs::create_dir_all(&dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        let mut bytes = Vec::new();
        for frame in 0..FRAMES as u64 {
            for ch in 0..2 {
                bytes.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
            }
        }
        fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
        let get = |key: &str, default: f64| case.params.iter().find(|(k, _)| *k == key).map_or(default, |(_, v)| *v);
        let mode = MODES.iter().position(|m| *m == case.mode).unwrap();
        commands.push_str(&format!(
            "render <veal.so> Filterclavier 48000 {name}.in.f32 {name}.f32 \"Transpose={}\" \"Detune={}\" \
             \"Max. Resonance={}\" \"Mode={mode}\" \"Portamento time={}\" \"Bypass=0\" \"Input Gain={}\" \
             \"Output Gain={}\"\n",
            get("transpose", 0.0),
            get("detune", 0.0),
            get("maxres", 32.0),
            get("inertia", 20.0),
            get("level_in", 1.0),
            get("level_out", 1.0),
            name = case.name
        ));
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
