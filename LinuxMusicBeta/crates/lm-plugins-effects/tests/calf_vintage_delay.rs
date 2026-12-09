//! Calf Vintage Delay: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/vintagedelay/`, their commands in its README). The inputs are made here, by the functions below;
//! `LM_CALF_REFS_OUT=<dir>` writes them (and the renderer's command lines) for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::calf::vintage_delay::DESCRIPTOR, "calf-vintagedelay");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::vintage_delay::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (two channels, 4 bytes a sample, the sum of the cases under 300 KB)
const FRAMES: usize = 4800;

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

/// A sine on each side, a different pitch on each
fn sine(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let hz = if ch == 0 { 1000.0 } else { 1500.0 };
    0.5 * (std::f32::consts::TAU * hz * t + ch as f32).sin()
}

/// Continuous noise near full scale (a hot signal into the feedback)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// The burst on the left, the sine on the right
fn mixed(frame: u64, ch: usize) -> f32 {
    if ch == 0 { burst(frame, ch) } else { sine(frame, ch) }
}

/// One A/B case: its input, the port's settings (the state's keys, the choices by key), the host tempo, and the
/// renderer's settings (the LADSPA port names, the choices by index), each given explicitly
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
    tempo: f64,
    ladspa: &'static [(&'static str, &'static str)],
}

/// Every port set explicitly, at Calf's metadata defaults, then the case's changes
const DEFAULTS: &[(&str, &str)] = &[
    ("Active", "1"),
    ("Input Gain", "1"),
    ("Output Gain", "1"),
    ("Subdivide", "4"),
    ("Time L", "3"),
    ("Time R", "5"),
    ("Feedback", "0.5"),
    ("Wet", "0.25"),
    ("Mix mode", "1"),
    ("Medium", "1"),
    ("Dry", "1"),
    ("Stereo Width", "1"),
    ("Fragmentation", "0"),
    ("Pattern Beats", "4"),
    ("Pattern Fragmentation", "4"),
    ("Timing", "0"),
    ("BPM", "120"),
    ("ms", "500"),
    ("Frequency", "2"),
    ("Host BPM", "120"),
];

/// The renderer's settings of a case: the defaults with the case's own on top (the last of a name wins)
fn ladspa_settings(case: &Case) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&str, &str)> = DEFAULTS.to_vec();
    for (k, v) in case.ladspa {
        out.retain(|(name, _)| name != k);
        out.push((k, v));
    }
    out
}

const CASES: &[Case] = &[
    Case { name: "defaults", input: burst, params: &[], fields: &[], tempo: 120.0, ladspa: &[] },
    Case {
        name: "pingpong_fast",
        input: burst,
        params: &[
            ("subdiv", 8.0),
            ("time_l", 2.0),
            ("time_r", 3.0),
            ("feedback", 0.6),
            ("amount", 0.5),
            ("bpm", 240.0),
        ],
        fields: &[("mix_mode", "pingpong"), ("medium", "tape")],
        tempo: 120.0,
        ladspa: &[
            ("Subdivide", "8"),
            ("Time L", "2"),
            ("Time R", "3"),
            ("Feedback", "0.6"),
            ("Wet", "0.5"),
            ("BPM", "240"),
        ],
    },
    Case {
        name: "stereo_oldtape",
        input: sine,
        params: &[
            ("subdiv", 8.0),
            ("bpm", 240.0),
            ("time_l", 1.0),
            ("time_r", 2.0),
            ("feedback", 0.7),
            ("amount", 1.0),
            ("dry", 0.5),
            ("width", 0.3),
            ("level_in", 0.5),
            ("level_out", 2.0),
        ],
        fields: &[("mix_mode", "stereo"), ("medium", "oldtape")],
        tempo: 120.0,
        ladspa: &[
            ("Subdivide", "8"),
            ("BPM", "240"),
            ("Time L", "1"),
            ("Time R", "2"),
            ("Feedback", "0.7"),
            ("Wet", "1"),
            ("Dry", "0.5"),
            ("Stereo Width", "0.3"),
            ("Input Gain", "0.5"),
            ("Output Gain", "2"),
            ("Mix mode", "0"),
            ("Medium", "2"),
        ],
    },
    Case {
        name: "lr_plain_hot",
        input: hot,
        params: &[
            ("subdiv", 8.0),
            ("time_l", 1.0),
            ("time_r", 3.0),
            ("feedback", 0.9),
            ("amount", 0.8),
            ("level_in", 4.0),
            ("level_out", 0.5),
            ("hz", 5.0),
        ],
        fields: &[("timing", "hz"), ("mix_mode", "lr"), ("medium", "plain")],
        tempo: 120.0,
        ladspa: &[
            ("Subdivide", "8"),
            ("Time L", "1"),
            ("Time R", "3"),
            ("Feedback", "0.9"),
            ("Wet", "0.8"),
            ("Input Gain", "4"),
            ("Output Gain", "0.5"),
            ("Timing", "2"),
            ("Frequency", "5"),
            ("Mix mode", "2"),
            ("Medium", "0"),
        ],
    },
    Case {
        name: "rl_ms_wide",
        input: mixed,
        params: &[
            ("subdiv", 8.0),
            ("time_l", 2.0),
            ("time_r", 1.0),
            ("feedback", 0.4),
            ("amount", 0.6),
            ("width", -1.0),
            ("ms", 125.0),
        ],
        fields: &[("timing", "ms"), ("mix_mode", "rl"), ("medium", "tape")],
        tempo: 120.0,
        ladspa: &[
            ("Subdivide", "8"),
            ("Time L", "2"),
            ("Time R", "1"),
            ("Feedback", "0.4"),
            ("Wet", "0.6"),
            ("Stereo Width", "-1"),
            ("ms", "125"),
            ("Timing", "1"),
            ("Mix mode", "3"),
            ("Medium", "1"),
        ],
    },
    Case {
        name: "sync_host",
        input: burst,
        params: &[("subdiv", 16.0), ("time_l", 1.0), ("time_r", 2.0), ("feedback", 0.5), ("amount", 0.5)],
        fields: &[("timing", "sync"), ("mix_mode", "pingpong"), ("medium", "tape")],
        tempo: 133.0,
        ladspa: &[
            ("Subdivide", "16"),
            ("Time L", "1"),
            ("Time R", "2"),
            ("Wet", "0.5"),
            ("Timing", "3"),
            ("Host BPM", "133"),
        ],
    },
];

/// The case's input as the renderer reads it: interleaved little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 8);
    for frame in 0..FRAMES as u64 {
        for ch in 0..2 {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
    }
    out
}

/// The port's output over the case's input, the host's tempo at the case's
fn port(case: &Case) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, value) in case.fields {
        state = state.with(*key, Value::text(*value));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| case_input_of(f, c));
    bench.set_tempo(case.tempo);
    bench.render(FRAMES, 256, &[], false)
}

thread_local! {
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(burst);
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The references, read as the renderer wrote them: interleaved f32
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/vintagedelay").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(), Vec::new()];
    for frame in floats.chunks_exact(2) {
        sides[0].push(frame[0]);
        sides[1].push(frame[1]);
    }
    sides
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the signal's peak
#[test]
fn it_matches_calf_on_every_case() {
    for case in CASES {
        INPUT.with(|i| i.set(case.input));
        let ours = port(case);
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
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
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
        let mut line = format!("render <veal.so> VintageDelay 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
