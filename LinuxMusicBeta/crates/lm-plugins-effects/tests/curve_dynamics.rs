//! TAP Dynamics: the contract, and the A/B against TAP's own code (`tools/ladspa-ab`, the references in
//! `tests/data/curvedynamics/ab/`, their commands in its README). The stereo cases are the original's stereo plugin
//! (`tap_dynamics_st`), the mono cases its mono plugin (`tap_dynamics_m`) on a one-channel signal. The inputs are made
//! here, by the functions below; `LM_CURVEDYN_REFS_OUT=<dir>` writes them and the renderer's command lines, for the
//! references to be made again.
//!
//! The renderer's controls are given explicitly, to both sides, from the defaults of the plugin's hints (Attack 128,
//! Release 502, the rest 0; the function 0, the stereo mode 0) with each case's changes on top.
//!
//! The A/B inputs are made by this file's own functions and written to the renderer as they are, so both see the same
//! bits (a sine computed in another precision would differ by its rounding alone).

lm_plugin::contract_tests!(lm_plugins_effects::curve_dynamics::DESCRIPTOR, "curvedynamics");

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::curve_dynamics::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.12 s: the references stay small (the stereo cases are 46 KB each, the whole folder under 250 KB)
const FRAMES: usize = 5760;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence (the attack shows, and the release)
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 2400 { 0.25 * noise(frame, ch) } else { 0.0 }
}

/// A sine on each side, a different pitch on each, at -16.5 dBFS RMS
fn sine(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let hz = if ch == 0 { 1000.0 } else { 1500.0 };
    0.15 * (std::f32::consts::TAU * hz * t + ch as f32).sin()
}

/// Continuous noise far under the detectors' ceiling (about -38 dBFS RMS): the hard gate's region
fn quiet(frame: u64, ch: usize) -> f32 {
    0.02 * noise(frame, ch)
}

/// A sine at half scale on each side (-9 dB RMS): past the original's overflow, for the loud-material test
fn loud(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    0.5 * (std::f32::consts::TAU * 1000.0 * t + ch as f32).sin()
}

/// The burst on the left, the sine on the right (the two sides differ: the stereo link shows)
fn mixed(frame: u64, ch: usize) -> f32 {
    if ch == 0 { burst(frame, ch) } else { sine(frame, ch) }
}

/// The renderer's label of the original plugin, and its channels
#[derive(Clone, Copy)]
enum Original {
    Stereo,
    Mono,
}

/// One A/B case: the original it is compared with, its input, the settings that change from the defaults (the
/// state's keys: numbers, and the fields by key)
struct Case {
    name: &'static str,
    original: Original,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
}

/// Every parameter, at the plugin's defaults (the state's keys)
const DEFAULTS: &[(&str, f64)] = &[("attack", 128.0), ("release", 502.0), ("offsetGain", 0.0), ("makeupGain", 0.0)];

/// The fields at their defaults (the first choice of each)
const FIELD_DEFAULTS: &[(&str, &str)] = &[("function", "compress2to1At6"), ("stereoMode", "independent")];

const CASES: &[Case] = &[
    Case { name: "defaults", original: Original::Stereo, input: burst, params: &[], fields: &[] },
    Case {
        name: "expander_sine",
        original: Original::Stereo,
        input: sine,
        params: &[("attack", 20.0), ("release", 200.0)],
        fields: &[("function", "expander")],
    },
    Case {
        name: "expander_average_mixed",
        original: Original::Stereo,
        input: mixed,
        params: &[("attack", 5.0), ("release", 80.0), ("offsetGain", -2.0)],
        fields: &[("function", "expander"), ("stereoMode", "average")],
    },
    Case {
        name: "softknee_maximum_mixed",
        original: Original::Stereo,
        input: mixed,
        params: &[("attack", 5.0), ("release", 80.0), ("makeupGain", 6.0)],
        fields: &[("function", "softKneeGate24"), ("stereoMode", "maximum")],
    },
    Case {
        name: "gate35_quiet_fast",
        original: Original::Stereo,
        input: quiet,
        params: &[("attack", 4.0), ("release", 10.0)],
        fields: &[("function", "gateHard35")],
    },
    Case { name: "mono_defaults", original: Original::Mono, input: burst, params: &[], fields: &[] },
    Case {
        name: "mono_compress_gate_sine",
        original: Original::Mono,
        input: sine,
        params: &[("attack", 20.0), ("release", 300.0), ("makeupGain", 4.0)],
        fields: &[("function", "compressGate")],
    },
];

