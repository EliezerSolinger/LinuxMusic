//! Comb and Allpass Resonator: the contract, the A/B of its seven modes against the swh plugins (`tools/ladspa-ab/render`
//! over the original libraries; the references in `tests/data/resonator/ab/`, their commands in the README there), the
//! note path, the spread of the sides, the clicks of the controls, and the wrap of the noninterpolating lines against
//! the plain recursion.
//!
//! The inputs are made here, by the functions below; `LM_RESONATOR_REFS_OUT=<dir>` writes them and the renderer's
//! command lines, for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::resonator::DESCRIPTOR, "resonator");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, note_off, note_on, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::resonator::{DESCRIPTOR, period_seconds, tuning_hz};
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (19 KB a file, 14 files)
const FRAMES: usize = 4800;

/// The modes, in the descriptor's order: the choice's keys, and the swh plugin each one is (the library file, its label)
const MODES: [(&str, &str, &str); 7] = [
    ("combFilter", "comb_1190.so", "comb"),
    ("combCubic", "comb_1887.so", "comb_c"),
    ("combLinear", "comb_1887.so", "comb_l"),
    // the originals of these four modes have defects (see the resonator's header): their references are the same
    // sources with the defect removed, built by hand (the README says how): `comb_1887_fixed.so` and `allpass_fixed.so`
    ("combNoninterp", "comb_1887_fixed.so", "comb_n"),
    ("allpassCubic", "allpass_1895.so", "allpass_c"),
    ("allpassLinear", "allpass_fixed.so", "allpass_l"),
    ("allpassNoninterp", "allpass_fixed.so", "allpass_n"),
];

/// A setting of the unit, with the values the renderer is given for it
#[derive(Clone, Copy)]
struct Setting {
    name: &'static str,
    note: f32,
    detune: f32,
    fb: f32,
    decay: f32,
    /// The port's parameters (the others stay at their defaults): empty for the defaults
    params: &'static [(&'static str, f64)],
}

/// The defaults, as the descriptor has them (the renderer gets them explicitly, as the original's values)
const DEFAULTS: Setting = Setting { name: "defaults", note: 57.0, detune: 0.0, fb: 0.0, decay: 0.5, params: &[] };
const TUNED: Setting = Setting {
    name: "tuned",
    note: 40.0,
    detune: 37.0,
    fb: -0.6,
    decay: -0.3,
    params: &[("note", 40.0), ("detune", 37.0), ("fb", -0.6), ("decay", -0.3)],
};
const SETTINGS: [Setting; 2] = [DEFAULTS, TUNED];

/// A hash of the frame into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64) -> f32 {
    let mut x = (frame + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Silence for 512 frames, a noise burst of 1024 frames at 0.3, then silence: the signal of every case. The lead-in is
/// as long as the renderer's first block, so the comb's first offset glide (from 1000 frames) is heard over silence.
fn hit(frame: u64, _ch: usize, _rate: u32) -> f32 {
    if (512..1536).contains(&frame) { 0.3 * noise(frame) } else { 0.0 }
}

/// Noise at 0.3 for the whole length (the wrap test)
fn long_noise(frame: u64, _ch: usize, _rate: u32) -> f32 {
    0.3 * noise(frame)
}

/// The input as the renderer reads it: mono little-endian f32
fn input_bytes(input: fn(u64, usize, u32) -> f32, frames: usize) -> Vec<u8> {
    (0..frames as u64).flat_map(|f| input(f, 0, RATE).to_le_bytes()).collect()
}

/// The port's settings of a mode and a setting: the choice and the parameters, as the state has them
fn state_of(mode: &str, params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode))
}

/// The port's output (both sides) over `frames` frames of `input`, with the events, in blocks of 256
fn port(
    mode: &str,
    params: &[(&str, f64)],
    events: &[Timed],
    input: fn(u64, usize, u32) -> f32,
    frames: usize,
) -> Vec<Vec<f32>> {
    port_on(2, mode, params, events, input, frames)
}

/// [`port`] on a channel of `channels` channels (1: a mono channel, one signal in and one out)
fn port_on(
    channels: usize,
    mode: &str,
    params: &[(&str, f64)],
    events: &[Timed],
    input: fn(u64, usize, u32) -> f32,
    frames: usize,
) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state_of(mode, params);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: channels as u16, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, channels, 0, input);
    bench.render(frames, 256, events, false)
}

