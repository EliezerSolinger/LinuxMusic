//! Calf Equalizer 12 Band against the original: the port renders each case of `CASES` and the reference (Calf's own C++,
//! run by `tools/ladspa-ab/render` from the veal library) is in `tests/data/calf/equalizer12band/`, its command lines in
//! the README there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_CALF_REFS_OUT=<dir>` writes them and the renderer's command
//! lines (`commands.txt`) for the references to be made again.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::calf::equalizer12::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::calf::equalizer12::DESCRIPTOR, "calf-equalizer12band");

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

/// One A/B case: its input, the port's settings (the state's keys, in Calf's units), the choice fields by key (the
/// filters' switches and slopes: their keys), and the renderer's settings (the LADSPA port names, each given
/// explicitly; a case's own on top of the defaults)
struct Case {
    name: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    choices: &'static [(&'static str, &'static str)],
    ladspa: &'static [(&'static str, &'static str)],
}

/// Every port set explicitly, at the metadata.cpp defaults (the LADSPA hints differ from them for several ports). The
/// switches and the slopes are the indices of their choices, as the renderer takes them: 0 off, 1 on, 2 left, 3 right,
/// 4 mid, 5 side; the slopes 0 12 dB, 1 24 dB, 2 36 dB.
const DEFAULTS: &[(&str, &str)] = &[
    ("Bypass", "0"),
    ("Input Gain", "1"),
    ("Output Gain", "1"),
    ("HP Active", "0"),
    ("HP Freq", "30"),
    ("HP Mode", "1"),
    ("HP Q", "0.707"),
    ("LP Active", "0"),
    ("LP Freq", "18000"),
    ("LP Mode", "1"),
    ("LP Q", "0.707"),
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
    ("Freq 1", "60"),
    ("Q 1", "1"),
    ("F2 Active", "0"),
    ("Level 2", "1"),
    ("Freq 2", "120"),
    ("Q 2", "1"),
    ("F3 Active", "0"),
    ("Level 3", "1"),
    ("Freq 3", "250"),
    ("Q 3", "1"),
    ("F4 Active", "0"),
    ("Level 4", "1"),
    ("Freq 4", "500"),
    ("Q 4", "1"),
    ("F5 Active", "0"),
    ("Level 5", "1"),
    ("Freq 5", "1000"),
    ("Q 5", "1"),
    ("F6 Active", "0"),
    ("Level 6", "1"),
    ("Freq 6", "2000"),
    ("Q 6", "1"),
    ("F7 Active", "0"),
    ("Level 7", "1"),
    ("Freq 7", "4000"),
    ("Q 7", "1"),
    ("F8 Active", "0"),
    ("Level 8", "1"),
    ("Freq 8", "8000"),
    ("Q 8", "1"),
    ("Individual Filters", "1"),
    ("Zoom", "0.25"),
    ("Analyzer Active", "0"),
    ("Analyzer Mode", "1"),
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
    Case { name: "defaults", input: burst, params: &[], choices: &[], ladspa: &[] },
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
            ("p3_level", 2.0),
            ("p3_freq", 1000.0),
            ("p3_q", 2.0),
            ("p5_level", 0.5),
            ("p5_freq", 3000.0),
            ("p5_q", 4.0),
            ("p8_level", 6.0),
            ("p8_freq", 12000.0),
            ("p8_q", 0.5),
        ],
        choices: &[
            ("ls_active", "on"),
            ("hs_active", "right"),
            ("p1_active", "left"),
            ("p3_active", "mid"),
            ("p5_active", "side"),
            ("p8_active", "on"),
        ],
        ladspa: &[
            ("LS Active", "1"),
            ("Level L", "4"),
            ("Freq L", "200"),
            ("LS Q", "0.9"),
            ("HS Active", "3"),
            ("Level H", "0.25"),
            ("Freq H", "4000"),
            ("HS Q", "1.5"),
            ("F1 Active", "2"),
            ("Level 1", "3"),
            ("Freq 1", "300"),
            ("Q 1", "1"),
            ("F3 Active", "4"),
            ("Level 3", "2"),
            ("Freq 3", "1000"),
            ("Q 3", "2"),
            ("F5 Active", "5"),
            ("Level 5", "0.5"),
            ("Freq 5", "3000"),
            ("Q 5", "4"),
            ("F8 Active", "1"),
            ("Level 8", "6"),
            ("Freq 8", "12000"),
            ("Q 8", "0.5"),
        ],
    },
    Case {
        name: "hp36_lp24_left",
        input: moderate_noise,
        params: &[
            ("level_in", 0.5),
            ("level_out", 2.0),
            ("hp_freq", 80.0),
            ("hp_q", 1.2),
            ("lp_freq", 6000.0),
            ("lp_q", 3.0),
        ],
        choices: &[("hp_active", "on"), ("hp_mode", "36db"), ("lp_active", "left"), ("lp_mode", "24db")],
        ladspa: &[
            ("Input Gain", "0.5"),
            ("Output Gain", "2"),
            ("HP Active", "1"),
            ("HP Freq", "80"),
            ("HP Mode", "2"),
            ("HP Q", "1.2"),
            ("LP Active", "2"),
            ("LP Freq", "6000"),
            ("LP Mode", "1"),
            ("LP Q", "3"),
        ],
    },
    Case {
        name: "hot_mid_side",
        input: hot,
        params: &[
            ("level_in", 4.0),
            ("level_out", 0.5),
            ("hp_freq", 20.0),
            ("hp_q", 0.5),
            ("ls_level", 8.0),
            ("ls_freq", 5000.0),
            ("ls_q", 10.0),
            ("p1_level", 0.0625),
            ("p1_freq", 60.0),
            ("p1_q", 10.0),
            ("p7_level", 16.0),
            ("p7_freq", 4000.0),
            ("p7_q", 0.1),
            ("p8_level", 0.25),
            ("p8_freq", 8000.0),
            ("p8_q", 50.0),
        ],
        choices: &[
            ("hp_active", "right"),
            ("hp_mode", "12db"),
            ("ls_active", "on"),
            ("p1_active", "mid"),
            ("p7_active", "side"),
            ("p8_active", "left"),
        ],
        ladspa: &[
            ("Input Gain", "4"),
            ("Output Gain", "0.5"),
            ("HP Active", "3"),
            ("HP Freq", "20"),
            ("HP Mode", "0"),
            ("HP Q", "0.5"),
            ("LS Active", "1"),
            ("Level L", "8"),
            ("Freq L", "5000"),
            ("LS Q", "10"),
            ("F1 Active", "4"),
            ("Level 1", "0.0625"),
            ("Freq 1", "60"),
            ("Q 1", "10"),
            ("F7 Active", "5"),
            ("Level 7", "16"),
            ("Freq 7", "4000"),
            ("Q 7", "0.1"),
            ("F8 Active", "2"),
            ("Level 8", "0.25"),
            ("Freq 8", "8000"),
            ("Q 8", "50"),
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
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/calf/equalizer12band").join(format!("{name}.f32"));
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
        let mut line = format!("render <veal.so> Equalizer12Band 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