/// The original's label, as the renderer takes it
fn label(original: Original) -> &'static str {
    match original {
        Original::Stereo => "tap_dynamics_st",
        Original::Mono => "tap_dynamics_m",
    }
}

fn channels(original: Original) -> usize {
    match original {
        Original::Stereo => 2,
        Original::Mono => 1,
    }
}

/// The complete settings of a case: the defaults with the case's own on top
fn settings(case: &Case) -> (Vec<(&'static str, f64)>, Vec<(&'static str, &'static str)>) {
    let mut params: Vec<(&'static str, f64)> = DEFAULTS.to_vec();
    for &(k, v) in case.params {
        params.retain(|(name, _)| *name != k);
        params.push((k, v));
    }
    let mut fields: Vec<(&'static str, &'static str)> = FIELD_DEFAULTS.to_vec();
    for &(k, v) in case.fields {
        fields.retain(|(name, _)| *name != k);
        fields.push((k, v));
    }
    (params, fields)
}

/// The renderer's name of each parameter (the port's name as the plugin declares it)
fn ladspa_name(key: &str) -> &'static str {
    match key {
        "attack" => "Attack [ms]",
        "release" => "Release [ms]",
        "offsetGain" => "Offset Gain [dB]",
        "makeupGain" => "Makeup Gain [dB]",
        other => panic!("no port for {other}"),
    }
}

/// The renderer's index of each choice (the order of the plugin's own lists)
fn ladspa_index(key: &str, choice: &str) -> usize {
    const FUNCTIONS: [&str; 15] = [
        "compress2to1At6",
        "compress2to1At9",
        "compress2to1At12",
        "compress2to1At18",
        "compress2p5to1At12",
        "compress3to1At12",
        "compress3to1At15",
        "compressGate",
        "expander",
        "limit6",
        "limit12",
        "gateHard35",
        "softLimit",
        "softKneeGate24",
        "softGate36",
    ];
    const LINKS: [&str; 3] = ["independent", "average", "maximum"];
    let list: &[&str] = match key {
        "function" => &FUNCTIONS,
        "stereoMode" => &LINKS,
        other => panic!("no choice {other}"),
    };
    list.iter().position(|x| *x == choice).unwrap_or_else(|| panic!("no choice {choice:?}"))
}

/// The renderer's settings of a case: every control, with the choices as the renderer's indices (the stereo mode is
/// the stereo plugin's only: the mono plugin has no such port)
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    let (params, fields) = settings(case);
    let mut out = Vec::new();
    for (key, value) in params {
        out.push((ladspa_name(key).to_string(), format!("{value}")));
    }
    for (key, choice) in fields {
        if key == "stereoMode" && matches!(case.original, Original::Mono) {
            continue;
        }
        let port = if key == "function" { "Function" } else { "Stereo Mode" };
        out.push((port.to_string(), ladspa_index(key, choice).to_string()));
    }
    out
}

