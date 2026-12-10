//! TAP Fractal Doubler against the original: the port renders each case of `CASES`, the reference is TAP's own C
//! (`tap_doubler.c`, run by `tools/ladspa-ab/render` from the TAP library) and is in `tests/data/doubler/ab/`, its
//! command lines in the README there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_DOUBLER_REFS_OUT=<dir> cargo test -p lm-plugins-effects
//! --test doubler write_references_inputs` writes them and the renderer's command lines (`commands.txt`) for the
//! references to be made again.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::doubler::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::doubler::DESCRIPTOR, "doubler");

const RATE: u32 = 48_000;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Two tones and a little noise, the sides apart (a voice-like mix)
fn mix(frame: u64, ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let phase = ch as f64 * 0.7;
    let tone =
        0.3 * (std::f64::consts::TAU * 220.0 * t + phase).sin() + 0.2 * (std::f64::consts::TAU * 1330.0 * t).sin();
    (tone as f32) + 0.05 * noise(frame, ch)
}

/// A sweep from 20 Hz to 20 kHz over the piece, the same on both sides
fn sweep(frame: u64, _ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = 12_000.0 / f64::from(RATE);
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// Continuous noise near full scale (a hot signal into the wet line)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// A sine on each side, a different pitch on each
fn sine(frame: u64, ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let hz = if ch == 0 { 1000.0 } else { 1500.0 };
    (0.5 * (std::f64::consts::TAU * hz * t + ch as f64).sin()) as f32
}

/// One A/B case: its input and length, the port's settings (the state's keys, in the TAP units), and the renderer's
/// settings (the LADSPA port names, each given explicitly: every port of the eight)
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    frames: usize,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
}

/// The ports' defaults (TAP's own), in the renderer's names
const DEFAULTS: &[(&str, &str)] = &[
    ("Time Tracking", "0.5"),
    ("Pitch Tracking", "0.5"),
    ("Dry Level [dB]", "0"),
    ("Dry Left Position", "0"),
    ("Dry Right Position", "1"),
    ("Wet Level [dB]", "0"),
    ("Wet Left Position", "0"),
    ("Wet Right Position", "1"),
];

/// The renderer's settings of a case: the defaults with the case's own on top
fn ladspa_settings(case: &Case) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&str, &str)> = DEFAULTS.to_vec();
    for (k, v) in case.ladspa {
        out.retain(|(name, _)| name != k);
        out.push((k, v));
    }
    out
}

const CASES: &[Case] = &[
    Case { name: "defaults", input: mix, frames: 12_000, params: &[], ladspa: &[] },
    Case {
        name: "wander_swapped",
        input: sweep,
        frames: 12_000,
        params: &[
            ("time", 1.0),
            ("pitch", 0.0),
            ("dryLevel", -3.0),
            ("dryPosL", 1.0),
            ("dryPosR", 0.0),
            ("wetLevel", -6.0),
            ("wetPosL", 0.3),
            ("wetPosR", 0.7),
        ],
        ladspa: &[
            ("Time Tracking", "1"),
            ("Pitch Tracking", "0"),
            ("Dry Level [dB]", "-3"),
            ("Dry Left Position", "1"),
            ("Dry Right Position", "0"),
            ("Wet Level [dB]", "-6"),
            ("Wet Left Position", "0.3"),
            ("Wet Right Position", "0.7"),
        ],
    },
    Case {
        name: "hot_wet_only",
        input: hot,
        frames: 4_800,
        params: &[("time", 0.5), ("pitch", 0.5), ("dryLevel", -90.0), ("wetLevel", 12.0)],
        ladspa: &[("Dry Level [dB]", "-90"), ("Wet Level [dB]", "12")],
    },
    Case {
        name: "sine_low_pitch",
        input: sine,
        frames: 4_800,
        params: &[("time", 0.2), ("pitch", 0.8), ("dryLevel", -90.0), ("wetLevel", 0.0)],
        ladspa: &[("Time Tracking", "0.2"), ("Pitch Tracking", "0.8"), ("Dry Level [dB]", "-90")],
    },
];

thread_local! {
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(mix);
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The case's input as the renderer reads it: interleaved little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(case.frames * 8);
    for frame in 0..case.frames as u64 {
        for ch in 0..2 {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
    }
    out
}

/// A stereo render of the port: the state's settings over the defaults, `frames` long, from `input`
fn render(params: &[(&str, f64)], input: fn(u64, usize) -> f32, frames: usize) -> Vec<Vec<f32>> {
    render_moves(params, &[], input, frames)
}

/// As [`render`], with parameter events on the way (`moves`, at their absolute frames)
fn render_moves(
    params: &[(&str, f64)],
    moves: &[Timed],
    input: fn(u64, usize) -> f32,
    frames: usize,
) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| case_input_of(f, c));
    bench.render(frames, 256, moves, false)
}

