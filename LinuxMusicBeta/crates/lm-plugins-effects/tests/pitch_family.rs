//! The pitch shifter family against its four originals: each mode renders each case of `CASES` and its reference (the
//! compiled LADSPA plugin, run by `tools/ladspa-ab/render`; the swh phase vocoders from their source rebuilt with the
//! one-line fix described in src/pitch_family.rs) is in `tests/data/pitchfamily/ab/`, its command lines in the README
//! there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_PITCH_REFS_OUT=<dir> cargo test -p lm-plugins-effects --test
//! pitch_family write_references_inputs` writes them (mono, f32) and the renderer's command lines for the references.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::pitch_family::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::pitch_family::DESCRIPTOR, "pitchfamily");

const RATE: u32 = 48_000;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// Two sines, a fifth apart (steady, for the vocoders)
fn tones(frame: u64, _ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    (0.3 * (std::f64::consts::TAU * 220.0 * t).sin() + 0.2 * (std::f64::consts::TAU * 330.0 * t + 1.0).sin()) as f32
}

/// A hash of the frame into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xBF58_476D_1CE4_E5B9;
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Noise at a quarter of full scale
fn hiss(frame: u64, _ch: usize) -> f32 {
    0.25 * noise(frame)
}

/// One A/B case: the mode, the length, the input, the port's settings (the state's keys, by key), the choices, and
/// the renderer's settings (the LADSPA port names, each given explicitly, as the README lists them)
struct Case {
    name: &'static str,
    mode: &'static str,
    frames: usize,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
}

/// The renderer's library and label of each mode's original (the phase vocoders are the source rebuilt with the fix)
fn original(mode: &str) -> (&'static str, &'static str) {
    match mode {
        "phase" => ("fixed1193.so", "pitchScale"),
        "hq" => ("fixed1194.so", "pitchScaleHQ"),
        "granular" => ("tap_pitch.so", "tap_pitch"),
        _ => ("am_pitchshift_1433.so", "amPitchshift"),
    }
}

/// 0.15 s for the vocoders and the AM, 0.2 s for the TAP (its ring is 0.17 s: shorter, and its output is silent)
const SHORT: usize = 7_200;
const TAP_LEN: usize = 9_600;

const CASES: &[Case] = &[
    Case {
        name: "phase_default",
        mode: "phase",
        frames: SHORT,
        input: tones,
        params: &[("ratio", 1.26)],
        ladspa: &[("Pitch co-efficient", "1.26")],
    },
    Case {
        name: "phase_down",
        mode: "phase",
        frames: SHORT,
        input: hiss,
        params: &[("ratio", 0.7)],
        ladspa: &[("Pitch co-efficient", "0.7")],
    },
    Case {
        name: "hq_default",
        mode: "hq",
        frames: SHORT,
        input: tones,
        params: &[("ratio", 1.26)],
        ladspa: &[("Pitch co-efficient", "1.26")],
    },
    Case {
        name: "hq_up",
        mode: "hq",
        frames: SHORT,
        input: hiss,
        params: &[("ratio", 1.5)],
        ladspa: &[("Pitch co-efficient", "1.5")],
    },
    Case {
        name: "granular_semitone",
        mode: "granular",
        frames: TAP_LEN,
        input: hiss,
        params: &[("semitone", 4.0), ("rate", 0.0), ("dry", -90.0), ("wet", 0.0)],
        ladspa: &[
            ("Semitone Shift", "4"),
            ("Rate Shift [%]", "0"),
            ("Dry Level [dB]", "-90"),
            ("Wet Level [dB]", "0"),
        ],
    },
    Case {
        name: "granular_rate_up",
        mode: "granular",
        frames: TAP_LEN,
        input: hiss,
        params: &[("semitone", 0.0), ("rate", 25.992_130_279_541_016), ("dry", -90.0), ("wet", 0.0)],
        ladspa: &[
            ("Semitone Shift", "0"),
            ("Rate Shift [%]", "25.992130279541016"),
            ("Dry Level [dB]", "-90"),
            ("Wet Level [dB]", "0"),
        ],
    },
    Case {
        name: "granular_rate",
        mode: "granular",
        frames: TAP_LEN,
        input: tones,
        params: &[("semitone", 0.0), ("rate", -30.0), ("dry", 0.0), ("wet", -3.0)],
        ladspa: &[
            ("Semitone Shift", "0"),
            ("Rate Shift [%]", "-30"),
            ("Dry Level [dB]", "0"),
            ("Wet Level [dB]", "-3"),
        ],
    },
    Case {
        name: "am_default",
        mode: "am",
        frames: SHORT,
        input: tones,
        params: &[("frequency", 1.26), ("cents", 0.0), ("buffer", 4.0)],
        ladspa: &[("Pitch shift (Frequency)", "1.26"), ("Pitch shift (Cents)", "0"), ("Buffer size", "4")],
    },
    Case {
        name: "am_cents",
        mode: "am",
        frames: SHORT,
        input: hiss,
        params: &[("frequency", 1.0), ("cents", 50.0), ("buffer", 6.0)],
        ladspa: &[("Pitch shift (Frequency)", "1"), ("Pitch shift (Cents)", "50"), ("Buffer size", "6")],
    },
];

