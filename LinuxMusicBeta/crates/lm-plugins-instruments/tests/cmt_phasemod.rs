//! Phase Modulated Voice (cmt `phasemod`): the contract, the A/B against the original's compiled code, that a note is heard
//! at the defaults, lets itself go, and scales linearly with the velocity (the note's level).
//!
//! The references are the original's renders (`data/cmtphasemod/ab/`, the commands in its README): one note, let go after
//! 0.125 s, rendered by the original's `cmt.so` 48 kHz mono at velocity 1. The case values here are the ones the references
//! were rendered with.

mod common;

lm_plugin::contract_tests!(lm_plugins_instruments::cmt_phasemod::DESCRIPTOR, "cmtphasemod");

use common::{render, state};
use lm_plugin::testing::{note_off, note_on};
use lm_plugins_instruments::cmt_phasemod::{DESCRIPTOR, OPS, WAVE_KEYS, index};
use lm_state::Value;

const RATE: u32 = 48_000;
const SEED: u64 = 7;
const FRAMES: usize = 12_000;
const ON: u64 = 0;
const OFF: u64 = 6_016;
/// The host's fade-in of a note (at most 92 frames at 48 kHz)
const FADE_IN: usize = 100;

fn reference(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// One operator's numeric settings: modulation, octave, attack, decay, sustain, release
type Op = [f64; 6];

const KEYS: [&str; 6] = ["Modulation", "Octave", "Attack", "Decay", "Sustain", "Release"];

/// The parameters of a case: the operators' settings (named `dco<n><Key>`). The cases give the original's octaves
/// (`2^x`); the parameter is in semitones, so the octave goes in as `12 x`
fn params(ops: &[Op]) -> Vec<(String, f64)> {
    let mut v = Vec::new();
    for (o, op) in ops.iter().enumerate() {
        for (k, value) in op.iter().enumerate() {
            let value = if KEYS[k] == "Octave" { value * 12.0 } else { *value };
            v.push((format!("dco{}{}", o + 1, KEYS[k]), value));
        }
    }
    v
}

fn residue_db(ours: &[f32], theirs: &[f32]) -> f64 {
    let mut worst = 0.0f64;
    let mut peak = 0.0f64;
    for n in (ON as usize + FADE_IN)..FRAMES {
        worst = worst.max(f64::from((ours[n] - theirs[n]).abs()));
        peak = peak.max(f64::from(theirs[n].abs()));
    }
    20.0 * (worst / peak).log10()
}

struct Case {
    name: &'static str,
    reference: &'static [u8],
    ops: Vec<Op>,
    waves: [usize; OPS],
    key: u8,
}

fn check(c: &Case) {
    let mut p: Vec<(&str, f64)> = Vec::new();
    let owned = params(&c.ops);
    for (k, v) in &owned {
        p.push((k.as_str(), *v));
    }
    let fields: Vec<(String, Value)> =
        c.waves.iter().enumerate().map(|(o, w)| (format!("dco{}Wave", o + 1), Value::text(WAVE_KEYS[*w]))).collect();
    let fields: Vec<(&str, Value)> = fields.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    let s = state(&p, &fields);
    let events = [note_on(ON, 1, c.key, 1.0), note_off(OFF, 1, c.key)];
    let ours = render(&DESCRIPTOR, &s, RATE, SEED, FRAMES, &events);
    assert_eq!(ours[0], ours[1], "{}: a mono note on both sides", c.name);
    let theirs = reference(c.reference);
    assert_eq!(theirs.len(), FRAMES, "{}: the reference's length", c.name);
    let db = residue_db(&ours[0], &theirs);
    eprintln!("cmtphasemod {}: residue {db:.1} dB", c.name);
    assert!(db <= -90.0, "{}: residue {db:.1} dB against the original", c.name);
}

/// The defaults of the port (the instrument's own, see `DEFAULTS` in the module)
fn defaults_ops() -> Vec<Op> {
    vec![
        [0.0, 1.0, 0.01, 0.35, 0.0, 0.1],
        [0.45, 0.0, 0.01, 1.5, 0.3, 0.4],
        [0.0, 1.0, 0.01, 0.25, 0.0, 0.2],
        [0.0, 2.0, 0.01, 0.6, 0.0, 0.3],
        [0.0, 0.0, 0.01, 0.9, 0.0, 0.3],
        [0.0, -1.0, 0.01, 0.5, 0.0, 0.2],
    ]
}

#[test]
fn ab_against_the_original_at_the_defaults() {
    check(&Case {
        name: "defaults",
        reference: include_bytes!("data/cmtphasemod/ab/defaults.f32"),
        ops: defaults_ops(),
        waves: [0; OPS],
        key: 69,
    });
}

#[test]
fn ab_against_the_original_e_piano() {
    let mut ops = defaults_ops();
    ops[0] = [0.0, 1.0, 0.01, 0.4, 0.0, 0.1];
    ops[1] = [0.9, 0.0, 0.01, 1.2, 0.2, 0.5];
    check(&Case {
        name: "e_piano",
        reference: include_bytes!("data/cmtphasemod/ab/e_piano.f32"),
        ops,
        waves: [1, 0, 0, 0, 0, 0],
        key: 57,
    });
}

#[test]
fn ab_against_the_original_stacked_chain() {
    let ops = vec![
        [0.3, 0.0, 0.01, 0.8, 0.2, 0.3],
        [0.6, 1.0, 0.01, 0.6, 0.1, 0.4],
        [0.4, 0.0, 0.01, 0.9, 0.0, 0.3],
        [0.5, -1.0, 0.01, 0.5, 0.2, 0.2],
        [0.2, 1.0, 0.01, 0.7, 0.0, 0.3],
        [0.0, 0.0, 0.05, 0.6, 0.5, 0.6],
    ];
    check(&Case {
        name: "stacked_chain",
        reference: include_bytes!("data/cmtphasemod/ab/stacked_chain.f32"),
        ops,
        waves: [0, 1, 2, 3, 4, 0],
        key: 81,
    });
}

#[test]
fn ab_against_the_original_square_saw_long() {
    check(&Case {
        name: "square_saw_long",
        reference: include_bytes!("data/cmtphasemod/ab/square_saw_long.f32"),
        ops: vec![[0.0, 0.0, 0.01, 2.0, 1.0, 0.5]; OPS],
        waves: [2, 3, 2, 3, 0, 1],
        key: 57,
    });
}

/// A note is heard at the defaults (the note's level, not a click)
#[test]
fn a_note_is_heard_at_the_defaults() {
    let s = state(&[], &[]);
    let x = render(&DESCRIPTOR, &s, RATE, SEED, FRAMES, &[note_on(ON, 1, 69, 1.0), note_off(OFF, 1, 69)]);
    let peak = x[0][ON as usize + FADE_IN..OFF as usize].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak > 0.1, "the default note peaks at {peak}");
}

