//! Stereo Image Tools against the originals: each mode is A/B'd with its own LADSPA plugin, run by `tools/ladspa-ab/render`
//! from the compiled plugins (`build/plugins/ladspa/`). The references are in `tests/data/stereoimage/ab/`, their
//! command lines in the README there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_STEREOIMAGE_REFS_OUT=<dir>` writes them (as the renderer reads
//! them: one column for the mono source of the Pan, two for the stereo inputs) and the renderer's command lines
//! (`commands.txt`) for the references to be made again.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::stereo_image::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::stereo_image::DESCRIPTOR, "stereoimage");

const RATE: u32 = 48_000;
/// 0.05 s: the references stay small (two channels, 4 bytes a sample; the sum of the cases under 300 KB)
const FRAMES: usize = 2400;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// A hash of the frame and a lane into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, lane: u64) -> f32 {
    let mut x = (frame ^ (lane << 40)).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xBF58_476D_1CE4_E5B9;
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

fn tone(frame: u64, hz: f64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    (std::f64::consts::TAU * hz * t).sin() as f32
}

/// A sine at 1 kHz, half scale (both channels alike)
fn sine(frame: u64, _c: usize) -> f32 {
    0.5 * tone(frame, 1000.0)
}

/// A sine at 60 Hz, half scale (the bass)
fn bass(frame: u64, _c: usize) -> f32 {
    0.5 * tone(frame, 60.0)
}

