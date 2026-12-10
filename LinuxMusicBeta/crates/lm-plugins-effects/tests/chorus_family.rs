//! Chorus family: the contract, the A/B of each mode against its own LADSPA plugin (the references in
//! `tests/data/chorusfamily/ab/`, their renderer command lines in its README), and the behaviour the departures and the
//! defaults rest on. The inputs are made here, by the functions below; `LM_CHORUS_REFS_OUT=<dir>` writes them (and the
//! commands) for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::chorus_family::DESCRIPTOR, "chorusfamily");

mod measure;

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::chorus_family::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A tone with a slow swell (the same on both sides: a mono input)
fn tone(frame: u64, _ch: usize) -> f32 {
    let t = frame as f32 / RATE as f32;
    0.4 * (std::f32::consts::TAU * 330.0 * t).sin() * (0.7 + 0.3 * (std::f32::consts::TAU * 3.0 * t).sin())
}

/// Full-scale-ish noise (a hot signal into the feedback and the fractals)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// The tone on the left, a sine on the right (a stereo input)
fn mixed(frame: u64, ch: usize) -> f32 {
    if ch == 0 {
        tone(frame, ch)
    } else {
        let t = frame as f32 / RATE as f32;
        0.5 * (std::f32::consts::TAU * 1500.0 * t).sin()
    }
}

/// One A/B case: its mode, its input, the port's settings (the state's keys), the renderer's settings (the LADSPA port
/// names), the length, whether the input is one channel (`mono_in`: the port gets it on both sides), and the number of
/// the reference's outputs (one: the reference is compared with both sides of the port; two: left and right)
struct Case {
    name: &'static str,
    mode: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
    frames: usize,
    mono_in: bool,
    outs: usize,
}

/// The renderer's plugin of each mode: its library and its label. The fractal's reference is rendered from the CAPS
/// source with the one line of the header changed (`caps_fixed.so`, see the README)
fn renderer_of(mode: &str) -> (&'static str, &'static str) {
    match mode {
        "chorus" => ("caps.so", "ChorusI"),
        "fractal" => ("caps_fixed.so", "ChorusII"),
        "stereo" => ("caps.so", "StereoChorusI"),
        "stereo_fractal" => ("caps.so", "StereoChorusII"),
        "multivoice" => ("multivoice_chorus_1201.so", "multivoiceChorus"),
        _ => ("tap_chorusflanger.so", "tap_chorusflanger"),
    }
}

const CASES: &[Case] = &[
    // CHORUS (ChorusI): its defaults and a fast, deep, fed-back setting
    Case { name: "chorus_defaults", mode: "chorus", input: tone, params: &[], ladspa: &[], frames: 4800, mono_in: true, outs: 1 },
    Case {
        name: "chorus_fast",
        mode: "chorus",
        input: tone,
        params: &[("monoDelay", 10.0), ("monoWidth", 4.0), ("monoRate", 5.0), ("monoBlend", 0.8), ("monoFeedforward", 0.5), ("monoFeedback", 0.5)],
        ladspa: &[("t (ms)", "10"), ("width (ms)", "4"), ("rate (Hz)", "5"), ("blend", "0.8"), ("feedforward", "0.5"), ("feedback", "0.5")],
        frames: 4800,
        mono_in: true,
        outs: 1,
    },
    // FRACTAL (ChorusII, from the rebuilt source): its defaults and a moving fractal with feedback
    Case { name: "fractal_defaults", mode: "fractal", input: tone, params: &[], ladspa: &[], frames: 4800, mono_in: true, outs: 1 },
    Case {
        name: "fractal_rate",
        mode: "fractal",
        input: tone,
        params: &[("fracRate", 1.0), ("fracFeedback", 0.3), ("fracDelay", 6.0)],
        ladspa: &[("rate", "1"), ("feedback", "0.3"), ("t (ms)", "6")],
        frames: 4800,
        mono_in: true,
        outs: 1,
    },
    // STEREO (StereoChorusI): its defaults, and a fast sweep with the phase turned down and feedback
    Case { name: "stereo_defaults", mode: "stereo", input: tone, params: &[], ladspa: &[], frames: 4800, mono_in: true, outs: 2 },
    Case {
        name: "stereo_phase",
        mode: "stereo",
        input: tone,
        params: &[("stereoRate", 5.0), ("stereoPhase", 0.25), ("stereoFeedback", 0.4)],
        ladspa: &[("rate (Hz)", "5"), ("phase", "0.25"), ("feedback", "0.4")],
        frames: 4096,
        mono_in: true,
        outs: 2,
    },
    // STEREO FRACTAL (StereoChorusII): its defaults
    Case { name: "stereo_fractal_defaults", mode: "stereo_fractal", input: tone, params: &[], ladspa: &[], frames: 4800, mono_in: true, outs: 2 },
    // MULTIVOICE: its four voices (the port's default; the renderer is set to the same), and eight voices, hot
    Case {
        name: "multivoice_defaults",
        mode: "multivoice",
        input: tone,
        params: &[],
        ladspa: &[("Number of voices", "4")],
        frames: 4800,
        mono_in: true,
        outs: 1,
    },
    Case {
        name: "multivoice_hot",
        mode: "multivoice",
        input: hot,
        params: &[("voices", 8.0), ("voiceDetune", 3.0), ("voiceLfoRate", 4.0), ("voiceAttenuation", -6.0)],
        ladspa: &[("Number of voices", "8"), ("Detune (%)", "3"), ("LFO frequency (Hz)", "4"), ("Output attenuation (dB)", "-6")],
        frames: 3600,
        mono_in: true,
        outs: 1,
    },
    // TAP: its defaults, and its sweep in the flanger range with the sides' phase full, deep, and the levels
    Case { name: "tap_defaults", mode: "tap", input: mixed, params: &[], ladspa: &[], frames: 4800, mono_in: false, outs: 2 },
    Case {
        name: "tap_flange",
        mode: "tap",
        input: mixed,
        params: &[("tapFrequency", 3.0), ("tapPhase", 180.0), ("tapDepth", 100.0), ("tapDelay", 60.0), ("tapContour", 800.0), ("tapDry", -3.0), ("tapWet", -6.0)],
        ladspa: &[
            ("Frequency [Hz]", "3"),
            ("L/R Phase Shift [deg]", "180"),
            ("Depth [%]", "100"),
            ("Delay [ms]", "60"),
            ("Contour [Hz]", "800"),
            ("Dry Level [dB]", "-3"),
            ("Wet Level [dB]", "-6"),
        ],
        frames: 4800,
        mono_in: false,
        outs: 2,
    },
];

