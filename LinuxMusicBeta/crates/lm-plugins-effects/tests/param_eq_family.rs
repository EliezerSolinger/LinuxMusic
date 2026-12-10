//! The Parametric EQ Family against the originals: each mode renders each case of `CASES` and its own plugin (the swh
//! singlePara, lsFilter, triplePara; the TAP Equalizer and Equalizer/BW), run by `tools/ladspa-ab/render` from the
//! compiled sets in `build/plugins/ladspa`. The references are in `tests/data/parameqfamily/ab/`, their command lines
//! in the README there. The residue must be at least 90 dB under the reference's peak, on every case.
//!
//! The inputs are made here, by the functions below; `LM_PEQ_REFS_OUT=<dir> cargo test -p lm-plugins-effects --test
//! param_eq_family write_references_inputs` writes them and the renderer's command lines (`commands.txt`) for the
//! references to be made again.
//!
//! The partner (tilt and shelves) and the M/S matrix are the unit's own, not the originals': they are tested by
//! measurement below, not by the A/B. The cases set the originals' values explicitly (the defaults of the unit are
//! musical, see the header of the module).

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::param_eq_family::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::param_eq_family::DESCRIPTOR, "parameqfamily");

const RATE: u32 = 48_000;
/// 0.05 s: the references stay small (two channels, 4 bytes a sample; the twelve cases under 300 KB in all)
const FRAMES: usize = 2400;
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

