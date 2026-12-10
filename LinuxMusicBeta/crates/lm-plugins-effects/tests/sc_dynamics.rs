//! SC Series Dynamics: the contract, and the A/B against the swh originals (`tools/ladspa-ab`, the compiled plugins of
//! `build/plugins/ladspa`; the references in `tests/data/scdynamics/ab/`, their renderer command lines in its README).
//! The inputs are made here by the functions below; `LM_SCDYN_REFS_OUT=<dir>` writes them, and the renderer's command
//! lines, for the references to be made again.
//!
//! The renderer takes every control the mode has from the case's settings (the defaults of the schema with the case's
//! changes on top), since the LADSPA hints differ from the schema's defaults for some ports. Its audio inputs are in port
//! order: a keyed mode's key first, then the input (mono: one channel; stereo: L and R). A mono mode's port is fed the
//! same signal on both sides, and the reference is its one channel.

lm_plugin::contract_tests!(lm_plugins_effects::sc_dynamics::DESCRIPTOR, "scdynamics");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::sc_dynamics::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// 0.0625 s: the references stay small (at most 252 KB in all)
const FRAMES: usize = 3000;

type Signal = fn(u64, usize) -> f32;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

fn secs(frame: u64) -> f32 {
    frame as f32 / RATE as f32
}

/// A noise burst of 25 ms, then silence (the attack shows, and the release)
fn burst_mono(frame: u64, _ch: usize) -> f32 {
    if frame < 1200 { 0.6 * noise(frame, 0) } else { 0.0 }
}

/// Continuous noise near full scale on each side, different on the two (a hot signal, over every threshold)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch + 5)
}

fn hot_mono(frame: u64, _ch: usize) -> f32 {
    0.9 * noise(frame, 0)
}

/// The hot signal's magnitude: a non-negative signal (SC4m's peak follower is the same on it as the original's)
fn rectified_mono(frame: u64, _ch: usize) -> f32 {
    (0.9 * noise(frame, 0)).abs()
}

/// A steady tone, loud enough to be over the threshold of the keyed cases
fn tone_mono(frame: u64, _ch: usize) -> f32 {
    0.5 * (std::f32::consts::TAU * 700.0 * secs(frame)).sin()
}

/// Loud, then quiet: the expander and the Dyson compressor's gain have both a loud and a quiet part to work on
fn gated(frame: u64, ch: usize) -> f32 {
    noise(frame, ch + 11) * if frame < 1500 { 0.8 } else { 0.04 }
}

fn gated_mono(frame: u64, _ch: usize) -> f32 {
    noise(frame, 0) * if frame < 1500 { 0.8 } else { 0.04 }
}

/// A key: a tone in the middle, silence around (mono)
fn key_burst(frame: u64, _ch: usize) -> f32 {
    if (500..1800).contains(&frame) { 0.8 * (std::f32::consts::TAU * 2000.0 * secs(frame)).sin() } else { 0.0 }
}

/// A key of continuous noise (mono)
fn key_noise(frame: u64, _ch: usize) -> f32 {
    0.6 * noise(frame, 21)
}

/// One A/B case: the mode (its key), the input, the key (mono, if any), whether the input is stereo, and the settings
/// that change from the defaults (the state's keys)
struct Case {
    name: &'static str,
    mode: &'static str,
    input: Signal,
    key: Option<Signal>,
    stereo: bool,
    params: &'static [(&'static str, f64)],
}

/// Every control at the originals' values (the LADSPA defaults the references were rendered with): each case has all of
/// them explicitly, its own changes on top. The schema's defaults (the unit's own) are tested apart.
const DEFAULTS: &[(&str, f64)] = &[
    ("attack", 101.125),
    ("release", 401.0),
    ("threshold", 0.0),
    ("ratio", 1.0),
    ("knee", 3.25),
    ("makeup", 0.0),
    ("rmsPeak", 0.0),
    ("chainBalance", 0.0),
    ("attenuation", 0.0),
    ("peakLimit", 0.0),
    ("dysonRelease", 0.25),
    ("fastRatio", 0.5),
    ("slowRatio", 0.5),
];

