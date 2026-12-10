//! Echo family: the contract, the A/B of each mode against its own LADSPA plugin (the references in
//! `tests/data/echofamily/ab/`, their renderer command lines in its README), and the behaviour of the twists (the
//! tempo sync, the ducking) and of TAP's one-sided Haas. The inputs are made here, by the functions below;
//! `LM_ECHO_REFS_OUT=<dir>` writes them (and the commands) for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::echo_family::DESCRIPTOR, "echofamily");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::echo_family::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

mod measure;

const RATE: u32 = 48_000;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence (the echoes show)
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, ch) } else { 0.0 }
}

/// Continuous noise near full scale (a hot signal into the feedback)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// The burst on the left, a sine on the right
fn mixed(frame: u64, ch: usize) -> f32 {
    if ch == 0 {
        burst(frame, ch)
    } else {
        let t = frame as f32 / RATE as f32;
        0.5 * (std::f32::consts::TAU * 1500.0 * t).sin()
    }
}

/// One impulse at the start
fn impulse(frame: u64, _ch: usize) -> f32 {
    if frame == 0 { 1.0 } else { 0.0 }
}

/// Full-scale noise for 0.3 s, then silence
fn hot_300ms(frame: u64, ch: usize) -> f32 {
    if frame < 14_400 { hot(frame, ch) } else { 0.0 }
}

/// One A/B case: its mode, its input, the port's settings (the state's keys), the host tempo, the renderer's settings
/// (the LADSPA port names), and whether the plugin is mono (its reference is one channel, the input the same on both
/// sides of the port)
struct Case {
    name: &'static str,
    mode: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
    frames: usize,
    mono: bool,
}

/// The renderer's settings of TAP at its defaults
const TAP_DEFAULTS: &[(&str, &str)] = &[
    ("L Delay [ms]", "100"),
    ("L Feedback [%]", "0"),
    ("R/Haas Delay [ms]", "100"),
    ("R/Haas Feedback [%]", "0"),
    ("L Echo Level [dB]", "0"),
    ("R Echo Level [dB]", "0"),
    ("Dry Level [dB]", "0"),
    ("Cross Mode", "0"),
    ("Haas Effect", "0"),
    ("Swap Outputs", "0"),
];

/// The renderer's settings of the tape at its defaults
const TAPE_DEFAULTS: &[(&str, &str)] = &[
    ("Tape speed (inches/sec, 1=normal)", "1"),
    ("Dry level (dB)", "-90"),
    ("Tap 1 distance (inches)", "0"),
    ("Tap 1 level (dB)", "0"),
    ("Tap 2 distance (inches)", "1"),
    ("Tap 2 level (dB)", "-90"),
    ("Tap 3 distance (inches)", "2"),
    ("Tap 3 level (dB)", "-90"),
    ("Tap 4 distance (inches)", "3"),
    ("Tap 4 level (dB)", "-90"),
];

/// The renderer's settings of the reverse delay at its defaults
const REV_DEFAULTS: &[(&str, &str)] = &[
    ("Delay Time (s)", "0"),
    ("Dry Level (dB)", "0"),
    ("Wet Level (dB)", "0"),
    ("Feedback", "0"),
    ("Crossfade samples", "1250"),
];

/// The renderer's settings of a case: its mode's defaults with the case's own on top (the last of a name wins)
fn ladspa_settings(case: &Case) -> Vec<(&'static str, &'static str)> {
    let base = match case.mode {
        "tape" => TAPE_DEFAULTS,
        "tap" => TAP_DEFAULTS,
        _ => REV_DEFAULTS,
    };
    let mut out: Vec<(&str, &str)> = base.to_vec();
    for (k, v) in case.ladspa {
        out.retain(|(name, _)| name != k);
        out.push((k, v));
    }
    out
}

/// The renderer's label of each mode's plugin, and its library
fn renderer_of(mode: &str) -> (&'static str, &'static str) {
    match mode {
        "tape" => ("tape_delay_1211.so", "tapeDelay"),
        "tap" => ("tap_echo.so", "tap_stereo_echo"),
        _ => ("revdelay_1605.so", "revdelay"),
    }
}