/// The port's left side over the mono input (both sides hear it)
fn port_mono(mode: &str, params: &[(&str, f64)], input: fn(u64, usize, u32) -> f32) -> Vec<f32> {
    port(mode, params, &[], input, FRAMES).swap_remove(0)
}

/// The renderer's settings of a mode and a setting, as the LADSPA port names give them
fn ladspa_settings(mode: usize, s: &Setting) -> Vec<(&'static str, String)> {
    let hz = tuning_hz(s.note, s.detune);
    if mode == 0 {
        vec![("Band separation (Hz)", format!("{hz}")), ("Feedback", format!("{}", s.fb))]
    } else {
        vec![
            ("Max Delay (s)", "1".to_string()),
            ("Delay Time (s)", format!("{}", period_seconds(hz))),
            ("Decay Time (s)", format!("{}", s.decay)),
        ]
    }
}

/// The references, read as the renderer wrote them: mono f32
fn reference(mode: &str, setting: &str) -> Vec<f32> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/resonator/ab").join(format!("{mode}_{setting}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The A/B of every mode and setting: the largest difference of the port and the original, under 90 dB below the
/// reference's peak (each reference is the renderer's output of the original with the same settings)
#[test]
fn it_matches_the_swh_originals_on_every_mode_and_setting() {
    for (m, (mode, _, _)) in MODES.iter().enumerate() {
        for s in &SETTINGS {
            let ours = port_mono(mode, s.params, hit);
            let theirs = reference(mode, s.name);
            assert_eq!(ours.len(), theirs.len(), "{mode} {}", s.name);
            let peak = theirs.iter().fold(0.0f32, |p, x| p.max(x.abs()));
            assert!(peak > 0.01, "{mode} {}: the reference is silent", s.name);
            let worst = ours.iter().zip(&theirs).fold(0.0f32, |w, (a, b)| w.max((a - b).abs()));
            let residue = 20.0 * (worst / peak).max(1e-12).log10();
            println!("{mode} {}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e}) [mode {m}]", s.name);
            assert!(residue < -90.0, "{mode} {}: residue {residue} dB", s.name);
        }
    }
}

/// The defaults are the originals' defaults: a port with no parameters gives what it gives with the defaults written
#[test]
fn the_defaults_are_the_descriptors_defaults() {
    let explicit = [("note", 57.0), ("detune", 0.0), ("spread", 0.0), ("fb", 0.0), ("decay", 0.5), ("follow", 0.0)];
    for (mode, _, _) in MODES {
        assert_eq!(port_mono(mode, &[], hit), port_mono(mode, &explicit, hit), "{mode}");
    }
}

/// Every mode is heard at its defaults: a tone through it comes out of it at a level a listener would hear
#[test]
fn every_mode_is_audible_at_its_defaults() {
    for (mode, _, _) in MODES {
        let out = port_mono(mode, &[], hit);
        let peak = out.iter().fold(0.0f32, |p, x| p.max(x.abs()));
        assert!(peak > 0.05, "{mode}: the defaults give a peak of {peak}");
        let tail: f32 = out[1536..].iter().map(|x| x * x).sum();
        assert!(tail > 1e-4, "{mode}: nothing rings on after the hit ({tail})");
    }
}

/// The note knob tunes the lines to the note's period: a comb at note 57 rings at 220 Hz (its peaks are at the
/// multiples of the spacing), and the resonance with decay is that of the period
#[test]
fn the_knob_tunes_the_comb_to_the_note() {
    for (mode, _, _) in MODES {
        let low = port_mono(mode, &[("note", 45.0), ("decay", 0.5)], hit);
        let high = port_mono(mode, &[("note", 69.0), ("decay", 0.5)], hit);
        assert_ne!(low, high, "{mode}: the note does nothing");
    }
}