const CASES: &[Case] = &[
    Case { name: "sc1_ramp", mode: "sc1", input: burst_mono, key: None, stereo: false, params: &[] },
    Case {
        name: "sc1_bite",
        mode: "sc1",
        input: hot_mono,
        key: None,
        stereo: false,
        params: &[
            ("threshold", -20.0),
            ("ratio", 4.0),
            ("attack", 5.0),
            ("release", 50.0),
            ("knee", 3.0),
            ("makeup", 6.0),
        ],
    },
    Case {
        name: "sc2_key",
        mode: "sc2",
        input: tone_mono,
        key: Some(key_burst),
        stereo: false,
        params: &[
            ("threshold", -24.0),
            ("ratio", 6.0),
            ("attack", 2.0),
            ("release", 60.0),
            ("knee", 4.0),
            ("makeup", 3.0),
        ],
    },
    Case {
        name: "sc2_noisekey",
        mode: "sc2",
        input: hot_mono,
        key: Some(key_noise),
        stereo: false,
        params: &[
            ("threshold", -18.0),
            ("ratio", 3.0),
            ("attack", 10.0),
            ("release", 120.0),
            ("knee", 2.0),
            ("makeup", 2.0),
        ],
    },
    Case {
        name: "sc3_linked",
        mode: "sc3",
        input: hot,
        key: Some(key_noise),
        stereo: true,
        params: &[
            ("threshold", -20.0),
            ("ratio", 4.0),
            ("attack", 3.0),
            ("release", 40.0),
            ("knee", 3.0),
            ("makeup", 3.0),
            ("chainBalance", 0.5),
        ],
    },
    Case {
        // the balance at rest: the key is not heard (the original's key term is 0)
        name: "sc3_nokey",
        mode: "sc3",
        input: hot,
        key: Some(key_burst),
        stereo: true,
        params: &[
            ("threshold", -20.0),
            ("ratio", 4.0),
            ("attack", 3.0),
            ("release", 40.0),
            ("knee", 3.0),
            ("makeup", 3.0),
        ],
    },
    Case {
        name: "sc4_bite",
        mode: "sc4",
        input: hot,
        key: None,
        stereo: true,
        params: &[
            ("threshold", -20.0),
            ("ratio", 6.0),
            ("attack", 4.0),
            ("release", 60.0),
            ("knee", 3.0),
            ("makeup", 4.0),
        ],
    },
    Case {
        name: "sc4_fast_peak",
        mode: "sc4",
        input: hot,
        key: None,
        stereo: true,
        params: &[
            ("threshold", -18.0),
            ("ratio", 8.0),
            ("attack", 1.5),
            ("release", 30.0),
            ("knee", 2.0),
            ("makeup", 3.0),
            ("rmsPeak", 1.0),
        ],
    },
    Case {
        name: "sc4_mix",
        mode: "sc4",
        input: gated,
        key: None,
        stereo: true,
        params: &[
            ("threshold", -24.0),
            ("ratio", 3.0),
            ("attack", 6.0),
            ("release", 90.0),
            ("knee", 4.0),
            ("makeup", 2.0),
            ("rmsPeak", 0.4),
        ],
    },
    Case {
        name: "sc4m_bite",
        mode: "sc4m",
        input: hot_mono,
        key: None,
        stereo: false,
        params: &[
            ("threshold", -20.0),
            ("ratio", 6.0),
            ("attack", 4.0),
            ("release", 60.0),
            ("knee", 3.0),
            ("makeup", 4.0),
        ],
    },
    Case {
        name: "sc4m_peak_rect",
        mode: "sc4m",
        input: rectified_mono,
        key: None,
        stereo: false,
        params: &[
            ("threshold", -20.0),
            ("ratio", 6.0),
            ("attack", 4.0),
            ("release", 60.0),
            ("knee", 3.0),
            ("makeup", 4.0),
            ("rmsPeak", 0.6),
        ],
    },
    Case {
        name: "se4_expand",
        mode: "se4",
        input: gated,
        key: None,
        stereo: true,
        params: &[
            ("threshold", -20.0),
            ("ratio", 4.0),
            ("attack", 3.0),
            ("release", 50.0),
            ("knee", 3.0),
            ("attenuation", -6.0),
            ("rmsPeak", 0.3),
        ],
    },
    Case { name: "dyson_default", mode: "dyson", input: hot_mono, key: None, stereo: false, params: &[] },
    Case {
        name: "dyson_slow03",
        mode: "dyson",
        input: gated_mono,
        key: None,
        stereo: false,
        params: &[("peakLimit", -6.0), ("dysonRelease", 0.1), ("fastRatio", 0.3), ("slowRatio", 0.3)],
    },
    Case {
        name: "dyson_slow08",
        mode: "dyson",
        input: hot_mono,
        key: None,
        stereo: false,
        params: &[("peakLimit", -3.0), ("dysonRelease", 0.05), ("fastRatio", 0.6), ("slowRatio", 0.8)],
    },
];