const CASES: &[Case] = &[
    // TAP: the stereo echo, its defaults and its cross, Haas, swap
    Case {
        name: "tap_defaults",
        mode: "tap",
        input: mixed,
        params: &[],
        ladspa: &[],
        frames: 4800,
        mono: false,
    },
    Case {
        name: "tap_haas_cross",
        mode: "tap",
        input: mixed,
        params: &[("tapCross", 1.0), ("tapHaas", 1.0), ("tapLeftTime", 15.0)],
        ladspa: &[("Cross Mode", "1"), ("Haas Effect", "1"), ("L Delay [ms]", "15")],
        frames: 4800,
        mono: false,
    },
    Case {
        name: "tap_pingpong",
        mode: "tap",
        input: hot,
        params: &[
            ("tapCross", 1.0),
            ("tapLeftTime", 20.0),
            ("tapRightTime", 35.0),
            ("tapLeftFeedback", 60.0),
            ("tapRightFeedback", 60.0),
            ("tapLeftLevel", -3.0),
            ("tapRightLevel", -3.0),
            ("tapDry", -6.0),
        ],
        ladspa: &[
            ("Cross Mode", "1"),
            ("L Delay [ms]", "20"),
            ("R/Haas Delay [ms]", "35"),
            ("L Feedback [%]", "60"),
            ("R/Haas Feedback [%]", "60"),
            ("L Echo Level [dB]", "-3"),
            ("R Echo Level [dB]", "-3"),
            ("Dry Level [dB]", "-6"),
        ],
        frames: 4800,
        mono: false,
    },
    Case {
        name: "tap_swap_levels",
        mode: "tap",
        input: hot,
        params: &[
            ("tapSwap", 1.0),
            ("tapLeftTime", 10.0),
            ("tapRightTime", 33.0),
            ("tapLeftFeedback", 30.0),
            ("tapLeftLevel", -6.0),
            ("tapRightLevel", 3.0),
            ("tapDry", -6.0),
        ],
        ladspa: &[
            ("Swap Outputs", "1"),
            ("L Delay [ms]", "10"),
            ("R/Haas Delay [ms]", "33"),
            ("L Feedback [%]", "30"),
            ("L Echo Level [dB]", "-6"),
            ("R Echo Level [dB]", "3"),
            ("Dry Level [dB]", "-6"),
        ],
        frames: 4800,
        mono: false,
    },
    // TAPE: the four heads, the speed, the saturation of the level and the slow hot tape
    Case {
        name: "tape_defaults",
        mode: "tape",
        input: burst,
        // (the LADSPA defaults, set explicitly: the port's own defaults are musical)
        params: &[("head1Pos", 0.0)],
        ladspa: &[],
        frames: 7200,
        mono: true,
    },
    Case {
        name: "tape_slap",
        mode: "tape",
        input: burst,
        params: &[
            ("tapeSpeed", 4.0),
            ("tapeDry", -6.0),
            ("head1Pos", 0.02),
            ("head1Level", -2.0),
            ("head2Pos", 0.06),
            ("head2Level", -6.0),
            ("head3Pos", 0.1),
            ("head3Level", -10.0),
            ("head4Pos", 0.14),
            ("head4Level", -14.0),
        ],
        ladspa: &[
            ("Tape speed (inches/sec, 1=normal)", "4"),
            ("Dry level (dB)", "-6"),
            ("Tap 1 distance (inches)", "0.02"),
            ("Tap 1 level (dB)", "-2"),
            ("Tap 2 distance (inches)", "0.06"),
            ("Tap 2 level (dB)", "-6"),
            ("Tap 3 distance (inches)", "0.1"),
            ("Tap 3 level (dB)", "-10"),
            ("Tap 4 distance (inches)", "0.14"),
            ("Tap 4 level (dB)", "-14"),
        ],
        frames: 7200,
        mono: true,
    },
    Case {
        name: "tape_slow_hot",
        mode: "tape",
        input: hot,
        params: &[
            ("tapeSpeed", 0.5),
            ("head1Pos", 0.02),
            ("head1Level", 0.0),
            ("head2Pos", 0.05),
            ("head2Level", -3.0),
        ],
        ladspa: &[
            ("Tape speed (inches/sec, 1=normal)", "0.5"),
            ("Tap 1 distance (inches)", "0.02"),
            ("Tap 1 level (dB)", "0"),
            ("Tap 2 distance (inches)", "0.05"),
            ("Tap 2 level (dB)", "-3"),
        ],
        frames: 7200,
        mono: true,
    },
    // REVERSE: the reversed echo with feedback, and the hot feedback at a short delay
    Case {
        name: "rev_defaults",
        mode: "reverse",
        input: burst,
        // (the LADSPA default, set explicitly: the port's own default is musical)
        params: &[("revTime", 0.0)],
        ladspa: &[],
        frames: 4800,
        mono: true,
    },
    Case {
        name: "rev_feedback",
        mode: "reverse",
        input: burst,
        params: &[("revTime", 0.02), ("revDry", -6.0), ("revWet", -3.0), ("revFeedback", 0.6), ("revXfade", 300.0)],
        ladspa: &[
            ("Delay Time (s)", "0.02"),
            ("Dry Level (dB)", "-6"),
            ("Wet Level (dB)", "-3"),
            ("Feedback", "0.6"),
            ("Crossfade samples", "300"),
        ],
        frames: 4800,
        mono: true,
    },
    Case {
        name: "rev_hot",
        mode: "reverse",
        input: hot,
        params: &[("revTime", 0.01), ("revFeedback", 0.9), ("revXfade", 40.0)],
        ladspa: &[("Delay Time (s)", "0.01"), ("Feedback", "0.9"), ("Crossfade samples", "40")],
        frames: 4800,
        mono: true,
    },
];

