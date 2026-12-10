//! Calf Sidechain Limiter against the original: the port renders each case of `CASES` and the reference (Calf's own C++,
//! run by `tools/ladspa-ab/render` from the veal library) is in `tests/data/calf/sidechainlimiter/`, its command lines in
//! the README there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The cases with a key route a second stereo signal to the effect's sidechain input; the renderer's `--keyed` mode puts it
//! into the module's own key inputs (the LADSPA build does not expose them), the input file then having four channels.
//!
//! The inputs are made here, by the functions below; `LM_CALF_REFS_OUT=<dir>` writes them and the renderer's command
//! lines (`commands.txt`) for the references to be made again.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::sidechain_limiter::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::calf::sidechain_limiter::DESCRIPTOR, "calf-sidechainlimiter");

const RATE: u32 = 48_000;
/// 0.075 s: the references stay small (two channels, 4 bytes a sample, the sum of the cases under 300 KB)
const FRAMES: usize = 3600;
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

/// A key: a tone burst in the middle, a little different on each side
fn key_burst(frame: u64, ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    if (1200..2400).contains(&frame) {
        (0.8 * (std::f64::consts::TAU * (800.0 + 300.0 * ch as f64) * t).sin()) as f32
    } else {
        0.0
    }
}

/// A key: noise, quieter on the right
fn key_noise(frame: u64, ch: usize) -> f32 {
    (if ch == 0 { 0.7 } else { 0.4 }) * noise(frame, ch + 17)
}

type Signal = fn(u64, usize) -> f32;

/// One A/B case: its input, the port's settings (the state's keys, in Calf's units), the choice fields (the state's
/// text values), and the renderer's settings are the same settings with the LADSPA names
struct Case {
    name: &'static str,
    input: Signal,
    /// The key routed to the sidechain input, if any (without one the key is silent)
    key: Option<Signal>,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
}

/// Every control at Calf's metadata.cpp defaults; a case's own settings go on top
const DEFAULTS: &[(&str, f64)] = &[
    ("level_in", 1.0),
    ("level_out", 1.0),
    ("freq0", 100.0),
    ("freq1", 750.0),
    ("freq2", 5000.0),
    ("limit", 1.0),
    ("attack", 4.0),
    ("release", 30.0),
    ("minrel", 0.0),
    ("weight0", 0.0),
    ("weight1", 0.0),
    ("weight2", 0.0),
    ("weight3", 0.0),
    ("weight_sc", 0.0),
    ("release0", 0.5),
    ("release1", 0.2),
    ("release2", -0.2),
    ("release3", -0.5),
    ("release_sc", -0.5),
    ("solo0", 0.0),
    ("solo1", 0.0),
    ("solo2", 0.0),
    ("solo3", 0.0),
    ("solo_sc", 0.0),
    ("asc", 1.0),
    ("asc_coeff", 0.5),
    ("oversampling", 1.0),
    ("level_sc", 1.0),
    ("auto_level", 1.0),
];

const FIELD_DEFAULTS: &[(&str, &str)] = &[("mode", "lr8")];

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

/// The renderer's name of each control (the LADSPA port's name as the plugin declares it)
fn ladspa_name(key: &str) -> String {
    let band = |base: &str| -> usize { key[base.len()..].parse::<usize>().expect("a band index") };
    let name = match key {
        "level_in" => "Input Gain".to_string(),
        "level_out" => "Output Gain".to_string(),
        "freq0" => "Split 1/2".to_string(),
        "freq1" => "Split 2/3".to_string(),
        "freq2" => "Split 3/4".to_string(),
        "limit" => "Limit".to_string(),
        "attack" => "Lookahead".to_string(),
        "release" => "Release".to_string(),
        "minrel" => "Min Release".to_string(),
        "asc" => "ASC".to_string(),
        "asc_coeff" => "ASC Level".to_string(),
        "oversampling" => "Oversampling".to_string(),
        "auto_level" => "Auto-level".to_string(),
        "level_sc" => "Level S/C".to_string(),
        "weight_sc" => "Weight S/C".to_string(),
        "release_sc" => "Release S/C".to_string(),
        "solo_sc" => "Solo S/C".to_string(),
        _ if key.starts_with("weight") => format!("Weight {}", band("weight") + 1),
        _ if key.starts_with("release") => format!("Release {}", band("release") + 1),
        _ if key.starts_with("solo") => format!("Solo {}", band("solo") + 1),
        other => panic!("no port for {other}"),
    };
    name
}