/// The renderer's label and library of each mode (the library file in `build/plugins/ladspa`)
fn label_and_library(mode: &str) -> (&'static str, &'static str) {
    match mode {
        "sc1" => ("sc1", "sc1_1425"),
        "sc2" => ("sc2", "sc2_1426"),
        "sc3" => ("sc3", "sc3_1427"),
        "sc4" => ("sc4", "sc4_1882"),
        "sc4m" => ("sc4m", "sc4m_1916"),
        "se4" => ("se4", "se4_1883"),
        "dyson" => ("dysonCompress", "dyson_compress_1403"),
        other => panic!("no mode {other}"),
    }
}

/// The renderer's name of each control (the LADSPA port's name as the plugin declares it), for the ports of the mode
fn ladspa_name(key: &str) -> &'static str {
    match key {
        "attack" => "Attack time (ms)",
        "release" => "Release time (ms)",
        "threshold" => "Threshold level (dB)",
        "ratio" => "Ratio (1:n)",
        "knee" => "Knee radius (dB)",
        "makeup" => "Makeup gain (dB)",
        "rmsPeak" => "RMS/peak",
        "chainBalance" => "Chain balance",
        "attenuation" => "Attenuation (dB)",
        "peakLimit" => "Peak limit (dB)",
        "dysonRelease" => "Release time (s)",
        "fastRatio" => "Fast compression ratio",
        "slowRatio" => "Compression ratio",
        other => panic!("no port for {other}"),
    }
}

/// The controls each mode has (the keys of the state, in the renderer's port order)
fn controls_of(mode: &str) -> &'static [&'static str] {
    match mode {
        "sc1" | "sc2" => &["attack", "release", "threshold", "ratio", "knee", "makeup"],
        "sc3" => &["attack", "release", "threshold", "ratio", "knee", "makeup", "chainBalance"],
        "sc4" | "sc4m" => &["attack", "release", "threshold", "ratio", "knee", "makeup", "rmsPeak"],
        "se4" => &["attack", "release", "threshold", "ratio", "knee", "attenuation", "rmsPeak"],
        "dyson" => &["peakLimit", "dysonRelease", "fastRatio", "slowRatio"],
        other => panic!("no mode {other}"),
    }
}

/// The complete settings of a case: the defaults with the case's own on top
fn settings(case: &Case) -> Vec<(&'static str, f64)> {
    let mut params: Vec<(&'static str, f64)> = DEFAULTS.to_vec();
    for &(k, v) in case.params {
        params.retain(|(name, _)| *name != k);
        params.push((k, v));
    }
    params
}

/// The renderer's arguments of a case: the mode's controls, from the settings
fn renderer_settings(case: &Case) -> Vec<(String, String)> {
    let params = settings(case);
    controls_of(case.mode)
        .iter()
        .map(|key| {
            let value = params.iter().find(|(k, _)| k == key).expect("a setting").1;
            (ladspa_name(key).to_string(), format!("{value}"))
        })
        .collect()
}

/// The case's input file as the renderer reads it: a keyed mode's key (mono) first, then L R (stereo) or the mono input
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 16);
    for frame in 0..FRAMES as u64 {
        if let Some(key) = case.key {
            out.extend_from_slice(&key(frame, 0).to_le_bytes());
        }
        let channels = if case.stereo { 2 } else { 1 };
        for ch in 0..channels {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
    }
    out
}

