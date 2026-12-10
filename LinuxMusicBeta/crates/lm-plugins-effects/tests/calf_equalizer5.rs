//! Calf Equalizer 5 Band against the original: the port renders each case of `CASES` and the reference (Calf's own C++,
//! run by `tools/ladspa-ab/render` from the veal library) is in `tests/data/calf/equalizer5band/`, its command lines in
//! the README there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_CALF_REFS_OUT=<dir>` writes them and the renderer's command
//! lines (`commands.txt`) for the references to be made again. Each case names the port's settings by key (Calf's
//! names, in Calf's units) and the renderer's are derived from them by [`ladspa_name`], on top of the metadata.cpp
//! defaults, which are all given explicitly (the LADSPA hints differ from them for several ports).

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::equalizer5::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::calf::equalizer5::DESCRIPTOR, "calf-equalizer5band");

const RATE: u32 = 48_000;
/// 0.096 s, eighteen blocks of 256 frames: the references stay small (two channels, 4 bytes a sample, the sum of the
/// cases under 300 KB), and the renderer's blocks are whole grid pieces. The glide of a moved frequency takes about 0.3 s,
/// so the cases hear it run. (A shorter final block ends on a chunk that Calf calls once rather than twice: the port
/// cannot know where a host block ends, so the references are whole blocks.)
const FRAMES: usize = 4608;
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

/// A sweep from 20 Hz to 20 kHz over the piece, the same on both sides
fn sweep(frame: u64, _ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = FRAMES as f64 / f64::from(RATE);
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// Continuous noise at 0.4 of full scale
fn moderate_noise(frame: u64, ch: usize) -> f32 {
    0.4 * noise(frame, ch)
}

/// Continuous noise near full scale (a hot signal into the bands)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// One A/B case: its input, the port's numeric settings by key (Calf's names, Calf's units), and its choice fields by
/// key (the switches, as the choices' keys: off, on, left, right, mid, side)
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    choices: &'static [(&'static str, &'static str)],
}

/// The renderer's name of a port (the LADSPA port names of Calf's metadata, as `render --list` gives them), for a key
fn ladspa_name(key: &str) -> Option<String> {
    let band = |n: char, what: &str| -> Option<String> {
        let idx = match n {
            '1' => 1,
            '2' => 2,
            '3' => 3,
            _ => return None,
        };
        Some(match what {
            "level" => format!("Level {idx}"),
            "freq" => format!("Freq {idx}"),
            "q" => format!("Q {idx}"),
            "active" => format!("F{idx} Active"),
            _ => return None,
        })
    };
    Some(match key {
        "level_in" => "Input Gain".into(),
        "level_out" => "Output Gain".into(),
        "zoom" => "Zoom".into(),
        "individuals" => "Individual Filters".into(),
        "analyzer" => "Analyzer Active".into(),
        "analyzer_mode" => "Analyzer Mode".into(),
        "ls_level" => "Level L".into(),
        "ls_freq" => "Freq L".into(),
        "ls_q" => "LS Q".into(),
        "ls_active" => "LS Active".into(),
        "hs_level" => "Level H".into(),
        "hs_freq" => "Freq H".into(),
        "hs_q" => "HS Q".into(),
        "hs_active" => "HS Active".into(),
        k if k.starts_with('p') && k.as_bytes().get(2) == Some(&b'_') => {
            return band(k.as_bytes()[1] as char, &k[3..]);
        }
        _ => return None,
    })
}

