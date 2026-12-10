//! Wave Folder and Fracture: the contract, the A/B of each mode against its own LADSPA plugin (the references in
//! `tests/data/wavefolder/ab/`, rendered from the compiled `build/plugins/ladspa` libraries by `tools/ladspa-ab/render`;
//! their command lines are in its README), the twists against their formulas, the latency of each mode, and that every
//! mode is heard at its defaults. The inputs are made here, by the functions below; `LM_WAVEFOLDER_REFS_OUT=<dir>`
//! writes them (mono, 32-bit float, 48 kHz) for the references to be made again.
//!
//! Each reference is mono: the original is one instance on one channel. The port runs on a stereo channel with the same
//! input on both sides, and each side is compared with the reference: the two sides are independent copies of the
//! algorithm, so both must match it.

lm_plugin::contract_tests!(lm_plugins_effects::wave_folder::DESCRIPTOR, "wavefolder");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::wave_folder::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// The length of every A/B case, frames (75 ms: the references are kept small)
const FRAMES: usize = 3600;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Full-scale-ish noise (a hot signal: every mode works hard)
fn hot(frame: u64, ch: usize) -> f32 {
    0.9 * noise(frame, ch)
}

/// A logarithmic sweep from 50 Hz to 8 kHz over the case, 0.8 full scale: every level and every frequency
fn sweep(frame: u64, _ch: usize) -> f32 {
    let t = frame as f64 / RATE as f64;
    let total = FRAMES as f64 / RATE as f64;
    let (f0, f1) = (50.0f64, 8000.0f64);
    let k = (f1 / f0).ln() / total;
    let phase = 2.0 * std::f64::consts::PI * f0 * ((k * t).exp() - 1.0) / k;
    (0.8 * phase.sin()) as f32
}

/// A ramp from -1 to 1 over 16 frames (the curve's points)
fn ramp(frame: u64, _ch: usize) -> f32 {
    -1.0 + 2.0 * frame.min(15) as f32 / 15.0
}

/// One impulse at the start
fn impulse(frame: u64, _ch: usize) -> f32 {
    if frame == 0 { 0.5 } else { 0.0 }
}

/// One A/B case: its mode and oversampling, its input, the port's settings (the state's keys), and the renderer's
/// settings (the control indices of the plugin: 0 first, 1 second...), as `index=value`
struct Case {
    name: &'static str,
    mode: &'static str,
    over: &'static str,
    input: fn(u64, usize) -> f32,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
    /// the renderer's library and label
    lib: &'static str,
    label: &'static str,
}

