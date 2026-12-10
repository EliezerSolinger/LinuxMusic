//! Calf Sidechain Compressor: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/sidechaincompressor/`, their commands in its README). The inputs are made here, by the functions
//! below; `LM_CALF_REFS_OUT=<dir>` writes them and the renderer's command lines, for the references to be made again.
//!
//! The renderer restores the values it is given after connecting the ports (Calf writes its own defaults into them),
//! and the LADSPA hints differ from `metadata.cpp` for several ports: so every control is given explicitly, to both
//! sides, from `DEFAULTS` (the metadata.cpp defaults) with each case's changes on top. The cases with a key (S/C
//! Route on) route a second stereo signal to the effect's sidechain input; the renderer's `--keyed` mode puts it into
//! the module's own key inputs (the LADSPA build does not expose them), the input file having four channels.

lm_plugin::contract_tests!(lm_plugins_effects::calf::sidechain_compressor::DESCRIPTOR, "calf-sidechaincompressor");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::sidechain_compressor::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.05 s: the references stay small (two channels, 4 bytes a sample)
const FRAMES: usize = 2400;

type Signal = fn(u64, usize) -> f32;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 25 ms at the start, then silence (the attack shows, and the release)
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 1200 { 0.6 * noise(frame, ch) } else { 0.0 }
}

/// A steady sine on each side, a different pitch on each (a program under the threshold of a loud key)
fn sine(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let hz = if ch == 0 { 1000.0 } else { 3000.0 };
    0.4 * (std::f32::consts::TAU * hz * t + ch as f32).sin()
}

/// Continuous noise near full scale (a hot signal, over every threshold)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch + 5)
}

/// A loud low tone with a hiss on top: the filters of the modes have something to choose between
fn rumble(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    0.5 * (std::f32::consts::TAU * 80.0 * t).sin() + 0.2 * noise(frame, ch + 9)
}

/// A key: a burst of a tone in the middle, silence around
fn key_burst(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    if (600..1800).contains(&frame) {
        0.8 * (std::f32::consts::TAU * (2000.0 + 500.0 * ch as f32) * t).sin()
    } else {
        0.0
    }
}

/// A different key: continuous noise, quieter on the right
fn key_noise(frame: u64, ch: usize) -> f32 {
    (if ch == 0 { 0.7 } else { 0.35 }) * noise(frame, ch + 21)
}

/// One A/B case: its input, the key routed to the sidechain input (if any), the settings that change from the defaults
/// (the state's keys, the choices by key)
struct Case {
    name: &'static str,
    input: Signal,
    key: Option<Signal>,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
}

/// Every parameter, at the metadata.cpp defaults (the state's keys)
const DEFAULTS: &[(&str, f64)] = &[
    ("level_in", 1.0),
    ("threshold", 0.125),
    ("ratio", 2.0),
    ("attack", 20.0),
    ("release", 250.0),
    ("makeup", 1.0),
    ("knee", 2.828_427_125),
    ("f1_freq", 250.0),
    ("f2_freq", 4500.0),
    ("f1_level", 1.0),
    ("f2_level", 1.0),
    ("sc_listen", 0.0),
    ("sc_route", 0.0),
    ("sc_level", 1.0),
    ("mix", 1.0),
];

/// The choices at their defaults (the state's keys, the choices by key)
const FIELD_DEFAULTS: &[(&str, &str)] =
    &[("detection", "rms"), ("stereo_link", "maximum"), ("sc_mode", "wideband_f1_off_f2_off")];

/// Calf's S/C Mode list, by the keys of the port
const MODES: [&str; 10] = [
    "wideband_f1_off_f2_off",
    "deesser_wide_f1_bell_f2_hp",
    "deesser_split_f1_off_f2_hp",
    "derumbler_wide_f1_lp_f2_bell",
    "derumbler_split_f1_lp_f2_off",
    "weighted_1_f1_shelf_f2_shelf",
    "weighted_2_f1_shelf_f2_bell",
    "weighted_3_f1_bell_f2_shelf",
    "bandpass_1_f1_bp_f2_off",
    "bandpass_2_f1_hp_f2_lp",
];

/// A compressor that bites on the cases' signals, for each mode
const BITE: &[(&str, f64)] =
    &[("threshold", 0.05), ("ratio", 6.0), ("attack", 2.0), ("release", 40.0), ("f1_level", 4.0), ("f2_level", 3.0)];