/// The case's input as the renderer reads it: interleaved little-endian f32 (one channel for a mono case)
fn input_bytes(case: &Case) -> Vec<u8> {
    let channels = if case.mono { 1 } else { 2 };
    let mut out = Vec::with_capacity(case.frames * channels * 4);
    for frame in 0..case.frames as u64 {
        for ch in 0..channels {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
    }
    out
}

/// The state of a port: the case's parameters and fields, on top of the defaults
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
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(burst);
    /// Whether the run's input is the same on both sides (a mono case: its reference is the input's left side)
    static SAME_SIDES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn current_input(frame: u64, ch: usize, _: u32) -> f32 {
    let ch = if SAME_SIDES.with(|s| s.get()) { 0 } else { ch };
    INPUT.with(|i| i.get())(frame, ch)
}

/// The port's output over an input, the host's tempo, with the given mode, sync and parameters (two channels)
fn run(
    mode: &str,
    sync: &str,
    params: &[(&str, f64)],
    input: fn(u64, usize) -> f32,
    frames: usize,
    tempo: f64,
) -> Vec<Vec<f32>> {
    run_with(mode, sync, params, input, frames, tempo, false)
}

fn run_with(
    mode: &str,
    sync: &str,
    params: &[(&str, f64)],
    input: fn(u64, usize) -> f32,
    frames: usize,
    tempo: f64,
    same_sides: bool,
) -> Vec<Vec<f32>> {
    run_events(mode, sync, params, input, frames, tempo, same_sides, &[])
}

/// [`run_with`] with parameters changing while it plays (`events`, in the order of their frames)
#[allow(clippy::too_many_arguments)]
fn run_events(
    mode: &str,
    sync: &str,
    params: &[(&str, f64)],
    input: fn(u64, usize) -> f32,
    frames: usize,
    tempo: f64,
    same_sides: bool,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    run_blocks(mode, sync, params, input, frames, tempo, same_sides, events, 256)
}

/// [`run_events`] at a block size of `block` frames
#[allow(clippy::too_many_arguments)]
fn run_blocks(
    mode: &str,
    sync: &str,
    params: &[(&str, f64)],
    input: fn(u64, usize) -> f32,
    frames: usize,
    tempo: f64,
    same_sides: bool,
    events: &[Timed],
    block: usize,
) -> Vec<Vec<f32>> {
    SAME_SIDES.with(|s| s.set(same_sides));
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
    bench.render(frames, block, events, false)
}

/// The port's output with the host's tempo changing from block to block: `tempo(k)` is set before the block k of 256
/// frames (a synced delay follows it)
fn run_tempo(
    mode: &str,
    sync: &str,
    params: &[(&str, f64)],
    input: fn(u64, usize) -> f32,
    frames: usize,
    tempo: impl Fn(usize) -> f64,
) -> Vec<Vec<f32>> {
    SAME_SIDES.with(|s| s.set(false));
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
    let mut out = vec![Vec::with_capacity(frames), Vec::with_capacity(frames)];
    for k in 0..frames / 256 {
        bench.set_tempo(tempo(k));
        for (o, side) in out.iter_mut().zip(bench.render(256, 256, &[], false)) {
            o.extend(side);
        }
    }
    out
}

/// The port's output of a case (both channels; a mono case gives the same input on both sides)
fn port(case: &Case) -> Vec<Vec<f32>> {
    run_with(case.mode, "free", case.params, case.input, case.frames, 120.0, case.mono)
}

/// The reference of a case, read as the renderer wrote it: one vector per channel of the renderer's output
fn reference(case: &Case) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/echofamily/ab").join(format!("{}.f32", case.name));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if case.mono {
        return vec![floats];
    }
    let mut sides = vec![Vec::new(), Vec::new()];
    for frame in floats.chunks_exact(2) {
        sides[0].push(frame[0]);
        sides[1].push(frame[1]);
    }
    sides
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the signal's peak
#[test]
fn it_matches_its_ladspa_plugin_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        let mut worst = 0.0f32;
        for (side, b) in theirs.iter().enumerate() {
            // (a mono reference is compared with both sides of the port: the input is the same on both)
            let a = if case.mono { &ours[0] } else { &ours[side] };
            assert_eq!(a.len(), b.len(), "{}", case.name);
            for (x, y) in a.iter().zip(b) {
                worst = worst.max((x - y).abs());
            }
            if case.mono {
                for (x, y) in ours[1].iter().zip(b) {
                    worst = worst.max((x - y).abs());
                }
            }
        }
        if peak <= 0.01 {
            // a silent reference (the tape at its defaults: a head at 0 inches reads the tape before it is written)
            println!("{}: silent in both (worst {worst:.3e})", case.name);
            assert_eq!(worst, 0.0, "{}: the reference is silent and the port is not", case.name);
            continue;
        }
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

