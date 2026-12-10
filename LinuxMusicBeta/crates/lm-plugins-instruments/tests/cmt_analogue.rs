//! Analogue Voice (cmt `analogue`): the contract, the A/B against the original's compiled code, and that a note is heard at
//! the defaults and lets itself go.
//!
//! The references are the original's renders (`data/cmtanalogue/ab/`, the commands in its README): one note at key 69,
//! 57 or 81, let go after 0.125 s, rendered by the original's `cmt.so` 48 kHz mono. The case values here are the ones the
//! references were rendered with.

mod common;

lm_plugin::contract_tests!(lm_plugins_instruments::cmt_analogue::DESCRIPTOR, "cmtanalogue");

use common::{render, state};
use lm_plugin::testing::{note_off, note_on};
use lm_plugins_instruments::cmt_analogue::DESCRIPTOR;
use lm_state::Value;

const RATE: u32 = 48_000;
const SEED: u64 = 5;
/// The references' length and the note's frames (the note starts at frame 0, is let go at 6016)
const FRAMES: usize = 12_000;
const ON: u64 = 0;
const OFF: u64 = 6_016;
/// The host's fade-in of a note (at most 92 frames at 48 kHz)
const FADE_IN: usize = 100;

fn reference(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

struct Case {
    name: &'static str,
    reference: &'static [u8],
    params: &'static [(&'static str, f64)],
    waves: (&'static str, &'static str),
    key: u8,
    velocity: f32,
}

/// The residue of ours against the original, in dB under the reference's peak, after the fade-in
fn residue_db(ours: &[f32], theirs: &[f32]) -> f64 {
    let mut worst = 0.0f64;
    let mut peak = 0.0f64;
    for n in (ON as usize + FADE_IN)..FRAMES {
        worst = worst.max(f64::from((ours[n] - theirs[n]).abs()));
        peak = peak.max(f64::from(theirs[n].abs()));
    }
    20.0 * (worst / peak).log10()
}

fn check(c: &Case) {
    let s = state(c.params, &[("dco1Wave", Value::text(c.waves.0)), ("dco2Wave", Value::text(c.waves.1))]);
    let events = [note_on(ON, 1, c.key, c.velocity), note_off(OFF, 1, c.key)];
    let ours = render(&DESCRIPTOR, &s, RATE, SEED, FRAMES, &events);
    assert_eq!(ours[0], ours[1], "{}: a mono note on both sides", c.name);
    let theirs = reference(c.reference);
    assert_eq!(theirs.len(), FRAMES, "{}: the reference's length", c.name);
    let db = residue_db(&ours[0], &theirs);
    eprintln!("cmtanalogue {}: residue {db:.1} dB", c.name);
    assert!(db <= -90.0, "{}: residue {db:.1} dB against the original", c.name);
}

#[test]
fn ab_against_the_original_at_the_defaults() {
    check(&Case {
        name: "defaults",
        reference: include_bytes!("data/cmtanalogue/ab/defaults.f32"),
        params: &[],
        waves: ("sawtooth", "square"),
        key: 69,
        velocity: 0.8,
    });
}

#[test]
fn ab_against_the_original_bright_lead() {
    check(&Case {
        name: "bright_lead",
        reference: include_bytes!("data/cmtanalogue/ab/bright_lead.f32"),
        params: &[
            ("dco1Fm", 0.5),
            ("dco1Pwm", 1.0),
            ("dco2Octave", 3.0), // (a quarter of an octave, in semitones)
            ("filtEnvMod", 8.0),
            ("filtRes", 0.7),
            ("filtAttack", 0.02),
            ("filtDecay", 0.3),
            ("filtSustain", 0.4),
            ("lfoFreq", 0.8),
            ("lfoFadeIn", 0.1),
            ("dco2Pwm", 0.3),
        ],
        waves: ("square", "triangle"),
        key: 57,
        velocity: 1.0,
    });
}

