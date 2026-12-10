//! Tremolo and Autopan: the contract, the A/B against TAP's own code (the originals rebuilt with the one correction in
//! `tests/data/tremolopan/ab/fixed-phase.patch`; the references and their command lines are in
//! `tests/data/tremolopan/ab/`), and what the unit does: the modes, the mid-side image, the stereo phase, the audible
//! defaults, the block invariance, the mono rest, and the knobs' glide.
//!
//! The A/B feeds the port the cases' signals (one signal on both sides for the tremolo, which is mono in TAP, and
//! different ones for the autopanner's two sides) and compares its outputs with the originals' outputs for the same
//! input, sample by sample.

lm_plugin::contract_tests!(lm_plugins_effects::tremolo_pan::DESCRIPTOR, "tremolopan");

mod measure;

use std::fs;
use std::path::Path;

use lm_plugin::Registry;
use lm_plugin::testing::{Bench, test_resources};
use lm_plugins_effects::tremolo_pan::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{change, sane};

const RATE: u32 = 48_000;
/// Frames of every case: a quarter second (the references stay under 300 KB in all)
const FRAMES: usize = 12_000;

type InputFn = fn(u64, usize, u32) -> f32;

/// A hash of the frame into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xBF58_476D_1CE4_E5B9;
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Noise at half scale
fn half_noise(frame: u64, _ch: usize, _rate: u32) -> f32 {
    0.5 * noise(frame)
}

/// Noise near full scale, for a hot signal
fn hot_noise(frame: u64, _ch: usize, _rate: u32) -> f32 {
    0.95 * noise(frame)
}

/// A 1 kHz tone at 0.3 (-10 dBFS peak)
fn tone_1k(frame: u64, _ch: usize, rate: u32) -> f32 {
    0.3 * (std::f32::consts::TAU * 1000.0 * frame as f32 / rate as f32).sin()
}

/// A 3 kHz tone at 0.3
fn tone_3k(frame: u64, _ch: usize, rate: u32) -> f32 {
    0.3 * (std::f32::consts::TAU * 3000.0 * frame as f32 / rate as f32).sin()
}

/// A steady 0.5 (a level that shows the wave alone)
fn steady(_frame: u64, _ch: usize, _rate: u32) -> f32 {
    0.5
}

/// Half-scale noise on the left and a 1 kHz tone on the right (the sides differ: each side's own wave)
fn left_noise_right_tone(frame: u64, ch: usize, rate: u32) -> f32 {
    if ch == 0 { half_noise(frame, ch, rate) } else { tone_1k(frame, ch, rate) }
}

/// Hot noise on the left and a 3 kHz tone on the right
fn left_hot_right_tone(frame: u64, ch: usize, rate: u32) -> f32 {
    if ch == 0 { hot_noise(frame, ch, rate) } else { tone_3k(frame, ch, rate) }
}

/// One case of the A/B: the mode, the settings (explicit, as the originals' run), the signals
struct Case {
    name: &'static str,
    /// `tremolo` (TAP Tremolo on each side, one signal on both) or `autopan` (TAP AutoPanner, two signals)
    mode: &'static str,
    rate: f64,
    depth: f64,
    gain: f64,
    input: InputFn,
}

const CASES: &[Case] = &[
    Case { name: "tremolo_defaults", mode: "tremolo", rate: 4.0, depth: 50.0, gain: 0.0, input: half_noise },
    Case { name: "tremolo_hot", mode: "tremolo", rate: 7.3, depth: 100.0, gain: 12.0, input: tone_1k },
    Case { name: "autopan_defaults", mode: "autopan", rate: 4.0, depth: 50.0, gain: 0.0, input: left_noise_right_tone },
    Case { name: "autopan_edge", mode: "autopan", rate: 19.5, depth: 100.0, gain: -20.0, input: left_hot_right_tone },
];

/// The renderer's input for a case: the mono file for the tremolo (its one signal), interleaved stereo for the
/// autopanner (its two signals)
fn reference_channels(case: &Case) -> usize {
    if case.mode == "tremolo" { 1 } else { 2 }
}

struct Settings<'a> {
    fields: &'a [(&'a str, &'a str)],
    params: &'a [(&'a str, f64)],
}

fn state_of(s: &Settings<'_>) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in s.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, choice) in s.fields {
        state = state.with(key, Value::text(*choice));
    }
    state
}

/// The port's output over `frames` frames on `channels` channels, with the settings and the events
fn render_with(s: &Settings<'_>, channels: u16, input: InputFn, frames: usize, block: usize, events: &[lm_plugin::testing::Timed], rate: u32) -> Vec<Vec<f32>> {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let state = state_of(s);
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = lm_plugin::BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input);
    bench.render(frames, block, events, false)
}

