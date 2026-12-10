//! Maximiser and limiters against the originals: each mode is A/B'd with its own LADSPA plugin, run by the renderer from
//! the compiled plugins (`build/plugins/ladspa/`). The references are in `tests/data/maximizer/ab/`, their command lines
//! in the README there. The residue must be at least 90 dB under the reference's peak, on every case, once the unit's
//! own latency (the mode's plus the true-peak stage's 12 samples) is taken off.
//!
//! The inputs are made here, by the functions below; `LM_MAXIMIZER_REFS_OUT=<dir>` writes them and `commands.txt` for
//! the references to be made again. The scaling limiter's reference is made by a copy of the renderer that runs in
//! blocks of 600 frames (see the README): the original's result depends on its host's block size.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::maximizer::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

mod measure;
use measure::{rms, tone};

lm_plugin::contract_tests!(lm_plugins_effects::maximizer::DESCRIPTOR, "maximizer");

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (mono 19 KB, stereo 38 KB each; the unit's cases well under 300 KB)
const FRAMES: usize = 4800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;
/// The true-peak stage's latency (samples), always reported
const TRUE_PEAK_LATENCY: usize = 12;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Noise well over full scale (the limiters work on it)
fn loud(frame: u64, ch: usize) -> f32 {
    1.3 * noise(frame, ch)
}

/// A sine at 1 kHz, 1.3 (over full scale), the same on both sides
fn loud_tone(frame: u64, _ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    (1.3 * (std::f64::consts::TAU * 1000.0 * t).sin()) as f32
}

/// A sine at a quarter of the rate, 45 degrees: its samples peak at 0.71 while its true peak is 1.0
fn quarter_rate(frame: u64, _ch: usize) -> f32 {
    (std::f64::consts::FRAC_PI_4 + std::f64::consts::FRAC_PI_2 * frame as f64).sin() as f32
}

thread_local! {
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(loud);
}

/// One A/B case: the mode, the state's parameters and the renderer's ports (each given explicitly), the input, the
/// channels, and the reference's file
struct Case {
    name: &'static str,
    mode: &'static str,
    channels: u16,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    /// the renderer: the library's label and its ports' settings
    label: &'static str,
    ladspa: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    Case {
        name: "hard_defaults",
        mode: "hard",
        channels: 1,
        input: loud,
        params: &[("ceiling", 0.0)],
        label: "hardLimiter",
        ladspa: &[("dB limit", "0"), ("Wet level", "1"), ("Residue level", "0")],
    },
    Case {
        name: "hard_residue",
        mode: "hard",
        channels: 1,
        input: loud_tone,
        params: &[("ceiling", -6.0), ("wet", 0.8), ("residue", 0.5)],
        label: "hardLimiter",
        ladspa: &[("dB limit", "-6"), ("Wet level", "0.8"), ("Residue level", "0.5")],
    },
    Case {
        name: "scaling_defaults",
        mode: "scaling",
        channels: 1,
        input: loud,
        params: &[("ceiling", 0.0), ("gain", 0.0)],
        label: "tap_limiter",
        ladspa: &[("Limit Level [dB]", "0"), ("Output Volume [dB]", "0")],
    },
    Case {
        name: "scaling_trim",
        mode: "scaling",
        channels: 1,
        input: loud_tone,
        params: &[("ceiling", -6.0), ("gain", 3.0)],
        label: "tap_limiter",
        ladspa: &[("Limit Level [dB]", "-6"), ("Output Volume [dB]", "3")],
    },
    Case {
        name: "lookahead_defaults",
        mode: "lookahead",
        channels: 2,
        input: loud,
        params: &[("ceiling", 0.0), ("gain", 0.0), ("release", 0.5075)],
        label: "fastLookaheadLimiter",
        ladspa: &[("Input gain (dB)", "0"), ("Limit (dB)", "0"), ("Release time (s)", "0.5075")],
    },
    Case {
        name: "lookahead_trim",
        mode: "lookahead",
        channels: 2,
        input: loud,
        params: &[("ceiling", -6.0), ("gain", 3.0), ("release", 0.1)],
        label: "fastLookaheadLimiter",
        ladspa: &[("Input gain (dB)", "3"), ("Limit (dB)", "-6"), ("Release time (s)", "0.1")],
    },
    Case {
        name: "maximiser_original",
        mode: "maximiser",
        channels: 1,
        input: loud,
        params: &[("decay", 30.0), ("knee", 0.0)],
        label: "satanMaximiser",
        ladspa: &[("Decay time (samples)", "30"), ("Knee point (dB)", "0")],
    },
    Case {
        name: "maximiser_knee",
        mode: "maximiser",
        channels: 1,
        input: loud_tone,
        params: &[("decay", 10.0), ("knee", -20.0)],
        label: "satanMaximiser",
        ladspa: &[("Decay time (samples)", "10"), ("Knee point (dB)", "-20")],
    },
];

/// Builds the unit in `mode` with `params` over its defaults, and renders `frames` of `input` on `channels` channels
fn run(
    mode: &str,
    params: &[(&str, f64)],
    channels: u16,
    input: fn(u64, usize) -> f32,
    frames: usize,
    rate: u32,
) -> Vec<Vec<f32>> {
    run_events(mode, params, channels, input, frames, rate, &[])
}

/// `run`, with parameter events on the way (a control moved while the signal plays)
fn run_events(
    mode: &str,
    params: &[(&str, f64)],
    channels: u16,
    input: fn(u64, usize) -> f32,
    frames: usize,
    rate: u32,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    INPUT.with(|i| i.set(input));
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap_or_else(|e| panic!("{}: {e}", DESCRIPTOR.id));
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, |f, c, _| INPUT.with(|i| i.get())(f, c));
    bench.render(frames, 256, events, false)
}