const CASES: &[Case] = &[
    Case { name: "defaults", input: burst, key: None, params: &[], fields: &[] },
    Case {
        name: "deesser_wide",
        input: hot,
        key: None,
        params: &[("threshold", 0.05), ("ratio", 6.0), ("attack", 2.0), ("release", 40.0), ("f1_level", 4.0)],
        fields: &[("sc_mode", "deesser_wide_f1_bell_f2_hp"), ("detection", "peak")],
    },
    Case {
        name: "deesser_split",
        input: hot,
        key: None,
        params: &[
            ("threshold", 0.05),
            ("ratio", 6.0),
            ("attack", 2.0),
            ("release", 40.0),
            ("f2_level", 2.0),
            ("f2_freq", 3000.0),
        ],
        fields: &[("sc_mode", "deesser_split_f1_off_f2_hp")],
    },
    Case {
        name: "derumbler_wide",
        input: rumble,
        key: None,
        params: BITE,
        fields: &[("sc_mode", "derumbler_wide_f1_lp_f2_bell"), ("stereo_link", "average")],
    },
    Case {
        name: "derumbler_split",
        input: rumble,
        key: None,
        params: &[
            ("threshold", 0.05),
            ("ratio", 6.0),
            ("attack", 2.0),
            ("release", 40.0),
            ("f1_level", 2.0),
            ("f1_freq", 300.0),
        ],
        fields: &[("sc_mode", "derumbler_split_f1_lp_f2_off")],
    },
    Case {
        name: "weighted_1",
        input: rumble,
        key: None,
        params: BITE,
        fields: &[("sc_mode", "weighted_1_f1_shelf_f2_shelf")],
    },
    Case {
        name: "weighted_2",
        input: hot,
        key: None,
        params: &[
            ("threshold", 0.05),
            ("ratio", 6.0),
            ("f1_level", 0.25),
            ("f2_level", 4.0),
            ("f2_freq", 1500.0),
            ("sc_listen", 1.0),
        ],
        fields: &[("sc_mode", "weighted_2_f1_shelf_f2_bell")],
    },
    Case {
        name: "weighted_3",
        input: burst,
        key: None,
        params: BITE,
        fields: &[("sc_mode", "weighted_3_f1_bell_f2_shelf")],
    },
    Case {
        name: "bandpass_1",
        input: hot,
        key: None,
        params: &[("threshold", 0.1), ("ratio", 4.0), ("f1_freq", 1200.0), ("f1_level", 2.0), ("mix", 0.6)],
        fields: &[("sc_mode", "bandpass_1_f1_bp_f2_off")],
    },
    Case {
        name: "bandpass_2",
        input: rumble,
        key: None,
        params: &[
            ("threshold", 0.1),
            ("ratio", 3.0),
            ("f1_freq", 60.0),
            ("f2_freq", 400.0),
            ("level_in", 2.0),
            ("makeup", 2.0),
        ],
        fields: &[("sc_mode", "bandpass_2_f1_hp_f2_lp")],
    },
    // the key: the signal is under the threshold by itself, the key is not
    Case {
        name: "key_wideband",
        input: sine,
        key: Some(key_burst),
        params: &[
            ("sc_route", 1.0),
            ("threshold", 0.1),
            ("ratio", 8.0),
            ("attack", 1.0),
            ("release", 30.0),
            ("sc_level", 2.0),
        ],
        fields: &[("detection", "peak")],
    },
    Case {
        name: "key_deesser_split",
        input: hot,
        key: Some(key_noise),
        params: &[
            ("sc_route", 1.0),
            ("threshold", 0.1),
            ("ratio", 5.0),
            ("attack", 2.0),
            ("release", 50.0),
            ("f2_level", 2.0),
        ],
        fields: &[("sc_mode", "deesser_split_f1_off_f2_hp")],
    },
    Case {
        name: "key_weighted_listen",
        input: sine,
        key: Some(key_burst),
        params: &[("sc_route", 1.0), ("sc_listen", 1.0), ("f1_level", 0.5), ("f2_level", 2.0), ("level_in", 2.0)],
        fields: &[("sc_mode", "weighted_2_f1_shelf_f2_bell")],
    },
    Case {
        name: "key_bandpass_mix",
        input: rumble,
        key: Some(key_noise),
        params: &[
            ("sc_route", 1.0),
            ("threshold", 0.08),
            ("ratio", 10.0),
            ("mix", 0.5),
            ("sc_level", 0.5),
            ("f1_freq", 800.0),
        ],
        fields: &[("sc_mode", "bandpass_1_f1_bp_f2_off")],
    },
];

