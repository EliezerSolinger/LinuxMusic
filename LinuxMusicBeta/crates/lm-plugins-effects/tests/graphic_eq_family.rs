//! The graphic equaliser family against the originals: the port renders each case of `CASES`, and the references are
//! the LADSPA plugins themselves, run by `tools/ladspa-ab/render` from the compiled sets: `mbeq` (swh, mono) and
//! `Eq` / `Eq2x2` (CAPS, mono and stereo), in `tests/data/graphiceqfamily/ab/`, their command lines in the README there.
//! The residue must be at least 90 dB under the reference's peak, on every case. The solo and mid/side switches are the
//! port's own (no original has them): they are tested by their properties at the bottom of this file.
//!
//! The inputs are made here; `LM_GEQ_REFS_OUT=<dir>` writes them and the renderer's command lines (`commands.txt`) for
//! the references to be made again.

use std::cell::Cell;
use std::f64::consts::PI;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::graphic_eq_family::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::graphic_eq_family::DESCRIPTOR, "graphiceqfamily");

const RATE: u32 = 48_000;
/// 0.096 s, eighteen blocks of 256 frames: the references stay small (the sum of the cases under 300 KB)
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

/// Forty-eight tones between 30 Hz and 19 kHz (fixed frequencies and phases from the seed), faded in from silence, so
/// that no energy sits in the top bins of the mbeq's FFT, where the original is defective (see the header of the port)
fn tones(frame: u64, _ch: usize) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let mut sum = 0.0f64;
    for k in 0..48u64 {
        let f = 30.0 + 18_970.0 * f64::from(0.5 * noise(k, 7) + 0.5);
        let phase = f64::from(noise(k, 11)) * PI;
        sum += (std::f64::consts::TAU * f * t + phase).sin();
    }
    // a 50 ms fade in: an abrupt onset puts energy in the top bins, where the original is defective (the header)
    let fade = (frame as f64 / 2400.0).min(1.0);
    (0.05 * fade * sum) as f32
}

/// Continuous noise near full scale (a hot signal into the bands)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// One A/B case: its input, the port's settings (the state's keys, in dB or as the choice's key), and the renderer's
/// settings (the reference's port indices, each given explicitly, on top of the reference's defaults)
struct Case {
    name: &'static str,
    /// Stereo (the Eq2x2 reference) or one channel (the Eq or mbeq reference)
    channels: usize,
    input: fn(u64, usize) -> f32,
    /// The renderer's label and the keys of the port's own settings
    label: &'static str,
    mode: &'static str,
    params: &'static [(&'static str, f64)],
}

/// The unit's defaults (flat), which the cases start from
const MB_DEFAULTS: [f64; 15] = [0.0; 15];
const CP_DEFAULTS: [f64; 10] = [0.0; 10];

/// The mbeq's ports for a case: its defaults, then the case's own (the port index of each slider)
fn mb_ports(over: &[(usize, f64)]) -> Vec<(usize, f64)> {
    let mut out: Vec<(usize, f64)> = MB_DEFAULTS.iter().enumerate().map(|(i, v)| (i, *v)).collect();
    for (i, v) in over {
        out.retain(|(k, _)| k != i);
        out.push((*i, *v));
    }
    out
}

/// The CAPS (Eq / Eq2x2) ports for a case: the defaults on the ports `first`..`first+10`, then the case's own
fn cp_ports(first: usize, over: &[(usize, f64)]) -> Vec<(usize, f64)> {
    let mut out: Vec<(usize, f64)> = CP_DEFAULTS.iter().enumerate().map(|(i, v)| (first + i, *v)).collect();
    for (i, v) in over {
        out.retain(|(k, _)| k != i);
        out.push((*i, *v));
    }
    out
}