/// The renderer's settings of a case: every control given, the choice as the renderer's index (Filter Mode 0 is LR4,
/// 1 is LR8); the global Bypass is not ported and is given at rest
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    let (params, fields) = settings(case);
    let mut out = vec![("Bypass".to_string(), "0".to_string())];
    for (key, value) in params {
        out.push((ladspa_name(key), format!("{value}")));
    }
    for (key, choice) in fields {
        let index = match choice {
            "lr4" => 0,
            "lr8" => 1,
            other => panic!("no choice {other:?}"),
        };
        assert_eq!(key, "mode");
        out.push(("Filter Mode".to_string(), index.to_string()));
    }
    out
}

const CASES: &[Case] = &[
    Case { name: "defaults", input: burst, key: None, params: &[], fields: &[] },
    Case {
        name: "hard_limit",
        key: None,
        input: hot,
        params: &[
            ("freq0", 300.0),
            ("freq1", 2000.0),
            ("freq2", 8000.0),
            ("limit", 0.25),
            ("attack", 2.0),
            ("release", 80.0),
            ("asc", 0.0),
            ("auto_level", 0.0),
        ],
        fields: &[("mode", "lr4")],
    },
    Case {
        name: "bands_weighted",
        key: None,
        input: sweep,
        params: &[
            ("level_in", 2.0),
            ("level_out", 0.9),
            ("freq0", 200.0),
            ("freq1", 1500.0),
            ("freq2", 6000.0),
            ("limit", 0.5),
            ("attack", 3.0),
            ("release", 60.0),
            ("minrel", 1.0),
            ("weight0", 0.5),
            ("weight1", -0.5),
            ("weight2", 1.0),
            ("weight3", -1.0),
            ("release0", 0.8),
            ("release1", -0.8),
            ("asc_coeff", 0.7),
            ("oversampling", 2.0),
        ],
        fields: &[("mode", "lr8")],
    },
    Case {
        name: "solo_over4",
        key: None,
        input: sine,
        params: &[
            ("level_in", 1.5),
            ("freq0", 600.0),
            ("freq1", 3000.0),
            ("freq2", 8000.0),
            ("limit", 0.4),
            ("attack", 1.0),
            ("release", 200.0),
            ("solo2", 1.0),
            ("asc_coeff", 0.2),
            ("oversampling", 4.0),
        ],
        fields: &[("mode", "lr4")],
    },
    Case {
        name: "over3_asc_off",
        key: None,
        input: hot,
        params: &[
            ("level_out", 1.2),
            ("limit", 0.6),
            ("attack", 3.0),
            ("release", 60.0),
            ("weight1", 1.0),
            ("asc", 0.0),
            ("auto_level", 0.0),
            ("oversampling", 3.0),
        ],
        fields: &[],
    },
    // the key: a loud noise over a quiet burst, the strips' weights and the key's level at their defaults
    Case { name: "key_defaults", input: burst, key: Some(key_noise), params: &[("limit", 0.5)], fields: &[] },
    Case {
        name: "key_weighted",
        input: sine,
        key: Some(key_burst),
        params: &[
            ("limit", 0.3),
            ("attack", 2.0),
            ("weight_sc", 0.6),
            ("weight0", -0.3),
            ("level_sc", 2.0),
            ("release_sc", 0.3),
            ("oversampling", 2.0),
        ],
        fields: &[("mode", "lr4")],
    },
    // only the key's strip in the sum
    Case {
        name: "key_solo_sc",
        input: hot,
        key: Some(key_burst),
        params: &[("limit", 0.4), ("solo_sc", 1.0), ("level_sc", 1.5), ("auto_level", 0.0), ("minrel", 1.0)],
        fields: &[],
    },
    Case {
        name: "key_over4",
        input: burst,
        key: Some(key_noise),
        params: &[
            ("limit", 0.6),
            ("attack", 3.0),
            ("release", 60.0),
            ("oversampling", 4.0),
            ("asc", 0.0),
            ("level_sc", 0.5),
        ],
        fields: &[],
    },
];

