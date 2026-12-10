//! Calf Multiband Gate: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/multibandgate/`, their commands in its README). The inputs are made here, by the functions below;
//! `LM_CALF_REFS_OUT=<dir>` writes them and the renderer's command lines, for the references to be made again.
//!
//! The renderer restores the values it is given after connecting the ports (Calf writes its own defaults into them),
//! and the LADSPA hints differ from `metadata.cpp` for several ports: so every control is given explicitly, to both
//! sides, from `defaults()` (the metadata.cpp defaults) with each case's changes on top.

lm_plugin::contract_tests!(lm_plugins_effects::calf::multiband_gate::DESCRIPTOR, "calf-multibandgate");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::multiband_gate::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (two channels, 4 bytes a sample, the six cases well under 300 KB)
const FRAMES: usize = 4800;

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

/// Two tones (1 kHz left, 1.7 kHz right), each swelling and falling 16 times a second, so that the gates open and
/// close on them in different bands
fn pulsed(frame: u64, ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    let hz = if ch == 0 { 1000.0 } else { 1700.0 };
    let env = 0.5 + 0.5 * (std::f32::consts::TAU * 16.0 * t).sin();
    0.6 * env * (std::f32::consts::TAU * hz * t).sin()
}

/// The burst on the left, the sine on the right
fn mixed(frame: u64, ch: usize) -> f32 {
    if ch == 0 { burst(frame, ch) } else { sine(frame, ch) }
}

/// A logarithmic sweep from 20 Hz to 20 kHz over the case, on both sides: it crosses every split and threshold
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

/// Every control at the metadata.cpp default, to the renderer's names: the global Bypass and the Input and Output
/// Gains, the splits, the filter mode, the notebook, then each band's controls
fn defaults() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = [
        ("Bypass", "0"),
        ("Input Gain", "1"),
        ("Output Gain", "1"),
        ("Split 1/2", "120"),
        ("Split 2/3", "1000"),
        ("Split 3/4", "6000"),
        ("Filter Mode", "1"),
        ("Notebook", "0"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    for band in 1..=4 {
        for (name, value) in [
            ("Reduction", "0.06125"),
            ("Threshold", "0.25"),
            ("Ratio", "2"),
            ("Attack", "150"),
            ("Release", "300"),
            ("Makeup", "2"),
            ("Knee", "2.828427125"),
            ("Detection", "0"),
            ("Bypass", "1"),
            ("Solo", "0"),
        ] {
            out.push((format!("{name} {band}"), value.to_string()));
        }
    }
    out
}

/// The renderer's settings of a case: the defaults with the case's own on top (the last of a name wins)
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    let mut out = defaults();
    for (k, v) in case.ladspa {
        out.retain(|(name, _)| name.as_str() != *k);
        out.push((k.to_string(), v.to_string()));
    }
    out
}

