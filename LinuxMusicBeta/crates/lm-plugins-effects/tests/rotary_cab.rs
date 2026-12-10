//! Rotary Cabinet: the contract, the A/B of its speeds against TAP Rotary Speaker (`tap_rotspeak`, rendered stereo by
//! `tools/ladspa-ab/render` from a copy of the original with its read centred on the latency, see the README next to
//! the references in `tests/data/rotarycab/ab/`), the latency the unit reports, the speed switch with its inertia, and
//! that the unit is audible at its defaults. The inputs are made here, by the functions below; `LM_ROTARY_REFS_OUT=<dir>`
//! writes them (as interleaved f32 files) for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::rotary_cab::DESCRIPTOR, "rotarycab");

use std::fs;
use std::path::Path;

mod measure;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::rotary_cab::DESCRIPTOR;
use lm_render::{ProcessSpec, Processor};
use lm_state::{PARAMS_KEY, Value};
use measure::Signal;

const RATE: u32 = 48_000;
/// Frames of every case: 1/6 s, stereo (four references of 64 KB each, under the 300 KB of a unit)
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

/// A 220 Hz tone with a slow swell, its right channel a little apart, and a little noise
fn music(frame: u64, ch: usize, rate: u32) -> f32 {
    let t = frame as f32 / rate as f32;
    0.4 * (t * 220.0 * std::f32::consts::TAU + ch as f32 * 0.3).sin()
        * (0.6 + 0.4 * (t * 3.0 * std::f32::consts::TAU).sin())
        + 0.15 * noise(frame, ch)
}

/// Noise at half scale
fn steady(frame: u64, ch: usize, _rate: u32) -> f32 {
    0.5 * noise(frame, ch)
}

/// Noise past full scale
fn hot(frame: u64, ch: usize, _rate: u32) -> f32 {
    1.2 * noise(frame, ch)
}

/// A logarithmic sweep from 20 Hz to 20 kHz over the case, the right channel a quarter turn behind
fn sweep(frame: u64, ch: usize, rate: u32) -> f32 {
    let total = FRAMES as f64 / f64::from(rate);
    let t = frame as f64 / f64::from(rate);
    let phase = std::f64::consts::TAU * (20.0 * t + (20_000.0 - 20.0) * t * t / (2.0 * total)) + ch as f64 * 0.25;
    (0.8 * phase.sin()) as f32
}

/// One case: its parameters by the plugin's keys (over the defaults), its input, and the renderer's command for the same
/// values (the ports' names and values)
struct Spec {
    name: &'static str,
    /// The plugin's parameters over the defaults (keys of the schema)
    params: &'static [(&'static str, f64)],
    input: InputFn,
    /// The renderer's ports and their values (the command line of the references)
    ports: &'static [(&'static str, f64)],
}

const CASES: &[Spec] = &[
    // the port's defaults: the slow speeds, the mic distance at 25 % and the balance in the middle
    Spec {
        name: "rot_defaults",
        params: &[("hornSlow", 0.8), ("rotorSlow", 0.7), ("micDistance", 25.0), ("hornBalance", 0.5), ("fast", 0.0)],
        input: music,
        ports: &[
            ("Horn Frequency [Hz]", 0.8),
            ("Rotor Frequency [Hz]", 0.7),
            ("Mic Distance [%]", 25.0),
            ("Rotor/Horn Mix", 0.5),
        ],
    },
    // the fast speeds, a full mic distance, most of the sound from the drum; the switch is on at build (a constant speed)
    Spec {
        name: "rot_fast",
        params: &[("hornFast", 6.7), ("rotorFast", 5.9), ("micDistance", 100.0), ("hornBalance", 0.2), ("fast", 1.0)],
        input: sweep,
        ports: &[
            ("Horn Frequency [Hz]", 6.7),
            ("Rotor Frequency [Hz]", 5.9),
            ("Mic Distance [%]", 100.0),
            ("Rotor/Horn Mix", 0.2),
        ],
    },
    // a hot input at full scale, the horn most of the sound and the drum at 0 Hz (the original's clip of its depth)
    Spec {
        name: "rot_hot",
        params: &[("hornSlow", 4.0), ("rotorSlow", 0.0), ("micDistance", 60.0), ("hornBalance", 0.8), ("fast", 0.0)],
        input: hot,
        ports: &[
            ("Horn Frequency [Hz]", 4.0),
            ("Rotor Frequency [Hz]", 0.0),
            ("Mic Distance [%]", 60.0),
            ("Rotor/Horn Mix", 0.8),
        ],
    },
    // the original's own defaults, all rotors standing still (the depth at its clip): the port with those values
    Spec {
        name: "rot_still",
        params: &[("hornSlow", 0.0), ("rotorSlow", 0.0), ("micDistance", 25.0), ("hornBalance", 0.5), ("fast", 0.0)],
        input: steady,
        ports: &[
            ("Horn Frequency [Hz]", 0.0),
            ("Rotor Frequency [Hz]", 0.0),
            ("Mic Distance [%]", 25.0),
            ("Rotor/Horn Mix", 0.5),
        ],
    },
];