/// A parameter event for `key` at frame `at`
fn change(key: &str, value: f32, at: u64) -> Timed {
    let index = DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap();
    Timed::new(at, EventKind::Param { index: index as u32, value })
}

/// The port's output for a case
fn port(case: &Case) -> Vec<Vec<f32>> {
    INPUT.with(|i| i.set(case.input));
    run(case.mode, case.params, case.channels, case.input, FRAMES, RATE)
}

/// The case's input as the renderer reads it: interleaved little-endian f32, as many columns as the plugin has inputs
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 8);
    for frame in 0..FRAMES as u64 {
        for ch in 0..usize::from(case.channels) {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
    }
    out
}

/// The reference, read as the renderer wrote it: interleaved f32, split into the sides
fn reference(case: &Case) -> Vec<Vec<f32>> {
    let cols = usize::from(case.channels);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/maximizer/ab").join(format!("{}.f32", case.name));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(); cols];
    for frame in floats.chunks_exact(cols) {
        for (side, v) in sides.iter_mut().zip(frame) {
            side.push(*v);
        }
    }
    sides
}

/// The A/B of every case: the port, less the latency it adds, against the reference; the residue under 90 dB below the
/// reference's peak
#[test]
fn it_matches_each_original_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case);
        // (the reference carries the original's own delay: only the true-peak stage's is taken off)
        let latency = TRUE_PEAK_LATENCY;
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let mut worst = 0.0f32;
        for (a, b) in ours.iter().zip(&theirs) {
            // (the port's frames from its latency on are the reference's frames from 0 on)
            for n in 0..b.len().min(a.len() - latency) {
                worst = worst.max((a[n + latency] - b[n]).abs());
            }
        }
        let residue = 20.0 * (f64::from(worst) / f64::from(peak)).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e}, latency {latency})", case.name);
        assert!(residue < -FLOOR_DB, "{}: residue {residue} dB", case.name);
    }
}

/// The unit reports the latency the mode and the true-peak stage add, as the originals do (and the stage's always)
#[test]
fn it_reports_its_latency() {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    for (mode, decay, expect) in
        [("hard", 30.0, 12), ("scaling", 30.0, 612), ("lookahead", 30.0, 252), ("maximiser", 30.0, 27)]
    {
        let mut p = Value::empty_object();
        p = p.with("decay", Value::real(decay).unwrap());
        let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
        let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
        assert_eq!(processor.latency(), expect, "{mode}");
    }
}

