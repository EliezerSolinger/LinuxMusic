//! Dynamics Strip: the contract, the A/B against the originals (the compiled LADSPA plugins, through `tools/ladspa-ab`,
//! references in `tests/data/dynstrip/ab/`, their commands in its README), what each mode does at its defaults, and the
//! sidechain and the ducking switch.
//!
//! The inputs are made here, by the functions below. The mono cases feed both sides the same signal (the originals are
//! one-channel plugins; the strip's sides are independent copies, so each side must equal the original). The stereo case
//! is the linked gate against swh's `stereo_gate`, with a different signal on each side. `LM_DYNSTRIP_REFS_OUT=<dir>`
//! writes the inputs and the renderer's command lines (`write_references_inputs`), for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::dyn_strip::DESCRIPTOR, "dynstrip");

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::dyn_strip::{DESCRIPTOR, linear_threshold};
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 75 ms: the references stay small (the mono ones are 14 KB, the stereo one 29 KB)
const FRAMES: usize = 3600;

// The signals the bench reads (its inputs are plain function pointers): set before each run
thread_local! {
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(burst);
    static KEY: Cell<Option<fn(u64, usize) -> f32>> = Cell::new(None);
}

/// A quiet noise, 34 dB under full scale: below every threshold of the defaults
fn quiet(frame: u64, _ch: usize) -> f32 {
    0.02 * noise(frame, 0)
}

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A 50 ms noise burst at -6 dBFS, then silence: the attack, the hold and the release all show
fn burst(frame: u64, _ch: usize) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, 0) } else { 0.0 }
}

/// Continuous noise near full scale: over every threshold
fn hot(frame: u64, _ch: usize) -> f32 {
    0.9 * noise(frame, 0)
}

/// The linked gate's stereo input: the burst on the left, a quiet sine on the right
fn stereo_burst_sine(frame: u64, ch: usize) -> f32 {
    if ch == 0 { burst(frame, 0) } else { 0.2 * (std::f32::consts::TAU * 700.0 * frame as f32 / RATE as f32).sin() }
}

/// The key a sidechain case routes: a 300 Hz tone that opens and closes
fn key_tone(frame: u64, _ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let gate = if frame < 1200 || (1800..3000).contains(&frame) { 0.0 } else { 1.0 };
    gate * 0.5 * (std::f32::consts::TAU * 300.0 * t).sin()
}

/// One A/B case: the original (its label in the library), the strip's settings, and its input
struct Case {
    name: &'static str,
    /// the original's library (`cmt`, `gate_1921`, `caps`) and label
    library: &'static str,
    label: &'static str,
    /// channels of the reference (1: both sides carry the same signal)
    channels: usize,
    input: fn(u64, usize) -> f32,
    /// the strip's choices (mode, tracking) and its parameters
    mode: &'static str,
    tracking: &'static str,
    params: &'static [(&'static str, f64)],
}

/// The unit's parameters at the defaults (the state's keys)
const DEFAULTS: &[(&str, f64)] = &[
    ("threshold", -20.0),
    ("ratio", 4.0),
    ("attack", 10.0),
    ("release", 100.0),
    ("hold", 100.0),
    ("range", -90.0),
    ("knee", 3.25),
    ("makeup", 6.0),
    ("lfFc", 33.6),
    ("hfFc", 23_520.0),
    ("keyListen", 0.0),
    ("duck", 0.0),
];