#[test]
fn ab_against_the_original_hot_rectified() {
    check(&Case {
        name: "hot_rectified",
        reference: include_bytes!("data/cmtanalogue/ab/hot_rectified.f32"),
        params: &[
            ("dco1Sustain", 2.0),
            ("filtRes", 0.95),
            ("dco2Attack", 0.05),
            ("dco2Sustain", 1.5),
            ("filtSustain", 2.0),
            ("dco1Decay", 0.2),
            ("dco1Release", 1.0),
        ],
        waves: ("rectified", "sine"),
        key: 81,
        velocity: 1.0,
    });
}

#[test]
fn ab_against_the_original_pwm_sweep_and_lfo() {
    check(&Case {
        name: "pwm_sweep_lfo",
        reference: include_bytes!("data/cmtanalogue/ab/pwm_sweep_lfo.f32"),
        params: &[
            ("dco1Pwm", 2.5),
            ("dco2Pwm", -0.1),
            ("lfoFreq", 0.5),
            ("lfoFadeIn", 0.2),
            ("dco1Fm", -0.7),
            ("dco2Fm", 0.4),
            ("filtLfoMod", 3.0),
            ("filtRes", 0.5),
            ("filtEnvMod", 3.0),
            ("dco1Attack", 0.02),
            ("dco1Decay", 0.4),
            ("dco1Sustain", 0.5),
        ],
        waves: ("sawtooth", "triangle"),
        key: 69,
        velocity: 0.5,
    });
}

/// A note is heard at the defaults (the note's level, not a click)
#[test]
fn a_note_is_heard_at_the_defaults() {
    let s = state(&[], &[]);
    let x = render(&DESCRIPTOR, &s, RATE, SEED, FRAMES, &[note_on(ON, 1, 69, 0.8), note_off(OFF, 1, 69)]);
    let peak = x[0][ON as usize + FADE_IN..OFF as usize].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak > 0.1, "the default note peaks at {peak}");
}

/// The note lets itself go: its envelopes end the voice, which then gives no sound at all
#[test]
fn the_released_note_ends() {
    let len = 3 * RATE as usize;
    let s = state(&[], &[]);
    let x = render(&DESCRIPTOR, &s, RATE, SEED, len, &[note_on(ON, 1, 69, 0.8), note_off(OFF, 1, 69)]);
    let end = OFF as usize + (1.5 * f64::from(RATE)) as usize;
    assert!(x[0][end..].iter().all(|v| *v == 0.0), "silent after its release");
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

/// The octaves are semitones on the face and in the schema: 0 to 12 (a whole octave), and a saved state of version 1
/// (the original's octaves) comes up as semitones: `0.25` octave is `3` semitones
#[test]
fn the_octaves_are_semitones() {
    let schema = DESCRIPTOR.schema();
    for key in ["dco1Octave", "dco2Octave"] {
        let p = schema.params.iter().find(|p| p.key == key).unwrap();
        assert_eq!((p.min, p.max, p.unit), (if key == "dco1Octave" { 0.012 } else { 0.0 }, 12.0, "st"), "{key}");
    }
    let waves = [("dco1Wave", Value::text("sawtooth")), ("dco2Wave", Value::text("square"))];
    let registry = lm_plugin::Registry::new(&[&DESCRIPTOR]).unwrap();
    // (the version 1 octaves, in the original's units: the saved state has them all)
    let v1_octaves = [("dco1Octave", 0.001), ("dco2Octave", 0.25)];
    let v1 = registry.complete(DESCRIPTOR.id, &state(&v1_octaves, &waves)).unwrap();
    let up = registry.load(DESCRIPTOR.id, 1, v1).unwrap();
    let got = up.get(lm_state::PARAMS_KEY).and_then(|p| p.get("dco2Octave")).and_then(Value::as_real).unwrap();
    assert!((got - 3.0).abs() < 1e-12, "{got}");
}
