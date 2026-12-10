//! Flanger family: the contract, the A/B of each mode against its own swh plugin (the references in
//! `tests/data/flangerfamily/ab/`, their renderer command lines in its README), and the behaviour of the twists
//! (through-zero, the DJ's kill crossfader, the tempo sync), the latency, and the audibility of every mode at its
//! defaults. The inputs are made here, by the functions below; `LM_FLANGER_REFS_OUT=<dir>` writes them (and the
//! renderer's command lines) for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::flanger_family::DESCRIPTOR, "flangerfamily");

mod measure;

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::flanger_family::DESCRIPTOR;
use lm_render::{ProcessSpec, Processor};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// The reference's length, frames (0.15 s): the references are kept small (the unit's share of the data)
const FRAMES: usize = 7200;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A 200 Hz sine at half scale: the sweeps are read at a rate the float rounding of a fast-math build hardly moves (noise
/// would turn a sub-sample difference of the read position into a large one), as the brief allows for the sweeps
fn tone(frame: u64, _ch: usize) -> f32 {
    0.5 * (std::f32::consts::TAU * 200.0 * frame as f32 / RATE as f32).sin()
}

/// Noise at half scale, all the way (a wide band for the combs to show)
fn half_noise(frame: u64, ch: usize) -> f32 {
    0.5 * noise(frame, ch)
}

/// One impulse at the start
fn impulse(frame: u64, _ch: usize) -> f32 {
    if frame == 0 { 1.0 } else { 0.0 }
}

/// One A/B case: its mode, its input, the port's settings (the state's keys), and the renderer's settings (the LADSPA
/// port names, on top of the plugin's defaults).
struct Case {
    name: &'static str,
    mode: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
}

const FLANGER_DEFAULTS: &[(&str, &str)] =
    &[("Delay base (ms)", "6.325"), ("Max slowdown (ms)", "2.5"), ("LFO frequency (Hz)", "0.33437"), ("Feedback", "0")];

const DJ_DEFAULTS: &[(&str, &str)] =
    &[("LFO sync", "0"), ("LFO period (s)", "1"), ("LFO depth (ms)", "4"), ("Feedback (%)", "0")];

const RETRO_DEFAULTS: &[(&str, &str)] = &[("Average stall (ms)", "2.5"), ("Flange frequency (Hz)", "1")];

const GIANT_DEFAULTS: &[(&str, &str)] = &[
    ("Double delay", "0"),
    ("LFO frequency 1 (Hz)", "1"),
    ("Delay 1 range (s)", "2.625"),
    ("LFO frequency 2 (Hz)", "1"),
    ("Delay 2 range (s)", "0"),
    ("Feedback", "0"),
    ("Dry/Wet level", "0.5"),
];

/// The renderer's settings of a case: its mode's defaults with the case's own on top (the last of a name wins)
fn ladspa_settings(case: &Case) -> Vec<(&'static str, &'static str)> {
    let base = match case.mode {
        "flanger" => FLANGER_DEFAULTS,
        "dj" => DJ_DEFAULTS,
        "retro" => RETRO_DEFAULTS,
        _ => GIANT_DEFAULTS,
    };
    let mut out: Vec<(&str, &str)> = base.to_vec();
    for (k, v) in case.ladspa {
        out.retain(|(name, _)| name != k);
        out.push((k, v));
    }
    out
}

/// The renderer's library and label of each mode's plugin
fn renderer_of(mode: &str) -> (&'static str, &'static str) {
    match mode {
        "flanger" => ("flanger_1191.so", "flanger"),
        "dj" => ("dj_flanger_1438.so", "djFlanger"),
        "retro" => ("retro_flange_1208.so", "retroFlange"),
        _ => ("giant_flange_1437.so", "giantFlange"),
    }
}

const CASES: &[Case] = &[
    Case { name: "fl_defaults", mode: "flanger", input: half_noise, params: &[("flFeedback", 0.0)], ladspa: &[] },
    Case {
        name: "fl_fast_feedback",
        mode: "flanger",
        input: tone,
        params: &[("flBase", 1.0), ("flSweep", 3.0), ("flRate", 5.0), ("flFeedback", 0.7)],
        ladspa: &[
            ("Delay base (ms)", "1"),
            ("Max slowdown (ms)", "3"),
            ("LFO frequency (Hz)", "5"),
            ("Feedback", "0.7"),
        ],
    },
    Case { name: "dj_defaults", mode: "dj", input: half_noise, params: &[], ladspa: &[] },
    Case {
        name: "dj_fast_feedback",
        mode: "dj",
        input: tone,
        params: &[("djPeriod", 0.25), ("djDepth", 5.0), ("djFeedback", 60.0)],
        ladspa: &[("LFO period (s)", "0.25"), ("LFO depth (ms)", "5"), ("Feedback (%)", "60")],
    },
    Case { name: "retro_defaults", mode: "retro", input: tone, params: &[], ladspa: &[] },
    Case {
        name: "retro_fast",
        mode: "retro",
        input: tone,
        params: &[("rtStall", 6.0), ("rtFreq", 6.0)],
        ladspa: &[("Average stall (ms)", "6"), ("Flange frequency (Hz)", "6")],
    },
    Case { name: "giant_defaults", mode: "giant", input: half_noise, params: &[], ladspa: &[] },
    Case {
        name: "giant_double_feedback",
        mode: "giant",
        input: tone,
        params: &[
            ("gfDouble", 1.0),
            ("gfFreq1", 4.0),
            ("gfDelay1", 0.05),
            ("gfFreq2", 2.0),
            ("gfDelay2", 0.03),
            ("gfFeedback", 50.0),
            ("gfWet", 0.7),
        ],
        ladspa: &[
            ("Double delay", "1"),
            ("LFO frequency 1 (Hz)", "4"),
            ("Delay 1 range (s)", "0.05"),
            ("LFO frequency 2 (Hz)", "2"),
            ("Delay 2 range (s)", "0.03"),
            ("Feedback", "50"),
            ("Dry/Wet level", "0.7"),
        ],
    },
];

/// The case's input as the renderer reads it: interleaved little-endian f32 (one channel: every case is mono)
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 4);
    for frame in 0..FRAMES as u64 {
        out.extend_from_slice(&(case.input)(frame, 0).to_le_bytes());
    }
    out
}