/// The case's input as the renderer reads it: interleaved little-endian f32, one channel per side
fn input_bytes(case: &Case) -> Vec<u8> {
    let n = channels(case.original);
    let mut out = Vec::with_capacity(FRAMES * n * 4);
    for frame in 0..FRAMES as u64 {
        for ch in 0..n {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
    }
    out
}

thread_local! {
    static INPUT: Cell<fn(u64, usize) -> f32> = const { Cell::new(burst) };
}

fn case_input_of(frame: u64, ch: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The port's output over the case's input, one vector per channel (the settings of the case, every key given)
fn port(case: &Case) -> Vec<Vec<f32>> {
    port_for(case, FRAMES)
}

/// [`port`] over `frames` frames
fn port_for(case: &Case, frames: usize) -> Vec<Vec<f32>> {
    port_timed(case, frames, &[])
}

/// [`port_for`] with controls moved while it plays (the events, in the order of their frames)
fn port_timed(case: &Case, frames: usize, events: &[Timed]) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let (params, fields) = settings(case);
    let mut p = Value::empty_object();
    for (key, value) in &params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, value) in &fields {
        state = state.with(*key, Value::text(*value));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let n = channels(case.original);
    let cx = BuildContext { spec, resources: &resources, channels: n as u16, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(case.input));
    let mut bench = Bench::effect(processor, spec, n, 0, case_input_of);
    bench.render(frames, 256, events, false)
}

/// A loud sine (half scale, -9 dB RMS) through the limiter at -12 dB: the detector's level is 20 log10(2 rms) = -3.0 dB,
/// the curve holds -12 dB there, so the gain is -9.0 dB; the port settles on it (the attack is 128 ms: the tail after
/// 0.75 s is measured)
#[test]
fn a_loud_sine_is_held_at_the_curve() {
    let case =
        Case { name: "loud", original: Original::Stereo, input: loud, params: &[], fields: &[("function", "limit12")] };
    let out = port_for(&case, 48_000);
    let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
    let level = 20.0 * (2.0 * 0.5 / std::f32::consts::SQRT_2).log10();
    let want = -12.0 - level;
    for (side, v) in out.iter().enumerate() {
        let gain = 20.0 * (rms(&v[36_000..]) / (0.5 / std::f32::consts::SQRT_2)).log10();
        assert!((gain - want).abs() < 0.3, "side {side}: {gain} dB, the curve asks {want} dB");
    }
}

/// The references, read as the renderer wrote them: interleaved f32, split into the channels
fn reference(name: &str, n: usize) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/curvedynamics/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(); n];
    for frame in floats.chunks_exact(n) {
        for (side, x) in sides.iter_mut().zip(frame) {
            side.push(*x);
        }
    }
    sides
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the reference's peak
#[test]
fn it_matches_tap_on_every_case() {
    for case in CASES {
        let n = channels(case.original);
        let ours = port(case);
        let theirs = reference(case.name, n);
        assert_eq!(ours.len(), n, "{}", case.name);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let mut worst = 0.0f32;
        for (a, b) in ours.iter().zip(&theirs) {
            assert_eq!(a.len(), b.len(), "{}", case.name);
            for (x, y) in a.iter().zip(b) {
                worst = worst.max((x - y).abs());
            }
        }
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_CURVEDYN_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line = format!(
            "render <build>/{}.so {} 48000 {}/{}.in.f32 {}.f32",
            label(case.original),
            label(case.original),
            dir.display(),
            case.name,
            case.name
        );
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// A control moved while a tone plays glides over its piece, as the other ports' do: a makeup change of 6 dB at 0.5 s
/// would step the output by its whole size in one sample. The largest step around the change stays within the steps
/// of the tone itself, before and after (the output's own: the gain changes its level), for each control that the
/// port glides (the times, the offset, the makeup gain)
#[test]
fn a_moved_control_glides_without_a_step() {
    let case = Case { name: "moved", original: Original::Stereo, input: sine, params: &[], fields: &[] };
    let at = 24_000usize;
    let step = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    // (the parameter's index in the descriptor, its new value)
    for (index, value) in [(3u32, 6.0f32), (2, 6.0), (0, 20.0), (1, 40.0)] {
        let ev = [Timed::new(at as u64, EventKind::Param { index, value })];
        let out = port_timed(&case, 36_000, &ev);
        for (side, v) in out.iter().enumerate() {
            let own = step(&v[at - 1200..at - 200]).max(step(&v[at + 1000..at + 2000]));
            let jump = step(&v[at - 200..at + 1000]);
            assert!(
                jump < 1.2 * own,
                "control {index} to {value}, side {side}: a step of {jump}, the tone's own is {own}"
            );
        }
    }
}

/// A faint noise (about -46 dBFS RMS): under the hard gate's threshold, for the gates to act on
fn faint(frame: u64, ch: usize) -> f32 {
    0.004 * noise(frame, ch)
}

/// Every mode is heard at its defaults: on a loud tone, or on quiet or faint noise (the gates act under their
/// thresholds, the limiters and compressors over theirs), its level moves by a decibel or more once it has settled
#[test]
fn every_mode_is_audible_at_its_defaults() {
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    let inputs: [fn(u64, usize) -> f32; 3] = [loud, quiet, faint];
    for key in lm_plugins_effects::curve_dynamics::FUNCTION_KEYS {
        let mut best = 0.0f32;
        for input in inputs {
            let fields: &'static [(&'static str, &'static str)] = Box::leak(Box::new([("function", key)]));
            let case = Case { name: key, original: Original::Stereo, input, params: &[], fields };
            let out = port_for(&case, 36_000);
            for (ch, v) in out.iter().enumerate() {
                let dry: Vec<f32> = (24_000..36_000u64).map(|f| input(f, ch)).collect();
                let gain = 20.0 * (rms(&v[24_000..]) / rms(&dry)).log10();
                best = best.max(gain.abs());
            }
        }
        println!("{key}: largest level change at the defaults {best:.1} dB");
        assert!(best >= 1.0, "{key}: the defaults change the level by {best} dB at most");
    }
}