fn peak_index(samples: &[f32], from: usize, to: usize) -> (usize, f32) {
    samples[from..to].iter().enumerate().fold((0, 0.0f32), |best, (i, x)| {
        if x.abs() > best.1 { (i + from, x.abs()) } else { best }
    })
}

/// TAP's one-sided Haas: with CROSS and HAAS the left input comes out delayed on the right only
#[test]
fn tap_haas_puts_the_echo_on_the_right_only() {
    let out = run("tap", "free", &[("tapCross", 1.0), ("tapHaas", 1.0), ("tapLeftTime", 15.0)], impulse, 2000, 120.0);
    let (at, level) = peak_index(&out[1], 1, 2000);
    // 15 ms is 720 samples
    assert!((at as i64 - 720).abs() <= 1 && level > 0.99, "right echo at {at} ({level})");
    let left_echo = out[0][1..2000].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(left_echo < 1e-6, "the left side has an echo of {left_echo}");
}

/// The sync: a quarter note at 120 bpm is 24000 samples; the right side at two of them is 48000
#[test]
fn tap_sync_follows_the_host_tempo() {
    let params: &[(&str, f64)] = &[("tapDry", -70.0), ("syncLeft", 1.0), ("syncRight", 2.0)];
    let out = run("tap", "quarter", params, impulse, 50_000, 120.0);
    let (l, _) = peak_index(&out[0], 1, 50_000);
    let (r, _) = peak_index(&out[1], 1, 50_000);
    assert!((l as i64 - 24_000).abs() <= 1, "left echo at {l}");
    assert!((r as i64 - 48_000).abs() <= 1, "right echo at {r}");
    // at 60 bpm the same note is twice as long
    let slow = run("tap", "quarter", params, impulse, 50_000, 60.0);
    let (l2, _) = peak_index(&slow[0], 1, 50_000);
    assert!((l2 as i64 - 48_000).abs() <= 1, "left echo at 60 bpm: {l2}");
}