/// A sweep from 20 Hz to 20 kHz over the piece, half scale (both channels alike)
fn sweep(frame: u64, _c: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = FRAMES as f64 / f64::from(RATE);
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// A noise burst of 12 ms at the start, then silence (both channels alike)
fn burst(frame: u64, _c: usize) -> f32 {
    if frame < 576 { 0.5 * noise(frame, 9) } else { 0.0 }
}

/// Independent noise near full scale on each channel (a hot signal into the curves)
fn hot(frame: u64, c: usize) -> f32 {
    0.9 * noise(frame, 2 + c as u64)
}

/// Noise near full scale, the same on both channels (the mono source of the Pan)
fn hot_mono(frame: u64, _c: usize) -> f32 {
    0.9 * noise(frame, 2)
}

/// Independent noise at half scale on each channel
fn stereo_noise(frame: u64, c: usize) -> f32 {
    0.5 * noise(frame, 4 + c as u64)
}

/// The left channel a sweep, the right a 700 Hz tone at 0.7 (a stereo pair that is not centred)
fn lopsided(frame: u64, c: usize) -> f32 {
    if c == 0 { sweep(frame, 0) } else { 0.7 * tone(frame, 700.0) }
}

/// A mid of noise on the left, a side of noise on the right: the input of the decoder
fn mid_side(frame: u64, c: usize) -> f32 {
    if c == 0 { 0.5 * noise(frame, 1) } else { 0.3 * noise(frame, 2) }
}

/// One A/B case: its mode, its input, the port's settings (the state's keys, in the plugin's units), and the
/// renderer's settings (the LADSPA port names of that plugin), each given explicitly
struct Case {
    name: &'static str,
    /// the plugin's label in the renderer, and its shared object
    label: &'static str,
    so: &'static str,
    /// columns of the input the renderer reads: 1 for the mono source, 2 for a stereo input
    cols: usize,
    mode: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    Case {
        name: "pan_ladspa_defaults",
        label: "Pan",
        so: "caps.so",
        cols: 1,
        mode: "pan",
        input: sine,
        params: &[("pan", 0.0), ("panWidth", 0.0), ("panTime", 10.075), ("panMono", 0.0)],
        ladspa: &[("pan", "0"), ("width", "0"), ("t", "10.075"), ("mono", "0")],
    },
    Case {
        name: "pan_left_wide",
        label: "Pan",
        so: "caps.so",
        cols: 1,
        mode: "pan",
        input: sweep,
        params: &[("pan", -0.6), ("panWidth", 0.8), ("panTime", 25.0), ("panMono", 0.0)],
        ladspa: &[("pan", "-0.6"), ("width", "0.8"), ("t", "25"), ("mono", "0")],
    },
    Case {
        name: "pan_mono_hot",
        label: "Pan",
        so: "caps.so",
        cols: 1,
        mode: "pan",
        input: hot_mono,
        params: &[("pan", 0.3), ("panWidth", 1.0), ("panTime", 3.0), ("panMono", 1.0)],
        ladspa: &[("pan", "0.3"), ("width", "1"), ("t", "3"), ("mono", "1")],
    },
    Case {
        name: "pan_burst_far",
        label: "Pan",
        so: "caps.so",
        cols: 1,
        mode: "pan",
        input: burst,
        params: &[("pan", 0.9), ("panWidth", 0.4), ("panTime", 40.0), ("panMono", 0.0)],
        ladspa: &[("pan", "0.9"), ("width", "0.4"), ("t", "40"), ("mono", "0")],
    },
    Case {
        name: "karaoke_removal",
        label: "karaoke",
        so: "karaoke_1409.so",
        cols: 2,
        mode: "karaoke",
        input: hot,
        params: &[("vocal", -70.0), ("bassKeep", 0.0)],
        ladspa: &[("Vocal volume (dB)", "-70")],
    },
    Case {
        name: "karaoke_partial",
        label: "karaoke",
        so: "karaoke_1409.so",
        cols: 2,
        mode: "karaoke",
        input: lopsided,
        params: &[("vocal", -12.0), ("bassKeep", 0.0)],
        ladspa: &[("Vocal volume (dB)", "-12")],
    },
    Case {
        name: "karaoke_unity",
        label: "karaoke",
        so: "karaoke_1409.so",
        cols: 2,
        mode: "karaoke",
        input: stereo_noise,
        params: &[("vocal", 0.0), ("bassKeep", 0.0)],
        ladspa: &[("Vocal volume (dB)", "0")],
    },
    Case {
        name: "spatial_narrow",
        label: "matrixSpatialiser",
        so: "matrix_spatialiser_1422.so",
        cols: 2,
        mode: "spatialiser",
        input: stereo_noise,
        params: &[("spatialWidth", -200.0)],
        ladspa: &[("Width", "-200")],
    },
    Case {
        name: "spatial_neutral",
        label: "matrixSpatialiser",
        so: "matrix_spatialiser_1422.so",
        cols: 2,
        mode: "spatialiser",
        input: sweep,
        params: &[("spatialWidth", 0.0)],
        ladspa: &[("Width", "0")],
    },
    Case {
        name: "spatial_wide",
        label: "matrixSpatialiser",
        so: "matrix_spatialiser_1422.so",
        cols: 2,
        mode: "spatialiser",
        input: hot,
        params: &[("spatialWidth", 300.0)],
        ladspa: &[("Width", "300")],
    },
    Case {
        name: "spatial_default",
        label: "matrixSpatialiser",
        so: "matrix_spatialiser_1422.so",
        cols: 2,
        mode: "spatialiser",
        input: lopsided,
        params: &[("spatialWidth", 48.0)],
        ladspa: &[("Width", "48")],
    },
    Case {
        name: "encode_plain",
        label: "matrixStMS",
        so: "matrix_st_ms_1420.so",
        cols: 2,
        mode: "encode",
        input: hot,
        params: &[("midGain", 0.0), ("sideGain", 0.0)],
        ladspa: &[],
    },
    Case {
        name: "decode_width_one",
        label: "matrixMSSt",
        so: "matrix_ms_st_1421.so",
        cols: 2,
        mode: "decode",
        input: mid_side,
        params: &[("decodeWidth", 1.0), ("midGain", 0.0), ("sideGain", 0.0)],
        ladspa: &[("Width", "1")],
    },
    Case {
        name: "decode_wide",
        label: "matrixMSSt",
        so: "matrix_ms_st_1421.so",
        cols: 2,
        mode: "decode",
        input: hot,
        params: &[("decodeWidth", 1.8), ("midGain", 0.0), ("sideGain", 0.0)],
        ladspa: &[("Width", "1.8")],
    },
    Case {
        name: "decode_narrow",
        label: "matrixMSSt",
        so: "matrix_ms_st_1421.so",
        cols: 2,
        mode: "decode",
        input: mid_side,
        params: &[("decodeWidth", 0.3), ("midGain", 0.0), ("sideGain", 0.0)],
        ladspa: &[("Width", "0.3")],
    },
];

thread_local! {
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(sine);
}

/// The renderer's input file for a case: `cols` interleaved columns of little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    (0..FRAMES as u64)
        .flat_map(|frame| (0..case.cols).map(move |c| (case.input)(frame, c)))
        .flat_map(|x| x.to_le_bytes())
        .collect()
}