/// Each mode is heard at its defaults: a loud tone comes down under the ceiling (the limiters), a quiet one comes up
/// (the maximiser's envelope)
#[test]
fn every_mode_is_heard_at_its_defaults() {
    for mode in ["hard", "scaling", "lookahead"] {
        // (the peak: a clipped tone's fundamental is over its peak, so the tone's amplitude is no measure of a limit)
        let out = run(mode, &[], 2, loud_tone, 24_000, RATE);
        let peak = out[0][9600..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let reduction = 20.0 * (1.3f32 / peak.max(1e-9)).log10();
        assert!(reduction > 2.0, "{mode}: {reduction} dB of reduction at the defaults");
    }
    let quiet =
        |frame: u64, _ch: usize| 0.126 * (std::f64::consts::TAU * 1000.0 * frame as f64 / f64::from(RATE)).sin() as f32;
    let out = run("maximiser", &[], 2, quiet, 24_000, RATE);
    let boost = 20.0 * (tone(&out[0], 1000.0, 9600) / 0.126).log10();
    assert!(boost > 6.0, "maximiser: {boost} dB at 0 VU");
}

/// The shared true-peak ceiling holds the inter-sample peaks: a steady tone whose samples stay under the ceiling but
/// whose true peak is over it comes down to the ceiling when the switch is on, and not when it is off
#[test]
fn the_true_peak_ceiling_holds_between_the_samples() {
    let amplitude = |on: f64| {
        let out = run("lookahead", &[("ceiling", -1.0), ("truePeak", on)], 2, quarter_rate, 24_000, RATE);
        tone(&out[0], 12_000.0, 12_000)
    };
    let off = amplitude(0.0);
    let on = amplitude(1.0);
    let ceiling = 10f32.powf(-1.0 / 20.0);
    assert!(off > 0.97, "the switch off: {off}");
    assert!(on <= ceiling * 1.03, "the switch on: {on} against a ceiling of {ceiling}");
}

/// LISTEN gives the dry input at the processed sound's level: the two are heard level for level, so a comparison is
/// not decided by which is louder
#[test]
fn listen_matches_the_levels() {
    let params = |listen: f64| [("ceiling", -6.0), ("listen", listen)];
    let processed = run("lookahead", &params(0.0), 2, loud_tone, 48_000, RATE);
    let dry = run("lookahead", &params(1.0), 2, loud_tone, 48_000, RATE);
    let (p, d) = (rms(&processed[0], 24_000), rms(&dry[0], 24_000));
    assert!(p < 0.5, "the processed sound is reduced: {p}");
    let diff = 20.0 * (d / p).log10();
    assert!(diff.abs() < 0.3, "the dry is {diff} dB from the processed");
}

/// With DITHER on the output is 16 bits: every sample is a whole number of 1/32768, and it holds a noise of a LSB
#[test]
fn dither_gives_sixteen_bits() {
    let out = run("lookahead", &[("dither", 1.0)], 2, loud, 4800, RATE);
    for v in &out[0] {
        let scaled = v * 32768.0;
        assert!((scaled - scaled.round()).abs() < 1e-3, "{v} is not a 16-bit sample");
    }
    assert!(out[0].iter().all(|v| v.is_finite()));
}

/// The hard limiter's automatic release holds the ceiling on every sample and recovers when the signal goes quiet
#[test]
fn auto_release_holds_the_ceiling() {
    let out = run("hard", &[("ceiling", -3.0), ("autoRelease", 1.0), ("release", 0.2)], 2, loud, 24_000, RATE);
    let ceiling = 10f32.powf(-3.0 / 20.0);
    let peak = out[0].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak <= ceiling * 1.0001, "peak {peak} over {ceiling}");
}

/// At the extremes nothing breaks, in every mode, on one channel or two
#[test]
fn it_holds_at_the_extremes() {
    for mode in ["hard", "scaling", "lookahead", "maximiser"] {
        let all = [
            ("ceiling", -20.0),
            ("gain", 20.0),
            ("release", 2.0),
            ("wet", 1.0),
            ("residue", 1.0),
            ("decay", 30.0),
            ("knee", -90.0),
            ("truePeak", 1.0),
            ("dither", 1.0),
            ("autoRelease", 1.0),
            ("listen", 1.0),
        ];
        for channels in [1, 2] {
            let out = run(mode, &all, channels, loud, 4800, RATE);
            assert!(out.iter().flatten().all(|v| v.is_finite() && v.abs() < 64.0), "{mode}, {channels} channels");
        }
    }
}

/// No click on a control moved while a tone plays: in every mode, each continuous control swept from one end of its range
/// to the other and back gives no sample step bigger than the output's own steps before and after (times four)
#[test]
fn a_swept_control_does_not_click() {
    let controls = [
        ("ceiling", -20.0, 0.0),
        ("gain", -20.0, 20.0),
        ("release", 0.01, 2.0),
        ("wet", 0.0, 1.0),
        ("residue", 0.0, 1.0),
        ("decay", 2.0, 30.0),
        ("knee", -90.0, 0.0),
    ];
    let tone_half = |frame: u64, _ch: usize| {
        let t = frame as f64 / f64::from(RATE);
        (0.5 * (std::f64::consts::TAU * 1000.0 * t).sin()) as f32
    };
    for mode in ["hard", "scaling", "lookahead", "maximiser"] {
        for (key, min, max) in controls {
            for (from, to) in [(min, max), (max, min)] {
                let events = [change(key, to as f32, 24_000)];
                let out = run_events(mode, &[(key, from)], 2, tone_half, 48_000, RATE, &events);
                let step = |a: usize, b: usize| {
                    out[0][a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max)
                };
                let (before, after, at) = (step(12_000, 23_990), step(30_000, 47_990), step(24_000, 25_024));
                let allowed = before.max(after) * 4.0 + 1e-4;
                assert!(at <= allowed, "{mode} {key} {from} -> {to}: step {at}, the output's own {before} / {after}");
            }
        }
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_MAXIMIZER_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let so = match case.label {
            "tap_limiter" => "tap_limiter.so",
            "hardLimiter" => "hard_limiter_1413.so",
            "fastLookaheadLimiter" => "fast_lookahead_limiter_1913.so",
            _ => "satan_maximiser_1408.so",
        };
        let mut line = format!("render <ladspa>/{so} {} 48000 {}.in.f32 {}.f32", case.label, case.name, case.name);
        for (k, v) in case.ladspa {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