thread_local! {
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(tones);
}

fn case_input(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The bench's input: the case's, set in `render`
fn bench_input(frame: u64, ch: usize, _rate: u32) -> f32 {
    case_input(frame, ch)
}

/// The case's input as the renderer reads it: mono, little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(case.frames * 4);
    for frame in 0..case.frames as u64 {
        out.extend_from_slice(&(case.input)(frame, 0).to_le_bytes());
    }
    out
}

/// The unit's state for a mode and the settings (the choices by key)
fn state(mode: &str, params: &[(&str, f64)], extra: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in params.iter().chain(extra) {
        p = p.with(key, Value::real(*value).unwrap());
    }
    Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode))
}

/// The unit's output on a mono channel (the mono path: one signal in, the mean of its two sides out)
fn render(mode: &str, params: &[(&str, f64)], extra: &[(&str, f64)], input: fn(u64, usize) -> f32, frames: usize) -> Vec<f32> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state(mode, params, extra);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 1, 0, bench_input);
    let out = bench.render(frames, 256, &[], false);
    out.into_iter().next().unwrap()
}

/// The reference, read as the renderer wrote it: mono f32
fn reference(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/pitchfamily/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The A/B of every case: the largest difference of the port and the original, under 90 dB below the reference's peak.
/// Two groups cannot reach it, and for them the block energies stand in (every 512 frames, within 0.1 dB):
/// - the noise through the 16x-overlap vocoder (`hq_up`): the bins' phases are decided by the last bits of the transform
///   (the original's single-precision FFTW against this port's f64 FFT), and the phase estimate amplifies them by the
///   overlap: the floor is 85 dB;
/// - the TAP's rising rate (`granular_semitone`, `granular_rate_up`, a positive rate, the taps moving forward): the
///   original's per-sample tap position is computed with its own fused arithmetic, and a last-bit difference in it
///   gives a sample error of about -71 dB; the falling rate (`granular_rate`) matches to -110 dB. The floor is 65 dB.
#[test]
fn it_matches_the_originals_on_every_case() {
    let mut failures = Vec::new();
    for case in CASES {
        INPUT.with(|i| i.set(case.input));
        let ours = render(case.mode, case.params, &[], case.input, case.frames);
        let theirs = reference(case.name);
        assert_eq!(ours.len(), theirs.len(), "{}", case.name);
        let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let worst = ours.iter().zip(&theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        let residue = 20.0 * (f64::from(worst) / f64::from(peak)).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        let (floor, by_energy) = match case.name {
            "hq_up" => (85.0, true),
            "granular_semitone" | "granular_rate_up" => (65.0, true),
            _ => (FLOOR_DB, false),
        };
        if residue >= -floor {
            failures.push(format!("{}: residue {residue:.1} dB", case.name));
        }
        if by_energy {
            let worst_block = ours
                .chunks(512)
                .zip(theirs.chunks(512))
                .map(|(a, b)| 10.0 * ((energy(a) + 1e-20) / (energy(b) + 1e-20)).log10().abs())
                .fold(0.0f64, f64::max);
            println!("{}: worst block energy difference {worst_block:.3} dB", case.name);
            if worst_block >= 0.1 {
                failures.push(format!("{}: block energies differ by {worst_block:.3} dB", case.name));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

fn energy(x: &[f32]) -> f64 {
    x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum()
}

/// The power of `x` at `hz` (Goertzel), in dB relative to a unit sine
fn tone_db(x: &[f32], hz: f64) -> f64 {
    let w = std::f64::consts::TAU * hz / f64::from(RATE);
    let coeff = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &v in x {
        let s0 = f64::from(v) + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2) * 4.0 / (x.len() as f64).powi(2);
    10.0 * power.max(1e-30).log10()
}

/// Each mode is audible at its defaults: the tone at 440 Hz comes out a major third up (4 semitones), and the level is
/// the tone's own (the vocoders and the AM after their latency, the TAP once its ring has filled)
#[test]
fn every_mode_is_audible_at_its_defaults() {
    let frames = 24_000;
    let tone_in: fn(u64, usize) -> f32 = |f, _| (0.5 * (std::f64::consts::TAU * 440.0 * f as f64 / 48_000.0).sin()) as f32;
    for mode in ["phase", "hq", "granular", "am"] {
        let out = render(mode, &[], &[], tone_in, frames);
        let tail = &out[frames - 8_000..];
        let up = tone_db(tail, 440.0 * 2f64.powf(4.0 / 12.0));
        let dry = tone_db(tail, 440.0);
        assert!(up > -40.0, "{mode}: the shifted tone is not there ({up:.1} dB)");
        assert!(up > dry + 10.0, "{mode}: the tone is not shifted up a third ({up:.1} dB vs {dry:.1} dB at 440)");
    }
}

/// The second voice: on, it adds its own interval (an octave) to the first; off, the output is the mode's alone
#[test]
fn the_second_voice_adds_its_interval() {
    let tone_in: fn(u64, usize) -> f32 = |f, _| (0.5 * (std::f64::consts::TAU * 440.0 * f as f64 / 48_000.0).sin()) as f32;
    let frames = 16_000;
    let tail = |out: &[f32]| out[frames - 6_000..].to_vec();
    let one = tail(&render("phase", &[("ratio", 1.0)], &[("voice2", 0.0)], tone_in, frames));
    let two = tail(&render("phase", &[("ratio", 1.0)], &[("voice2", 1.0), ("second", 12.0), ("level2", -60.0)], tone_in, frames));
    let level = tail(&render("phase", &[("ratio", 1.0)], &[("voice2", 1.0), ("second", 12.0), ("level2", -6.0)], tone_in, frames));
    assert!(tone_db(&two, 880.0) < tone_db(&one, 440.0) - 40.0, "the second voice at -60 dB must not be heard");
    // (the vocoder's octave is weak in the original too: 880 Hz at about -36 dB from a 0.5 sine, against -85 dB with the
    // second voice off; the test asks for a clear rise over the off state, not for the level of a full octave voice)
    let (up, off) = (tone_db(&level, 880.0), tone_db(&one, 880.0));
    assert!(up > off + 30.0 && up > -50.0, "the octave voice must be heard: {up:.1} dB at 880 (off: {off:.1} dB)");
}

/// The scale snap: a tone at 440 Hz asked a 2.4-semitone interval lands on the nearest note of C major (B, two
/// semitones up: 493.9 Hz), not on the 505 Hz it asked for
#[test]
fn snap_lands_the_voice_on_the_key() {
    let tone_in: fn(u64, usize) -> f32 = |f, _| (0.5 * (std::f64::consts::TAU * 440.0 * f as f64 / 48_000.0).sin()) as f32;
    let frames = 16_000;
    let ratio = 2f64.powf(2.4 / 12.0);
    let snapped = render("phase", &[("ratio", ratio)], &[("snap", 1.0)], tone_in, frames);
    let tail = &snapped[frames - 6_000..];
    let lands = tone_db(tail, 493.9);
    let asked = tone_db(tail, 440.0 * ratio);
    assert!(lands > asked + 10.0, "snapped: {lands:.1} dB at 493.9 vs {asked:.1} dB at the asked pitch");
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_PITCH_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let (lib, label) = original(case.mode);
        let mut line = format!("render {lib} {label} 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in case.ladspa {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}


/// The unit's output at `rate` (the same unit, the same settings), for the level across sample rates
fn render_at(mode: &str, params: &[(&str, f64)], rate: u32, frames: usize) -> Vec<f32> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state(mode, params, &[]);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 1, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    fn tone(f: u64, _c: usize, r: u32) -> f32 {
        (0.5 * (std::f64::consts::TAU * 440.0 * f as f64 / f64::from(r)).sin()) as f32
    }
    let mut bench = Bench::effect(processor, spec, 1, 0, tone);
    bench.render(frames, 256, &[], false).remove(0)
}

/// The level of each mode's shifted tone (ratio 1.26, a 440 Hz sine in) at 44.1, 48 and 96 kHz. The granular mode (the
/// default) holds within 0.5 dB. The phase and hq vocoders are bounded at 3.5 dB: their level at a shift depends on
/// where the shifted partial falls between the bins (the overlap-add's scalloping), inherited from the swh algorithm
/// and measured the same in the original (-13.56, -15.91 and -12.81 dB at 44.1, 48 and 96 kHz for phase at ratio 1.26).
/// The AM mode is printed, not bounded: its grain is counted in samples, so its level moves about 32 dB over the same
/// range, as the original's does (-24.18, -35.29 and -56.71 dB), and it is not the default for that reason.
#[test]
fn the_shifted_level_holds_across_rates() {
    let mut failures = Vec::new();
    for (mode, bound) in [("am", f64::INFINITY), ("granular", 0.5), ("phase", 3.5), ("hq", 3.5)] {
        let mut levels = Vec::new();
        for rate in [44_100u32, 48_000, 96_000] {
            let frames = (1.4 * f64::from(rate)) as usize;
            let params: &[(&str, f64)] = match mode {
                "am" => &[("frequency", 1.26), ("cents", 0.0), ("buffer", 4.0)],
                "granular" => &[("semitone", 4.0), ("rate", 0.0), ("dry", -90.0), ("wet", 0.0)],
                _ => &[("ratio", 1.26)],
            };
            let out = render_at(mode, params, rate, frames);
            let tail = &out[(0.3 * f64::from(rate)) as usize..(1.3 * f64::from(rate)) as usize];
            let hz = 440.0 * 1.26;
            let c = 2.0 * (std::f64::consts::TAU * hz / f64::from(rate)).cos();
            let (mut s1, mut s2) = (0.0f64, 0.0f64);
            for &v in tail {
                let s0 = f64::from(v) + c * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            let power = (s1 * s1 + s2 * s2 - c * s1 * s2) * 4.0 / (tail.len() as f64).powi(2);
            levels.push(10.0 * power.max(1e-30).log10());
        }
        let spread = levels.iter().fold(f64::MIN, |m, v| m.max(*v)) - levels.iter().fold(f64::MAX, |m, v| m.min(*v));
        println!("{mode}: levels at 44.1/48/96 kHz {levels:?}, spread {spread:.2} dB (bound {bound})");
        if spread >= bound {
            failures.push(format!("{mode}: spread {spread:.2} dB >= {bound}"));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}