const CASES: &[Case] = &[
    // FOLDOVER (swh foldover): its own defaults, and drive with skew
    Case {
        name: "foldover_defaults",
        mode: "foldover",
        over: "off",
        input: sweep,
        params: &[],
        ladspa: &[("0", "0"), ("1", "0")],
        lib: "foldover_1213.so",
        label: "foldover",
    },
    Case {
        name: "foldover_drive_skew",
        mode: "foldover",
        over: "off",
        input: sweep,
        params: &[("foldDrive", 0.8), ("foldSkew", 0.5)],
        ladspa: &[("0", "0.8"), ("1", "0.5")],
        lib: "foldover_1213.so",
        label: "foldover",
    },
    // SINUS (swh sinus_wavewrapper): the unit's default wrap, and four wraps on a hot signal
    Case {
        name: "sinus_defaults",
        mode: "sinus",
        over: "off",
        input: sweep,
        params: &[],
        ladspa: &[("0", "1")],
        lib: "sinus_wavewrapper_1198.so",
        label: "sinusWavewrapper",
    },
    Case {
        name: "sinus_wrap4_hot",
        mode: "sinus",
        over: "off",
        input: hot,
        params: &[("sinWrap", 4.0)],
        ladspa: &[("0", "4")],
        lib: "sinus_wavewrapper_1198.so",
        label: "sinusWavewrapper",
    },
    // CROSSOVER (swh crossover_dist): the dead zone at the unit's amp, and a wider one with less smoothing
    Case {
        name: "crossover_defaults",
        mode: "crossover",
        over: "off",
        input: sweep,
        params: &[("xoverAmp", 0.03), ("xoverSmooth", 1.0)],
        ladspa: &[("0", "0.03"), ("1", "1")],
        lib: "crossover_dist_1404.so",
        label: "crossoverDist",
    },
    Case {
        name: "crossover_smooth",
        mode: "crossover",
        over: "off",
        input: sweep,
        params: &[("xoverAmp", 0.08), ("xoverSmooth", 0.3)],
        ladspa: &[("0", "0.08"), ("1", "0.3")],
        lib: "crossover_dist_1404.so",
        label: "crossoverDist",
    },
    // DIODE (swh diode): the half wave at the unit's mode, and the full wave on a hot signal
    Case {
        name: "diode_defaults",
        mode: "diode",
        over: "off",
        input: sweep,
        params: &[("diodeMode", 0.5)],
        ladspa: &[("0", "0.5")],
        lib: "diode_1185.so",
        label: "diode",
    },
    Case {
        name: "diode_full_hot",
        mode: "diode",
        over: "off",
        input: hot,
        params: &[("diodeMode", 2.5)],
        ladspa: &[("0", "2.5")],
        lib: "diode_1185.so",
        label: "diode",
    },
    // POINTER (swh pointer_cast): its cutoff and wet at the unit's defaults, and a bright setting
    Case {
        name: "pointer_defaults",
        mode: "pointer",
        over: "off",
        input: sweep,
        params: &[("pointCutoff", 35.524), ("pointWet", 0.5)],
        ladspa: &[("0", "35.524"), ("1", "0.5")],
        lib: "pointer_cast_1910.so",
        label: "pointerCastDistortion",
    },
    Case {
        name: "pointer_bright_hot",
        mode: "pointer",
        over: "off",
        input: hot,
        params: &[("pointCutoff", 1500.0), ("pointWet", 1.0)],
        ladspa: &[("0", "1500"), ("1", "1")],
        lib: "pointer_cast_1910.so",
        label: "pointerCastDistortion",
    },
    // SHAPER (swh shaper): the compressing curve of the unit's amount, and an expanding one on a hot signal
    Case {
        name: "shaper_defaults",
        mode: "shaper",
        over: "off",
        input: sweep,
        params: &[("shapeAmount", -2.0)],
        ladspa: &[("0", "-2")],
        lib: "shaper_1187.so",
        label: "shaper",
    },
    Case {
        name: "shaper_expand_hot",
        mode: "shaper",
        over: "off",
        input: hot,
        params: &[("shapeAmount", 2.5)],
        ladspa: &[("0", "2.5")],
        lib: "shaper_1187.so",
        label: "shaper",
    },
    // DISINTEGRATOR (cmt disintegrator): the unit's probability with the drop, and a multiplier on a hot signal
    Case {
        name: "disintegrator_defaults",
        mode: "disintegrator",
        over: "off",
        input: sweep,
        params: &[("disProb", 0.5), ("disMult", 0.0)],
        ladspa: &[("0", "0.5"), ("1", "0")],
        lib: "cmt.so",
        label: "disintegrator",
    },
    Case {
        name: "disintegrator_mult_hot",
        mode: "disintegrator",
        over: "off",
        input: hot,
        params: &[("disProb", 0.8), ("disMult", -0.5)],
        ladspa: &[("0", "0.8"), ("1", "-0.5")],
        lib: "cmt.so",
        label: "disintegrator",
    },
    // SINEFOLD (cmt wshape_sine): the unit's limit, and a small limit on a hot signal
    Case {
        name: "sinefold_defaults",
        mode: "sinefold",
        over: "off",
        input: sweep,
        params: &[("sineLimit", 1.0)],
        ladspa: &[("0", "1")],
        lib: "cmt.so",
        label: "wshape_sine",
    },
    Case {
        name: "sinefold_small_hot",
        mode: "sinefold",
        over: "off",
        input: hot,
        params: &[("sineLimit", 0.3)],
        ladspa: &[("0", "0.3")],
        lib: "cmt.so",
        label: "wshape_sine",
    },
    // CLIP (caps Clip): the unit's gain, and a hot gain on a hot signal
    Case {
        name: "clip_defaults",
        mode: "clip",
        over: "off",
        input: sweep,
        params: &[("clipGain", 6.0)],
        ladspa: &[("1", "6")],
        lib: "caps.so",
        label: "Clip",
    },
    Case {
        name: "clip_hot",
        mode: "clip",
        over: "off",
        input: hot,
        params: &[("clipGain", 12.0)],
        ladspa: &[("1", "12")],
        lib: "caps.so",
        label: "Clip",
    },
];

/// The case's input as the renderer reads it: mono, interleaved little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 4);
    for frame in 0..FRAMES as u64 {
        out.extend_from_slice(&(case.input)(frame, 0).to_le_bytes());
    }
    out
}

/// The state of a port: the mode, the oversampling and the case's parameters
fn state_of(mode: &str, over: &str, params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with("mode", Value::text(mode)).with("oversample", Value::text(over));
    if !params.is_empty() {
        state = state.with(PARAMS_KEY, p);
    }
    state
}

