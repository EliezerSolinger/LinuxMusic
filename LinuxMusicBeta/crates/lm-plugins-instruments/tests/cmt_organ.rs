//! The cmt organ: the contract, the A/B against the original (`cmt.so`, label `organ`: one copy per note, driven per note
//! by `tools/ladspa-ab/organ-drive.c`; the references and their command lines are in `tests/data/cmtorgan/ab`), the
//! instrument against the same reference, and the switches each heard at their defaults.

mod common;

lm_plugin::contract_tests!(lm_plugins_instruments::cmt_organ::DESCRIPTOR, "cmtorgan");

use common::{agree, render, state};
use lm_plugin::testing::{note_off, note_on};
use lm_plugins_instruments::cmt_organ::{Controls, DESCRIPTOR, OrganState, TABLES, run, shape};

const RATE: u32 = 48_000;
const SEED: u64 = 7;
const FRAMES: usize = 8192;
const BLOCK: usize = 256;

/// The defaults' envelopes as ports: (attack, decay, sustain, release) for the low and the high group
const LO: [f32; 4] = [0.02, 0.5, 0.9, 0.15];
const HI: [f32; 4] = [0.02, 0.5, 0.8, 0.15];
const HARM: [f32; 6] = [0.2, 1.0, 0.0, 0.6, 0.0, 0.35];

/// One case as the driver runs it: segments of (frames, gate, frequency, velocity), the switches and the ports
struct Case {
    name: &'static str,
    segments: &'static [(usize, f32, f32, f32)],
    brass: f32,
    flute: f32,
    reed: f32,
    harm: [f32; 6],
    lo: [f32; 4],
    hi: [f32; 4],
}

const CASES: &[Case] = &[
    Case {
        name: "defaults",
        segments: &[(4096, 1.0, 440.0, 1.0), (4096, 0.0, 440.0, 1.0)],
        brass: 0.0,
        flute: 0.0,
        reed: 0.0,
        harm: HARM,
        lo: LO,
        hi: HI,
    },
    Case {
        name: "brass",
        segments: &[(4096, 1.0, 220.0, 1.0), (4096, 0.0, 220.0, 1.0)],
        brass: 1.0,
        flute: 0.0,
        reed: 0.0,
        harm: [0.7; 6],
        lo: LO,
        hi: HI,
    },
    Case {
        name: "reed_flute",
        segments: &[(4096, 1.0, 659.25, 1.0), (4096, 0.0, 659.25, 1.0)],
        brass: 0.0,
        flute: 1.0,
        reed: 1.0,
        harm: HARM,
        lo: LO,
        hi: HI,
    },
    Case {
        name: "hot",
        segments: &[(4096, 1.0, 100.0, 1.0), (4096, 0.0, 100.0, 1.0)],
        brass: 0.0,
        flute: 0.0,
        reed: 0.0,
        harm: [1.0; 6],
        lo: [0.01, 0.05, 1.0, 0.05],
        hi: [0.01, 0.05, 1.0, 0.05],
    },
    Case {
        name: "short",
        segments: &[(300, 1.0, 880.0, 1.0), (7892, 0.0, 880.0, 1.0)],
        brass: 0.0,
        flute: 0.0,
        reed: 0.0,
        harm: HARM,
        lo: [0.5, 0.5, 0.9, 0.3],
        hi: [0.5, 0.5, 0.8, 0.3],
    },
    Case {
        name: "sweep",
        segments: &[(2048, 1.0, 440.0, 0.5), (2048, 1.0, 660.0, 0.5), (4096, 0.0, 660.0, 0.5)],
        brass: 0.0,
        flute: 0.0,
        reed: 0.0,
        harm: HARM,
        lo: LO,
        hi: HI,
    },
];