/// Noise at half scale
fn half_noise(frame: u64, ch: usize) -> f32 {
    0.5 * noise(frame, ch)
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

/// Noise near full scale (a hot signal into the resonance and the boosts)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// One A/B case: its mode, its input, the port's settings (the state's keys, in the unit's units; anything not given
/// is the unit's default) and the choice fields by key
struct Case {
    name: &'static str,
    mode: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    fields: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    Case { name: "single_defaults", mode: "single", input: half_noise, params: &[], fields: &[] },
    Case {
        name: "single_cut_wide",
        mode: "single",
        input: sweep,
        params: &[("peakGain", -18.0), ("peakFreq", 3000.0), ("peakBw", 2.5)],
        fields: &[],
    },
    Case { name: "filter_defaults", mode: "filter", input: half_noise, params: &[], fields: &[] },
    Case {
        name: "filter_res_hp",
        mode: "filter",
        input: sweep,
        params: &[("filterCutoff", 800.0), ("filterResonance", 0.8)],
        fields: &[("filterType", "hp")],
    },
    Case {
        name: "filter_bp_hot",
        mode: "filter",
        input: hot,
        params: &[("filterCutoff", 2000.0), ("filterResonance", 0.5)],
        fields: &[("filterType", "bp")],
    },
    Case { name: "triple_defaults", mode: "triple", input: sweep, params: &[], fields: &[] },
    Case {
        name: "triple_all",
        mode: "triple",
        input: half_noise,
        params: &[
            ("trLowGain", 10.0),
            ("trLowFreq", 80.0),
            ("trLowSlope", 0.3),
            ("tr1Gain", -8.0),
            ("tr1Freq", 150.0),
            ("tr1Bw", 0.7),
            ("tr2Gain", 12.0),
            ("tr2Freq", 600.0),
            ("tr2Bw", 2.0),
            ("tr3Gain", -20.0),
            ("tr3Freq", 2500.0),
            ("tr3Bw", 1.5),
            ("trHighGain", 6.0),
            ("trHighFreq", 9000.0),
            ("trHighSlope", 0.9),
        ],
        fields: &[],
    },
    Case { name: "tap_defaults", mode: "tap", input: half_noise, params: &[], fields: &[] },
    Case {
        name: "tap_all",
        mode: "tap",
        input: sweep,
        params: &[
            ("t1Gain", -12.0),
            ("t2Gain", 6.0),
            ("t3Gain", 0.0),
            ("t4Gain", -20.0),
            ("t5Gain", 15.0),
            ("t6Gain", 3.0),
            ("t7Gain", -6.0),
            ("t8Gain", 10.0),
            ("t1Freq", 60.0),
            ("t2Freq", 300.0),
            ("t3Freq", 600.0),
            ("t4Freq", 1500.0),
            ("t5Freq", 4000.0),
            ("t6Freq", 7000.0),
            ("t7Freq", 14_000.0),
            ("t8Freq", 18_000.0),
        ],
        fields: &[],
    },
    Case { name: "tapbw_defaults", mode: "tapbw", input: half_noise, params: &[], fields: &[] },
    Case {
        name: "tapbw_all",
        mode: "tapbw",
        input: sweep,
        params: &[
            ("t1Gain", -12.0),
            ("t2Gain", 6.0),
            ("t4Gain", -20.0),
            ("t5Gain", 15.0),
            ("t6Gain", 3.0),
            ("t7Gain", -6.0),
            ("t8Gain", 10.0),
            ("t1Freq", 60.0),
            ("t2Freq", 300.0),
            ("t3Freq", 600.0),
            ("t4Freq", 1500.0),
            ("t5Freq", 4000.0),
            ("t6Freq", 7000.0),
            ("t7Freq", 14_000.0),
            ("t8Freq", 18_000.0),
            ("t1Bw", 0.2),
            ("t2Bw", 0.5),
            ("t3Bw", 1.0),
            ("t4Bw", 2.0),
            ("t5Bw", 3.0),
            ("t6Bw", 4.0),
            ("t7Bw", 5.0),
            ("t8Bw", 0.1),
        ],
        fields: &[],
    },
    Case {
        name: "tap_hot",
        mode: "tap",
        input: hot,
        params: &[("t3Gain", 20.0), ("t4Gain", 20.0), ("t5Gain", -50.0), ("t6Gain", 20.0), ("t4Freq", 1000.0)],
        fields: &[],
    },
];

/// The renderer's plugin for a mode: the library and its label
fn plugin_of(mode: &str) -> (&'static str, &'static str) {
    match mode {
        "single" => ("single_para_1203.so", "singlePara"),
        "filter" => ("ls_filter_1908.so", "lsFilter"),
        "triple" => ("triple_para_1204.so", "triplePara"),
        "tap" => ("tap_eq.so", "tap_equalizer"),
        "tapbw" => ("tap_eqbw.so", "tap_equalizer_bw"),
        other => panic!("no mode {other}"),
    }
}

/// The unit's keys of a mode and the port each one is, by the port's name as the plugin declares it (the renderer's)
fn ports_of(mode: &str) -> Vec<(String, String)> {
    let p = |k: &str, port: &str| (k.to_string(), port.to_string());
    match mode {
        "single" => {
            vec![p("peakGain", "Gain (dB)"), p("peakFreq", "Frequency (Hz)"), p("peakBw", "Bandwidth (octaves)")]
        }
        "filter" => vec![p("filterCutoff", "Cutoff frequency (Hz)"), p("filterResonance", "Resonance")],
        "triple" => vec![
            p("trLowGain", "Low-shelving gain (dB)"),
            p("trLowFreq", "Low-shelving frequency (Hz)"),
            p("trLowSlope", "Low-shelving slope"),
            p("tr1Gain", "Band 1 gain (dB)"),
            p("tr1Freq", "Band 1 frequency (Hz)"),
            p("tr1Bw", "Band 1 bandwidth (octaves)"),
            p("tr2Gain", "Band 2 gain (dB)"),
            p("tr2Freq", "Band 2 frequency (Hz)"),
            p("tr2Bw", "Band 2 bandwidth (octaves)"),
            p("tr3Gain", "Band 3 gain (dB)"),
            p("tr3Freq", "Band 3 frequency (Hz)"),
            p("tr3Bw", "Band 3 bandwidth (octaves)"),
            p("trHighGain", "High-shelving gain (dB)"),
            p("trHighFreq", "High-shelving frequency (Hz)"),
            p("trHighSlope", "High-shelving slope"),
        ],
        "tap" | "tapbw" => {
            let mut out = Vec::new();
            for k in 1..=8 {
                out.push((format!("t{k}Gain"), format!("Band {k} Gain [dB]")));
            }
            for k in 1..=8 {
                out.push((format!("t{k}Freq"), format!("Band {k} Freq [Hz]")));
            }
            if mode == "tapbw" {
                for k in 1..=8 {
                    out.push((format!("t{k}Bw"), format!("Band {k} Bandwidth [octaves]")));
                }
            }
            out
        }
        other => panic!("no mode {other}"),
    }
}

/// The complete state of a case: the registry's defaults with the case's own values on top
fn complete_state(case: &Case) -> Value {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in case.params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(case.mode));
    for (key, value) in case.fields {
        state = state.with(*key, Value::text(*value));
    }
    registry.complete(DESCRIPTOR.id, &state).unwrap()
}

