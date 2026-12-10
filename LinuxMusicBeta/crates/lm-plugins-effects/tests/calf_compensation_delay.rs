//! Calf Compensation Delay Line: the contract, the physics (a click arrives after the distance over the speed of sound
//! at the temperature, to the frame), and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/compensationdelay/`, their commands in its README). The inputs are made here, by the functions
//! below; `LM_CALF_REFS_OUT=<dir>` writes them (and the renderer's command lines) for the references to be made again.
//!
//! Calf's C++ delays half its distance and always computes at 50 °C (see the unit's header). The A/B therefore renders
//! Calf at twice the port's distance and runs the port at 50 °C, where Calf's speed is the port's.

lm_plugin::contract_tests!(lm_plugins_effects::calf::compensation_delay::DESCRIPTOR, "calf-compensationdelay");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::compensation_delay::DESCRIPTOR;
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

/// A noise burst of 50 ms at the start, then silence (the delayed burst shows)
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, ch) } else { 0.0 }
}

/// Continuous noise near full scale (a hot signal into the wet path)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// The burst on the left, a sine on the right (the sides differ, so the sides' delays are told apart)
fn mixed(frame: u64, ch: usize) -> f32 {
    if ch == 0 {
        burst(frame, ch)
    } else {
        let t = frame as f32 / RATE as f32;
        0.5 * (std::f32::consts::TAU * 1000.0 * t).sin()
    }
}

/// A click (one sample of 1) at frame 0 and silence after
fn click(frame: u64, _ch: usize) -> f32 {
    if frame == 0 { 1.0 } else { 0.0 }
}

/// One A/B case: its input, the port's settings (the state's keys), and the renderer's settings (the LADSPA port
/// names), each given explicitly
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
}

/// Every port set explicitly, at Calf's metadata defaults, then the case's changes
const DEFAULTS: &[(&str, &str)] = &[
    ("Distance (mm)", "0"),
    ("Distance (cm)", "0"),
    ("Distance (m)", "0"),
    ("Dry Amount", "0.000244140625"),
    ("Wet Amount", "1"),
    ("Temperature °C", "20"),
    ("Bypass", "0"),
    ("Input Gain", "1"),
    ("Output Gain", "1"),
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

/// The cases. The port's distance is the case's; Calf's is twice it (its half delay), and Calf's temperature is 50 °C
/// whatever is set (the port is set to 50 °C so both use the same speed).
const CASES: &[Case] = &[
    Case { name: "defaults", input: burst, params: &[], ladspa: &[] },
    Case {
        name: "one_metre",
        input: burst,
        params: &[("distance_m", 1.0), ("temp", 50.0)],
        ladspa: &[("Distance (m)", "2"), ("Temperature °C", "50")],
    },
    Case {
        name: "mixed_mid",
        input: mixed,
        params: &[
            ("distance_m", 2.0),
            ("distance_cm", 35.0),
            ("distance_mm", 7.0),
            ("dry", 0.5),
            ("wet", 0.5),
            ("level_in", 2.0),
            ("level_out", 0.5),
            ("temp", 50.0),
        ],
        // (twice 2 m 35 cm 7 mm, written in the ranges: 4 m 71 cm 4 mm)
        ladspa: &[
            ("Distance (m)", "4"),
            ("Distance (cm)", "71"),
            ("Distance (mm)", "4"),
            ("Dry Amount", "0.5"),
            ("Wet Amount", "0.5"),
            ("Input Gain", "2"),
            ("Output Gain", "0.5"),
            ("Temperature °C", "50"),
        ],
    },
    Case {
        name: "hot_far",
        input: hot,
        params: &[("distance_m", 30.0), ("dry", 0.7), ("temp", 50.0), ("level_in", 4.0), ("level_out", 0.25)],
        ladspa: &[
            ("Distance (m)", "60"),
            ("Dry Amount", "0.7"),
            ("Temperature °C", "50"),
            ("Input Gain", "4"),
            ("Output Gain", "0.25"),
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

thread_local! {
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(burst);
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The port's output over `frames` frames of `input`, with `params` over its defaults
fn render(input: fn(u64, usize) -> f32, params: &[(&str, f64)], frames: usize) -> Vec<Vec<f32>> {
    INPUT.with(|i| i.set(input));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| case_input_of(f, c));
    bench.render(frames, 256, &[], false)
}

/// The port's output over the case's input
fn port(case: &Case) -> Vec<Vec<f32>> {
    render(case.input, case.params, FRAMES)
}

/// Calf's speed of sound (`COMP_DELAY_SOUND_FRONT_DELAY` in `modules_delay.h`), in metres a second at `temp` degrees:
/// 1.85325 * 643.95 km/h at 0 °C (331.5 m/s), scaled by sqrt((T + 273.15) / 273.15)
fn calf_speed(temp: f64) -> f64 {
    1.85325 * 643.95 * ((temp + 273.15) / 273.15f64).sqrt() / 3.6
}

/// For several distances and temperatures, the click comes out after round(distance / c(T) * rate) frames, at the
/// peak of the output (the delay is the distance over the speed of sound at the knob's temperature, to the frame)
#[test]
fn a_click_arrives_after_the_distance_at_the_temperature() {
    let distances_m = [(1.0, 0.0, 0.0), (3.0, 50.0, 0.0), (12.0, 25.0, 3.0), (25.0, 0.0, 0.0)];
    for temp in [-20.0, 0.0, 20.0, 40.0] {
        for (m, cm, mm) in distances_m {
            let metres = m + cm / 100.0 + mm / 1000.0;
            let expected = (metres / calf_speed(temp) * f64::from(RATE)).round() as usize;
            let out = render(
                click,
                &[
                    ("distance_m", m),
                    ("distance_cm", cm),
                    ("distance_mm", mm),
                    ("dry", 0.000_244_140_625),
                    ("wet", 1.0),
                    ("temp", temp),
                ],
                6000,
            );
            let (arrival, peak) = out[0]
                .iter()
                .enumerate()
                .fold((0, 0.0f32), |best, (i, v)| if v.abs() > best.1 { (i, v.abs()) } else { best });
            println!("{temp} C, {metres} m: arrives at {arrival} (expected {expected}), peak {peak:.4}");
            assert_eq!(arrival, expected, "{temp} °C, {metres} m");
            assert!((peak - 1.0).abs() < 1e-3, "{temp} °C, {metres} m: the click is {peak}");
        }
    }
}

/// The references, read as the renderer wrote them: interleaved f32
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/compensationdelay").join(format!("{name}.f32"));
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
        let mut line = format!("render <veal.so> CompensationDelay 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