/// The velocity is the note's level: half the velocity, half the sound
#[test]
fn the_velocity_is_the_level() {
    let s = state(&[], &[]);
    let full = render(&DESCRIPTOR, &s, RATE, SEED, FRAMES, &[note_on(ON, 1, 69, 1.0), note_off(OFF, 1, 69)]);
    let half = render(&DESCRIPTOR, &s, RATE, SEED, FRAMES, &[note_on(ON, 1, 69, 0.5), note_off(OFF, 1, 69)]);
    for n in (ON as usize + FADE_IN)..FRAMES {
        assert!((half[0][n] - 0.5 * full[0][n]).abs() <= 1e-6, "frame {n}");
    }
}

/// The note lets itself go: its envelopes end the voice, which then gives no sound at all (the defaults' longest release
/// is 0.4 s, which falls to -100 dB in about 1.5 s; the voice is kept for four times it)
#[test]
fn the_released_note_ends() {
    let len = 4 * RATE as usize;
    let s = state(&[], &[]);
    let x = render(&DESCRIPTOR, &s, RATE, SEED, len, &[note_on(ON, 1, 69, 1.0), note_off(OFF, 1, 69)]);
    let end = OFF as usize + (2.5 * f64::from(RATE)) as usize;
    assert!(x[0][end..].iter().all(|v| *v == 0.0), "silent after its release");
}

#[test]
fn operator_indices_follow_the_original_ports() {
    assert_eq!(index(0, 0), 0);
    assert_eq!(index(5, 5), 35);
}

/// The default note is heard in every voice mode of the instrument functions (poly, mono, legato)
#[test]
fn a_note_is_heard_in_every_voice_mode() {
    for mode in ["poly", "mono", "legato"] {
        let s = state(&[], &[("voiceMode", Value::text(mode))]);
        let x = render(&DESCRIPTOR, &s, RATE, SEED, FRAMES, &[note_on(ON, 1, 69, 0.8), note_off(OFF, 1, 69)]);
        let peak = x[0][ON as usize + FADE_IN..OFF as usize].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.1, "{mode}: the default note peaks at {peak}");
    }
}

/// The octaves are semitones in the schema (`-24` to `24`), and a saved state of version 1 (the original's octaves)
/// comes up as semitones: an octave of `-1` is `-12` semitones
#[test]
fn the_octaves_are_semitones() {
    let schema = DESCRIPTOR.schema();
    for op in 1..=OPS {
        let p = schema.params.iter().find(|p| p.key == format!("dco{op}Octave")).unwrap();
        assert_eq!((p.min, p.max, p.unit), (-24.0, 24.0, "st"), "dco{op}Octave");
    }
    let waves: Vec<(String, Value)> = (1..=OPS).map(|o| (format!("dco{o}Wave"), Value::text("sine"))).collect();
    let fields: Vec<(&str, Value)> = waves.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    let registry = lm_plugin::Registry::new(&[&DESCRIPTOR]).unwrap();
    // (the version 1 octaves of the defaults, in the original's units: the saved state has them all)
    let v1_octaves = [("dco1Octave", 1.0), ("dco2Octave", 0.0), ("dco3Octave", 1.0), ("dco4Octave", 2.0), ("dco5Octave", 0.0), ("dco6Octave", -1.0)];
    let v1 = registry.complete(DESCRIPTOR.id, &state(&v1_octaves, &fields)).unwrap();
    let up = registry.load(DESCRIPTOR.id, 1, v1).unwrap();
    let got = up.get(lm_state::PARAMS_KEY).and_then(|p| p.get("dco6Octave")).and_then(Value::as_real).unwrap();
    assert!((got + 12.0).abs() < 1e-12, "{got}");
}
