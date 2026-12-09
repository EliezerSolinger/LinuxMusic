//! Calf Ring Modulator: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/ringmodulator/`, their commands in its README). The inputs are made here, by the functions below;
//! `LM_CALF_REFS_OUT=<dir>` writes them (and the renderer's command lines) for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::calf::ring_modulator::DESCRIPTOR, "calf-ringmodulator");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::ring_modulator::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.125 s: the references stay small (two channels, 4 bytes a sample, the five cases under 300 KB), and the
/// LFOs of the cases at 8 Hz cover a cycle
const FRAMES: usize = 6000;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, ch) } else { 0.0 }
}

/// Continuous noise near full scale
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// A sine on each side, a different pitch on each
fn sine(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let hz = if ch == 0 { 1000.0 } else { 1500.0 };
    0.5 * (std::f32::consts::TAU * hz * t + ch as f32).sin()
}

/// The burst on the left, the sine on the right
fn mixed(frame: u64, ch: usize) -> f32 {
    if ch == 0 { burst(frame, ch) } else { sine(frame, ch) }
}

/// A logarithmic sweep from 20 Hz to 20 kHz over the case, on both sides
fn sweep(frame: u64, ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let total = FRAMES as f64 / f64::from(RATE);
    let phase = std::f64::consts::TAU * (20.0 * t + (20_000.0 - 20.0) * t * t / (2.0 * total));
    let gain = if ch == 0 { 0.5 } else { 0.4 };
    (gain * phase.sin()) as f32
}

/// One A/B case: its input, the port's settings (the state's keys, the choices by key), and the renderer's settings
/// (the LADSPA port names, the choices by index), each given explicitly
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
    ladspa: &'static [(&'static str, &'static str)],
}

/// Every port set explicitly, at Calf's metadata defaults, then the case's changes
const DEFAULTS: &[(&str, &str)] = &[
    ("Bypass", "0"),
    ("Input Gain", "1"),
    ("Output Gain", "1"),
    ("Modulator", "0"),
    ("Mod Freq", "1000"),
    ("Mod Amount", "0.5"),
    ("Mod Phase", "0.5"),
    ("Mod Detune", "0"),
    ("Listen", "0"),
    ("LFO 1", "0"),
    ("LFO 1 Freq", "0.1"),
    ("Reset 1", "0"),
    ("Mod Freq LO", "100"),
    ("Mod Freq HI", "10000"),
    ("Mod Freq Active", "0"),
    ("Mod Detune LO", "-100"),
    ("Mod Detune HI", "100"),
    ("Mod Detune Active", "0"),
    ("LFO 2", "0"),
    ("LFO 2 Freq", "0.2"),
    ("Reset 2", "0"),
    ("LFO Freq LO", "0.05"),
    ("LFO Freq HI", "0.5"),
    ("LFO 1 Freq Active", "0"),
    ("Mod Amount LO", "0.3"),
    ("Mod Amount HI", "0.6"),
    ("Mod Amount Active", "0"),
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
    Case { name: "defaults", input: mixed, params: &[], fields: &[], ladspa: &[] },
    Case {
        name: "saw_detuned",
        input: sweep,
        params: &[("mod_freq", 440.0), ("mod_detune", 37.0), ("mod_phase", 0.25), ("mod_amount", 0.8)],
        fields: &[("mod_mode", "saw_down")],
        ladspa: &[
            ("Modulator", "4"),
            ("Mod Freq", "440"),
            ("Mod Detune", "37"),
            ("Mod Phase", "0.25"),
            ("Mod Amount", "0.8"),
        ],
    },
    Case {
        name: "square_listen",
        input: burst,
        params: &[
            ("mod_freq", 150.0),
            ("mod_amount", 1.0),
            ("mod_listen", 1.0),
            ("level_in", 2.0),
            ("level_out", 0.5),
        ],
        fields: &[("mod_mode", "square")],
        ladspa: &[
            ("Modulator", "2"),
            ("Mod Freq", "150"),
            ("Mod Amount", "1"),
            ("Listen", "1"),
            ("Input Gain", "2"),
            ("Output Gain", "0.5"),
        ],
    },
    Case {
        name: "lfo_modulated",
        input: hot,
        params: &[
            ("lfo1_freq", 8.0),
            ("lfo1_mod_freq_active", 1.0),
            ("lfo1_mod_freq_lo", 100.0),
            ("lfo1_mod_freq_hi", 2000.0),
            ("lfo1_mod_detune_active", 1.0),
            ("lfo1_mod_detune_lo", -50.0),
            ("lfo1_mod_detune_hi", 50.0),
            ("lfo2_freq", 8.0),
            ("lfo2_mod_amount_active", 1.0),
            ("lfo2_mod_amount_lo", 0.2),
            ("lfo2_mod_amount_hi", 0.9),
        ],
        fields: &[("lfo1_mode", "triangle")],
        ladspa: &[
            ("LFO 1", "1"),
            ("LFO 1 Freq", "8"),
            ("Mod Freq Active", "1"),
            ("Mod Freq LO", "100"),
            ("Mod Freq HI", "2000"),
            ("Mod Detune Active", "1"),
            ("Mod Detune LO", "-50"),
            ("Mod Detune HI", "50"),
            ("LFO 2 Freq", "8"),
            ("Mod Amount Active", "1"),
            ("Mod Amount LO", "0.2"),
            ("Mod Amount HI", "0.9"),
        ],
    },
    Case {
        name: "lfo_drives_lfo",
        input: sweep,
        params: &[
            ("lfo2_freq", 8.0),
            ("lfo2_lfo1_freq_active", 1.0),
            ("lfo2_lfo1_freq_lo", 0.5),
            ("lfo2_lfo1_freq_hi", 8.0),
            ("lfo1_freq", 0.5),
        ],
        fields: &[("lfo2_mode", "triangle"), ("lfo1_mode", "saw_up")],
        ladspa: &[
            ("LFO 2", "1"),
            ("LFO 2 Freq", "8"),
            ("LFO Freq LO", "0.5"),
            ("LFO Freq HI", "8"),
            ("LFO 1 Freq Active", "1"),
            ("LFO 1", "3"),
            ("LFO 1 Freq", "0.5"),
        ],
    },
];