/// A number of the complete state's parameters
fn number(complete: &Value, key: &str) -> f64 {
    complete.get(PARAMS_KEY).and_then(|p| p.get(key)).and_then(|v| v.as_real()).unwrap_or_else(|| panic!("{key}"))
}

/// The renderer's settings of a case: every port of its mode at the unit's value (the defaults where the case says
/// nothing), the choice of the filter's type as the plugin's index
fn ladspa_settings(case: &Case) -> Vec<(String, String)> {
    let complete = complete_state(case);
    let mut out = Vec::new();
    for (key, port) in ports_of(case.mode) {
        out.push((port, format!("{:?}", number(&complete, &key) as f32)));
    }
    if case.mode == "filter" {
        let kind = case.fields.iter().find(|(k, _)| *k == "filterType").map_or("lp", |(_, v)| *v);
        let index = match kind {
            "lp" => 0,
            "bp" => 1,
            _ => 2,
        };
        out.push(("Filter type (0=LP, 1=BP, 2=HP)".to_string(), index.to_string()));
    }
    out
}

thread_local! {
    static INPUT: Cell<fn(u64, usize) -> f32> = Cell::new(half_noise);
}

fn case_input_of(frame: u64, ch: usize) -> f32 {
    INPUT.with(|i| i.get())(frame, ch)
}

/// The case's input of one side as the renderer reads it: little-endian f32 (the originals are mono: each side is
/// rendered on its own, and the two are interleaved for the reference)
fn side_bytes(case: &Case, ch: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 4);
    for frame in 0..FRAMES as u64 {
        out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
    }
    out
}

/// The port's output over the case's input
fn port(case: &Case) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let complete = complete_state(case);
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let mut state = Value::empty_object().with(PARAMS_KEY, complete.get(PARAMS_KEY).unwrap().clone());
    state = state.with("mode", Value::text(case.mode));
    for (key, value) in case.fields {
        state = state.with(*key, Value::text(*value));
    }
    let state = registry.complete(d.id, &state).unwrap();
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, c, _| case_input_of(f, c));
    bench.render(FRAMES, 256, &[], false)
}

/// The references, read as the renderer wrote them: interleaved f32, split into the two sides
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/parameqfamily/ab").join(format!("{name}.f32"));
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
fn it_matches_its_original_on_every_case() {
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

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var): one
/// mono file per side, `<case>.L.in.f32` and `<case>.R.in.f32`, rendered to `<case>.L.f32` and `<case>.R.f32`
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_PEQ_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        let (lib, label) = plugin_of(case.mode);
        for (ch, side) in [(0usize, "L"), (1, "R")] {
            fs::write(dir.join(format!("{}.{side}.in.f32", case.name)), side_bytes(case, ch)).unwrap();
            let mut line =
                format!("render <{lib}> {label} 48000 {name}.{side}.in.f32 {name}.{side}.f32", name = case.name);
            for (k, v) in ladspa_settings(case) {
                line.push_str(&format!(" \"{k}={v}\""));
            }
            commands.push_str(&line);
            commands.push('\n');
        }
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