/// The ducking: with the input loud the echo is turned down, and it comes back when the input stops
#[test]
fn ducking_turns_the_echo_down_while_the_input_is_loud() {
    let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
    let plain = run("tap", "free", &[("tapDry", -70.0)], hot_300ms, 14_400, 120.0);
    let ducked = run(
        "tap",
        "free",
        &[("tapDry", -70.0), ("duck", 100.0), ("duckRelease", 10.0)],
        hot_300ms,
        14_400,
        120.0,
    );
    // 100 ms (the echo's delay) to 250 ms: the input is loud the whole time
    let (a, b) = (rms(&plain[0][4800..12_000]), rms(&ducked[0][4800..12_000]));
    assert!(b < 0.35 * a, "loud input: ducked echo {b} against {a}");
    // the echo of the burst arrives after the input stops (the burst is 50 ms here, the echo at 100 ms)
    let quiet_plain = run("tap", "free", &[("tapDry", -70.0)], burst, 9_600, 120.0);
    let quiet_ducked = run(
        "tap",
        "free",
        &[("tapDry", -70.0), ("duck", 100.0), ("duckRelease", 10.0)],
        burst,
        9_600,
        120.0,
    );
    let (c, d) = (rms(&quiet_plain[0][4800..9_600]), rms(&quiet_ducked[0][4800..9_600]));
    assert!(d > 0.9 * c, "quiet input: ducked echo {d} against {c}");
}

/// The default ducking is off: the echo is the same with the knob at 0 as the port without it
#[test]
fn ducking_off_leaves_the_echo_alone() {
    let a = run("tap", "free", &[], hot, 4800, 120.0);
    let b = run("tap", "free", &[("duck", 0.0), ("duckRelease", 500.0)], hot, 4800, 120.0);
    assert_eq!(a, b);
}