/// The case's input as the renderer reads it: interleaved little-endian f32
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
    static INPUT: Cell<Signal> = Cell::new(burst);
    static KEY: Cell<Signal> = Cell::new(burst);
}

fn key_of(frame: u64, ch: usize, _: u32) -> f32 {
    KEY.with(|i| i.get())(frame, ch)
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The port rendered over `input` with the settings of `case`, and the latency the port reports
fn render_port(
    params: &[(&'static str, f64)],
    fields: &[(&'static str, &'static str)],
    input: Signal,
    key: Option<Signal>,
) -> (Vec<Vec<f32>>, u32) {
    INPUT.with(|i| i.set(input));
    if let Some(k) = key {
        KEY.with(|c| c.set(k));
    }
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
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let latency = processor.latency();
    let mut bench = Bench::effect_keyed(processor, spec, 2, 0, |f, c, _| case_input_of(f, c), key.map(|_| key_of as _));
    (bench.render(FRAMES, 256, &[], false), latency)
}

/// The port's output over the case's input, with the case's settings
fn port(case: &Case) -> Vec<Vec<f32>> {
    let (params, fields) = settings(case);
    render_port(&params, &fields, case.input, case.key).0
}

/// A single click (0.5, both sides) at frame 1000, after the lookahead's first cycle
fn click(frame: u64, _ch: usize) -> f32 {
    if frame == CLICK_AT { 0.5 } else { 0.0 }
}
const CLICK_AT: u64 = 1000;

/// The latency reported is the delay the output really has: a click goes in, its peak comes out at the reported
/// latency, exactly, for each oversampling (1 to 4) and two lookaheads (the crossover is in the path, its phase too)
#[test]
fn the_latency_is_the_delay_of_a_click() {
    let mut failed = Vec::new();
    for over in [1.0f64, 2.0, 3.0, 4.0] {
        for attack in [1.0f64, 5.0] {
            let mut params: Vec<(&'static str, f64)> = DEFAULTS.to_vec();
            for (k, v) in [("oversampling", over), ("attack", attack)] {
                params.retain(|(name, _)| *name != k);
                params.push((k, v));
            }
            let (out, latency) = render_port(&params, FIELD_DEFAULTS, click, None);
            let peak = out[0]
                .iter()
                .enumerate()
                .fold((0usize, 0.0f32), |best, (i, v)| if v.abs() > best.1 { (i, v.abs()) } else { best })
                .0;
            let delay = peak as i64 - CLICK_AT as i64;
            println!("over {over} attack {attack}: latency {latency}, the click's peak at +{delay}");
            if delay != i64::from(latency) {
                failed.push(format!("over {over} attack {attack}: the peak at +{delay}, reported {latency}"));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The references, read as the renderer wrote them: interleaved f32, split into the two sides
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/sidechainlimiter").join(format!("{name}.f32"));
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
        let keyed = if case.key.is_some() { " --keyed" } else { "" };
        let mut line =
            format!("render <veal.so> SidechainLimiter 48000 {name}.in.f32 {name}.f32{keyed}", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// The key's strip is a band of the sum: with a key routed the output has it, with nothing routed (a silent key, as in
/// Calf with its key inputs unconnected) it does not
#[test]
fn the_routed_key_reaches_the_output() {
    let case = CASES.iter().find(|c| c.name == "key_solo_sc").unwrap();
    let (params, fields) = settings(case);
    let keyed = render_port(&params, &fields, case.input, case.key).0;
    let silent = render_port(&params, &fields, case.input, None).0;
    let level = |o: &[Vec<f32>]| o[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(level(&keyed) > 0.05, "the soloed key strip plays the key: {}", level(&keyed));
    assert!(level(&silent) < 0.001, "no key routed: nothing in the soloed key strip: {}", level(&silent));
}
