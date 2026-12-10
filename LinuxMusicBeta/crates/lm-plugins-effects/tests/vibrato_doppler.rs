//! Vibrato and Doppler: the contract, the A/B of each mode against its own LADSPA plugin (TAP Vibrato `tap_vibrato`,
//! TAP Reflector `tap_reflector`, rendered mono by `tools/ladspa-ab/render` from the compiled
//! `build/plugins/ladspa/`; the references and their command lines are in `tests/data/vibratodoppler/ab/`), the
//! latency of the vibrato's dry path, and that each mode is audible at its defaults. The inputs are made here, by the
//! functions below; `LM_VIBDOP_REFS_OUT=<dir>` writes them (as f32 files) for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::vibrato_doppler::DESCRIPTOR, "vibratodoppler");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::vibrato_doppler::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec, Processor};
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// Frames of every case: 1/6 s (eight references of 32 KB each, under the 300 KB of a unit)
const FRAMES: usize = 8000;

type InputFn = fn(u64, usize, u32) -> f32;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A 440 Hz tone with a slow swell
fn tone(frame: u64, _ch: usize, rate: u32) -> f32 {
    let t = frame as f32 / rate as f32;
    0.5 * (t * 440.0 * std::f32::consts::TAU).sin() * (0.6 + 0.4 * (t * 7.0 * std::f32::consts::TAU).sin())
}

/// Noise at half scale
fn steady(frame: u64, _ch: usize, _rate: u32) -> f32 {
    0.5 * noise(frame, 0)
}

/// Noise past full scale
fn hot(frame: u64, _ch: usize, _rate: u32) -> f32 {
    1.2 * noise(frame, 0)
}

/// A logarithmic sweep from 20 Hz to 20 kHz over the case
fn sweep(frame: u64, _ch: usize, rate: u32) -> f32 {
    let total = FRAMES as f64 / f64::from(rate);
    let t = frame as f64 / f64::from(rate);
    let phase = std::f64::consts::TAU * (20.0 * t + (20_000.0 - 20.0) * t * t / (2.0 * total));
    (0.8 * phase.sin()) as f32
}

/// One case: its mode and parameters by the plugin's keys, and the renderer's command for the same values (its label
/// and its ports' names and values)
struct Spec {
    name: &'static str,
    mode: &'static str,
    /// The plugin's parameters over the defaults (keys of the schema)
    params: &'static [(&'static str, f64)],
    input: InputFn,
    /// The renderer's label, its ports' names and values (the command line of the references)
    label: &'static str,
    ports: &'static [(&'static str, f64)],
}

const CASES: &[Spec] = &[
    Spec {
        name: "vib_defaults",
        mode: "vibrato",
        params: &[("vibFreq", 5.0), ("vibDepth", 2.0), ("vibDry", -90.0), ("vibWet", 0.0)],
        input: tone,
        label: "tap_vibrato",
        ports: &[("Frequency [Hz]", 5.0), ("Depth [%]", 2.0), ("Dry Level [dB]", -90.0), ("Wet Level [dB]", 0.0)],
    },
    // at 3 Hz the full depth is limited to half the ring: the clip of the original
    Spec {
        name: "vib_deep_clip",
        mode: "vibrato",
        params: &[("vibFreq", 3.0), ("vibDepth", 20.0), ("vibDry", -90.0), ("vibWet", 0.0)],
        input: sweep,
        label: "tap_vibrato",
        ports: &[("Frequency [Hz]", 3.0), ("Depth [%]", 20.0), ("Dry Level [dB]", -90.0), ("Wet Level [dB]", 0.0)],
    },
    Spec {
        name: "vib_mix",
        mode: "vibrato",
        params: &[("vibFreq", 6.0), ("vibDepth", 1.0), ("vibDry", -6.0), ("vibWet", -3.0)],
        input: steady,
        label: "tap_vibrato",
        ports: &[("Frequency [Hz]", 6.0), ("Depth [%]", 1.0), ("Dry Level [dB]", -6.0), ("Wet Level [dB]", -3.0)],
    },
    // a slower, shallower vibrato, with the dry on: the wet centred on the dry at a small depth
    Spec {
        name: "vib_mid",
        mode: "vibrato",
        params: &[("vibFreq", 6.0), ("vibDepth", 0.5), ("vibDry", -3.0), ("vibWet", 0.0)],
        input: sweep,
        label: "tap_vibrato",
        ports: &[("Frequency [Hz]", 6.0), ("Depth [%]", 0.5), ("Dry Level [dB]", -3.0), ("Wet Level [dB]", 0.0)],
    },
    // the dry path alone, on the original's own build: the dry does not depend on the depth, so it is the original's
    Spec {
        name: "vib_dry_only",
        mode: "vibrato",
        params: &[("vibFreq", 5.0), ("vibDepth", 2.0), ("vibDry", 0.0), ("vibWet", -90.0)],
        input: tone,
        label: "tap_vibrato",
        ports: &[("Frequency [Hz]", 5.0), ("Depth [%]", 2.0), ("Dry Level [dB]", 0.0), ("Wet Level [dB]", -90.0)],
    },
    Spec {
        name: "refl_defaults",
        mode: "reflector",
        params: &[("reflFragment", 415.0), ("reflDry", -90.0), ("reflWet", 0.0)],
        input: tone,
        label: "tap_reflector",
        ports: &[("Fragment Length [ms]", 415.0), ("Dry Level [dB]", -90.0), ("Wet Level [dB]", 0.0)],
    },
    Spec {
        name: "refl_short_mix",
        mode: "reflector",
        params: &[("reflFragment", 100.0), ("reflDry", -6.0), ("reflWet", -3.0)],
        input: steady,
        label: "tap_reflector",
        ports: &[("Fragment Length [ms]", 100.0), ("Dry Level [dB]", -6.0), ("Wet Level [dB]", -3.0)],
    },
    Spec {
        name: "refl_hot",
        mode: "reflector",
        params: &[("reflFragment", 60.0), ("reflDry", -90.0), ("reflWet", 0.0)],
        input: hot,
        label: "tap_reflector",
        ports: &[("Fragment Length [ms]", 60.0), ("Dry Level [dB]", -90.0), ("Wet Level [dB]", 0.0)],
    },
];