fn render(fields: &[(&str, &str)], params: &[(&str, f64)], channels: u16, input: InputFn) -> Vec<Vec<f32>> {
    render_with(&Settings { fields, params }, channels, input, FRAMES, 256, &[], RATE)
}

/// The originals' output for a case: interleaved little-endian f32 (one channel for the tremolo, two for the
/// autopanner), split per channel
fn reference(name: &str, channels: usize) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/tremolopan/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut out = vec![Vec::new(); channels];
    for frame in floats.chunks_exact(channels) {
        for (c, v) in frame.iter().enumerate() {
            out[c].push(*v);
        }
    }
    out
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-12).log10()
}

/// The unit's settings for a case, as the fields and parameters
fn settings_of(case: &Case) -> (Vec<(&'static str, &'static str)>, Vec<(&'static str, f64)>) {
    let fields = vec![("mode", case.mode), ("image", "lr"), ("sync", "free")];
    let params = vec![("rate", case.rate), ("depth", case.depth), ("gain", case.gain), ("phase", 0.0)];
    (fields, params)
}

/// Each case against TAP's output: under 90 dB below the reference's peak, on each side. Prints the residues
#[test]
fn it_matches_the_originals_on_every_case() {
    for case in CASES {
        let (fields, params) = settings_of(case);
        let fields_ref: Vec<(&str, &str)> = fields.clone();
        let channels = reference_channels(case);
        let theirs = reference(case.name, channels);
        let ours = render(&fields_ref, &params, 2, case.input);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        // the tremolo's one signal: both of the port's sides are compared with it (the same wave at offset 0); the
        // autopanner's sides with their own
        for side in 0..2 {
            let reference = &theirs[if channels == 1 { 0 } else { side }];
            assert_eq!(reference.len(), FRAMES, "{}", case.name);
            let mut worst = 0.0f32;
            for (x, y) in ours[side].iter().zip(reference) {
                worst = worst.max((x - y).abs());
            }
            let residue = db(worst / peak);
            println!("tremolopan {} side {side}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
            assert!(residue < -90.0, "{} side {side}: residue {residue} dB", case.name);
        }
    }
}

/// Every mode is audible at its defaults: the level of a steady signal swings by 6 dB or more over the cycle (the
/// tremolo's depth at 50 % goes from 1 to 0.5; the autopanner's sides too)
#[test]
fn every_mode_is_audible_at_its_defaults() {
    for mode in ["tremolo", "autopan"] {
        let out = render(&[("mode", mode), ("image", "lr"), ("sync", "free")], &[], 2, steady);
        let level = |x: &[f32]| x.iter().fold((f32::MAX, 0.0f32), |(lo, hi), v| (lo.min(v.abs()), hi.max(v.abs())));
        for (side, x) in out.iter().enumerate() {
            let (lo, hi) = level(x);
            assert!(db(hi / lo.max(1e-9)) > 5.5, "{mode} side {side}: {} dB swing", db(hi / lo.max(1e-9)));
        }
    }
}

/// The tremolo at a stereo phase of 180 degrees is the autopanner, bit for bit: the two sides in antiphase
#[test]
fn a_stereo_phase_of_180_is_the_autopanner() {
    let tremolo = render(&[("mode", "tremolo"), ("image", "lr"), ("sync", "free")], &[("phase", 180.0)], 2, hot_noise);
    let pan = render(&[("mode", "autopan"), ("image", "lr"), ("sync", "free")], &[], 2, hot_noise);
    assert_eq!(tremolo, pan);
}

/// The mid-side image: at depth 0 it is the left-right autopanner (both the identity), and the sum of the two sides
/// is the gain times the mid: the image moves, the mono sum does not
#[test]
fn the_mid_side_image_keeps_the_mono_sum() {
    let lr = render(&[("mode", "autopan"), ("image", "lr"), ("sync", "free")], &[("depth", 0.0)], 2, left_noise_right_tone);
    let ms = render(&[("mode", "autopan"), ("image", "ms"), ("sync", "free")], &[("depth", 0.0)], 2, left_noise_right_tone);
    let worst = (0..FRAMES).map(|n| (lr[0][n] - ms[0][n]).abs().max((lr[1][n] - ms[1][n]).abs())).fold(0.0f32, f32::max);
    assert!(worst < 1e-5, "at depth 0 the mid-side image differs from the autopanner by {worst:e}");

    let depth = 100.0;
    let ms = render(&[("mode", "autopan"), ("image", "ms"), ("sync", "free")], &[("depth", depth)], 2, left_noise_right_tone);
    let input = |n: usize| (left_noise_right_tone(n as u64, 0, RATE), left_noise_right_tone(n as u64, 1, RATE));
    let mut worst = 0.0f32;
    for n in 0..FRAMES {
        let (l, r) = input(n);
        worst = worst.max(((ms[0][n] + ms[1][n]) * 0.5 - 0.5 * (l + r)).abs());
    }
    assert!(worst < 1e-5, "the mono sum moved by {worst:e}");
}

/// The blocks do not matter: the same sound for any block of the host (the pieces fall where the grid says)
#[test]
fn the_blocks_do_not_change_the_sound() {
    let fields = [("mode", "autopan"), ("image", "lr"), ("sync", "free")];
    let s = Settings { fields: &fields, params: &[("rate", 7.0), ("depth", 80.0)] };
    let a = render_with(&s, 2, left_noise_right_tone, 6000, 64, &[], RATE);
    let b = render_with(&s, 2, left_noise_right_tone, 6000, 256, &[], RATE);
    assert_eq!(a, b);
}

/// On a mono channel the stereo phase is at rest: a mono tremolo at any phase is the same as at 0
#[test]
fn a_mono_channel_ignores_the_stereo_phase() {
    let fields = [("mode", "tremolo"), ("image", "lr"), ("sync", "free")];
    let centre = render_with(&Settings { fields: &fields, params: &[("phase", 0.0)] }, 1, tone_1k, FRAMES, 256, &[], RATE);
    let moved = render_with(&Settings { fields: &fields, params: &[("phase", 90.0)] }, 1, tone_1k, FRAMES, 256, &[], RATE);
    assert_eq!(centre, moved);
}

/// A depth moved during the sound glides: on a steady signal the largest step of the output around the change is no
/// larger than a few per cent (no click), and the wave goes on after it
#[test]
fn a_moved_knob_glides() {
    let fields = [("mode", "tremolo"), ("image", "lr"), ("sync", "free")];
    let events = [change(&DESCRIPTOR, "depth", 100.0, 20_000)];
    let s = Settings { fields: &fields, params: &[("depth", 0.0)] };
    let out = render_with(&s, 2, steady, 40_000, 256, &events, RATE);
    let step = |a: usize, b: usize| (a..b).map(|n| (out[0][n + 1] - out[0][n]).abs()).fold(0.0f32, f32::max);
    let around = step(19_900, 21_000);
    println!("tremolopan glide: largest step {around:e} around the change");
    assert!(around < 0.01, "the change steps by {around:e}");
    assert!(step(30_000, 31_000) > 5e-5, "the wave goes on after the change");
}

/// The stereo phase moved during a tone glides: the right side's wave does not jump, so the largest sample step around
/// the change is no larger than the tone's own step (0.3 at 1 kHz)
#[test]
fn a_moved_phase_glides() {
    let fields = [("mode", "tremolo"), ("image", "lr"), ("sync", "free")];
    let events = [change(&DESCRIPTOR, "phase", 180.0, 20_000)];
    let s = Settings { fields: &fields, params: &[("depth", 100.0), ("phase", 0.0)] };
    let out = render_with(&s, 2, tone_1k, 40_000, 256, &events, RATE);
    let step = |side: usize, a: usize, b: usize| (a..b).map(|n| (out[side][n + 1] - out[side][n]).abs()).fold(0.0f32, f32::max);
    // the tone's own largest step at the top of the wave (the right side at its peak, the tone at 0.3)
    let own = 0.3 * std::f32::consts::TAU * 1000.0 / RATE as f32;
    let around = step(1, 19_900, 21_000);
    println!("tremolopan phase glide: the tone's step {own:e}, largest step {around:e} around the change");
    assert!(around < 1.25 * own, "the phase change steps by {around:e} against the tone's {own:e}");
}

/// At the extremes nothing breaks, in every mode, image and sync, on one channel or two
#[test]
fn it_holds_at_the_extremes() {
    for mode in ["tremolo", "autopan"] {
        for image in ["lr", "ms"] {
            for sync in ["free", "sixteenth"] {
                let fields = [("mode", mode), ("image", image), ("sync", sync)];
                let params = [("rate", 20.0), ("depth", 100.0), ("gain", 20.0), ("phase", 180.0)];
                for channels in [1, 2] {
                    let out = render(&fields, &params, channels, hot_noise);
                    assert!(sane(&out), "{mode} {image} {sync} {channels} channels");
                }
            }
        }
    }
}

/// Writes the input files and the renderer's command lines for the references, behind `LM_TREMOLOPAN_REFS_OUT=<dir>`
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_TREMOLOPAN_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    for case in CASES {
        let channels = if case.mode == "tremolo" { 1 } else { 2 };
        let mut bytes = Vec::new();
        for frame in 0..FRAMES as u64 {
            for ch in 0..channels {
                bytes.extend_from_slice(&(case.input)(frame, ch, RATE).to_le_bytes());
            }
        }
        fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
    }
}