/// The renderer's command arguments of a case: its settings, the last of a name winning
fn ladspa_settings(case: &Case) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&str, &str)> = Vec::new();
    for (k, v) in case.ladspa {
        out.retain(|(name, _)| name != k);
        out.push((k, v));
    }
    out
}

/// The case's input as the renderer reads it: interleaved little-endian f32 (one channel for a mono input)
fn input_bytes(case: &Case) -> Vec<u8> {
    let channels = if case.mono_in { 1 } else { 2 };
    let mut out = Vec::with_capacity(case.frames * channels * 4);
    for frame in 0..case.frames as u64 {
        for ch in 0..channels {
            out.extend_from_slice(&(case.input)(frame, ch).to_le_bytes());
        }
    }
    out
}

/// The state of a port: the mode and the case's parameters, on top of the defaults
fn state_of(mode: &str, params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with("mode", Value::text(mode));
    if !params.is_empty() {
        state = state.with(PARAMS_KEY, p);
    }
    state
}

thread_local! {
    /// The input of the run in progress (the bench takes a plain function)
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(tone);
    /// Whether the run's input is one channel (the same on both sides)
    static SAME_SIDES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn current_input(frame: u64, ch: usize, _: u32) -> f32 {
    let ch = if SAME_SIDES.with(|s| s.get()) { 0 } else { ch };
    INPUT.with(|i| i.get())(frame, ch)
}

/// The port's output over an input, with the given mode and parameters (two channels)
fn run(mode: &str, params: &[(&str, f64)], input: fn(u64, usize) -> f32, frames: usize, same_sides: bool) -> Vec<Vec<f32>> {
    run_with(mode, params, input, frames, same_sides, &[])
}

/// The port's output, with parameters changing while it plays (`events`)
fn run_with(
    mode: &str,
    params: &[(&str, f64)],
    input: fn(u64, usize) -> f32,
    frames: usize,
    same_sides: bool,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    SAME_SIDES.with(|s| s.set(same_sides));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state_of(mode, params);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 2, 0, current_input);
    bench.set_tempo(120.0);
    bench.render(frames, 256, events, false)
}

/// The port's output of a case
fn port(case: &Case) -> Vec<Vec<f32>> {
    run(case.mode, case.params, case.input, case.frames, case.mono_in)
}

/// The reference of a case, read as the renderer wrote it: one vector per channel of the renderer's output
fn reference(case: &Case) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/chorusfamily/ab").join(format!("{}.f32", case.name));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if case.outs == 1 {
        return vec![floats];
    }
    let mut sides = vec![Vec::new(), Vec::new()];
    for frame in floats.chunks_exact(2) {
        sides[0].push(frame[0]);
        sides[1].push(frame[1]);
    }
    sides
}