thread_local! {
    static INPUT: std::cell::Cell<Signal> = std::cell::Cell::new(burst_mono);
    static KEY: std::cell::Cell<Signal> = std::cell::Cell::new(key_burst);
}

fn input_of(frame: u64, ch: usize, _: u32) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

fn key_of(frame: u64, ch: usize, _: u32) -> f32 {
    KEY.with(|i| i.get())(frame, ch)
}

/// The port's output over the case's input, both sides (a mono case is fed the same signal on both), with the key
/// (or without it); the channels as the port has them
fn port_with(case: &Case, key: Option<Signal>) -> Vec<Vec<f32>> {
    run_port(case, key, &[], FRAMES)
}

/// [`port_with`] with parameter events during the render, over `frames` frames
fn run_port(case: &Case, key: Option<Signal>, events: &[Timed], frames: usize) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (k, value) in settings(case) {
        p = p.with(k, Value::real(value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(case.mode));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(case.input));
    if let Some(k) = key {
        KEY.with(|c| c.set(k));
    }
    let mut bench = Bench::effect_keyed(processor, spec, 2, 0, input_of, key.map(|_| key_of as _));
    bench.render(frames, 256, events, false)
}

fn port(case: &Case) -> Vec<Vec<f32>> {
    port_with(case, case.key)
}

/// The references, read as the renderer wrote them: interleaved f32, `outs` channels
fn reference(name: &str, outs: usize) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/data/scdynamics/ab/{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let flat: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut chans = vec![Vec::with_capacity(flat.len() / outs); outs];
    for frame in flat.chunks_exact(outs) {
        for (ch, v) in frame.iter().enumerate() {
            chans[ch].push(*v);
        }
    }
    chans
}

/// The number of channels the renderer writes for a mode
fn outputs_of(mode: &str) -> usize {
    match mode {
        "sc3" | "sc4" | "se4" => 2,
        _ => 1,
    }
}

/// The largest difference between the port and the reference, over the channels the reference has (a mono reference
/// is the port's first side: a mono mode's two sides are the same signal)
fn worst_difference(ours: &[Vec<f32>], theirs: &[Vec<f32>]) -> f32 {
    let mut worst = 0.0f32;
    for (a, b) in ours.iter().zip(theirs) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            worst = worst.max((x - y).abs());
        }
    }
    worst
}

/// The A/B of every case: the largest difference of the port and the original, under 90 dB below the reference's peak
#[test]
fn it_matches_the_swh_originals_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case.name, outputs_of(case.mode));
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.005, "{}: the reference is silent", case.name);
        let worst = worst_difference(&ours[..theirs.len()], &theirs);
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

/// The key is the detector of a keyed mode: a routed key changes what SC2 does, and SC3 at a chain balance of 0 does
/// not hear it
#[test]
fn the_key_is_the_detector_of_the_keyed_modes() {
    let sc2 = CASES.iter().find(|c| c.name == "sc2_key").unwrap();
    let keyed = port(sc2);
    let own = port_with(sc2, None);
    assert!(worst_difference(&keyed, &own) > 0.01, "the key changes SC2");
    let sc3 = CASES.iter().find(|c| c.name == "sc3_nokey").unwrap();
    let with_key = port(sc3);
    let without = port_with(sc3, None);
    assert_eq!(with_key, without, "SC3 at chain balance 0 does not hear its key");
}

/// A steady tone well under the threshold, and one well over it (SE4's gain above it is the slope `ratio / (ratio - 1)`
/// dB per dB from the threshold): the quiet one comes out at the attenuation, the loud one far below it
fn steady_quiet(frame: u64, _ch: usize) -> f32 {
    0.01 * (std::f32::consts::TAU * 440.0 * secs(frame)).sin()
}

fn steady_loud(frame: u64, _ch: usize) -> f32 {
    0.7 * (std::f32::consts::TAU * 440.0 * secs(frame)).sin()
}