/// The port's run of a case, as the driver runs the original: each segment in blocks of 256 frames with the controls
/// of the segment (the state carried across the segments)
fn port_run(case: &Case) -> Vec<f32> {
    let rate = RATE as f32;
    let env = [
        shape(rate, case.lo[0], case.lo[1], case.lo[2], case.lo[3]),
        shape(rate, case.hi[0], case.hi[1], case.hi[2], case.hi[3]),
    ];
    let mut st = OrganState::default();
    let mut out = Vec::new();
    for &(frames, gate, freq, velocity) in case.segments {
        let mut left = frames;
        while left > 0 {
            let m = left.min(BLOCK);
            let c = Controls {
                gate,
                freq,
                velocity,
                brass: case.brass,
                flute: case.flute,
                reed: case.reed,
                harm: case.harm,
                env,
            };
            let mut buf = vec![0.0f32; m];
            run(&mut st, &c, rate, &mut buf);
            out.extend_from_slice(&buf);
            left -= m;
        }
    }
    out
}

fn reference(name: &str) -> Vec<f32> {
    let path = format!("{}/tests/data/cmtorgan/ab/{name}.f32", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

/// The largest difference against the original, and the level of the reference, in dB (residue under the peak)
fn residue_db(ours: &[f32], theirs: &[f32]) -> (f32, f32) {
    assert_eq!(ours.len(), theirs.len());
    let diff = ours.iter().zip(theirs).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    let peak = theirs.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    (diff, 20.0 * (diff / peak).log10())
}

#[test]
fn ab_against_the_original_in_every_case() {
    for case in CASES {
        let ours = port_run(case);
        let theirs = reference(case.name);
        let (diff, db) = residue_db(&ours, &theirs);
        eprintln!("cmtorgan A/B {:>10}: max difference {diff:.3e}, {db:.1} dB under the peak", case.name);
        assert!(db <= -90.0, "{}: {db} dB (difference {diff})", case.name);
    }
}

#[test]
fn the_tables_are_the_originals() {
    // sin(pi/2) / 6 at a quarter of the cycle; the triangle's and the pulse's corners
    assert_eq!(TABLES.sine[4096], (1.0 / 6.0) as f32);
    assert_eq!(TABLES.sine[0], 0.0);
    assert_eq!(TABLES.triangle[0], (-1.0 / 6.0) as f32);
    // the pulse: a ramp up from 0, -1/6 for a while, a ramp through 0 to +1/6, and back to 0
    assert_eq!(TABLES.pulse[0], 0.0);
    assert_eq!(TABLES.pulse[3000], (-1.0 / 6.0) as f32);
    assert_eq!(TABLES.pulse[8192], 0.0);
    assert_eq!(TABLES.pulse[12000], (1.0 / 6.0) as f32);
}

#[test]
fn the_instrument_plays_the_defaults_as_the_original() {
    let events = [note_on(0, 1, 69, 1.0), note_off(4096, 1, 69)];
    let ours = render(&DESCRIPTOR, &state(&[], &[]), RATE, SEED, FRAMES, &events);
    let theirs = reference("defaults");
    agree(&ours[0], &theirs, RATE, 1.0e-5, "left");
    agree(&ours[1], &theirs, RATE, 1.0e-5, "right");
}

#[test]
fn the_instrument_takes_the_velocity_as_the_level() {
    let events = [note_on(0, 1, 69, 0.5), note_off(4096, 1, 69)];
    let ours = render(&DESCRIPTOR, &state(&[], &[]), RATE, SEED, FRAMES, &events);
    let theirs: Vec<f32> = reference("defaults").iter().map(|v| v * 0.5).collect();
    agree(&ours[0], &theirs, RATE, 1.0e-5, "left");
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

#[test]
fn every_switch_is_heard_at_the_defaults() {
    let events = [note_on(0, 1, 69, 1.0), note_off(8000, 1, 69)];
    let base = render(&DESCRIPTOR, &state(&[], &[]), RATE, SEED, FRAMES, &events);
    let base_rms = rms(&base[0][..6000]);
    for key in ["brass", "flute", "reed"] {
        let on = render(&DESCRIPTOR, &state(&[(key, 1.0)], &[]), RATE, SEED, FRAMES, &events);
        let level = rms(&on[0][..6000]);
        let diff: Vec<f32> = on[0].iter().zip(&base[0]).map(|(a, b)| a - b).collect();
        assert!(level > 0.01, "{key}: silent");
        assert!(rms(&diff[..6000]) > 0.1 * base_rms, "{key}: the switch changes nothing");
    }
}