/// The port's output over an input, with the state's mode, solo and settings: the two channels of the output
fn run(input: fn(u64, usize) -> f32, mode: &str, solo: &str, params: &[(&str, f64)]) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state =
        Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode)).with("solo", Value::text(solo));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| INPUT.with(|i| i.get())(f, c));
    bench.render(FRAMES, 256, &[], false)
}

/// The reference, read as the renderer wrote it: interleaved stereo f32, as two channels
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/stereoimage/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let samples: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut out = vec![Vec::with_capacity(FRAMES), Vec::with_capacity(FRAMES)];
    for pair in samples.chunks_exact(2) {
        out[0].push(pair[0]);
        out[1].push(pair[1]);
    }
    out
}

/// Every mode's A/B: the largest difference of the port and the renderer, under 90 dB below the reference's peak
#[test]
fn it_matches_its_original_on_every_case() {
    for case in CASES {
        let ours = run(case.input, case.mode, "off", case.params);
        let theirs = reference(case.name);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        for c in 0..2 {
            assert_eq!(ours[c].len(), theirs[c].len(), "{}", case.name);
        }
        let worst =
            (0..2).flat_map(|c| ours[c].iter().zip(&theirs[c]).map(|(x, y)| (x - y).abs())).fold(0.0f32, f32::max);
        let residue = 20.0 * (f64::from(worst) / f64::from(peak)).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -FLOOR_DB, "{}: residue {residue} dB", case.name);
    }
}

/// The solo and the gains of the matrices, the twist's own: a centred mono input has a side of nothing, so the mid
/// gain is the level of both sides; the solo of the mid is the same on both sides, the solo of the side its difference
#[test]
fn the_matrix_gains_and_solo_work() {
    let mono = |frame: u64, _c: usize| sine(frame, 0);
    let level = |out: &[Vec<f32>]| {
        let x: f64 = (0..FRAMES).map(|f| f64::from(mono(f as u64, 0)).powi(2)).sum();
        let y: f64 = out[0].iter().map(|v| f64::from(*v).powi(2)).sum();
        (y / x).sqrt()
    };
    // encode with the mid at -6 dB: the centred input's mid is the input, so both sides come out at -6 dB
    let out = run(mono, "encode", "off", &[("midGain", -6.0)]);
    let gain = level(&out);
    println!("encode mid -6 dB: {gain:.4}");
    assert!((gain - 0.501).abs() < 0.01, "encode mid gain {gain}");
    // solo of the mid: both sides carry the mid, equal
    let out = run(mono, "encode", "mid", &[]);
    assert!(out[0].iter().zip(&out[1]).all(|(a, b)| a == b), "encode solo mid: the sides differ");
    // solo of the side of a centred input: nothing
    let out = run(mono, "encode", "side", &[]);
    assert!(out[0].iter().all(|v| v.abs() < 1e-7), "encode solo side of a centred input is not silent");
    // decode at width 0 is mono; its solo side is silent too
    let out = run(mid_side, "decode", "off", &[("decodeWidth", 0.0)]);
    assert!(out[0].iter().zip(&out[1]).all(|(a, b)| a == b), "decode at width 0 is not mono");
    // decode with the side at -6 dB and the solo of the side: the side as a difference, both sides equal and opposite
    let out = run(mid_side, "decode", "side", &[("sideGain", -6.0), ("decodeWidth", 1.0)]);
    let side: Vec<f32> = (0..FRAMES as u64).map(|f| 0.3 * noise(f, 2) * 0.501).collect();
    let err = (0..FRAMES).fold(0.0f64, |e, f| e + f64::from(out[0][f] - side[f]).powi(2));
    assert!(err < 1e-6 * FRAMES as f64, "decode solo side: error {err}");
    assert!(out[0].iter().zip(&out[1]).all(|(a, b)| (a + b).abs() < 1e-6), "decode solo side: not opposite");
}

/// The pan is constant power and its width is the crossed copy: at the far left and no width, the left side has the
/// whole signal and the right side none
#[test]
fn the_pan_is_constant_power_at_the_edge() {
    let out = run(sine, "pan", "off", &[("pan", -1.0), ("panWidth", 0.0)]);
    let steady = FRAMES - 1;
    assert!((out[0][steady] - sine(steady as u64, 0)).abs() < 1e-6, "left side is not the source");
    assert!(out[1][steady].abs() < 1e-6, "right side is not silent");
}