const CASES: &[Case] = &[
    Case {
        name: "gate_defaults",
        library: "gate_1921",
        label: "gate",
        channels: 1,
        input: burst,
        mode: "gate",
        tracking: "peak",
        params: &[],
    },
    Case {
        name: "gate_range_keys",
        library: "gate_1921",
        label: "gate",
        channels: 1,
        input: burst,
        mode: "gate",
        tracking: "peak",
        params: &[
            ("threshold", -35.0),
            ("attack", 1.0),
            ("hold", 20.0),
            ("release", 30.0),
            ("range", -20.0),
            ("lfFc", 200.0),
            ("hfFc", 8000.0),
        ],
    },
    Case {
        name: "gate_stereo_linked",
        library: "gate_1921",
        label: "stereo_gate",
        channels: 2,
        input: stereo_burst_sine,
        mode: "gate",
        tracking: "peak",
        params: &[],
    },
    Case {
        name: "compress_peak_defaults",
        library: "cmt",
        label: "compress_peak",
        channels: 1,
        input: burst,
        mode: "compress",
        tracking: "peak",
        params: &[],
    },
    Case {
        name: "compress_rms_hot",
        library: "cmt",
        label: "compress_rms",
        channels: 1,
        input: hot,
        mode: "compress",
        tracking: "rms",
        params: &[("threshold", -30.0), ("ratio", 8.0), ("attack", 1.0), ("release", 50.0)],
    },
    Case {
        name: "expand_peak_defaults",
        library: "cmt",
        label: "expand_peak",
        channels: 1,
        input: burst,
        mode: "expand",
        tracking: "peak",
        params: &[],
    },
    Case {
        name: "expand_rms_slow",
        library: "cmt",
        label: "expand_rms",
        channels: 1,
        input: burst,
        mode: "expand",
        tracking: "rms",
        params: &[("threshold", -30.0), ("ratio", 2.0), ("attack", 5.0), ("release", 200.0)],
    },
    Case {
        name: "limit_peak_hot",
        library: "cmt_fixed",
        label: "limit_peak",
        channels: 1,
        input: hot,
        mode: "limit",
        tracking: "peak",
        params: &[("threshold", -6.0), ("attack", 1.0), ("release", 100.0)],
    },
    Case {
        name: "limit_rms_burst",
        library: "cmt_fixed",
        label: "limit_rms",
        channels: 1,
        input: burst,
        mode: "limit",
        tracking: "rms",
        params: &[("threshold", -12.0), ("attack", 10.0), ("release", 50.0)],
    },
    Case {
        name: "hard_gate_burst",
        library: "cmt",
        label: "hard_gate",
        channels: 1,
        input: burst,
        mode: "hard_gate",
        tracking: "peak",
        params: &[("threshold", -30.0)],
    },
    Case {
        name: "caps_defaults",
        library: "caps",
        label: "Compress",
        channels: 1,
        input: burst,
        mode: "caps_compress",
        tracking: "peak",
        params: &[],
    },
    Case {
        name: "caps_hot",
        library: "caps",
        label: "Compress",
        channels: 1,
        input: hot,
        mode: "caps_compress",
        tracking: "peak",
        params: &[
            ("threshold", -30.0),
            ("ratio", 10.0),
            ("attack", 1.0),
            ("release", 200.0),
            ("knee", 6.0),
            ("makeup", 0.0),
        ],
    },
];

/// A complete state: the defaults with `over` on top, the choices as text
fn state_of(mode: &str, tracking: &str, over: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (key, default) in DEFAULTS {
        let v = over.iter().rev().find(|(k, _)| k == key).map_or(*default, |(_, v)| *v);
        p = p.with(key, Value::real(v).unwrap());
    }
    Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode)).with("tracking", Value::text(tracking))
}

/// The state's value of a parameter of a case: its own setting, else the default
fn value_of(case: &Case, key: &str) -> f64 {
    case.params
        .iter()
        .rev()
        .find(|(k, _)| *k == key)
        .or_else(|| DEFAULTS.iter().find(|(k, _)| *k == key))
        .map(|(_, v)| *v)
        .unwrap_or_else(|| panic!("no parameter {key}"))
}

/// The renderer's arguments of a case: the original's ports, from the strip's settings (the same conversions as the port:
/// the thresholds are linear for CMT and the hard gate, the ratio of CMT is 1/n, the times are seconds for CMT and caps)
fn renderer_args(case: &Case) -> Vec<String> {
    let f = |v: f32| format!("{v}");
    let thr = |k: &str| linear_threshold(value_of(case, k) as f32);
    let secs = |k: &str| (value_of(case, k) as f32) * 0.001;
    let mut args: Vec<String> = Vec::new();
    let mut put = |name: &str, v: String| args.push(format!("\"{name}={v}\""));
    match case.label {
        "gate" | "stereo_gate" => {
            put("Threshold (dB)", f(value_of(case, "threshold") as f32));
            put("Attack (ms)", f(value_of(case, "attack") as f32));
            put("Hold (ms)", f(value_of(case, "hold") as f32));
            put("Decay (ms)", f(value_of(case, "release") as f32));
            put("Range (dB)", f(value_of(case, "range") as f32));
            put("LF key filter (Hz)", f(value_of(case, "lfFc") as f32));
            put("HF key filter (Hz)", f(value_of(case, "hfFc") as f32));
            put("Output select (-1 = key listen, 0 = gate, 1 = bypass)", "0".to_string());
        }
        "compress_peak" | "compress_rms" | "expand_peak" | "expand_rms" | "limit_peak" | "limit_rms" | "hard_gate" => {
            put("Threshold", f(thr("threshold")));
            if case.label.starts_with("compress") || case.label.starts_with("expand") {
                let ratio = value_of(case, "ratio") as f32;
                let name = if case.label.starts_with("compress") { "Compression Ratio" } else { "Expansion Ratio" };
                put(name, f(1.0 / ratio));
            }
            if case.label != "hard_gate" {
                put("Output Envelope Attack (s)", f(secs("attack")));
                put("Output Envelope Decay (s)", f(secs("release")));
            }
        }
        "Compress" => {
            put("gain (dB)", f(value_of(case, "makeup") as f32));
            put("ratio (1:n)", f(value_of(case, "ratio") as f32));
            put("attack (s)", f(secs("attack")));
            put("release (s)", f(secs("release")));
            put("threshold (dB)", f(value_of(case, "threshold") as f32));
            put("knee radius (dB)", f(value_of(case, "knee") as f32));
        }
        other => panic!("no renderer ports for {other}"),
    }
    args
}