/// The cases, each with the renderer's ports: the reference's defaults and the case's own values, by port index
fn cases() -> Vec<(Case, Vec<(usize, f64)>)> {
    let mut v = Vec::new();
    // CAPS, stereo, against Eq2x2 (ports 2..11 are the bands)
    v.push((
        Case { name: "caps_defaults", channels: 2, input: burst, label: "Eq2x2", mode: "caps", params: &[] },
        cp_ports(2, &[]),
    ));
    v.push((
        Case {
            name: "caps_hot_sweep",
            channels: 2,
            input: sweep,
            label: "Eq2x2",
            mode: "caps",
            params: &[("cp31", 12.0), ("cp63", -24.0), ("cp250", 24.0), ("cp1000", -48.0), ("cp8000", 6.0)],
        },
        cp_ports(2, &[(2, 12.0), (3, -24.0), (5, 24.0), (7, -48.0), (10, 6.0)]),
    ));
    v.push((
        Case {
            name: "caps_hot_noise",
            channels: 2,
            input: hot,
            label: "Eq2x2",
            mode: "caps",
            params: &[("cp16000", 24.0), ("cp2000", -12.0), ("cp500", 9.0)],
        },
        cp_ports(2, &[(11, 24.0), (8, -12.0), (6, 9.0)]),
    ));
    // CAPS, one channel, against Eq (port 1..10 are the bands)
    v.push((
        Case { name: "caps_mono_defaults", channels: 1, input: hot, label: "Eq", mode: "caps", params: &[] },
        cp_ports(1, &[]),
    ));
    // mbeq, one channel (ports 0..14 are the bands)
    v.push((
        Case { name: "mb_defaults", channels: 1, input: tones, label: "mbeq", mode: "mbeq", params: &[] },
        mb_ports(&[]),
    ));
    v.push((
        Case {
            name: "mb_extremes",
            channels: 1,
            input: sweep,
            label: "mbeq",
            mode: "mbeq",
            params: &[("mb50", -70.0), ("mb1250", 30.0), ("mb10000", 30.0), ("mb3500", -20.0)],
        },
        mb_ports(&[(0, -70.0), (8, 30.0), (13, 30.0), (11, -20.0)]),
    ));
    // mbeq flat: every slider at 0 dB (the DC bin is zeroed, as in the original, so this is not an identity)
    v.push((
        Case {
            name: "mb_flat",
            channels: 1,
            input: sweep,
            label: "mbeq",
            mode: "mbeq",
            params: &[
                ("mb50", 0.0),
                ("mb100", 0.0),
                ("mb156", 0.0),
                ("mb220", 0.0),
                ("mb311", 0.0),
                ("mb440", 0.0),
                ("mb622", 0.0),
                ("mb880", 0.0),
                ("mb1250", 0.0),
                ("mb1750", 0.0),
                ("mb2500", 0.0),
                ("mb3500", 0.0),
                ("mb5000", 0.0),
                ("mb10000", 0.0),
                ("mb20000", 0.0),
            ],
        },
        mb_ports(&[
            (0, 0.0),
            (1, 0.0),
            (2, 0.0),
            (3, 0.0),
            (4, 0.0),
            (5, 0.0),
            (6, 0.0),
            (7, 0.0),
            (8, 0.0),
            (9, 0.0),
            (10, 0.0),
            (11, 0.0),
            (12, 0.0),
            (13, 0.0),
            (14, 0.0),
        ]),
    ));
    v
}

/// The case's input as the renderer reads it: interleaved little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 4 * case.channels);
    for frame in 0..FRAMES as u64 {
        for ch in 0..case.channels {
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

/// The port's output over the case's input, with the case's settings
fn port(case: &Case) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state =
        Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(case.mode)).with("ms", Value::text("lr"));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: case.channels as u16, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, case.channels, 0, |f, c, _| case_input_of(f, c));
    bench.render(FRAMES, 256, &[], false)
}

/// The references, read as the renderer wrote them: interleaved f32, split into the channels
fn reference(name: &str, channels: usize) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/graphiceqfamily/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut sides = vec![Vec::new(); channels];
    for frame in floats.chunks_exact(channels) {
        for (c, x) in frame.iter().enumerate() {
            sides[c].push(*x);
        }
    }
    sides
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the reference's peak
#[test]
fn it_matches_the_originals_on_every_case() {
    let mut failed = Vec::new();
    for (case, _) in cases() {
        INPUT.with(|i| i.set(case.input));
        let mut ours = port(&case);
        // the mbeq's overlap-add scale: the port's 2/3 against the original's 0.9186162 (see the port's header)
        if case.mode == "mbeq" {
            let k = 0.9186162f32 * 1.5;
            for c in &mut ours {
                for x in c.iter_mut() {
                    *x *= k;
                }
            }
        }
        let theirs = reference(case.name, case.channels);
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
        if residue >= -FLOOR_DB {
            failed.push(format!("{}: residue {residue:.1} dB", case.name));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("; "));
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_GEQ_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for (case, ports) in cases() {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(&case)).unwrap();
        let mut line = format!("render <lib.so> {} 48000 {name}.in.f32 {name}.f32", case.label, name = case.name);
        for (k, v) in &ports {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

// ----------------------------------------------------------------------------------------------------------------------
// The port's own switches (the originals have none of these): the properties they must keep

/// The port's output on a stereo channel of `channels` with the state's keys, over `input`
fn run_state(state: Value, channels: usize, input: fn(u64, usize) -> f32) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: channels as u16, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, channels, 0, |f, c, _| case_input_of(f, c));
    bench.render(FRAMES, 256, &[], false)
}

/// The state with a mode, a mid/side choice and numeric knobs over the defaults
fn state(mode: &str, ms: &str, knobs: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in knobs {
        p = p.with(key, Value::real(*value).unwrap());
    }
    Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode)).with("ms", Value::text(ms))
}