/// The state of a case: its mode and parameters, on top of the defaults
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

/// The processor of a mode and parameters on `channels` channels
fn processor_of(mode: &str, params: &[(&str, f64)], channels: u16) -> Box<dyn Processor> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state_of(mode, params);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    registry.build(d.id, &state, &cx).unwrap()
}

/// The port's output over `frames` on `channels` channels for `input`
fn render_with(mode: &str, params: &[(&str, f64)], channels: u16, input: InputFn, frames: usize) -> Vec<Vec<f32>> {
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let processor = processor_of(mode, params, channels);
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input);
    bench.render(frames, 256, &[], false)
}

fn render(mode: &str, params: &[(&str, f64)], input: InputFn) -> Vec<f32> {
    render_with(mode, params, 1, input, FRAMES).remove(0)
}

/// The renderer's reference of a case (mono), from `tests/data/vibratodoppler/ab/`
fn reference(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/vibratodoppler/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// Writes the inputs of the references (`LM_VIBDOP_REFS_OUT=<dir>`), and does nothing otherwise
#[test]
fn write_the_reference_inputs_when_asked() {
    let Ok(dir) = std::env::var("LM_VIBDOP_REFS_OUT") else { return };
    for spec in CASES {
        let mut bytes = Vec::with_capacity(FRAMES * 4);
        for frame in 0..FRAMES as u64 {
            bytes.extend_from_slice(&(spec.input)(frame, 0, RATE).to_le_bytes());
        }
        fs::write(Path::new(&dir).join(format!("{}.in.f32", spec.name)), bytes).unwrap();
        let ports: Vec<String> = spec.ports.iter().map(|(n, v)| format!("\"{n}={v}\"")).collect();
        println!(
            "render <lib>/{}.so {} 48000 {n}.in.f32 {n}.f32 {}",
            spec.label,
            spec.label,
            ports.join(" "),
            n = spec.name
        );
    }
}

/// Each case against the original's output, mono: the residue under the peak of the reference, in dB. Every case is
/// measured and printed before the check, so a failing case does not hide the others
#[test]
fn it_matches_the_original_on_every_case() {
    let mut failures = Vec::new();
    for spec in CASES {
        let ours = render(spec.mode, spec.params, spec.input);
        let theirs = reference(spec.name);
        assert_eq!(theirs.len(), FRAMES, "{}", spec.name);
        let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        // (the reflector is nearly silent in its first 0.8 s, the time its ring takes to fill: a small peak is still a check)
        assert!(peak > 1e-4, "{}: the reference is silent", spec.name);
        let worst = ours.iter().zip(&theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!(
            "vibratodoppler {}: residue {residue:.1} dB (peak {peak:.4}, ours rms {:.4}, theirs rms {:.4})",
            spec.name,
            rms(&ours),
            rms(&theirs)
        );
        if residue >= -90.0 {
            failures.push(format!("{}: the residue is {residue:.1} dB", spec.name));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("; "));
}

/// The vibrato's dry path comes out at the latency the unit reports, and the reflector's dry path has none
#[test]
fn the_latency_is_where_the_dry_path_comes_out() {
    fn impulse(frame: u64, _ch: usize, _rate: u32) -> f32 {
        if frame == 100 { 1.0 } else { 0.0 }
    }
    // the dry path alone: the wet level off
    let vib = processor_of("vibrato", &[("vibDry", 0.0), ("vibWet", -90.0)], 1);
    let latency = vib.latency();
    assert_eq!(latency, 1527, "the dry path's delay at 48 kHz (the renderer measures it on the original)");
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let mut bench =
        Bench::effect(processor_of("vibrato", &[("vibDry", 0.0), ("vibWet", -90.0)], 1), spec, 1, 0, impulse);
    let out = bench.render(FRAMES, 256, &[], false).remove(0);
    let at = out.iter().position(|v| v.abs() > 0.5).expect("the impulse comes out");
    assert_eq!(at as u32, 100 + latency);

    // the wet path is centred on the same delay: a wet-only click at no depth comes out at the same latency
    let centred = processor_of("vibrato", &[("vibFreq", 0.0), ("vibDry", -90.0), ("vibWet", 0.0)], 1);
    assert_eq!(centred.latency(), latency);
    let mut bench = Bench::effect(
        processor_of("vibrato", &[("vibFreq", 0.0), ("vibDry", -90.0), ("vibWet", 0.0)], 1),
        spec,
        1,
        0,
        impulse,
    );
    let out = bench.render(FRAMES, 256, &[], false).remove(0);
    assert_eq!(out.iter().position(|v| v.abs() > 0.5), Some(100 + latency as usize));

    let refl = processor_of("reflector", &[("reflDry", 0.0), ("reflWet", -90.0)], 1);
    assert_eq!(refl.latency(), 0);
    let mut bench =
        Bench::effect(processor_of("reflector", &[("reflDry", 0.0), ("reflWet", -90.0)], 1), spec, 1, 0, impulse);
    let out = bench.render(FRAMES, 256, &[], false).remove(0);
    assert_eq!(out.iter().position(|v| v.abs() > 0.5), Some(100));
}

/// Each mode is audible at its defaults: the vibrato's modulation differs from a plain delay of the same length (its
/// frequency at 0). The reflector's fragment is 415 ms and its buffer holds twice that, so its sound only fills in after
/// about 0.8 s: it is rendered for two seconds and measured over the last one
#[test]
fn each_mode_is_audible_at_its_defaults() {
    let half = FRAMES / 2;
    let vib = render("vibrato", &[], tone);
    let plain = render("vibrato", &[("vibFreq", 0.0), ("vibDepth", 0.0)], tone);
    let diff: Vec<f32> = vib.iter().zip(&plain).map(|(a, b)| a - b).collect();
    let ratio = rms(&diff[half..]) / rms(&plain[half..]);
    println!("vibrato at its defaults against a plain delay: {:.1} dB", 20.0 * ratio.log10());
    assert!(ratio > 0.01, "the vibrato at its defaults is a plain delay ({ratio})");
    assert!(rms(&vib[half..]) > 0.05, "the vibrato at its defaults is silent");

    const TWO_S: usize = 96_000;
    let refl = render_with("reflector", &[], 1, tone, TWO_S).remove(0);
    let input: Vec<f32> = (0..TWO_S as u64).map(|f| tone(f, 0, RATE)).collect();
    let level = rms(&refl[TWO_S / 2..]) / rms(&input[TWO_S / 2..]);
    println!("reflector at its defaults: level {level:.3} of the input (last second)");
    assert!(level > 0.05, "the reflector at its defaults is silent ({level})");
}

/// Both modes build and run on a stereo channel, every sample finite
#[test]
fn both_modes_run_on_a_stereo_channel() {
    for mode in ["vibrato", "reflector"] {
        let out = render_with(mode, &[], 2, steady, 2048);
        assert_eq!(out.len(), 2);
        assert!(out.iter().flatten().all(|v| v.is_finite()), "{mode}: a non-finite sample");
    }
}

/// A control turned while a tone plays glides: the sweep is 64 steps, one every 64 frames, from the default to the
/// target, and the largest sample step through it is no larger than twice the tone's own steps before it (a jump of
/// the delay or of a level would step the sound)
#[test]
fn a_control_swept_during_a_tone_glides() {
    const STEPS: usize = 64;
    const HOP: usize = 64;
    const START: usize = 60_000;
    const FRAMES_SWEPT: usize = 90_000;
    // (mode, the key, the default it starts from, the target)
    let cases: [(&str, &str, f32, f32); 5] = [
        ("vibrato", "vibDepth", 2.0, 10.0),
        ("vibrato", "vibFreq", 5.0, 2.0),
        ("vibrato", "vibWet", 0.0, -6.0),
        ("reflector", "reflFragment", 415.0, 380.0),
        ("reflector", "reflWet", 0.0, -6.0),
    ];
    let d = &DESCRIPTOR;
    for (mode, key, from, to) in cases {
        let index = d.schema().params.iter().position(|p| p.key == key).expect("a parameter of the unit");
        let events: Vec<Timed> = (0..STEPS)
            .map(|i| {
                let value = from + (to - from) * (i + 1) as f32 / STEPS as f32;
                Timed::new((START + i * HOP) as u64, EventKind::Param { index: index as u32, value })
            })
            .collect();
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let mut bench = Bench::effect(processor_of(mode, &[], 1), spec, 1, 0, tone);
        let out = bench.render(FRAMES_SWEPT, 256, &events, false).remove(0);
        let largest = |a: usize, b: usize| (a..b).map(|n| (out[n + 1] - out[n]).abs()).fold(0.0f32, f32::max);
        let steady = largest(START - 20_000, START - 5_000);
        let turn = largest(START - 200, START + STEPS * HOP + 200);
        println!("vibratodoppler {mode} {key}: largest sample step {turn:e} through the sweep, {steady:e} steady");
        assert!(turn < 2.0 * steady, "{mode} {key}: the sweep steps by {turn:e} against a steady {steady:e}");
    }
}