/// The port's output over a case's input: its strip settings with every key given, the choices as text
fn port(case: &Case) -> Vec<Vec<f32>> {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let over: Vec<(&str, f64)> = DEFAULTS.iter().map(|(k, _)| (*k, value_of(case, k))).collect();
    let state = state_of(case.mode, case.tracking, &over);
    INPUT.with(|i| i.set(case.input));
    KEY.with(|k| k.set(None));
    run_port(&registry, &state, 2, None)
}

/// Runs a state over the signals of the thread-locals for FRAMES frames on `channels` channels
fn run_port(registry: &Registry, state: &Value, channels: usize, _unused: Option<()>) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let complete = registry.complete(d.id, state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: channels as u16, offline: false };
    let processor = registry.build(d.id, state, &cx).unwrap();
    let routed = KEY.with(|k| k.get()).is_some();
    let mut bench = Bench::effect_keyed(
        processor,
        spec,
        channels,
        0,
        |f, c, _| INPUT.with(|i| i.get())(f, c),
        routed.then_some((|f, c, _| KEY.with(|k| k.get()).unwrap()(f, c)) as lm_plugin::testing::InputFn),
    );
    bench.render(FRAMES, 256, &[], false)
}

/// The reference of a case, as the renderer wrote it: interleaved little-endian f32
fn reference(name: &str, channels: usize) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/dynstrip/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(); channels];
    for frame in floats.chunks_exact(channels) {
        for (side, x) in sides.iter_mut().zip(frame) {
            side.push(*x);
        }
    }
    sides
}