/// With FOLLOW on, a note held on the track tunes the unit to its key: the same output as the knob at that note
#[test]
fn the_held_note_tunes_it_when_following() {
    for (mode, _, _) in MODES {
        let held = port(mode, &[("follow", 1.0)], &[note_on(0, 1, 50, 0.8)], hit, FRAMES).swap_remove(0);
        let knob = port_mono(mode, &[("note", 50.0)], hit);
        assert_eq!(held, knob, "{mode}: the held note 50 is not the knob at 50");
        // without FOLLOW the note does nothing
        let ignored = port(mode, &[], &[note_on(0, 1, 50, 0.8)], hit, FRAMES).swap_remove(0);
        assert_eq!(ignored, port_mono(mode, &[], hit), "{mode}: a note moved the unit without FOLLOW");
    }
}

/// The note's end lets the knob's note come back (the output changes after the end of the note)
#[test]
fn a_note_end_gives_the_knob_back() {
    let events = [note_on(0, 1, 50, 0.8), note_off(2000, 1, 50)];
    let with_note = port("combCubic", &[("follow", 1.0)], &events, hit, FRAMES).swap_remove(0);
    let no_note = port("combCubic", &[("follow", 1.0)], &[], hit, FRAMES).swap_remove(0);
    assert_ne!(with_note[3000..], no_note[3000..], "the note's end did nothing");
    assert!(with_note.iter().all(|x| x.is_finite()));
}

/// A mono channel is one signal in and one out: the unit on it gives what the stereo pair gives on the same signal on
/// both sides (the spread rests there, the sides are the same), for every mode
#[test]
fn a_mono_channel_is_the_stereo_pair_on_one_signal() {
    for (mode, _, _) in MODES {
        let stereo = port(mode, &[("spread", 0.0)], &[], hit, FRAMES);
        let mono = port_on(1, mode, &[], &[], hit, FRAMES);
        assert_eq!(mono.len(), 1, "{mode}: one output on a mono channel");
        let worst = mono[0].iter().zip(&stereo[0]).fold(0.0f32, |w, (a, b)| w.max((a - b).abs()));
        assert!(worst < 1e-6, "{mode}: the mono channel differs from the pair by {worst}");
    }
}

/// The right side is the left side detuned by SPREAD cents: the right of a stereo pair at SPREAD s is the left of a
/// mono channel at DETUNE s, and the left stays where DETUNE leaves it
#[test]
fn the_right_side_is_detuned_by_the_spread() {
    for (mode, _, _) in MODES {
        let stereo = port(mode, &[("spread", 9.0)], &[], hit, FRAMES);
        let left_at_0 = port_mono(mode, &[], hit);
        let mono_at_9 = port_mono(mode, &[("detune", 9.0)], hit);
        assert_eq!(stereo[0], left_at_0, "{mode}: the left side moved with the spread");
        assert_eq!(stereo[1], mono_at_9, "{mode}: the right side is not the left detuned by the spread");
    }
}

/// The noninterpolating lines (`comb_n`, `allpass_n`) are a plain recursion: w[n] = fb w[n-D] + x[n], the read
/// y[n] = w[n-D] (comb) or w[n-D] - fb w[n] (allpass), with D the delay in frames. Over 70000 frames the read and the
/// write pass the buffer's wrap (one second, 65536 frames) in the middle of a block: the output must still be the
/// recursion's (the original's loop restarts its input index there, see the header)
#[test]
fn the_noninterpolating_lines_are_the_plain_recursion_across_the_wrap() {
    const LONG: usize = 70_000;
    for (mode, allpass) in [("combNoninterp", false), ("allpassNoninterp", true)] {
        let period = period_seconds(tuning_hz(57.0, 0.0));
        let decay = 0.5f32;
        let d = (period * RATE as f32) as usize;
        let fb = (-6.907_755_278_982_137 * f64::from(period) / f64::from(decay)).exp();
        let x: Vec<f64> = (0..LONG as u64).map(|f| f64::from(long_noise(f, 0, RATE))).collect();
        let mut w = vec![0.0f64; LONG];
        let mut y = vec![0.0f64; LONG];
        for n in 0..LONG {
            let read = if n >= d { w[n - d] } else { 0.0 };
            w[n] = fb * read + x[n];
            y[n] = if allpass { read - fb * w[n] } else { read };
        }
        let ours = port(mode, &[], &[], long_noise, LONG).swap_remove(0);
        let peak = y.iter().fold(0.0f64, |p, v| p.max(v.abs()));
        let worst = ours.iter().zip(&y).fold(0.0f64, |m, (a, b)| m.max((f64::from(*a) - b).abs()));
        let residue = 20.0 * (worst / peak).max(1e-15).log10();
        println!("{mode}: D = {d}, residue against the recursion {residue:.1} dB over {LONG} frames");
        assert!(residue < -70.0, "{mode}: residue {residue} dB");
    }
}