/// The state of a port: the mode, the sync, and the parameters on top of the defaults
fn state_of(mode: &str, sync: &str, params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with("mode", Value::text(mode)).with("sync", Value::text(sync));
    if !params.is_empty() {
        state = state.with(PARAMS_KEY, p);
    }
    state
}

thread_local! {
    /// The input of the run in progress (the bench takes a plain function)
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(half_noise);
}

fn current_input(frame: u64, _ch: usize, _: u32) -> f32 {
    // a mono case: the input is the same on both sides of the port
    INPUT.with(|i| i.get())(frame, 0)
}

/// The port's output over an input (both sides), with the given mode, sync and parameters, at the host's tempo
fn run(
    mode: &str,
    sync: &str,
    params: &[(&str, f64)],
    input: fn(u64, usize) -> f32,
    frames: usize,
    tempo: f64,
) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state_of(mode, sync, params);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 2, 0, current_input);
    bench.set_tempo(tempo);
    bench.render(frames, 256, &[], false)
}

/// The latency the built processor reports
fn latency_of(mode: &str, params: &[(&str, f64)]) -> u32 {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state_of(mode, "free", params);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor: Box<dyn Processor> = registry.build(d.id, &state, &cx).unwrap();
    processor.latency()
}

/// The port's output of a case: both sides (a mono case gives the same input on both sides)
fn port(case: &Case) -> Vec<Vec<f32>> {
    run(case.mode, "free", case.params, case.input, FRAMES, 120.0)
}

/// The reference of a case, as the renderer wrote it: one channel
fn reference(case: &Case) -> Vec<f32> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/flangerfamily/ab").join(format!("{}.f32", case.name));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The A/B of every case: the largest difference of the port and the renderer (on both sides), under 90 dB below the
/// reference's peak
#[test]
fn it_matches_its_ladspa_plugin_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case);
        assert_eq!(theirs.len(), FRAMES, "{}: the reference's length", case.name);
        let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let mut worst = 0.0f32;
        for side in &ours {
            assert_eq!(side.len(), theirs.len(), "{}", case.name);
            for (x, y) in side.iter().zip(&theirs) {
                worst = worst.max((x - y).abs());
            }
        }
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