/// The renderer's name of each parameter (the LADSPA port's name as the plugin declares it)
fn ladspa_name(key: &str) -> &'static str {
    match key {
        "level_in" => "Input",
        "threshold" => "Threshold",
        "ratio" => "Ratio",
        "attack" => "Attack",
        "release" => "Release",
        "makeup" => "Makeup Gain",
        "knee" => "Knee",
        "f1_freq" => "F1 Freq",
        "f2_freq" => "F2 Freq",
        "f1_level" => "F1 Level",
        "f2_level" => "F2 Level",
        "sc_listen" => "S/C-Listen",
        "sc_route" => "S/C Route",
        "sc_level" => "S/C Level",
        "mix" => "Mix",
        other => panic!("no port for {other}"),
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

/// The renderer's settings of a case: every control, with the choices as the renderer's indices (the Bypass is not
/// ported: it is given at rest)
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    let (params, fields) = settings(case);
    let mut out = vec![("Bypass".to_string(), "0".to_string())];
    for (key, value) in params {
        out.push((ladspa_name(key).to_string(), format!("{value}")));
    }
    for (key, choice) in fields {
        let (name, index) = match key {
            "detection" => ("Detection", usize::from(choice == "peak")),
            "stereo_link" => ("Stereo Link", usize::from(choice == "maximum")),
            "sc_mode" => ("S/C Mode", MODES.iter().position(|m| *m == choice).expect("a mode")),
            other => panic!("no choice {other:?}"),
        };
        out.push((name.to_string(), index.to_string()));
    }
    out
}

/// The case's input as the renderer reads it: interleaved little-endian f32, L R (then keyL keyR for a keyed case)
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 16);
    for frame in 0..FRAMES as u64 {
        for ch in 0..2 {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
        if let Some(key) = case.key {
            for ch in 0..2 {
                out.extend_from_slice(&key(frame, ch).to_le_bytes());
            }
        }
    }
    out
}

thread_local! {
    static INPUT: std::cell::Cell<Signal> = std::cell::Cell::new(burst);
    static KEY: std::cell::Cell<Signal> = std::cell::Cell::new(burst);
}

fn input_of(frame: u64, ch: usize, _: u32) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

fn key_of(frame: u64, ch: usize, _: u32) -> f32 {
    KEY.with(|i| i.get())(frame, ch)
}

/// The port's output over the case's input (the settings of the case, every key given); the key routed or not
fn port_with(case: &Case, key: Option<Signal>) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let (params, fields) = settings(case);
    let mut p = Value::empty_object();
    for (k, value) in &params {
        p = p.with(k, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (k, value) in &fields {
        state = state.with(*k, Value::text(*value));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(case.input));
    if let Some(k) = key {
        KEY.with(|c| c.set(k));
    }
    let mut bench = Bench::effect_keyed(processor, spec, 2, 0, input_of, key.map(|_| key_of as _));
    bench.render(FRAMES, 256, &[], false)
}

fn port(case: &Case) -> Vec<Vec<f32>> {
    port_with(case, case.key)
}

/// The references, read as the renderer wrote them: interleaved f32
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/sidechaincompressor").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(), Vec::new()];
    for frame in floats.chunks_exact(2) {
        sides[0].push(frame[0]);
        sides[1].push(frame[1]);
    }
    sides
}

fn worst_difference(a: &[Vec<f32>], b: &[Vec<f32>]) -> f32 {
    let mut worst = 0.0f32;
    for (a, b) in a.iter().zip(b) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            worst = worst.max((x - y).abs());
        }
    }
    worst
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the signal's peak
#[test]
fn it_matches_calf_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case.name);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let worst = worst_difference(&ours, &theirs);
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

/// The key is what the detector hears when S/C Route is on and a key is routed; with nothing routed the unit hears its
/// own signal (as with Route off); with Route off a routed key is ignored
#[test]
fn the_routed_key_is_the_detector_only_with_route_on() {
    let case = CASES.iter().find(|c| c.name == "key_wideband").unwrap();
    let keyed = port(case);
    let unrouted = port_with(case, None);
    let apart = worst_difference(&keyed, &unrouted);
    assert!(apart > 0.05, "the key changes what the unit does: {apart}");
    // route off: the key is ignored, whatever is routed
    let mut off = Case { name: case.name, input: case.input, key: case.key, params: &[], fields: case.fields };
    let params: Vec<(&str, f64)> =
        case.params.iter().map(|&(k, v)| (k, if k == "sc_route" { 0.0 } else { v })).collect();
    off.params = Box::leak(params.into_boxed_slice());
    assert_eq!(port(&off), port_with(&off, None), "route off: a routed key is ignored");
    // route on and nothing routed: the same as route off (the unit's own signal is the detector)
    assert_eq!(port_with(case, None), port_with(&off, None), "nothing routed: the own signal");
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_CALF_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let keyed = if case.key.is_some() { " --keyed" } else { "" };
        let mut line =
            format!("render <veal.so> SidechainCompressor 48000 {name}.in.f32 {name}.f32{keyed}", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