const CASES: &[Case] = &[
    Case { name: "defaults", input: mixed, params: &[], fields: &[], ladspa: &[] },
    Case {
        name: "gate_peak_maximum",
        input: pulsed,
        params: &[
            ("bypass0", 0.0),
            ("bypass1", 0.0),
            ("bypass2", 0.0),
            ("bypass3", 0.0),
            ("threshold0", 0.2),
            ("threshold1", 0.2),
            ("threshold2", 0.2),
            ("threshold3", 0.2),
            ("ratio0", 8.0),
            ("ratio1", 8.0),
            ("ratio2", 8.0),
            ("ratio3", 8.0),
            ("knee0", 1.0),
            ("knee1", 1.0),
            ("knee2", 1.0),
            ("knee3", 1.0),
            ("attack0", 1.0),
            ("attack1", 1.0),
            ("attack2", 1.0),
            ("attack3", 1.0),
            ("release0", 30.0),
            ("release1", 30.0),
            ("release2", 30.0),
            ("release3", 30.0),
            ("range0", 0.25),
            ("range1", 0.25),
            ("range2", 0.25),
            ("range3", 0.25),
            ("makeup0", 2.0),
            ("makeup1", 2.0),
            ("makeup2", 2.0),
            ("makeup3", 2.0),
        ],
        fields: &[("detection0", "peak"), ("detection1", "peak"), ("detection2", "peak"), ("detection3", "peak")],
        ladspa: &[
            ("Bypass 1", "0"),
            ("Bypass 2", "0"),
            ("Bypass 3", "0"),
            ("Bypass 4", "0"),
            ("Threshold 1", "0.2"),
            ("Threshold 2", "0.2"),
            ("Threshold 3", "0.2"),
            ("Threshold 4", "0.2"),
            ("Ratio 1", "8"),
            ("Ratio 2", "8"),
            ("Ratio 3", "8"),
            ("Ratio 4", "8"),
            ("Knee 1", "1"),
            ("Knee 2", "1"),
            ("Knee 3", "1"),
            ("Knee 4", "1"),
            ("Attack 1", "1"),
            ("Attack 2", "1"),
            ("Attack 3", "1"),
            ("Attack 4", "1"),
            ("Release 1", "30"),
            ("Release 2", "30"),
            ("Release 3", "30"),
            ("Release 4", "30"),
            ("Reduction 1", "0.25"),
            ("Reduction 2", "0.25"),
            ("Reduction 3", "0.25"),
            ("Reduction 4", "0.25"),
            ("Makeup 1", "2"),
            ("Makeup 2", "2"),
            ("Makeup 3", "2"),
            ("Makeup 4", "2"),
            ("Detection 1", "1"),
            ("Detection 2", "1"),
            ("Detection 3", "1"),
            ("Detection 4", "1"),
        ],
    },
    Case {
        name: "lr4_sweep_bands",
        input: sweep,
        params: &[
            ("freq0", 300.0),
            ("freq1", 1500.0),
            ("freq2", 5000.0),
            ("bypass0", 0.0),
            ("bypass1", 0.0),
            ("bypass2", 0.0),
            ("bypass3", 0.0),
            ("threshold0", 0.05),
            ("threshold1", 0.1),
            ("threshold2", 0.2),
            ("threshold3", 0.3),
            ("ratio0", 4.0),
            ("ratio1", 4.0),
            ("ratio2", 4.0),
            ("ratio3", 4.0),
            ("knee0", 6.0),
            ("knee1", 6.0),
            ("knee2", 6.0),
            ("knee3", 6.0),
            ("attack0", 5.0),
            ("attack1", 5.0),
            ("attack2", 5.0),
            ("attack3", 5.0),
            ("release0", 100.0),
            ("release1", 100.0),
            ("release2", 100.0),
            ("release3", 100.0),
            ("range0", 0.5),
            ("range1", 0.5),
            ("range2", 0.5),
            ("range3", 0.5),
        ],
        fields: &[("mode", "lr4")],
        ladspa: &[
            ("Filter Mode", "0"),
            ("Split 1/2", "300"),
            ("Split 2/3", "1500"),
            ("Split 3/4", "5000"),
            ("Bypass 1", "0"),
            ("Bypass 2", "0"),
            ("Bypass 3", "0"),
            ("Bypass 4", "0"),
            ("Threshold 1", "0.05"),
            ("Threshold 2", "0.1"),
            ("Threshold 3", "0.2"),
            ("Threshold 4", "0.3"),
            ("Ratio 1", "4"),
            ("Ratio 2", "4"),
            ("Ratio 3", "4"),
            ("Ratio 4", "4"),
            ("Knee 1", "6"),
            ("Knee 2", "6"),
            ("Knee 3", "6"),
            ("Knee 4", "6"),
            ("Attack 1", "5"),
            ("Attack 2", "5"),
            ("Attack 3", "5"),
            ("Attack 4", "5"),
            ("Release 1", "100"),
            ("Release 2", "100"),
            ("Release 3", "100"),
            ("Release 4", "100"),
            ("Reduction 1", "0.5"),
            ("Reduction 2", "0.5"),
            ("Reduction 3", "0.5"),
            ("Reduction 4", "0.5"),
        ],
    },
    Case {
        name: "solo_band2",
        input: hot,
        params: &[
            ("bypass0", 0.0),
            ("bypass1", 0.0),
            ("bypass2", 0.0),
            ("bypass3", 0.0),
            ("solo2", 1.0),
            ("threshold2", 0.2),
            ("ratio2", 10.0),
            ("attack2", 2.0),
            ("release2", 20.0),
        ],
        fields: &[],
        ladspa: &[
            ("Bypass 1", "0"),
            ("Bypass 2", "0"),
            ("Bypass 3", "0"),
            ("Bypass 4", "0"),
            ("Solo 3", "1"),
            ("Threshold 3", "0.2"),
            ("Ratio 3", "10"),
            ("Attack 3", "2"),
            ("Release 3", "20"),
        ],
    },
    Case {
        name: "levels_hot",
        input: hot,
        params: &[
            ("level_in", 0.5),
            ("level_out", 2.0),
            ("bypass0", 0.0),
            ("bypass1", 0.0),
            ("bypass2", 0.0),
            ("bypass3", 0.0),
            ("threshold0", 0.3),
            ("threshold1", 0.3),
            ("threshold2", 0.3),
            ("threshold3", 0.3),
            ("ratio0", 20.0),
            ("ratio1", 20.0),
            ("ratio2", 20.0),
            ("ratio3", 20.0),
            ("attack0", 0.5),
            ("attack1", 0.5),
            ("attack2", 0.5),
            ("attack3", 0.5),
            ("release0", 5.0),
            ("release1", 5.0),
            ("release2", 5.0),
            ("release3", 5.0),
            ("makeup0", 1.5),
            ("makeup1", 1.5),
            ("makeup2", 1.5),
            ("makeup3", 1.5),
        ],
        fields: &[("detection1", "peak")],
        ladspa: &[
            ("Input Gain", "0.5"),
            ("Output Gain", "2"),
            ("Bypass 1", "0"),
            ("Bypass 2", "0"),
            ("Bypass 3", "0"),
            ("Bypass 4", "0"),
            ("Threshold 1", "0.3"),
            ("Threshold 2", "0.3"),
            ("Threshold 3", "0.3"),
            ("Threshold 4", "0.3"),
            ("Ratio 1", "20"),
            ("Ratio 2", "20"),
            ("Ratio 3", "20"),
            ("Ratio 4", "20"),
            ("Attack 1", "0.5"),
            ("Attack 2", "0.5"),
            ("Attack 3", "0.5"),
            ("Attack 4", "0.5"),
            ("Release 1", "5"),
            ("Release 2", "5"),
            ("Release 3", "5"),
            ("Release 4", "5"),
            ("Makeup 1", "1.5"),
            ("Makeup 2", "1.5"),
            ("Makeup 3", "1.5"),
            ("Makeup 4", "1.5"),
            ("Detection 2", "1"),
        ],
    },
    Case {
        name: "burst_deep_release",
        input: burst,
        params: &[
            ("bypass0", 0.0),
            ("bypass1", 0.0),
            ("bypass2", 0.0),
            ("bypass3", 0.0),
            ("threshold0", 0.2),
            ("threshold1", 0.2),
            ("threshold2", 0.2),
            ("threshold3", 0.2),
            ("ratio0", 20.0),
            ("ratio1", 20.0),
            ("ratio2", 20.0),
            ("ratio3", 20.0),
            ("attack0", 50.0),
            ("attack1", 50.0),
            ("attack2", 50.0),
            ("attack3", 50.0),
            ("release0", 60.0),
            ("release1", 60.0),
            ("release2", 60.0),
            ("release3", 60.0),
            ("range0", 0.001),
            ("range1", 0.001),
            ("range2", 0.001),
            ("range3", 0.001),
        ],
        fields: &[],
        ladspa: &[
            ("Bypass 1", "0"),
            ("Bypass 2", "0"),
            ("Bypass 3", "0"),
            ("Bypass 4", "0"),
            ("Threshold 1", "0.2"),
            ("Threshold 2", "0.2"),
            ("Threshold 3", "0.2"),
            ("Threshold 4", "0.2"),
            ("Ratio 1", "20"),
            ("Ratio 2", "20"),
            ("Ratio 3", "20"),
            ("Ratio 4", "20"),
            ("Attack 1", "50"),
            ("Attack 2", "50"),
            ("Attack 3", "50"),
            ("Attack 4", "50"),
            ("Release 1", "60"),
            ("Release 2", "60"),
            ("Release 3", "60"),
            ("Release 4", "60"),
            ("Reduction 1", "0.001"),
            ("Reduction 2", "0.001"),
            ("Reduction 3", "0.001"),
            ("Reduction 4", "0.001"),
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

thread_local! {
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(mixed);
}

fn input_fn(frame: u64, ch: usize, _rate: u32) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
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

/// The references, read as the renderer wrote them: interleaved f32
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/multibandgate").join(format!("{name}.f32"));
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

/// One tone on both sides (and on a mono channel): the sides see the same signal
fn same_tone(frame: u64, _ch: usize) -> f32 {
    0.5 * (std::f32::consts::TAU * 700.0 * frame as f32 / RATE as f32).sin()
}

/// The mono copy is the unit with its sides alike: the two sides share one detector (Maximum), so on one signal the
/// mono copy is the left side of the stereo unit
#[test]
fn the_mono_copy_is_the_unit_with_its_sides_alike() {
    let mono = render_with(&[], &[], 1, same_tone);
    let stereo = render_with(&[], &[], 2, same_tone);
    assert_eq!(mono.len(), 1);
    let peak = mono[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.01, "the mono copy is silent");
    let worst = mono[0].iter().zip(&stereo[0]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(worst < 1e-5, "mono against the left side: {worst}");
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
        let mut line = format!("render <veal.so> MultibandGate 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