thread_local! {
    /// The frequency of the sine the gain tests render (a bench input is a plain function)
    static TONE_HZ: Cell<f32> = const { Cell::new(1000.0) };
}

/// A stereo sine of -20 dBFS at the test's frequency, the same on both sides
fn tone(frame: u64, _ch: usize, _seed: u32) -> f32 {
    let hz = TONE_HZ.with(|h| h.get());
    (0.1 * (std::f64::consts::TAU * f64::from(hz) * frame as f64 / f64::from(RATE)).sin()) as f32
}

/// Renders the port over a stereo sine for the steady-state gain of a setting
fn sine_gain_db(state: &Value, hz: f32) -> f64 {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), state, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, state, &cx).unwrap();
    let n = 24_000usize;
    TONE_HZ.with(|h| h.set(hz));
    let input: Vec<f32> = (0..n as u64).map(|f| tone(f, 0, 0)).collect();
    let mut bench = Bench::effect(processor, spec, 2, 0, tone);
    let out = bench.render(n, 256, &[], false);
    // the second half, past the transient
    let rms = |x: &[f32]| {
        let half = &x[x.len() / 2..];
        (half.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / half.len() as f64).sqrt()
    };
    20.0 * (rms(&out[0]) / rms(&input)).log10()
}

/// A state of the unit: the mode, the choice fields, and the parameters given
fn state_with(mode: &str, fields: &[(&str, &str)], params: &[(&str, f64)]) -> Value {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
    for (key, value) in fields {
        state = state.with(*key, Value::text(*value));
    }
    registry.complete(DESCRIPTOR.id, &state).unwrap()
}

/// The defaults pass the signal: every mode is at unity at 200 Hz (the EQs flat, the filter below its cutoff), and
/// moving one control changes the response: a boost of the peak, band or TAP band 4 is 6 dB at 1 kHz, the filter's
/// cutoff moved down takes 1 kHz down
#[test]
fn every_mode_passes_the_signal_at_its_defaults_and_responds_to_a_gain() {
    for mode in ["single", "filter", "triple", "tap", "tapbw"] {
        let state = state_with(mode, &[], &[]);
        let unity = sine_gain_db(&state, 200.0);
        println!("{mode} at its defaults: {unity:.3} dB at 200 Hz");
        assert!(unity.abs() < 0.5, "{mode} does not pass the signal at its defaults: {unity} dB");
    }
    let boosted = [
        ("single", vec![("peakGain", 6.0), ("peakFreq", 1000.0)]),
        ("triple", vec![("tr2Gain", 6.0), ("tr2Freq", 1000.0)]),
        ("tap", vec![("t4Gain", 6.0), ("t4Freq", 1000.0)]),
    ];
    for (mode, params) in boosted {
        let state = state_with(mode, &[], &params);
        let gain = sine_gain_db(&state, 1000.0);
        println!("{mode} with a 6 dB gain at 1 kHz: {gain:.2} dB");
        assert!((gain - 6.0).abs() < 0.5, "{mode} does not respond to its gain: {gain} dB");
    }
    let cut = state_with("filter", &[], &[("filterCutoff", 300.0)]);
    let base = sine_gain_db(&state_with("filter", &[], &[]), 1000.0);
    let moved = sine_gain_db(&cut, 1000.0);
    println!("filter at 1 kHz: {base:.2} dB with the cutoff at 1.5 kHz, {moved:.2} dB at 300 Hz");
    assert!(moved < base - 6.0, "the filter's cutoff does not move the response: {base} -> {moved}");
}