#[test]
fn se4_pulls_what_is_over_its_threshold_down_by_its_slope() {
    let gain_db = |input: Signal| {
        let case = Case {
            name: "se4_steady",
            mode: "se4",
            input,
            key: None,
            stereo: true,
            params: &[
                ("threshold", -20.0),
                ("ratio", 4.0),
                ("attack", 3.0),
                ("release", 50.0),
                ("knee", 3.0),
                ("attenuation", -6.0),
                ("rmsPeak", 0.0),
            ],
        };
        let out = port(&case);
        let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
        let tail = FRAMES - 1000;
        let sig: Vec<f32> = (tail..FRAMES).map(|f| input(f as u64, 0)).collect();
        20.0 * (rms(&out[0][tail..]) / rms(&sig)).log10()
    };
    let quiet = gain_db(steady_quiet);
    let loud = gain_db(steady_loud);
    assert!((quiet + 6.0).abs() < 0.5, "under the knee: the attenuation, {quiet} dB");
    assert!(loud < quiet - 15.0, "over the threshold: pulled down by the slope, loud {loud} dB, quiet {quiet} dB");
}

/// The Dyson compressor's delay line is its look-ahead: the port reports it as its latency
#[test]
fn the_dyson_reports_its_delay_line() {
    let case = CASES.iter().find(|c| c.name == "dyson_default").unwrap();
    let out = port(case);
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object().with("mode", Value::text(case.mode));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    assert_eq!(processor.latency(), 999);
    assert!(out[0].iter().all(|x| x.is_finite()), "finite output");
}

/// A NaN and an infinity in the middle of a hot noise: no mode's output goes non-finite, and the sound comes back after
/// them (a NaN would otherwise sit in the running sums until the next reset)
fn non_finite_in_the_middle(frame: u64, ch: usize) -> f32 {
    match frame {
        1000 => f32::NAN,
        1001 => f32::INFINITY,
        _ => hot(frame, ch),
    }
}