/// The A/B of every case: the largest difference of the port and the original, under 90 dB below the reference's peak
/// (both sides of a mono case: the port's two sides carry the same signal)
#[test]
fn it_matches_the_originals_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case.name, case.channels);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        for (side, reference_side) in theirs.iter().enumerate() {
            let mut worst = 0.0f32;
            for (x, y) in ours[side].iter().zip(reference_side) {
                worst = worst.max((x - y).abs());
            }
            let residue = 20.0 * (worst / peak).max(1e-12).log10();
            println!("{} side {side}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
            assert!(residue < -90.0, "{} side {side}: residue {residue} dB", case.name);
        }
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var). The
/// inputs are interleaved f32, one channel for the mono cases (the same signal on both sides), two for the stereo gate
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_DYNSTRIP_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        let mut bytes = Vec::new();
        for frame in 0..FRAMES as u64 {
            for ch in 0..case.channels {
                bytes.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
            }
        }
        fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
        let lib = match case.library {
            "cmt_fixed" => "<cmt-fixed>/cmt.so".to_string(),
            "cmt" => "<build>/cmt.so".to_string(),
            "gate_1921" => "<build>/gate_1921.so".to_string(),
            other => format!("<build>/{other}.so"),
        };
        let mut line = format!(
            "RENDER {lib} {label} 48000 {dir}/{name}.in.f32 {name}.f32",
            label = case.label,
            dir = dir.display(),
            name = case.name
        );
        for arg in renderer_args(case) {
            line.push(' ');
            line.push_str(&arg);
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The unit at its defaults is audible in every mode: a hot or a burst signal is changed by more than 1 dB, a quiet
/// one (for the expander and the gate) too
#[test]
fn every_mode_is_audible_at_its_defaults() {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    for (mode, input) in [
        ("compress", hot as fn(u64, usize) -> f32),
        ("expand", quiet),
        ("limit", hot),
        ("hard_gate", quiet),
        ("gate", quiet),
        ("caps_compress", hot),
    ] {
        INPUT.with(|i| i.set(input));
        KEY.with(|k| k.set(None));
        let state = state_of(mode, "peak", &[]);
        let out = run_port(&registry, &state, 2, None);
        let x: Vec<f32> = (0..FRAMES as u64).map(|f| input(f, 0)).collect();
        let change = 20.0 * (rms(&out[0]) / rms(&x)).log10();
        assert!(change.abs() > 1.0, "{mode} at its defaults changes its input by {change:.2} dB");
    }
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// The ducking switch with nothing routed to the key: the signal passes bit for bit, whatever the mode
#[test]
fn ducking_with_nothing_routed_passes_the_signal() {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    for mode in ["compress", "gate", "hard_gate", "caps_compress"] {
        INPUT.with(|i| i.set(hot));
        KEY.with(|k| k.set(None));
        let state = state_of(mode, "peak", &[("duck", 1.0)]);
        let out = run_port(&registry, &state, 2, None);
        for (frame, got) in out[0].iter().enumerate() {
            assert_eq!(*got, hot(frame as u64, 0), "{mode}: frame {frame} changed");
        }
    }
}

/// With a key routed, the key is what the detector hears: a compressor fed a quiet signal and a loud key turns the
/// signal down, and the same signal with nothing routed (its own level under the threshold) is not turned down
#[test]
fn the_key_drives_the_detector() {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let state = state_of("compress", "peak", &[("ratio", 8.0)]);
    let sine_quiet = |f: u64, _c: usize| 0.02 * (std::f32::consts::TAU * 1000.0 * f as f32 / RATE as f32).sin();
    INPUT.with(|i| i.set(sine_quiet));
    KEY.with(|k| k.set(Some(key_tone)));
    let keyed = run_port(&registry, &state, 2, None);
    KEY.with(|k| k.set(None));
    let unkeyed = run_port(&registry, &state, 2, None);
    let (loud, plain) = (rms(&keyed[0][1500..1800]), rms(&unkeyed[0][1500..1800]));
    assert!(loud < plain * 0.8, "the key's loud part should turn the signal down: keyed {loud}, unkeyed {plain}");
}

/// A 100 Hz tone of 0.1 (-20 dBFS), for the glide test
fn tone(frame: u64, _ch: usize) -> f32 {
    0.1 * (std::f32::consts::TAU * 100.0 * frame as f32 / RATE as f32).sin()
}

/// The largest sample-to-sample step of side 0, from `from` on
fn largest_step(x: &[f32], from: usize) -> f32 {
    x[from..].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
}

/// Renders a state on the thread-local input for `frames`, with the events
fn run_with_events(registry: &Registry, state: &Value, frames: usize, events: &[Timed]) -> Vec<Vec<f32>> {
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let complete = registry.complete(DESCRIPTOR.id, state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(DESCRIPTOR.id, state, &cx).unwrap();
    let mut bench = Bench::effect_keyed(processor, spec, 2, 0, |f, c, _| INPUT.with(|i| i.get())(f, c), None);
    bench.render(frames, 256, events, false)
}

/// Every continuous control glides: moved during a tone, the output steps no more than the still run's own steps,
/// scaled to the gain the move ends at (a control that jumps at a block's edge makes a step far larger)
#[test]
fn a_swept_control_does_not_step_the_output() {
    const LONG: usize = 9_600;
    // the change at a crest of the tone (its zero crossings would hide a jump)
    const AT: usize = 4_920;
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let index = |key: &str| DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap() as u32;
    // (mode, control, from, to): the controls the modes take per sample
    let cases: [(&str, &str, f64, f64); 3] = [
        ("caps_compress", "makeup", 6.0, 7.0),
        ("compress", "threshold", -20.0, -21.0),
        ("expand", "threshold", -20.0, -19.0),
    ];
    for (mode, control, from, to) in cases {
        INPUT.with(|i| i.set(tone));
        KEY.with(|k| k.set(None));
        let state = state_of(mode, "peak", &[(control, from)]);
        let steady = run_with_events(&registry, &state, LONG, &[]);
        let event = Timed::new(AT as u64, EventKind::Param { index: index(control), value: to as f32 });
        let swept = run_with_events(&registry, &state, LONG, &[event]);
        let tail = LONG - 512;
        let scale = (rms(&swept[0][tail..]) / rms(&steady[0][tail..])).max(1.0);
        let bound = 1.5 * largest_step(&steady[0], 512) * scale;
        let got = largest_step(&swept[0], 512);
        println!("{mode} {control} {from} -> {to}: largest step {got:.5} against {bound:.5} (scale {scale:.3})");
        assert!(got <= bound, "{mode}: {control} {from} -> {to} steps the output by {got} (the bound {bound})");
    }
}