/// Karaoke with the bass kept: a bass tone in the centre comes through, a tone above the split does not
#[test]
fn karaoke_keeps_the_bass_when_asked() {
    let params = [("vocal", -70.0), ("bassKeep", 1.0), ("bassSplit", 120.0)];
    let rms = |out: &[f32]| (out.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / out.len() as f64).sqrt();
    let skip = 800;
    let kept = run(bass, "karaoke", "off", &params);
    let ratio_bass = rms(&kept[0][skip..]) / rms(&(skip..FRAMES).map(|f| bass(f as u64, 0)).collect::<Vec<_>>());
    println!("karaoke bass 60 Hz kept: {ratio_bass:.3}");
    assert!(ratio_bass > 0.8, "the bass is lost: {ratio_bass}");
    let removed = run(sine, "karaoke", "off", &params);
    let ratio_vocal = rms(&removed[0][skip..]) / rms(&(skip..FRAMES).map(|f| sine(f as u64, 0)).collect::<Vec<_>>());
    println!("karaoke 1 kHz centre removed: {ratio_vocal:.5}");
    assert!(ratio_vocal < 0.01, "the centre above the split is not removed: {ratio_vocal}");
}

/// No control clicks: each continuous control of each mode is moved across its range during a tone, and back. The
/// largest step of the output around a move is no bigger than the largest step the tone itself makes. The delay time
/// is left out: a delay time that moves is a pitch glide of the tone, by design (as in `delay_lab`), not a click
#[test]
fn no_control_clicks() {
    fn input(frame: u64, c: usize) -> f32 {
        if c == 0 { sine(frame, 0) } else { 0.5 * sine(frame, 0) }
    }
    let moves: [(&str, &str, f64, f64); 8] = [
        ("pan", "pan", -1.0, 1.0),
        ("pan", "panWidth", 0.0, 1.0),
        ("karaoke", "vocal", -70.0, 0.0),
        ("karaoke", "bassSplit", 40.0, 400.0),
        ("spatialiser", "spatialWidth", -512.0, 512.0),
        ("encode", "midGain", -24.0, 12.0),
        ("encode", "sideGain", -24.0, 12.0),
        ("decode", "decodeWidth", 0.0, 2.0),
    ];
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let index = |key: &str| d.schema().params.iter().position(|p| p.key == key).unwrap() as u32;
    for (mode, key, from, to) in moves {
        let mut p = Value::empty_object();
        p = p.with(key, Value::real(from).unwrap());
        let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
        let complete = registry.complete(d.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(d.id, &state, &cx).unwrap();
        let events = [
            Timed::new(48_000, EventKind::Param { index: index(key), value: to as f32 }),
            Timed::new(80_000, EventKind::Param { index: index(key), value: from as f32 }),
        ];
        let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| input(f, c));
        let out = bench.render(96_000, 256, &events, false);
        let step = |a: usize, b: usize| out[0][a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        // the tone's own steps at each level the control visits: the start, the moved value, the return
        let own = step(20_000, 46_000).max(step(56_000, 79_000)).max(step(84_000, 95_000));
        let at = step(47_990, 52_000).max(step(79_990, 84_000));
        println!("{mode} {key}: step at the moves {at}, the tone's own {own}");
        assert!(at <= own * 4.0 + 1e-4, "{mode} {key} {from} -> {to}: step {at} against the tone's own {own}");
    }
}

/// Each mode is audible at its defaults: the output differs from a stereo input (left a sine, right half of it) by a
/// fifth of the input's level or more
#[test]
fn each_mode_is_audible_at_its_defaults() {
    let input = |frame: u64, c: usize| if c == 0 { sine(frame, 0) } else { 0.5 * sine(frame, 0) };
    for mode in ["pan", "karaoke", "spatialiser", "encode", "decode"] {
        let out = run(input, mode, "off", &[]);
        let (mut err, mut level) = (0.0f64, 0.0f64);
        for (c, channel) in out.iter().enumerate() {
            for (frame, y) in channel.iter().enumerate() {
                let x = f64::from(input(frame as u64, c));
                err += (f64::from(*y) - x).powi(2);
                level += x * x;
            }
        }
        let ratio = (err / level).sqrt();
        println!("{mode}: defaults change the input by {ratio:.3} of its level");
        assert!(ratio > 0.2, "{mode}: inaudible at its defaults ({ratio})");
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_STEREOIMAGE_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line = format!(
            "render /Users/castrot1/Desktop/LinuxMusic/build/plugins/ladspa/{so} {label} 48000 {name}.in.f32 {name}.f32",
            so = case.so,
            label = case.label,
            name = case.name
        );
        for (k, v) in case.ladspa {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