/// The references, read as the renderer wrote them: interleaved f32, split into the two sides
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/doubler/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(), Vec::new()];
    for frame in floats.chunks_exact(2) {
        sides[0].push(frame[0]);
        sides[1].push(frame[1]);
    }
    sides
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the reference's peak
#[test]
fn it_matches_tap_on_every_case() {
    for case in CASES {
        let ours = render(case.params, case.input, case.frames);
        let theirs = reference(case.name);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let mut worst = 0.0f32;
        for (a, b) in ours.iter().zip(&theirs) {
            assert_eq!(a.len(), b.len(), "{}", case.name);
            for (x, y) in a.iter().zip(b) {
                worst = worst.max((x - y).abs());
            }
        }
        let residue = 20.0 * (f64::from(worst) / f64::from(peak)).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -FLOOR_DB, "{}: residue {residue} dB", case.name);
    }
}

/// The wet line is a delay of 25 to 50 ms (TAP's 37.5 ms ± 12.5 ms, the time knob's walk): an impulse on the left
/// with the dry off comes out on the wet alone, in that window
#[test]
fn the_wet_is_delayed_by_25_to_50_ms() {
    let impulse = |f: u64, ch: usize| if f == 0 && ch == 0 { 1.0 } else { 0.0 };
    let out = render(&[("dryLevel", -90.0), ("wetPosL", 0.0), ("wetPosR", 0.0), ("wetLevel", 0.0)], impulse, 4800);
    let (at, peak) = out[0]
        .iter()
        .enumerate()
        .fold((0usize, 0.0f32), |(i, m), (j, x)| if x.abs() > m { (j, x.abs()) } else { (i, m) });
    assert!(peak > 0.1, "the wet is silent");
    assert!((1200..=2400).contains(&at), "the echo at sample {at} (of 48 kHz): outside 25 to 50 ms");
}

/// A 1 kHz tone at half scale, the source of the glide test
fn tone_1k(frame: u64, ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    (0.5 * (std::f64::consts::TAU * 1000.0 * t + ch as f64 * 0.7).sin()) as f32
}

/// The largest difference of two neighbouring samples, over both sides, after the wet line has filled (its first 60 ms
/// are the empty ring's start-up step, which is the same with or without the moves)
fn largest_step(out: &[Vec<f32>]) -> f32 {
    out.iter().flat_map(|x| x[4_800..].windows(2).map(|w| (w[1] - w[0]).abs())).fold(0.0f32, f32::max)
}

/// Every control moved over its whole range during a tone, once as a jump (at the start of a block) and once as a sweep
/// (40 blocks, a step each): the largest sample step is within 1.1 times the tone's own, the steady steps of the same
/// tone with the control at either end of its range. A moved control glides (no click, no read jump in the wet)
#[test]
fn a_moved_control_glides() {
    // (the state's key, its index in the keys, from, to)
    const CONTROLS: [(&str, u32, f64, f64); 8] = [
        ("time", 0, 0.0, 1.0),
        ("pitch", 1, 0.0, 1.0),
        ("dryLevel", 2, 0.0, -90.0),
        ("dryPosL", 3, 0.0, 1.0),
        ("dryPosR", 4, 1.0, 0.0),
        ("wetLevel", 5, 0.0, 12.0),
        ("wetPosL", 6, 0.0, 1.0),
        ("wetPosR", 7, 1.0, 0.0),
    ];
    const FRAMES: usize = 48_000;
    for (key, index, from, to) in CONTROLS {
        let at = |v: f64| [(key, v)];
        // the tone's own: the steady render at either end, the same tone
        let own = largest_step(&render(&at(from), tone_1k, FRAMES)).max(largest_step(&render(&at(to), tone_1k, FRAMES)));
        let jump = [Timed::new(12_032, EventKind::Param { index, value: to as f32 })];
        let sweep: Vec<Timed> = (0..40u64)
            .map(|j| {
                let v = from + (to - from) * (j + 1) as f64 / 40.0;
                Timed::new(24_000 + 256 * j, EventKind::Param { index, value: v as f32 })
            })
            .collect();
        for (kind, moves) in [("jump", &jump[..]), ("sweep", &sweep[..])] {
            let out = render_moves(&at(from), moves, tone_1k, FRAMES);
            let worst = largest_step(&out);
            println!("{key} {kind}: largest step {worst:.4}, the tone's own {own:.4}");
            assert!(worst < 1.1 * own, "{key} {kind}: a step of {worst}, the tone's own {own}");
        }
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_DOUBLER_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line = format!("render <tap_doubler.so> tap_doubler 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