/// Every port set explicitly, at the metadata.cpp defaults (the renderer's names; the switches are 0 off, 1 on, 2 left,
/// 3 right, 4 mid, 5 side)
const DEFAULTS: &[(&str, &str)] = &[
    ("Bypass", "0"),
    ("Input Gain", "1"),
    ("Output Gain", "1"),
    ("LS Active", "0"),
    ("Level L", "1"),
    ("Freq L", "100"),
    ("LS Q", "0.707"),
    ("HS Active", "0"),
    ("Level H", "1"),
    ("Freq H", "5000"),
    ("HS Q", "0.707"),
    ("F1 Active", "0"),
    ("Level 1", "1"),
    ("Freq 1", "250"),
    ("Q 1", "1"),
    ("F2 Active", "0"),
    ("Level 2", "1"),
    ("Freq 2", "1000"),
    ("Q 2", "1"),
    ("F3 Active", "0"),
    ("Level 3", "1"),
    ("Freq 3", "4000"),
    ("Q 3", "1"),
    ("Individual Filters", "1"),
    ("Zoom", "0.25"),
    ("Analyzer Active", "0"),
    ("Analyzer Mode", "1"),
];

/// The index of a switch's choice, as the renderer takes it
fn switch_index(choice: &str) -> &'static str {
    match choice {
        "off" => "0",
        "on" => "1",
        "left" => "2",
        "right" => "3",
        "mid" => "4",
        "side" => "5",
        other => panic!("no switch choice {other}"),
    }
}

/// The renderer's settings of a case: the defaults with the case's own on top (the last of a name wins)
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = DEFAULTS.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let mut set = |name: String, value: String| {
        out.retain(|(k, _)| *k != name);
        out.push((name, value));
    };
    for (key, value) in case.params {
        set(ladspa_name(key).unwrap_or_else(|| panic!("no port for {key}")), format!("{value}"));
    }
    for (key, choice) in case.choices {
        set(ladspa_name(key).unwrap_or_else(|| panic!("no port for {key}")), switch_index(choice).to_string());
    }
    out
}

const CASES: &[Case] = &[
    Case { name: "defaults", input: burst, params: &[], choices: &[] },
    Case {
        name: "shelves_bands",
        input: sweep,
        params: &[
            ("ls_level", 4.0),
            ("ls_freq", 200.0),
            ("ls_q", 0.9),
            ("hs_level", 0.25),
            ("hs_freq", 4000.0),
            ("hs_q", 1.5),
            ("p1_level", 3.0),
            ("p1_freq", 300.0),
            ("p1_q", 1.0),
            ("p2_level", 2.0),
            ("p2_freq", 1000.0),
            ("p2_q", 2.0),
            ("p3_level", 0.5),
            ("p3_freq", 3000.0),
            ("p3_q", 4.0),
        ],
        choices: &[
            ("ls_active", "on"),
            ("hs_active", "right"),
            ("p1_active", "left"),
            ("p2_active", "mid"),
            ("p3_active", "side"),
        ],
    },
    Case {
        name: "peaks_left_right",
        input: moderate_noise,
        params: &[
            ("level_in", 0.5),
            ("level_out", 2.0),
            ("p1_level", 0.25),
            ("p1_freq", 60.0),
            ("p1_q", 4.0),
            ("p2_level", 4.0),
            ("p2_freq", 2500.0),
            ("p2_q", 0.7),
            ("p3_level", 0.5),
            ("p3_freq", 12000.0),
            ("p3_q", 2.0),
        ],
        choices: &[("p1_active", "left"), ("p2_active", "right"), ("p3_active", "on")],
    },
    Case {
        name: "hot_mid_side",
        input: hot,
        params: &[
            ("level_in", 4.0),
            ("level_out", 0.5),
            ("ls_level", 8.0),
            ("ls_freq", 5000.0),
            ("ls_q", 10.0),
            ("p1_level", 0.0625),
            ("p1_freq", 80.0),
            ("p1_q", 10.0),
            ("p3_level", 16.0),
            ("p3_freq", 8000.0),
            ("p3_q", 0.1),
        ],
        choices: &[("ls_active", "on"), ("p1_active", "mid"), ("p3_active", "side")],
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
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p);
    for (key, choice) in case.choices {
        state = state.with(key, Value::text(*choice));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| case_input_of(f, c));
    bench.render(FRAMES, 256, &[], false)
}

/// The references, read as the renderer wrote them: interleaved f32, split into the two sides
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/equalizer5band").join(format!("{name}.f32"));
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
        let mut line = format!("render <veal.so> Equalizer5Band 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