#[test]
fn a_non_finite_sample_does_not_outlive_itself() {
    for mode in ["sc1", "sc2", "sc3", "sc4", "sc4m", "se4", "dyson"] {
        let case = Case {
            name: "non_finite",
            mode,
            input: non_finite_in_the_middle,
            key: None,
            stereo: mode != "dyson",
            params: &[("threshold", -20.0), ("ratio", 4.0)],
        };
        let out = port(&case);
        assert!(out.iter().all(|ch| ch.iter().all(|x| x.is_finite())), "{mode}: finite output");
        let tail = &out[0][1500..];
        let rms = (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt();
        assert!(rms > 0.01, "{mode}: the sound comes back after the non-finite samples, rms {rms}");
    }
}

const MAKEUP_LOW: &[(&str, f64)] = &[("makeup", 0.0)];
const MAKEUP_HIGH: &[(&str, f64)] = &[("makeup", 12.0)];
const ATTENUATION_LOW: &[(&str, f64)] = &[("attenuation", 0.0)];
const ATTENUATION_HIGH: &[(&str, f64)] = &[("attenuation", -12.0)];
const THRESHOLD_LOW: &[(&str, f64)] = &[("attack", 1.5), ("ratio", 4.0), ("threshold", -30.0)];
const THRESHOLD_HIGH: &[(&str, f64)] = &[("attack", 1.5), ("ratio", 4.0), ("threshold", -10.0)];
const RATIO_LOW: &[(&str, f64)] = &[("attack", 1.5), ("threshold", -20.0), ("ratio", 2.0)];
const RATIO_HIGH: &[(&str, f64)] = &[("attack", 1.5), ("threshold", -20.0), ("ratio", 8.0)];
const KNEE_LOW: &[(&str, f64)] = &[("attack", 1.5), ("threshold", -6.0), ("ratio", 20.0), ("knee", 1.0)];
const KNEE_HIGH: &[(&str, f64)] = &[("attack", 1.5), ("threshold", -6.0), ("ratio", 20.0), ("knee", 10.0)];

/// A steady half-scale DC: no ripple in the detectors, so a turned control's own motion is all there is to see
fn dc_half(_frame: u64, _ch: usize) -> f32 {
    0.5
}

/// A control turned during a steady input glides: over the glide the largest sample step is at most twice its mean (a
/// smoothstep's is 1.5 times; a click would be one large step), and the two settings differ audibly
fn assert_turn_glides(mode: &'static str, index: u32, low: &'static [(&'static str, f64)], high: &'static [(&'static str, f64)]) {
    const AT: u64 = 9000;
    const LONG: usize = 12_000;
    const GLIDE: f32 = 240.0;
    let case = |params: &'static [(&'static str, f64)]| Case { name: "glide", mode, input: dc_half, key: None, stereo: false, params };
    let low_out = run_port(&case(low), None, &[], LONG);
    let high_out = run_port(&case(high), None, &[], LONG);
    let value = high[high.len() - 1].1 as f32;
    let events = [Timed::new(AT, EventKind::Param { index, value })];
    let swept = run_port(&case(low), None, &events, LONG);
    let y = &swept[0];
    // in dB: the gains are linear in the glided settings' dB, so the smooth shape is in the dB (in amplitude the steps grow
    // with the gain, which is not a click)
    let db = |v: f32| 20.0 * (v / 0.5).log10();
    let (start, end) = (db(y[8999]), db(y[9300]));
    assert!((end - start).abs() > 1.0, "{mode} parameter {index}: the settings differ by {} dB", (end - start).abs());
    assert!((y[8999] - low_out[0][8999]).abs() < 1e-5, "{mode} {index}: the turn starts at the low setting");
    assert!((y[9300] - high_out[0][9300]).abs() < 1e-5, "{mode} {index}: the turn ends at the high setting");
    let mean_step = (end - start).abs() / GLIDE;
    let max_step = y[8950..9400].windows(2).map(|w| (db(w[1]) - db(w[0])).abs()).fold(0.0f32, f32::max);
    assert!(max_step <= 2.0 * mean_step, "{mode} parameter {index}: the largest step {max_step} dB, the mean {mean_step} dB");
}

/// The makeup (SC4) and the attenuation (SE4) turned: they glide
#[test]
fn a_turned_makeup_or_attenuation_glides() {
    assert_turn_glides("sc4", 5, MAKEUP_LOW, MAKEUP_HIGH);
    assert_turn_glides("se4", 8, ATTENUATION_LOW, ATTENUATION_HIGH);
}

/// The threshold, the ratio and the knee turned (SC4, with an instant attack, so that the curve moves the gain at once):
/// they glide too, sample by sample along the curve
#[test]
fn a_turned_threshold_ratio_or_knee_glides() {
    assert_turn_glides("sc4", 2, THRESHOLD_LOW, THRESHOLD_HIGH);
    assert_turn_glides("sc4", 3, RATIO_LOW, RATIO_HIGH);
    assert_turn_glides("sc4", 4, KNEE_LOW, KNEE_HIGH);
}

/// The port at the schema's defaults (only the mode given): every mode is audible on a hot signal, the gain changing
/// by more than half a dB over the tail
#[test]
fn each_mode_is_audible_at_its_defaults() {
    let modes = ["sc1", "sc2", "sc3", "sc4", "sc4m", "se4", "dyson"];
    for mode in modes {
        let d = &DESCRIPTOR;
        let registry = Registry::new(&[d]).unwrap();
        let state = Value::empty_object().with("mode", Value::text(mode));
        let complete = registry.complete(d.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(d.id, &state, &cx).unwrap();
        INPUT.with(|i| i.set(hot_mono));
        let mut bench = Bench::effect_keyed(processor, spec, 2, 0, input_of, None);
        let out = bench.render(FRAMES, 256, &[], false);
        assert!(out.iter().all(|ch| ch.iter().all(|x| x.is_finite())), "{mode}: finite");
        let tail = 1500..FRAMES;
        let input: Vec<f32> = tail.clone().map(|f| hot_mono(f as u64, 0)).collect();
        let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
        let gain_db = 20.0 * (rms(&out[0][tail]) / rms(&input)).log10();
        assert!(gain_db.abs() > 0.5, "{mode}: {gain_db} dB at its defaults");
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_SCDYN_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let (label, library) = label_and_library(case.mode);
        let mut line = format!(
            "render <build/plugins/ladspa/{library}.so> {label} 48000 {name}.in.f32 {name}.f32",
            name = case.name
        );
        for (k, v) in renderer_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