/// The reverse's sync: the length is the note at the host's tempo
#[test]
fn reverse_sync_sets_the_length_from_the_note() {
    // a quarter note at 120 bpm is the delay of 0.5 s: the same as the free delay of 0.5 s, sample for sample
    let synced = run("reverse", "quarter", &[("syncLeft", 1.0)], burst, 60_000, 120.0);
    let free = run("reverse", "free", &[("revTime", 0.5)], burst, 60_000, 120.0);
    assert_eq!(synced, free);
    let level = synced[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(level > 0.1, "no echo ({level})");
    // and at 60 bpm it is a second long
    let slow = run("reverse", "quarter", &[("syncLeft", 1.0)], burst, 60_000, 60.0);
    let free_slow = run("reverse", "free", &[("revTime", 1.0)], burst, 60_000, 60.0);
    assert_eq!(slow, free_slow);
}

fn rms(v: &[f32]) -> f32 {
    (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
}

/// Each mode is heard at its defaults: the burst comes back as an echo after it (the tape's head and the reverse's
/// delay used to sit at 0, where the tape was silent and the reverse was a dry bypass)
#[test]
fn each_mode_is_audible_at_its_defaults() {
    for mode in ["tape", "tap", "reverse"] {
        let out = run(mode, "free", &[], burst, 24_000, 120.0);
        let echo = out.iter().map(|side| rms(&side[2400..24_000])).fold(0.0f32, f32::max);
        assert!(echo > 0.01, "{mode} at its defaults: the echo's rms is {echo}");
    }
}

/// A non-finite input sample (a NaN from upstream) does not stay in the echo: the ducker's envelope and the feedback
/// paths would keep it for good, and the echo would be NaN from then on
#[test]
fn a_non_finite_input_does_not_stay_in_the_echo() {
    fn poisoned(frame: u64, ch: usize) -> f32 {
        match frame {
            0 => f32::NAN,
            1..=2400 => 0.5 * noise(frame, ch),
            _ => 0.0,
        }
    }
    let cases: [(&str, &[(&str, f64)]); 3] = [
        ("tap", &[("duck", 50.0), ("tapLeftFeedback", 40.0), ("tapRightFeedback", 40.0)]),
        ("tape", &[("head1Pos", 0.25)]),
        ("reverse", &[("revTime", 0.02), ("revFeedback", 0.6)]),
    ];
    for (mode, params) in cases {
        let out = run(mode, "free", params, poisoned, 14_400, 120.0);
        for side in &out {
            assert!(side.iter().all(|x| x.is_finite()), "{mode}: a non-finite output sample");
        }
        let tail = out.iter().map(|side| rms(&side[4800..14_400])).fold(0.0f32, f32::max);
        assert!(tail > 1e-4, "{mode}: the echo after the poisoned sample is {tail}");
    }
}

/// A 1 kHz tone at half scale, both sides
fn tone(frame: u64, _ch: usize) -> f32 {
    0.5 * (std::f32::consts::TAU * 1000.0 * frame as f32 / RATE as f32).sin()
}

fn max_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

/// A control swept during a tone (over 32 blocks from frame 24 000) makes no sample step bigger than the same run's own
/// steps: the port glides its controls, as the other units do
#[test]
fn a_swept_control_does_not_click() {
    let cases: [(&str, &[(&str, f64)], &str, f32, f32); 5] = [
        ("tap", &[("tapLeftTime", 100.0)], "tapLeftTime", 100.0, 130.0),
        ("tap", &[], "tapLeftLevel", 0.0, -12.0),
        ("tape", &[("head1Pos", 0.25)], "head1Pos", 0.25, 0.3),
        ("tape", &[("head1Pos", 0.25)], "head1Level", 0.0, -12.0),
        ("reverse", &[("revTime", 0.25)], "revWet", 0.0, -12.0),
    ];
    let mut failures = Vec::new();
    for (mode, params, key, from, to) in cases {
        let steady = run(mode, "free", params, tone, 48_000, 120.0);
        let sweep: Vec<Timed> = (1..=32u64)
            .map(|k| measure::change(&DESCRIPTOR, key, from + (to - from) * k as f32 / 32.0, 24_000 + k * 256))
            .collect();
        let swept = run_events(mode, "free", params, tone, 48_000, 120.0, false, &sweep);
        let window = 23_000..40_000;
        let (a, b) = (max_step(&steady[0][window.clone()]), max_step(&swept[0][window]));
        if b > 1.5 * a + 1e-3 {
            failures.push(format!("{mode} {key}: a step of {b} against the run's own {a}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The reverse's time sweep does not depend on the host's block size: the same sweep at blocks of 32 and of 100 frames
/// (a block that ends mid-piece) gives the same output
#[test]
fn a_reverse_time_sweep_is_block_invariant() {
    let sweep: Vec<Timed> = (1..=32u64)
        .map(|k| measure::change(&DESCRIPTOR, "revTime", 0.25 + 0.25 * k as f32 / 32.0, 24_576 + k * 256))
        .collect();
    let small = run_blocks("reverse", "free", &[("revTime", 0.25)], tone, 40_960, 120.0, false, &sweep, 32);
    let large = run_blocks("reverse", "free", &[("revTime", 0.25)], tone, 40_960, 120.0, false, &sweep, 100);
    assert!(small == large, "the sweep differs between blocks of 32 and of 100 frames");
}

/// A synced delay glides when the host's tempo changes: a tempo sweep of 0.05 bpm a block (the echo moves about ten
/// samples a block) makes no sample step bigger than the steady tempo's own
#[test]
fn a_synced_delay_glides_with_the_tempo() {
    let params: &[(&str, f64)] = &[("tapDry", -70.0)];
    // (an eighth at 120 bpm is 12 000 samples: the echo is in the window from there on)
    let steady = run_tempo("tap", "eighth", params, tone, 24_576, |_| 120.0);
    let swept = run_tempo("tap", "eighth", params, tone, 24_576, |k| 120.0 - 0.05 * k as f64);
    let window = 14_000..24_000;
    assert!(swept[0] != steady[0], "the tempo did not reach the delay");
    let (a, b) = (max_step(&steady[0][window.clone()]), max_step(&swept[0][window]));
    assert!(b <= 1.5 * a + 1e-3, "a step of {b} against the steady tempo's own {a}");
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_ECHO_REFS_OUT") else { return };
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