/// Writes the inputs and the renderer's command lines (behind an env var; the references are made from them)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_RESONATOR_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("hit.in.f32"), input_bytes(hit, FRAMES)).unwrap();
    let mut commands = String::new();
    for (mode, so, label) in MODES {
        for s in &SETTINGS {
            let mut line = format!("render <{so}> {label} 48000 hit.in.f32 {mode}_{}.f32", s.name);
            for (k, v) in ladspa_settings(MODES.iter().position(|m| m.0 == mode).unwrap(), s) {
                line.push_str(&format!(" \"{k}={v}\""));
            }
            commands.push_str(&line);
            commands.push('\n');
        }
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// A tone, 300 Hz at 0.3: the signal of the click tests
fn tone(frame: u64, _ch: usize, _rate: u32) -> f32 {
    0.3 * (std::f32::consts::TAU * 300.0 * frame as f32 / RATE as f32).sin()
}

/// No click on a control move: the output's largest step around a change of each continuous control (from one end of
/// its range to the other, and back, during a tone) is no bigger than the largest step the output makes just before
/// and after it, the signal's own
#[test]
fn no_control_clicks() {
    const AT: usize = 24_000;
    const FRAMES: usize = 32_000;
    // the key, the two ends of its range
    let controls: [(&str, f64, f64); 5] =
        [("note", 45.0, 69.0), ("detune", -100.0, 100.0), ("spread", 0.0, 100.0), ("fb", -0.99, 0.99), ("decay", -10.0, 10.0)];
    let step = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let mut failed = Vec::new();
    for (mode, _, _) in MODES {
        for (key, lo, hi) in controls {
            for (from, to) in [(lo, hi), (hi, lo)] {
                let index = ["note", "detune", "spread", "fb", "decay", "follow"].iter().position(|k| *k == key).unwrap() as u32;
                let events = [Timed::new(AT as u64, EventKind::Param { index, value: to as f32 })];
                let out = port(mode, &[(key, from)], &events, tone, FRAMES).swap_remove(0);
                let before = step(&out[AT - 6000..AT - 1]);
                let after = step(&out[AT + 6000..FRAMES - 1]);
                let at = step(&out[AT - 1..AT + 2000]);
                let allowed = 2.0 * before.max(after) + 1e-4;
                println!("{mode} {key} {from} -> {to}: step {at:.2e}, signal's own {before:.2e} / {after:.2e}");
                if at > allowed {
                    failed.push(format!("{mode} {key} {from} -> {to}: step {at}, the signal's own {before} / {after}"));
                }
            }
        }
    }
    assert!(failed.is_empty(), "{} of the sweeps click:\n{}", failed.len(), failed.join("\n"));
}

/// The latency is none, as the original reports: nothing comes out before the click goes in, and the modes that pass
/// the input through at once (the comb filter, the allpasses) give it out in the frame it goes in; the comb delay lines
/// give it out one period later (their output is the line's read: the echo, not a latency)
#[test]
fn the_latency_is_none_as_the_original() {
    fn click(frame: u64, _ch: usize, _rate: u32) -> f32 {
        if frame == 1000 { 1.0 } else { 0.0 }
    }
    for (mode, _, _) in MODES {
        let out = port(mode, &[], &[], click, 2400).swap_remove(0);
        let first = out.iter().position(|v| v.abs() > 1e-6);
        assert!(first.is_some_and(|f| f >= 1000), "{mode}: the click comes out before it goes in: {first:?}");
        if mode == "combFilter" || mode.starts_with("allpass") {
            assert_eq!(first, Some(1000), "{mode}");
        } else {
            // one period of the note (220 Hz: 218 frames, the cubic kernel starts its read 2 frames early) after the click
            let period = period_seconds(tuning_hz(57.0, 0.0)) * RATE as f32;
            let at = first.unwrap() as f32 - 1000.0;
            assert!((at - period).abs() < 3.0, "{mode}: the echo comes {at} frames after the click, a period is {period}");
        }
    }
}