/// Through-zero at depth 0: the wet and the dry are the input 10 ms back, so the output is the input delayed by the
/// fixed delay exactly (the cancellation of the two copies is the sweep's, which is zero here)
#[test]
fn through_zero_at_zero_depth_is_the_input_delayed_by_ten_ms() {
    let out = run("flanger", "free", &[("flZero", 1.0), ("flSweep", 0.0), ("flFeedback", 0.0)], impulse_train, 3000, 120.0);
    let delay = 480;
    for n in 1000..3000 {
        let want = impulse_train(n as u64 - delay as u64, 0);
        assert!((out[0][n] - want).abs() < 1e-5, "frame {n}: {} against {want}", out[0][n]);
    }
    assert_eq!(latency_of("flanger", &[("flZero", 1.0)]), delay as u32);
    assert_eq!(latency_of("flanger", &[]), 0);
}

/// A pulse every 200 frames, to see the through-zero delay and the sweep's copies
fn impulse_train(frame: u64, _ch: usize) -> f32 {
    if frame % 200 == 7 { 0.5 } else { 0.0 }
}

/// Through-zero is audible: with a sweep of 5 ms the output differs from the input delayed by the fixed delay
#[test]
fn through_zero_sweeps_the_copies_through_each_other() {
    let out = run("flanger", "free", &[("flZero", 1.0), ("flSweep", 5.0), ("flRate", 3.0), ("flFeedback", 0.0)], half_noise, 9600, 120.0);
    let delayed: Vec<f32> = (0..9600).map(|n| if n >= 480 { half_noise(n as u64 - 480, 0) } else { 0.0 }).collect();
    let diff: f32 = out[0][2000..9600].iter().zip(&delayed[2000..9600]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(diff > 0.05, "the through-zero sweep sounds like the plain delay (diff {diff})");
}

/// The DJ's kill crossfader: with the kill on the output is the input (the flanger is turned off), with the crossfader
/// at 50 % it is the mean of the input and the flanger at 100 %
#[test]
fn dj_kill_is_the_dry_and_the_crossfader_mixes() {
    let dry = run("dj", "free", &[("djKill", 1.0)], half_noise, 4800, 120.0);
    for n in 0..4800 {
        assert_eq!(dry[0][n], half_noise(n as u64, 0), "frame {n} under the kill");
    }
    let wet = run("dj", "free", &[], half_noise, 4800, 120.0);
    let half = run("dj", "free", &[("djMix", 50.0)], half_noise, 4800, 120.0);
    for n in 0..4800 {
        let want = 0.5 * half_noise(n as u64, 0) + 0.5 * wet[0][n];
        assert!((half[0][n] - want).abs() < 1e-5, "frame {n}: {} against {want}", half[0][n]);
    }
}

/// The tempo sync: the flanger's law at a quarter note at 120 bpm has its peaks every 24000 samples (the law's period
/// is the note): the same output at the same tempo, and a different one at 60 bpm (the period doubles)
#[test]
fn sync_follows_the_host_tempo() {
    let a = run("flanger", "quarter", &[], half_noise, 30_000, 120.0);
    let b = run("flanger", "quarter", &[], half_noise, 30_000, 120.0);
    assert_eq!(a, b);
    let slow = run("flanger", "quarter", &[], half_noise, 30_000, 60.0);
    let free = run("flanger", "free", &[("flRate", 1.0)], half_noise, 30_000, 60.0);
    // at 60 bpm a quarter note is one second: the same law as a free rate of 1 Hz
    // (the synced one, playing, starts its delay at the target and the free one ramps to it over the first block; the
    // feedback forgets the difference within a tenth of a second)
    let worst = (6000..30_000).map(|n| (slow[0][n] - free[0][n]).abs()).fold(0.0f32, f32::max);
    assert!(worst < 1e-4, "the synced law and the free law of the same rate part by {worst}");
}

/// Every mode is audible at its defaults: the output differs from the input (the effect is heard)
#[test]
fn every_mode_is_audible_at_its_defaults() {
    for mode in ["flanger", "dj", "retro", "giant"] {
        let out = run(mode, "free", &[], half_noise, 9600, 120.0);
        let diff: f32 = out[0][2400..9600]
            .iter()
            .enumerate()
            .map(|(i, x)| (x - half_noise((i + 2400) as u64, 0)).abs())
            .fold(0.0, |m, x| m.max(x));
        assert!(diff > 0.01, "{mode} is inert at its defaults (diff {diff})");
    }
    // the flanger's output is its line's, so it is compared with the line unheard (feedback 0: the input at 0.707):
    // the defaults add a clear flange on top, at least a quarter of the signal's own level
    let dry = run("flanger", "free", &[("flFeedback", 0.0)], half_noise, 9600, 120.0);
    let wet = run("flanger", "free", &[], half_noise, 9600, 120.0);
    let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
    let added: Vec<f32> = wet[0][2400..].iter().zip(&dry[0][2400..]).map(|(a, b)| a - b).collect();
    let ratio = rms(&added) / rms(&dry[0][2400..]);
    assert!(ratio > 0.25, "the flanger at its defaults adds only {ratio} of the signal");
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_FLANGER_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let (file, label) = renderer_of(case.mode);
        let mut line = format!("render {file} {label} 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// A control swept across a span while the 200 Hz tone plays, one step every 600 frames: the largest sample step of the
/// sweep, and the largest of the same run with nothing swept (the flanger's own movement, and the tone's)
fn sweep_steps(mode: &str, key: &str, base: &[(&str, f64)], lo: f64, hi: f64) -> (f32, f32) {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let every = 600u64;
    let steps = 40u64;
    let frames = (steps * every) as usize + 2000;
    // the unit with the control at `at`, playing the tone, with the events; the largest sample step after the start
    let run = |at: f64, events: &[_]| {
        let mut p = Value::empty_object();
        for (k, v) in base {
            p = p.with(k, Value::real(*v).unwrap());
        }
        p = p.with(key, Value::real(at).unwrap());
        let state =
            Value::empty_object().with("mode", Value::text(mode)).with("sync", Value::text("free")).with(PARAMS_KEY, p);
        let complete = registry.complete(d.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(d.id, &state, &cx).unwrap();
        INPUT.with(|i| i.set(tone));
        let mut bench = Bench::effect(processor, spec, 2, 0, current_input);
        let out = bench.render(frames, 256, events, false);
        (4000..frames - 2).map(|n| (out[0][n + 1] - out[0][n]).abs()).fold(0.0f32, f32::max)
    };
    let events: Vec<_> = (1..=steps)
        .map(|k| measure::change(d, key, (lo + (hi - lo) * k as f64 / steps as f64) as f32, k * every))
        .collect();
    (run(lo, &events), run(lo, &[]).max(run(hi, &[])))
}

/// Every continuous control, swept while a tone plays, gives no sample step beyond twice the unswept run's
#[test]
fn a_swept_control_gives_no_step() {
    let cases: &[(&str, &str, &[(&str, f64)], f64, f64)] = &[
        ("flanger", "flBase", &[("flFeedback", 0.5)], 6.0, 12.0),
        ("flanger", "flSweep", &[("flFeedback", 0.5)], 1.0, 6.0),
        ("flanger", "flRate", &[("flFeedback", 0.5)], 0.3, 1.5),
        ("flanger", "flFeedback", &[], 0.0, 0.8),
        ("dj", "djPeriod", &[], 1.0, 0.4),
        ("dj", "djDepth", &[], 2.0, 5.0),
        ("dj", "djFeedback", &[], 0.0, 70.0),
        ("dj", "djMix", &[], 100.0, 30.0),
        ("retro", "rtStall", &[], 2.5, 6.0),
        ("retro", "rtFreq", &[], 1.0, 3.0),
        ("giant", "gfFreq1", &[], 1.0, 3.0),
        ("giant", "gfDelay1", &[], 2.0, 2.3),
        ("giant", "gfFreq2", &[("gfDelay2", 0.5)], 1.0, 3.0),
        ("giant", "gfDelay2", &[], 0.4, 0.43),
        ("giant", "gfFeedback", &[], 0.0, 60.0),
        ("giant", "gfWet", &[], 0.0, 1.0),
    ];
    for (mode, key, base, lo, hi) in cases {
        let (swept, still) = sweep_steps(mode, key, base, *lo, *hi);
        println!("{mode} {key}: swept {swept:e}, unswept {still:e}");
        assert!(swept < 2.0 * still.max(0.013), "{mode} {key}: the sweep steps by {swept:e} against {still:e}");
    }
}

/// A tempo change while the sync plays moves no phase: the law's period follows the tempo and its phase is the tick's, so
/// the sweep goes on at the new tempo with no step beyond the steady run's (before, the phase was snapped to the new bar)
#[test]
fn a_tempo_change_while_synced_gives_no_step() {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let render = |change: bool| {
        let state = state_of("flanger", "quarter", &[]);
        let complete = registry.complete(d.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(d.id, &state, &cx).unwrap();
        INPUT.with(|i| i.set(tone));
        let mut bench = Bench::effect(processor, spec, 2, 0, current_input);
        bench.set_tempo(120.0);
        bench.set_playing(true);
        let mut out = bench.render(48_000, 256, &[], false);
        if change {
            bench.set_tempo(100.0);
        }
        let rest = bench.render(48_000, 256, &[], false);
        out[0].extend_from_slice(&rest[0]);
        out.swap_remove(0)
    };
    let steps = |v: &[f32], from: usize, to: usize| (from..to).map(|n| (v[n + 1] - v[n]).abs()).fold(0.0f32, f32::max);
    let steady = render(false);
    let changed = render(true);
    let still = steps(&steady, 2000, 94_000);
    let around = steps(&changed, 47_000, 49_500);
    assert!(around < 2.0 * still, "the tempo change steps by {around:e} against the steady {still:e}");
}

/// The flanger at its defaults (the given mode), with the events, on one input, at the host's tempo of 120 bpm
fn run_with_events(mode: &str, events: &[lm_plugin::testing::Timed], input: fn(u64, usize) -> f32, frames: usize) -> Vec<f32> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state_of(mode, "free", &[]);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 2, 0, current_input);
    bench.set_tempo(120.0);
    bench.render(frames, 256, events, false).swap_remove(0)
}

/// A tone's burst of 2000 frames, then silence: the tails of the feedback paths
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 2000 { half_noise(frame, ch) } else { 0.0 }
}

/// THRU ZERO toggled while the tone plays (at the defaults, feedback on): the output glides from one path to the other
/// over about 10 ms, so no sample steps beyond twice the steady run's (before, the switch stepped by about half the level)
#[test]
fn a_through_zero_toggle_gives_no_step() {
    let d = &DESCRIPTOR;
    let at = 24_050u64;
    let frames = 48_000;
    let toggled = run_with_events("flanger", &[measure::change(d, "flZero", 1.0, at)], tone, frames);
    let steady = run_with_events("flanger", &[], tone, frames);
    let steps = |v: &[f32], from: usize, to: usize| (from..to).map(|n| (v[n + 1] - v[n]).abs()).fold(0.0f32, f32::max);
    let still = steps(&steady, 1000, frames - 2);
    let around = steps(&toggled, at as usize - 50, at as usize + 1200);
    println!("toggle: step {around:e}, steady {still:e}");
    assert!(around < 2.0 * still, "the toggle steps by {around:e} against the steady {still:e}");
}

/// The DJ's feedback at its top, after a burst: the line's tail goes to zero rather than lingering in the denormal range
/// (a denormal is slow on every processor, and a long silent tail would spend its time there)
#[test]
fn a_dj_tail_has_no_denormals() {
    let out = run("dj", "free", &[("djFeedback", 99.0)], burst, 48_000 * 20, 120.0);
    let denormal = out[0][2000..].iter().filter(|x| x.is_subnormal()).count();
    assert_eq!(denormal, 0, "{denormal} denormal samples in the DJ's tail");
}