/// The faded multitone on each side, the right side a little later (so the sides differ)
fn stereo_tones(frame: u64, ch: usize) -> f32 {
    tones(frame + 37 * ch as u64, 0)
}

/// The left and right of a case with the two sides apart: a moderate noise on each side
fn stereo_noise(frame: u64, ch: usize) -> f32 {
    0.4 * noise(frame, ch + 3)
}

fn rms(a: &[f32]) -> f32 {
    (a.iter().map(|x| x * x).sum::<f32>() / a.len().max(1) as f32).sqrt()
}

/// A 1 kHz sine at 0.3 on both sides: inside the band where both graphics are flat
fn sine_1k(frame: u64, _ch: usize) -> f32 {
    (0.3 * (std::f64::consts::TAU * 1000.0 * frame as f64 / f64::from(RATE)).sin()) as f32
}

/// Every mode passes the signal at its defaults: the graphic starts flat, so a 1 kHz sine comes out at its level within
/// 0.5 dB (the CAPS graphic is flat to 0.4 dB below 8 kHz in the original; the mbeq is unity), once the mbeq's latency is
/// taken off; and it is not silent
#[test]
fn every_mode_passes_the_signal_at_its_defaults() {
    const STEADY: std::ops::Range<usize> = 1000..4000;
    for (mode, lag) in [("mbeq", 768usize), ("caps", 0usize)] {
        INPUT.with(|i| i.set(sine_1k));
        let out = run_state(state(mode, "lr", &[]), 2, sine_1k);
        let kept: Vec<f32> = STEADY.map(|f| out[0][f]).collect();
        let input: Vec<f32> = STEADY.map(|f| sine_1k((f - lag) as u64, 0)).collect();
        let gain = 20.0 * f64::from(rms(&kept) / rms(&input)).log10();
        assert!(rms(&kept) > 0.05, "{mode}: silent at its defaults");
        assert!(gain.abs() < 0.5, "{mode}: flat defaults change a 1 kHz sine by {gain:.2} dB");
    }
}

/// Moving a slider changes the response: a +12 dB boost on one band makes the output differ from the flat one by
/// more than -20 dB of its level (the slider is the graphic's own band, `mb1250` and `cp1000`)
#[test]
fn moving_a_slider_changes_the_response() {
    for (mode, key) in [("mbeq", "mb1250"), ("caps", "cp1000")] {
        let flat = run_state(state(mode, "lr", &[]), 2, stereo_noise);
        let moved = run_state(state(mode, "lr", &[(key, 12.0)]), 2, stereo_noise);
        let diff: Vec<f32> = (0..FRAMES).map(|f| moved[0][f] - flat[0][f]).collect();
        let change = 20.0 * f64::from(rms(&diff) / rms(&flat[0])).log10();
        assert!(change > -20.0, "{mode} {key}: moving it changes the sound by only {change:.1} dB");
    }
}

/// The latency: the FFT's overlap-add (768 samples) for mbeq, none for the CAPS graphic
#[test]
fn the_latency_is_the_mode_s() {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    for (mode, want) in [("mbeq", 768u32), ("caps", 0u32)] {
        let st = state(mode, "lr", &[]);
        let complete = registry.complete(DESCRIPTOR.id, &st).unwrap();
        let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(DESCRIPTOR.id, &st, &cx).unwrap();
        assert_eq!(processor.latency(), want, "{mode}");
    }
}

fn tone_right(frame: u64, _ch: usize) -> f32 {
    stereo_tones(frame, 1)
}

fn tone_left(frame: u64, _ch: usize) -> f32 {
    stereo_tones(frame, 0)
}

fn tone_mid(frame: u64, _ch: usize) -> f32 {
    0.5 * (stereo_tones(frame, 0) + stereo_tones(frame, 1))
}

fn tone_side(frame: u64, _ch: usize) -> f32 {
    0.5 * (stereo_tones(frame, 0) - stereo_tones(frame, 1))
}