/// The state of a case: its parameters, on top of the defaults
fn state_of(params: &[(&str, f64)]) -> Value {
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object();
    if !params.is_empty() {
        state = state.with(PARAMS_KEY, p);
    }
    state
}

/// The processor of parameters on `channels` channels
fn processor_of(params: &[(&str, f64)], channels: u16) -> Box<dyn Processor> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = state_of(params);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    registry.build(d.id, &state, &cx).unwrap()
}

/// The port's output over `frames` on two channels for `input`: the left and the right
fn render_with(params: &[(&str, f64)], input: InputFn, frames: usize) -> Vec<Vec<f32>> {
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let processor = processor_of(params, 2);
    let mut bench = Bench::effect(processor, spec, 2, 0, input);
    bench.render(frames, 256, &[], false)
}

/// The renderer's reference of a case (stereo, interleaved), from `tests/data/rotarycab/ab/`
fn reference(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/rotarycab/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// Writes the inputs of the references (`LM_ROTARY_REFS_OUT=<dir>`), and does nothing otherwise
#[test]
fn write_the_reference_inputs_when_asked() {
    let Ok(dir) = std::env::var("LM_ROTARY_REFS_OUT") else { return };
    for spec in CASES {
        let mut bytes = Vec::with_capacity(FRAMES * 8);
        for frame in 0..FRAMES as u64 {
            for ch in 0..2 {
                bytes.extend_from_slice(&(spec.input)(frame, ch, RATE).to_le_bytes());
            }
        }
        fs::write(Path::new(&dir).join(format!("{}.in.f32", spec.name)), bytes).unwrap();
        let ports: Vec<String> = spec.ports.iter().map(|(n, v)| format!("\"{n}={v}\"")).collect();
        println!(
            "render <centred>/tap_rotspeak_centred.so tap_rotspeak 48000 {n}.in.f32 {n}.f32 {}",
            ports.join(" "),
            n = spec.name
        );
    }
}

/// Each case against the original's output, stereo: the residue under the peak of the reference, in dB. Every case is
/// measured and printed before the check, so a failing case does not hide the others
#[test]
fn it_matches_the_original_on_every_case() {
    let mut failures = Vec::new();
    for spec in CASES {
        let ours = render_with(spec.params, spec.input, FRAMES);
        let ours: Vec<f32> = (0..FRAMES).flat_map(|f| [ours[0][f], ours[1][f]]).collect();
        let theirs = reference(spec.name);
        assert_eq!(theirs.len(), FRAMES * 2, "{}", spec.name);
        let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 1e-4, "{}: the reference is silent", spec.name);
        let worst = ours.iter().zip(&theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!(
            "rotarycab {}: residue {residue:.1} dB (peak {peak:.4}, ours rms {:.4}, theirs rms {:.4})",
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

/// The signal comes out at the latency the unit reports: at rest (no Doppler) an impulse comes out at the latency, to
/// within the two samples the crossover's phase moves its peak (the original, at rest, does the same)
#[test]
fn the_latency_is_where_the_signal_comes_out() {
    fn impulse(frame: u64, _ch: usize, _rate: u32) -> f32 {
        if frame == 100 { 1.0 } else { 0.0 }
    }
    let rest: &[(&str, f64)] = &[("hornSlow", 0.0), ("rotorSlow", 0.0), ("micDistance", 0.0), ("hornBalance", 0.5)];
    let latency = processor_of(rest, 2).latency();
    assert_eq!(latency, 2292, "the half ring at 48 kHz");
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let mut bench = Bench::effect(processor_of(rest, 2), spec, 2, 0, impulse);
    let out = bench.render(FRAMES, 256, &[], false);
    let at = out[0]
        .iter()
        .enumerate()
        .fold((0, 0.0f32), |(ia, pa), (i, v)| if v.abs() > pa { (i, v.abs()) } else { (ia, pa) })
        .0;
    let offset = at as i64 - 100 - i64::from(latency);
    assert!(offset.abs() <= 2, "the impulse peaks {offset} samples from the latency");
}

/// The largest step between two samples of `x` over `range`
fn largest_step(x: &[f32], range: std::ops::Range<usize>) -> f32 {
    x[range].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
}

/// The fast case against the original to -100 dB: its read positions round the way the original's do (the Doppler depth
/// is the original's, computed as `a * (rate / 200)`, and the filters' sine and cosine are stored as floats): at -92 dB
/// the case had a float rounding of the read position in a few frames
#[test]
fn the_fast_case_matches_the_original_to_100_db() {
    let spec = CASES.iter().find(|c| c.name == "rot_fast").unwrap();
    let ours = render_with(spec.params, spec.input, FRAMES);
    let ours: Vec<f32> = (0..FRAMES).flat_map(|f| [ours[0][f], ours[1][f]]).collect();
    let theirs = reference(spec.name);
    let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let worst = ours.iter().zip(&theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    let residue = 20.0 * (worst / peak).max(1e-12).log10();
    assert!(residue < -100.0, "the fast case's residue is {residue:.1} dB");
}

/// Every continuous control moved in the middle of a steady tone (at frame 24000) makes no step larger than the tone's
/// own: the mic distance and the balance glide over the block (the rotors at rest, so only the levels move)
#[test]
fn a_control_swept_during_a_tone_does_not_step() {
    let rest: &[(&str, f64)] = &[("hornSlow", 0.0), ("rotorSlow", 0.0), ("micDistance", 25.0), ("hornBalance", 0.5)];
    // The move at the middle of a block (the glide runs over the rest of the block, as the crate's knobs do) and at the
    // largest level of the tone: the drum's read at rest is exactly the latency behind the input, so the output at a
    // frame is the input one latency earlier
    let level = |f: u64| (f as f64 * 220.0 * std::f64::consts::TAU / 48_000.0).sin().abs();
    let at = (23_000u64..26_000).filter(|f| f % 256 == 128).max_by(|a, b| level(a - 2292).total_cmp(&level(b - 2292))).unwrap();
    for (key, to) in [("micDistance", 100.0f32), ("hornBalance", 0.0)] {
        let events = [measure::change(&DESCRIPTOR, key, to, at)];
        let out = measure::render_with(&DESCRIPTOR, 2, rest, Signal::nominal(220.0), 60_000, &events);
        let x = &out[0];
        let own = largest_step(x, 8_000..23_000).max(largest_step(x, 45_000..55_000));
        let across = largest_step(x, 23_000..30_000);
        assert!(own > 0.0, "{key}: the steady tone is silent");
        assert!(across <= own * 1.1, "{key}: a step of {across} across the move, the tone's own is {own}");
    }
}

/// The unit is audible at its defaults: its rotation changes the sound against the same unit with both rotors at rest
#[test]
fn it_is_audible_at_its_defaults() {
    let half = FRAMES / 2;
    let turning = render_with(&[], music, FRAMES);
    let still = render_with(&[("hornSlow", 0.0), ("rotorSlow", 0.0)], music, FRAMES);
    let diff: Vec<f32> = turning[0].iter().zip(&still[0]).skip(half).map(|(a, b)| a - b).collect();
    let ratio = rms(&diff) / rms(&still[0][half..]);
    println!("rotarycab at its defaults against the rotors at rest: {:.1} dB", 20.0 * ratio.log10());
    assert!(ratio > 0.1, "the rotation at its defaults is hardly heard ({ratio})");
    assert!(rms(&turning[0][half..]) > 0.05, "the unit at its defaults is silent");
}

/// Both sides run, every sample finite, on a stereo channel and on a mono one
#[test]
fn both_sides_run_and_stay_finite() {
    for channels in [1u16, 2] {
        let out = render_with_channels(&[], steady, 2048, channels);
        assert_eq!(out.len(), usize::from(channels));
        assert!(out.iter().flatten().all(|v| v.is_finite()), "a non-finite sample on {channels} channels");
    }
}

fn render_with_channels(params: &[(&str, f64)], input: InputFn, frames: usize, channels: u16) -> Vec<Vec<f32>> {
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let processor = processor_of(params, channels);
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input);
    bench.render(frames, 256, &[], false)
}