/// The partner's shelves at a setting (the turnover pair "t1": low 35 Hz, high 6.5 kHz): +6 dB on the low shelf is
/// +6 dB well under its turnover and 0 well over it; the high shelf the other way; the tilt turns the two shelves
/// against each other (+6 tilt: -3 dB low, +3 dB high, well past their turnovers)
#[test]
fn the_partner_shelves_and_the_tilt_do_what_they_say() {
    let low = state_with("single", &[("turnover", "t1")], &[("peakGain", 0.0), ("lowShelf", 6.0)]);
    let lo = sine_gain_db(&low, 12.0);
    let hi = sine_gain_db(&low, 5000.0);
    println!("low shelf +6: {lo:.2} dB at 12 Hz, {hi:.2} dB at 5 kHz");
    // (the shelf's turnover is 35 Hz: 12 Hz is well under it, a little short of its full 6 dB)
    assert!(lo > 4.5 && lo < 6.2, "low shelf at 12 Hz: {lo}");
    assert!(hi.abs() < 0.3, "low shelf at 5 kHz: {hi}");

    let high = state_with("single", &[("turnover", "t1")], &[("peakGain", 0.0), ("highShelf", 6.0)]);
    let lo = sine_gain_db(&high, 500.0);
    let hi = sine_gain_db(&high, 20_000.0);
    println!("high shelf +6: {lo:.2} dB at 500 Hz, {hi:.2} dB at 20 kHz");
    assert!(lo.abs() < 0.3, "high shelf at 500 Hz: {lo}");
    assert!((hi - 6.0).abs() < 1.0, "high shelf at 20 kHz: {hi}");

    let tilt = state_with("single", &[("turnover", "t1")], &[("peakGain", 0.0), ("tilt", 6.0)]);
    // (the low half of the tilt lives under its 35 Hz turnover, the high half over its 6.5 kHz one)
    let lo = sine_gain_db(&tilt, 12.0);
    let hi = sine_gain_db(&tilt, 10_000.0);
    println!("tilt +6: {lo:.2} dB at 12 Hz, {hi:.2} dB at 10 kHz");
    assert!(lo < -1.5 && hi > 1.5, "tilt: {lo} / {hi}");
}