/// The mbeq on each switch is the mono engine on the signal it works on: the left and right are each the engine on
/// their side (`lr`); on `mid` the mid goes through the engine and the side passes at once, on `side` the reverse
#[test]
fn the_mbeq_switches_route_the_engine_as_said() {
    let flat: Vec<(&str, f64)> = MB_FLAT.to_vec();
    let stereo = |ms: &str| run_state(state("mbeq", ms, &flat), 2, stereo_tones);
    let mono = |input: fn(u64, usize) -> f32| run_state(state("mbeq", "lr", &flat), 1, input);
    let lr = stereo("lr");
    let (left, right) = (mono(tone_left), mono(tone_right));
    let mid = stereo("mid");
    let (m_engine, s_in) = (mono(tone_mid), tone_side);
    let side = stereo("side");
    let (s_engine, m_in) = (mono(tone_side), tone_mid);
    for f in 0..FRAMES {
        assert!((lr[0][f] - left[0][f]).abs() < 1e-6, "lr left at {f}");
        assert!((lr[1][f] - right[0][f]).abs() < 1e-6, "lr right at {f}");
        let (sum, diff) = (0.5 * (mid[0][f] + mid[1][f]), 0.5 * (mid[0][f] - mid[1][f]));
        assert!((sum - m_engine[0][f]).abs() < 1e-5, "mid engine at {f}");
        assert!((diff - s_in(f as u64, 0)).abs() < 1e-5, "mid passes the side at {f}");
        let (sum, diff) = (0.5 * (side[0][f] + side[1][f]), 0.5 * (side[0][f] - side[1][f]));
        assert!((sum - m_in(f as u64, 0)).abs() < 1e-5, "side passes the mid at {f}");
        assert!((diff - s_engine[0][f]).abs() < 1e-5, "side engine at {f}");
    }
}

const MB_FLAT: [(&str, f64); 15] = [
    ("mb50", 0.0),
    ("mb100", 0.0),
    ("mb156", 0.0),
    ("mb220", 0.0),
    ("mb311", 0.0),
    ("mb440", 0.0),
    ("mb622", 0.0),
    ("mb880", 0.0),
    ("mb1250", 0.0),
    ("mb1750", 0.0),
    ("mb2500", 0.0),
    ("mb3500", 0.0),
    ("mb5000", 0.0),
    ("mb10000", 0.0),
    ("mb20000", 0.0),
];

/// Mid versus side on the same boost: the mid switch leaves the side alone and the side switch leaves the mid alone
#[test]
fn mid_and_side_work_on_their_own_signal() {
    let boost: Vec<(&str, f64)> = vec![("cp1000", 12.0)];
    let mid = run_state(state("caps", "mid", &boost), 2, stereo_noise);
    let side = run_state(state("caps", "side", &boost), 2, stereo_noise);
    for f in 2000..FRAMES {
        let (l, r) = (stereo_noise(f as u64, 0), stereo_noise(f as u64, 1));
        let (m, s) = (0.5 * (l + r), 0.5 * (l - r));
        // mid switch: the sides' difference is kept (S passes), the sum changes
        assert!(((mid[0][f] - mid[1][f]) - 2.0 * s).abs() < 1e-5);
        // side switch: the sum is kept (M passes)
        assert!(((side[0][f] + side[1][f]) - 2.0 * m).abs() < 1e-5);
    }
    let changed = (2000..FRAMES)
        .any(|f| ((mid[0][f] + mid[1][f]) - (stereo_noise(f as u64, 0) + stereo_noise(f as u64, 1))).abs() > 1e-3);
    assert!(changed, "the mid switch does not change the mid");
}

/// Soloing every band is the same sound as no solo: the solos only keep the soloed bands in the sum
#[test]
fn soloing_every_band_is_the_same_sound() {
    let mut solos: Vec<(&str, f64)> = Vec::new();
    for k in CP_KEYS_ALL {
        solos.push((k, 1.0));
    }
    let plain = run_state(state("caps", "lr", &[]), 2, stereo_noise);
    let soloed = run_state(state("caps", "lr", &solos), 2, stereo_noise);
    let worst = (0..FRAMES).fold(0.0f32, |m, f| m.max((plain[0][f] - soloed[0][f]).abs()));
    assert!(worst < 1e-6, "{worst}");
}

const CP_KEYS_ALL: [&str; 10] = [
    "cpSolo31",
    "cpSolo63",
    "cpSolo125",
    "cpSolo250",
    "cpSolo500",
    "cpSolo1000",
    "cpSolo2000",
    "cpSolo4000",
    "cpSolo8000",
    "cpSolo16000",
];