/// The input of a case, stereo, `FRAMES` frames: the same on every run
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 8);
    for frame in 0..FRAMES as u64 {
        for ch in 0..2 {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
    }
    out
}

/// The port's output over the case's input (per side: left, right)
fn port(case: &Case) -> Vec<Vec<f32>> {
    render_with(case.params, case.fields, 2, case.input)
}

/// The port's output on `channels` channels over `input`, with the settings given (per channel)
fn render_with(
    params: &[(&str, f64)],
    fields: &[(&str, &str)],
    channels: u16,
    input: fn(u64, usize) -> f32,
) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, value) in fields {
        state = state.with(*key, Value::text(*value));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input_fn);
    bench.render(FRAMES, 256, &[], false)
}

/// One tone on both sides (and on a mono channel): the sides see the same signal
fn same_tone(frame: u64, _ch: usize) -> f32 {
    0.5 * (std::f32::consts::TAU * 700.0 * frame as f32 / RATE as f32).sin()
}

/// The mono copy is the unit with its sides alike: its output is the left side of the stereo unit with Mod Phase at
/// 0 (the rest the mono copy takes), on one signal
#[test]
fn the_mono_copy_is_the_unit_with_its_sides_alike() {
    let mono = render_with(&[], &[], 1, same_tone);
    let stereo = render_with(&[("mod_phase", 0.0)], &[], 2, same_tone);
    assert_eq!(mono.len(), 1);
    let peak = mono[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.1, "the mono copy is silent");
    let worst = mono[0].iter().zip(&stereo[0]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(worst < 1e-5, "mono against the left side: {worst}");
}

thread_local! {
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(mixed);
}

fn input_fn(frame: u64, ch: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The references, read as the renderer wrote them: interleaved f32
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/ringmodulator").join(format!("{name}.f32"));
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
        let mut line = format!("render <veal.so> RingModulator 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
