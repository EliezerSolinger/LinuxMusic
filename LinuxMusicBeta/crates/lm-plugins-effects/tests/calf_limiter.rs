//! Calf Limiter against the original: the port renders each case of `CASES` and the reference (Calf's own C++, run by
//! `tools/ladspa-ab/render` from the veal library) is in `tests/data/calf/limiter/`, its command lines in the README
//! there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_CALF_REFS_OUT=<dir>` writes them and the renderer's command
//! lines (`commands.txt`) for the references to be made again.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::limiter::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::calf::limiter::DESCRIPTOR, "calf-limiter");

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (two channels, 4 bytes a sample, the sum of the cases under 300 KB)
const FRAMES: usize = 4800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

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

/// A sine on each side, a different pitch on each
fn sine(frame: u64, ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let hz = if ch == 0 { 1000.0 } else { 1500.0 };
    (0.5 * (std::f64::consts::TAU * hz * t + ch as f64).sin()) as f32
}

/// A sweep from 20 Hz to 20 kHz over the piece, the same on both sides
fn sweep(frame: u64, _ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = FRAMES as f64 / f64::from(RATE);
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// Continuous noise near full scale (a hot signal into the limit)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// One A/B case: its input, the port's settings (the state's keys, in Calf's units), and the renderer's settings (the
/// LADSPA port names, each given explicitly on top of the defaults)
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
}

/// Every port set explicitly, at Calf's metadata defaults, then the case's changes
const DEFAULTS: &[(&str, &str)] = &[
    ("Bypass", "0"),
    ("Input Gain", "1"),
    ("Output Gain", "1"),
    ("Limit", "1"),
    ("Lookahead", "5"),
    ("Release", "50"),
    ("ASC", "1"),
    ("ASC Level", "0.5"),
    ("Oversampling", "1"),
    ("Auto-level", "1"),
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
    Case { name: "defaults", input: burst, params: &[], ladspa: &[] },
    Case {
        name: "hard_limit",
        input: hot,
        params: &[("limit", 0.25), ("attack", 2.0), ("release", 80.0), ("asc", 0.0), ("auto_level", 0.0)],
        ladspa: &[("Limit", "0.25"), ("Lookahead", "2"), ("Release", "80"), ("ASC", "0"), ("Auto-level", "0")],
    },
    Case {
        name: "asc_over4",
        input: sweep,
        params: &[
            ("level_in", 2.0),
            ("limit", 0.5),
            ("attack", 1.0),
            ("release", 60.0),
            ("asc", 1.0),
            ("asc_coeff", 0.2),
            ("oversampling", 4.0),
            ("auto_level", 1.0),
            ("level_out", 0.8),
        ],
        ladspa: &[
            ("Input Gain", "2"),
            ("Limit", "0.5"),
            ("Lookahead", "1"),
            ("Release", "60"),
            ("ASC", "1"),
            ("ASC Level", "0.2"),
            ("Oversampling", "4"),
            ("Auto-level", "1"),
            ("Output Gain", "0.8"),
        ],
    },
    Case {
        name: "sine_over2",
        input: sine,
        params: &[
            ("level_in", 1.5),
            ("limit", 0.6),
            ("attack", 10.0),
            ("release", 200.0),
            ("asc", 1.0),
            ("asc_coeff", 0.9),
            ("oversampling", 2.0),
            ("auto_level", 0.0),
        ],
        ladspa: &[
            ("Input Gain", "1.5"),
            ("Limit", "0.6"),
            ("Lookahead", "10"),
            ("Release", "200"),
            ("ASC", "1"),
            ("ASC Level", "0.9"),
            ("Oversampling", "2"),
            ("Auto-level", "0"),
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
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(burst);
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The port's output over the case's input
fn port(case: &Case) -> Vec<Vec<f32>> {
    render_port(case.params, case.input).0
}

/// The port rendered over `input` with the state's `params`, and the latency the port reports
fn render_port(params: &[(&str, f64)], input: fn(u64, usize) -> f32) -> (Vec<Vec<f32>>, u32) {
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
    let latency = processor.latency();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| case_input_of(f, c));
    (bench.render(FRAMES, 256, &[], false), latency)
}

/// A single click (0.5, both sides) at frame 1000, after the lookahead's first cycle
fn click(frame: u64, _ch: usize) -> f32 {
    if frame == CLICK_AT { 0.5 } else { 0.0 }
}
const CLICK_AT: u64 = 1000;

/// The latency reported is the delay the output really has: a click goes in, its peak comes out at the reported
/// latency (within a sample), for each oversampling and two lookaheads, and the output has no other peak above it
#[test]
fn the_latency_is_the_delay_of_a_click() {
    for over in [1.0f64, 2.0, 4.0] {
        for attack in [1.0f64, 5.0] {
            let params = [("oversampling", over), ("attack", attack)];
            let (out, latency) = render_port(&params, click);
            let peak = out[0]
                .iter()
                .enumerate()
                .fold((0usize, 0.0f32), |best, (i, v)| if v.abs() > best.1 { (i, v.abs()) } else { best })
                .0;
            let delay = peak as i64 - CLICK_AT as i64;
            println!("over {over} attack {attack}: latency {latency}, the click's peak at +{delay}");
            assert!(
                (delay - i64::from(latency)).abs() <= 1,
                "over {over} attack {attack}: the peak at +{delay}, reported {latency}"
            );
        }
    }
}

/// The references, read as the renderer wrote them: interleaved f32, split into the two sides
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/limiter").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(), Vec::new()];
    for frame in floats.chunks_exact(2) {
        sides[0].push(frame[0]);
        sides[1].push(frame[1]);
    }
    sides
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the reference's peak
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
        let residue = 20.0 * (f64::from(worst) / f64::from(peak)).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -FLOOR_DB, "{}: residue {residue} dB", case.name);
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
        let mut line = format!("render <veal.so> Limiter 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