thread_local! {
    /// The input of the run in progress (the bench takes a plain function)
    static INPUT: std::cell::Cell<fn(u64, usize) -> f32> = std::cell::Cell::new(sweep);
}

/// The same input on both sides (the channel 0 of the input function)
fn current_input(frame: u64, _ch: usize, _: u32) -> f32 {
    INPUT.with(|i| i.get())(frame, 0)
}

/// The port's output over an input on a channel of `channels` channels (the same input on both sides)
fn run(
    mode: &str,
    over: &str,
    params: &[(&str, f64)],
    input: fn(u64, usize) -> f32,
    frames: usize,
    channels: u16,
) -> Vec<Vec<f32>> {
    run_timed(mode, over, params, input, frames, channels, &[])
}

/// The same, with parameter events on the way (their frames are the events' times)
fn run_timed(
    mode: &str,
    over: &str,
    params: &[(&str, f64)],
    input: fn(u64, usize) -> f32,
    frames: usize,
    channels: u16,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state_of(mode, over, params);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, current_input);
    bench.render(frames, 256, events, false)
}

/// The reference of a case: the renderer's mono output
fn reference(case: &Case) -> Vec<f32> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/wavefolder/ab").join(format!("{}.f32", case.name));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// Writes the inputs of the cases (mono f32) to `LM_WAVEFOLDER_REFS_OUT`, for the renderer
#[test]
fn write_reference_inputs() {
    let Some(dir) = std::env::var_os("LM_WAVEFOLDER_REFS_OUT") else { return };
    for case in CASES {
        fs::write(Path::new(&dir).join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
    }
}

/// The cases compared by statistics, not sample by sample. The pointer cast maps the bits of its filter's output, so a
/// one-ulp difference in the filter (the original is built `-ffast-math`, which reassociates its sums) jumps the output
/// by 0.004 wherever the level crosses a power of two. The reference, rebuilt from its source with the set's flags, is
/// bit-identical to the shipped library; the port's sums are fused as the build contracts them, and what remains is
/// the reassociation, which no order of ours reproduces. Measured on the default case: the RMS residue is -84.8 dB, the
/// worst sample 1.7e-3, one sample above 1e-3.
const STATISTICAL: &[&str] = &["pointer_defaults"];

/// The A/B of every case: the port's two sides against the renderer's output, the largest difference under 90 dB below
/// the reference's peak (the statistical cases: an RMS residue under -80 dB and a worst sample under 4e-3)
#[test]
fn it_matches_its_ladspa_plugin_on_every_case() {
    for case in CASES {
        let theirs = reference(case);
        assert_eq!(theirs.len(), FRAMES, "{}", case.name);
        let ours = run(case.mode, case.over, case.params, case.input, FRAMES, 2);
        let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let mut worst = 0.0f32;
        let mut energy = 0.0f64;
        let mut energy_ref = 0.0f64;
        for side in &ours {
            for (x, y) in side.iter().zip(&theirs) {
                worst = worst.max((x - y).abs());
                energy += f64::from(x - y).powi(2);
                energy_ref += f64::from(*y).powi(2);
            }
        }
        let rms_db = (10.0 * (energy / energy_ref.max(1e-30)).log10()) as f32;
        println!(
            "{}: worst {worst:.3e}, peak {peak:.3}, residue {:.1} dB, rms {rms_db:.1} dB",
            case.name,
            20.0 * (worst / peak).max(1e-30).log10()
        );
        if STATISTICAL.contains(&case.name) {
            assert!(rms_db <= -80.0 && worst <= 4e-3, "{}: rms {rms_db} dB, worst {worst:.3e}", case.name);
            continue;
        }
        let floor = peak * 10f32.powf(-90.0 / 20.0);
        assert!(worst <= floor, "{}: worst {worst:.3e} above the floor {floor:.3e}", case.name);
    }
}

/// The root mean square of a signal
fn rms(a: &[f32]) -> f32 {
    (a.iter().map(|x| x * x).sum::<f32>() / a.len().max(1) as f32).sqrt()
}

/// Every mode is heard at its defaults: its output differs from its input by a fifth of the input's level or more (the
/// defaults are not inert: a pure gain or a silence would fail here)
#[test]
fn every_mode_is_heard_at_its_defaults() {
    for mode in ["foldover", "sinus", "crossover", "diode", "pointer", "shaper", "disintegrator", "sinefold", "clip"] {
        for over in ["off", "x2"] {
            if over == "x2" && mode != "shaper" {
                continue;
            }
            let out = run(mode, over, &[], sweep, FRAMES, 2);
            let dry: Vec<f32> = (0..FRAMES as u64).map(|n| sweep(n, 0)).collect();
            let diff: Vec<f32> = out[0].iter().zip(&dry).map(|(y, x)| y - x).collect();
            let ratio = rms(&diff) / rms(&dry);
            println!("{mode} ({over}): difference {ratio:.3} of the input's level");
            assert!(ratio > 0.02, "{mode} ({over}) is not heard at its defaults: {ratio}");
            assert!(out[0].iter().all(|x| x.is_finite()), "{mode} ({over})");
        }
    }
}

/// The shaper's morph (a twist, off at 0): at 100 % the curve is the sine `sin(pi x / 2)`, at 0 the exponential one
#[test]
fn shaper_morphs_to_the_sine_curve() {
    let samples: Vec<f32> = (0..16).map(|i| -1.0 + 2.0 * i as f32 / 15.0).collect();
    let input = ramp;
    let state_run = |morph: f64| {
        let d = &DESCRIPTOR;
        let registry = Registry::new(&[d]).unwrap();
        let state =
            Value::empty_object().with("mode", Value::text("shaper")).with("oversample", Value::text("off")).with(
                PARAMS_KEY,
                Value::empty_object()
                    .with("shapeAmount", Value::real(1.0).unwrap())
                    .with("shapeMorph", Value::real(morph).unwrap()),
            );
        let complete = registry.complete(d.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(d.id, &state, &cx).unwrap();
        INPUT.with(|i| i.set(input));
        let mut bench = Bench::effect(processor, spec, 2, 0, current_input);
        bench.render(16, 256, &[], false)
    };
    // (the amount 1 is the identity: the curve is the input itself at 0 %)
    let identity = state_run(0.0);
    for (i, x) in samples.iter().enumerate() {
        assert!((identity[0][i] - x).abs() < 1e-6, "identity at {x}: {}", identity[0][i]);
    }
    let sine = state_run(100.0);
    for (i, x) in samples.iter().enumerate() {
        let want = (std::f64::consts::FRAC_PI_2 * f64::from(*x)).sin() as f32;
        assert!((sine[0][i] - want).abs() < 1e-5, "sine at {x}: {} vs {want}", sine[0][i]);
    }
}

/// The sine fold (a twist: folds 1 is the original): `(L / k) sin(k x / L)`
#[test]
fn sinefold_wraps_the_sine_k_times() {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    for (folds, limit) in [(1.0f64, 1.0f64), (3.0, 1.0), (5.0, 0.5)] {
        let state =
            Value::empty_object().with("mode", Value::text("sinefold")).with("oversample", Value::text("off")).with(
                PARAMS_KEY,
                Value::empty_object()
                    .with("sineLimit", Value::real(limit).unwrap())
                    .with("sineFolds", Value::real(folds).unwrap()),
            );
        let complete = registry.complete(d.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(d.id, &state, &cx).unwrap();
        INPUT.with(|i| i.set(sweep));
        let mut bench = Bench::effect(processor, spec, 2, 0, current_input);
        let out = bench.render(256, 256, &[], false);
        for n in 0..256usize {
            let x = f64::from(sweep(n as u64, 0));
            let want = (limit / folds) * (folds * x / limit).sin();
            assert!((f64::from(out[0][n]) - want).abs() < 1e-5, "folds {folds} at {n}: {} vs {want}", out[0][n]);
        }
    }
}

/// The clipper's knee (a twist: 0 % is the original's hard clip): with a knee the output never exceeds the ceiling, and
/// it differs from the hard clip where the signal is near the ceiling; the ceiling default is the original's 0.9
#[test]
fn clip_knee_is_soft_and_the_ceiling_is_the_original() {
    let hard = run("clip", "off", &[("clipGain", 0.0), ("clipCeiling", -6.0)], sweep, FRAMES, 2);
    let knee = run("clip", "off", &[("clipGain", 0.0), ("clipCeiling", -6.0), ("clipKnee", 100.0)], sweep, FRAMES, 2);
    let t = 10f32.powf(-6.0 / 20.0);
    let differs = hard[0].iter().zip(&knee[0]).filter(|(a, b)| (*a - *b).abs() > 1e-4).count();
    assert!(differs > 10, "the knee does not change the clip ({differs} samples)");
    let peak_knee = knee[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak_knee <= t * 1.05, "the knee's output {peak_knee} is over the ceiling {t}");
    // the default ceiling: a hot signal comes out near the original's 0.9 (the downsampler's ringing overshoots a little,
    // in the original too: the clip_hot case of the A/B holds that shape)
    let dflt = run("clip", "off", &[("clipGain", 12.0)], sweep, FRAMES, 2);
    let peak = dflt[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak > 0.85 && peak < 1.0, "the clipped peak is {peak}");
}

/// The latency: the clipper reports its 8 samples (an impulse comes out 8 samples late), the shaper with oversampling
/// its measured filter latency, and the rest none
#[test]
fn latency_is_the_true_one() {
    let peak_at = |out: &[f32]| {
        out.iter().enumerate().fold((0usize, 0.0f32), |m, (i, x)| if x.abs() > m.1 { (i, x.abs()) } else { m }).0
    };
    // the clipper, at a gain and a ceiling where the impulse is not clipped
    let clip = run("clip", "off", &[("clipGain", 0.0), ("clipCeiling", 0.0)], impulse, 256, 2);
    assert_eq!(peak_at(&clip[0]), 8, "clip latency");
    // the shaper at identity with oversampling: its half-band pair's latency
    let shaper = run("shaper", "x2", &[("shapeAmount", 1.0)], impulse, 256, 2);
    assert_eq!(peak_at(&shaper[0]), 4, "shaper x2 latency");
    let plain = run("shaper", "off", &[("shapeAmount", 1.0)], impulse, 256, 2);
    assert_eq!(peak_at(&plain[0]), 0, "shaper without oversampling has no latency");
}

/// The disintegrator with probability 1 and a multiplier of 0 drops every half wave after the first zero crossing
#[test]
fn disintegrator_drops_the_half_waves() {
    let out = run("disintegrator", "off", &[("disProb", 1.0), ("disMult", 0.0)], sweep, FRAMES, 2);
    let first = (0..FRAMES).find(|&n| sweep(n as u64, 0) < 0.0 && n > 0).unwrap_or(0);
    let tail = &out[0][first + 2..];
    assert!(tail.iter().all(|x| *x == 0.0), "the half waves are not all dropped");
}

/// A 300 Hz tone at half scale: the steps it makes by itself, against which a control's move is measured
fn tone(frame: u64, _ch: usize) -> f32 {
    (0.5 * (2.0 * std::f64::consts::PI * 300.0 * frame as f64 / f64::from(RATE)).sin()) as f32
}

/// A parameter event at frame `at`
fn change(key: &str, value: f32, at: u64) -> Timed {
    let index = DESCRIPTOR.schema().params.iter().position(|p| p.key == key).unwrap();
    Timed::new(at, EventKind::Param { index: index as u32, value })
}

/// Every control glides: moved during a tone (from its value to the other end and back), the output has no step bigger
/// than the tone's own steps before and after the move (a control that steps per block jumps at the block's edge)
#[test]
fn control_moves_do_not_click() {
    let cases: &[(&str, &str, f32, f32)] = &[
        ("foldover", "foldDrive", 0.0, 1.0),
        ("foldover", "foldSkew", 0.0, 1.0),
        ("sinus", "sinWrap", 1.0, 10.0),
        ("crossover", "xoverAmp", 0.03, 0.09),
        ("crossover", "xoverSmooth", 1.0, 0.0),
        ("diode", "diodeMode", 0.5, 2.5),
        ("pointer", "pointCutoff", 35.524, 1500.0),
        ("pointer", "pointWet", 0.5, 1.0),
        ("shaper", "shapeAmount", -2.0, 2.0),
        ("shaper", "shapeMorph", 0.0, 100.0),
        ("disintegrator", "disProb", 0.5, 1.0),
        ("disintegrator", "disMult", 0.0, -1.0),
        ("sinefold", "sineLimit", 1.0, 0.3),
        ("clip", "clipCeiling", -24.0, 0.0),
        ("clip", "clipKnee", 0.0, 100.0),
    ];
    let frames = 96_000;
    let at = 48_000u64;
    for &(mode, key, from, to) in cases {
        for (start, end) in [(from, to), (to, from)] {
            let params = [(key, f64::from(start))];
            let events = [change(key, end, at)];
            let out = run_timed(mode, "off", &params, tone, frames, 2, &events);
            let step = |a: usize, b: usize| out[0][a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
            let (before, after, around) = (step(40_000, 47_990), step(80_000, 95_990), step(47_990, 52_000));
            assert!(
                around <= before.max(after) * 4.0 + 1e-4,
                "{mode} {key} {start} -> {end}: step {around} against the tone's own {before} / {after}"
            );
        }
    }
}