/// The A/B of every case: the largest difference of the port and the renderer, under 90 dB below the reference's peak
#[test]
fn it_matches_its_ladspa_plugin_on_every_case() {
    for case in CASES {
        let ours = port(case);
        let theirs = reference(case);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        let mut worst = 0.0f32;
        for (side, b) in theirs.iter().enumerate() {
            // (a one-output reference is compared with both sides of the port: the mono algorithm runs on each)
            for a_side in if case.outs == 1 { vec![0, 1] } else { vec![side] } {
                let a = &ours[a_side];
                assert_eq!(a.len(), b.len(), "{}", case.name);
                for (x, y) in a.iter().zip(b) {
                    worst = worst.max((x - y).abs());
                }
            }
        }
        if peak <= 0.01 {
            println!("{}: silent in both (worst {worst:.3e})", case.name);
            assert_eq!(worst, 0.0, "{}: the reference is silent and the port is not", case.name);
            continue;
        }
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

fn rms(v: &[f32]) -> f32 {
    (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
}

/// Each mode is heard at its defaults: its output differs from the dry input by a clear amount
#[test]
fn every_mode_is_audible_at_its_defaults() {
    for mode in ["chorus", "fractal", "stereo", "stereo_fractal", "multivoice", "tap"] {
        let out = run(mode, &[], tone, 9600, true);
        let diff: Vec<f32> = out[0].iter().zip(out[1].iter()).map(|(l, r)| 0.5 * (l + r)).collect();
        let dry: Vec<f32> = (0..9600u64).map(|f| tone(f, 0)).collect();
        let delta: Vec<f32> = diff.iter().zip(dry.iter()).map(|(a, b)| a - b).collect();
        assert!(rms(&delta[4800..]) > 0.02, "{mode} is not heard at its defaults: {}", rms(&delta[4800..]));
    }
}

/// The multivoice with one voice has no law and passes its input through, bit for bit (0 dB out)
#[test]
fn multivoice_with_one_voice_passes_the_input() {
    let out = run("multivoice", &[("voices", 1.0)], tone, 2048, true);
    for (i, x) in out[0].iter().enumerate() {
        assert_eq!(*x, tone(i as u64, 0), "frame {i}");
    }
}

/// The stereo chorus spreads its sides by the phase: a half turn gives two different sides, no phase one sound
#[test]
fn stereo_sides_differ_by_the_phase() {
    let spread = run("stereo", &[("stereoPhase", 1.0)], tone, 4800, true);
    let flat = run("stereo", &[("stereoPhase", 0.0)], tone, 4800, true);
    let d = |o: &Vec<Vec<f32>>| o[0].iter().zip(o[1].iter()).map(|(l, r)| l - r).collect::<Vec<f32>>();
    assert!(rms(&d(&spread)[2400..]) > 0.01, "the sides do not differ at a half turn");
    assert!(rms(&d(&flat)[..]) < 1e-6, "the sides differ at no phase");
}

/// The fix of StereoChorusI's update: a rate change is heard with the phase where it was (the original's `&&` held
/// the LFO at its start rate then)
#[test]
fn stereo_rate_is_heard_when_the_phase_is_unchanged() {
    let fast = run("stereo", &[("stereoRate", 5.0), ("stereoPhase", 0.5)], tone, 9600, true);
    let slow = run("stereo", &[("stereoRate", 0.15), ("stereoPhase", 0.5)], tone, 9600, true);
    let d: Vec<f32> = fast[0].iter().zip(slow[0].iter()).map(|(a, b)| a - b).collect();
    assert!(rms(&d[4800..]) > 0.01, "the rate change is not heard");
}

/// The fix of CAPS ChorusII's rate: the fractal moves with its rate, where the original's single tap stood still
#[test]
fn fractal_rate_moves_the_fractal() {
    let moving = run("fractal", &[("fracRate", 1.0)], tone, 9600, true);
    let still = run("fractal", &[("fracRate", 0.0)], tone, 9600, true);
    let d: Vec<f32> = moving[0].iter().zip(still[0].iter()).map(|(a, b)| a - b).collect();
    assert!(rms(&d[4800..]) > 1e-3, "the fractal does not move with its rate: {}", rms(&d[4800..]));
}

/// The extremes of every knob of every mode: finite, and not wild (a hot input at full scale)
#[test]
fn every_mode_stays_sane_at_its_extremes() {
    let maxes: &[(&str, f64)] = &[
        ("monoDelay", 40.0), ("monoWidth", 10.0), ("monoRate", 5.0), ("monoBlend", 1.0), ("monoFeedforward", 1.0), ("monoFeedback", 1.0),
        ("fracDelay", 40.0), ("fracWidth", 10.0), ("fracRate", 1.0), ("fracBlend", 1.0), ("fracFeedforward", 1.0), ("fracFeedback", 0.5),
        ("stereoDelay", 40.0), ("stereoWidth", 10.0), ("stereoRate", 5.0), ("stereoPhase", 1.0), ("stereoBlend", 1.0), ("stereoFeedforward", 1.0), ("stereoFeedback", 1.0),
        ("sfDelay", 40.0), ("sfWidth", 10.0), ("sfRate", 1.0), ("sfBlend", 1.0), ("sfFeedforward", 1.0), ("sfFeedback", 1.0),
        ("voices", 8.0), ("voiceDelayBase", 40.0), ("voiceSpread", 2.0), ("voiceDetune", 5.0), ("voiceLfoRate", 30.0), ("voiceAttenuation", 0.0),
        ("tapFrequency", 5.0), ("tapPhase", 180.0), ("tapDepth", 100.0), ("tapDelay", 100.0), ("tapContour", 20000.0), ("tapDry", 20.0), ("tapWet", 20.0),
    ];
    for mode in ["chorus", "fractal", "stereo", "stereo_fractal", "multivoice", "tap"] {
        let out = run(mode, maxes, hot, 9600, false);
        for side in &out {
            assert!(side.iter().all(|x| x.is_finite() && x.abs() < 100.0), "{mode} is not sane at its extremes");
        }
    }
}

/// The largest step between two samples of a signal
fn largest_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

/// A level or a tap of the ensemble changed while the tone plays glides over its piece: the sample step at the change stays small, where a jump
/// is a click (the output steps 0.02 a sample on its own, a jump of a level steps up to 0.4). The change is made at a
/// peak of the tone (frame 4836: at 4800 the tone is at a zero crossing, and a jump there would not show). The moves are
/// modest (12 dB, a delay 1 ms): a level glides over the piece the processor is given, which the bench cuts at the
/// change (28 frames here), so a move of 90 dB in that is a fast fade and not tested here; a delay moved far in one
/// piece sweeps its read like tape, a pitch glide, not a click.
#[test]
fn a_change_while_playing_glides_and_does_not_click() {
    let cases: &[(&str, &str, f32)] = &[
        ("chorus", "monoBlend", 0.0),
        ("chorus", "monoFeedforward", 0.0),
        ("fractal", "fracBlend", 0.0),
        ("stereo", "stereoFeedforward", 0.0),
        ("stereo_fractal", "sfBlend", 0.0),
        ("multivoice", "voiceAttenuation", -12.0),
        ("tap", "tapDry", -12.0),
        ("tap", "tapWet", -12.0),
        ("tap", "tapDepth", 0.0),
        ("tap", "tapDelay", 26.0),
    ];
    for &(mode, key, to) in cases {
        let at = 4836u64;
        let events = [measure::change(&DESCRIPTOR, key, to, at)];
        let out = run_with(mode, &[], tone, 9600, true, &events);
        // (the bench applies a change at the start of its block: the window covers the blocks either side)
        let change = largest_step(&out[0][4000..6000]);
        println!("{mode} {key}: the largest step at the change {change:.5}");
        assert!(change < 0.05, "{mode} {key}: the change steps {change} a sample (the tone's own steps are 0.0173)");
    }
}

/// The ensemble sounds from the start: its voices read behind the write pointer, `delay base` samples back, so they are
/// heard from the first 10 ms (the source's read ahead of it made them silent for about 160 ms)
#[test]
fn the_ensemble_sounds_from_the_start() {
    let out = run("multivoice", &[], tone, 4800, true);
    let delta: Vec<f32> = (1000..2400).map(|i| 0.5 * (out[0][i] + out[1][i]) - tone(i as u64, 0)).collect();
    assert!(rms(&delta) > 0.01, "the ensemble is silent at the start: {}", rms(&delta));
}

/// The ensemble's taps glide too: while a tap moves, its voices read between samples, and the change makes no step.
/// The ensemble's voices read `size - delay base` samples back (the source reads ahead of its write position, as the
/// A/B shows), so they are heard only after the line has filled once (from about frame 7700): the change is made there.
#[test]
fn the_ensemble_taps_glide_and_do_not_click() {
    // (a glide of these moves steps at most 0.064; a jump of the same tap steps 0.09 to 0.8)
    let cases: &[(&str, f32)] = &[("voiceDelayBase", 10.5), ("voiceSpread", 1.0), ("voiceDetune", 2.0)];
    for &(key, to) in cases {
        let at = 12_036u64;
        let events = [measure::change(&DESCRIPTOR, key, to, at)];
        let out = run_with("multivoice", &[], tone, 16_000, true, &events);
        let change = largest_step(&out[0][11_000..13_000]);
        println!("multivoice {key}: the largest step at the change {change:.5}");
        assert!(change < 0.08, "multivoice {key}: the change steps {change} a sample");
    }
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_CHORUS_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let (file, label) = renderer_of(case.mode);
        let mut line = format!("render {file} {label} 48000 {name}.in.f32 {name}.f32", name = case.name);
        for (k, v) in ladspa_settings(case) {
            line.push_str(&format!(" \"{k}={v}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}