/// The M/S matrix: on a mono signal the side is silent, so `side` leaves it as it is and `mid` filters it as `linked`
#[test]
fn the_mid_and_side_matrix_work_on_the_components() {
    /// A mono signal (both sides the same)
    fn mono_in(frame: u64, _ch: usize, _seed: u32) -> f32 {
        half_noise(frame, 0)
    }
    /// A signal only in the side: the left is the noise, the right its negative
    fn anti_in(frame: u64, ch: usize, _seed: u32) -> f32 {
        if ch == 0 { half_noise(frame, 0) } else { -half_noise(frame, 0) }
    }
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let run = |matrix: &str, input: fn(u64, usize, u32) -> f32| -> Vec<Vec<f32>> {
        let state = state_with("single", &[("matrix", matrix)], &[("peakGain", -12.0), ("peakFreq", 1000.0)]);
        let resources = test_resources(registry.schemas(), &d.type_name(), &state, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(d.id, &state, &cx).unwrap();
        let mut bench = Bench::effect(processor, spec, 2, 0, input);
        bench.render(FRAMES, 256, &[], false)
    };
    // on a mono signal the side is 0: `side` passes it untouched, on both sides
    let side = run("side", mono_in);
    for (a, b) in side[0].iter().zip(side[1].iter()) {
        assert!((a - b).abs() < 1e-6);
    }
    for (x, y) in side[0].iter().zip((0..FRAMES as u64).map(|f| half_noise(f, 0))) {
        assert!((x - y).abs() < 1e-6, "side is not passed on a mono signal");
    }
    // `mid` on the same mono signal is the filter of the mid, which is `linked`'s filter of the mono signal
    let mid = run("mid", mono_in);
    let linked = run("linked", mono_in);
    let worst = mid[0].iter().zip(&linked[0]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(worst < 1e-5, "mid on mono differs from linked: {worst}");
    // a signal only in the side: `mid` must leave it alone (the mid is 0)
    let mid_side_only = run("mid", anti_in);
    for (x, y) in mid_side_only[0].iter().zip((0..FRAMES as u64).map(|f| half_noise(f, 0))) {
        assert!((x - y).abs() < 1e-6, "mid touched the side");
    }
}

/// A 1 kHz sine at 0.1, the tone the sweeps play (its own sample step is 0.1 * 2 pi 1000 / 48000)
fn sine_1k(frame: u64, _ch: usize, _seed: u32) -> f32 {
    (0.1 * (std::f64::consts::TAU * 1000.0 * frame as f64 / f64::from(RATE)).sin()) as f32
}

/// The largest sample step after the start of a unit with the control swept (40 steps of 600 frames, the tone playing),
/// and the largest step of the same unit held at some of the sweep's positions
fn sweep_steps(mode: &str, key: &str, base: &[(&str, f64)], lo: f64, hi: f64) -> (f32, f32) {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let every = 600u64;
    let steps = 40u64;
    let frames = (steps * every) as usize + 2000;
    let run = |at: f64, events: &[_]| {
        let mut p = Value::empty_object();
        for (k, v) in base {
            p = p.with(k, Value::real(*v).unwrap());
        }
        p = p.with(key, Value::real(at).unwrap());
        let state = Value::empty_object().with(PARAMS_KEY, p).with("mode", Value::text(mode));
        let complete = registry.complete(d.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(d.id, &state, &cx).unwrap();
        let mut bench = Bench::effect(processor, spec, 2, 0, sine_1k);
        let out = bench.render(frames, 256, events, false);
        (4000..frames - 2).map(|n| (out[0][n + 1] - out[0][n]).abs()).fold(0.0f32, f32::max)
    };
    let events: Vec<_> = (1..=steps)
        .map(|k| measure::change(d, key, (lo + (hi - lo) * k as f64 / steps as f64) as f32, k * every))
        .collect();
    // the steady runs at the sweep's own positions: the level the unit's output reaches along the way
    let steady = (0..=steps)
        .step_by(5)
        .map(|k| run(lo + (hi - lo) * k as f64 / steps as f64, &[]))
        .fold(0.0f32, f32::max);
    (run(lo, &events), steady)
}

/// Every continuous control, swept while a tone plays, gives no sample step beyond twice the steady run's (the
/// steady run's own steps are the tone's and the unit's gain at its ends)
#[test]
fn a_swept_control_gives_no_step() {
    let cases: &[(&str, &str, &[(&str, f64)], f64, f64)] = &[
        ("single", "peakGain", &[], 0.0, 12.0),
        ("single", "peakFreq", &[("peakGain", 6.0)], 300.0, 3000.0),
        ("single", "peakBw", &[("peakGain", 6.0)], 0.3, 3.0),
        ("single", "tilt", &[], -6.0, 6.0),
        ("single", "lowShelf", &[], 0.0, 6.0),
        ("filter", "filterCutoff", &[], 300.0, 3000.0),
        ("filter", "filterResonance", &[], 0.0, 0.8),
        ("triple", "trLowGain", &[], 0.0, 6.0),
        ("triple", "tr2Gain", &[], 0.0, 6.0),
        ("triple", "tr2Freq", &[("tr2Gain", 6.0)], 300.0, 3000.0),
        ("triple", "tr3Bw", &[("tr3Gain", 6.0)], 0.3, 3.0),
        ("tap", "t4Gain", &[], 0.0, 6.0),
        ("tap", "t4Freq", &[("t4Gain", 6.0)], 500.0, 2500.0),
        ("tapbw", "t4Bw", &[("t4Gain", 6.0)], 0.3, 3.0),
    ];
    for (mode, key, base, lo, hi) in cases {
        let (swept, still) = sweep_steps(mode, key, base, *lo, *hi);
        println!("{mode} {key}: swept {swept:e}, steady {still:e}");
        assert!(swept < 2.0 * still.max(0.013), "{mode} {key}: the sweep steps by {swept:e} against {still:e}");
    }
}
