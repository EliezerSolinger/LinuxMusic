//! Restoration: the contract, the physics of each mode, and the A/B against the original swh plugins (`declip_1195.so`
//! and `dc_remove_1207.so`, rendered by `tools/ladspa-ab/render`; the references in `tests/data/restoration/ab/`, their
//! commands in its README). The inputs are made here by the functions below; `LM_RESTORATION_REFS_OUT=<dir>` writes
//! them (and the renderer's command lines) for the references to be made again.

lm_plugin::contract_tests!(lm_plugins_effects::restoration::DESCRIPTOR, "restoration");

use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::restoration::{DESCRIPTOR, dc_pole, declip};
use lm_render::ProcessSpec;
use lm_state::Value;

const RATE: u32 = 48_000;
/// 0.1 s: the references stay small (one channel, 4 bytes a sample; the cases under 300 KB in all)
const FRAMES: usize = 4800;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

fn sine(frame: u64, hz: f32) -> f32 {
    (frame as f32 / RATE as f32 * hz * std::f32::consts::TAU).sin()
}

/// A noise burst of 50 ms at the start, then silence
fn burst(frame: u64, ch: usize) -> f32 {
    if frame < 2400 { 0.5 * noise(frame, ch) } else { 0.0 }
}

/// The declip cases: a hot sine and a hot noise (both sides), and a sweep past full scale on the left
fn hot_sine(frame: u64, ch: usize) -> f32 {
    if ch == 0 { 1.6 * sine(frame, 220.0) } else { 0.9 * sine(frame, 1234.0) }
}

fn noise_hot(frame: u64, ch: usize) -> f32 {
    if ch == 0 { 1.3 * noise(frame, 0) } else { 0.5 * noise(frame, 1) }
}

fn sweep_over(frame: u64, ch: usize) -> f32 {
    if ch == 0 {
        let t = frame as f32 / RATE as f32;
        // 50 Hz rising to 8 kHz in 0.1 s, 1.5 times full scale
        1.5 * (std::f32::consts::TAU * (50.0 * t + 0.5 * (8000.0 - 50.0) * t * t / (FRAMES as f32 / RATE as f32))).sin()
    } else {
        0.95 * sine(frame, 1000.0)
    }
}

/// The DC cases: a noise burst on an offset, and a step of offset that goes away
fn offset_burst(frame: u64, ch: usize) -> f32 {
    if ch == 0 { 0.3 + burst(frame, 0) } else { -0.2 + 0.4 * sine(frame, 100.0) }
}

fn dc_step(frame: u64, ch: usize) -> f32 {
    if ch == 0 { if frame < 2400 { 0.5 } else { 0.0 } } else { -0.25 }
}

/// One A/B case: its mode (the port's choice, the renderer's plugin), its two inputs, and the file names
struct Case {
    name: &'static str,
    mode: &'static str,
    /// The original's library and label
    library: &'static str,
    label: &'static str,
    input: fn(u64, usize) -> f32,
}

const CASES: &[Case] = &[
    Case { name: "hot_sine", mode: "declip", library: "declip_1195.so", label: "declip", input: hot_sine },
    Case { name: "noise_hot", mode: "declip", library: "declip_1195.so", label: "declip", input: noise_hot },
    Case { name: "sweep_over", mode: "declip", library: "declip_1195.so", label: "declip", input: sweep_over },
    Case { name: "offset_burst", mode: "dc", library: "dc_remove_1207.so", label: "dcRemove", input: offset_burst },
    Case { name: "dc_step", mode: "dc", library: "dc_remove_1207.so", label: "dcRemove", input: dc_step },
];

/// The port's output over `frames` frames of `input` (both sides), in `mode` at `rate`
fn render(mode: &str, rate: u32, input: fn(u64, usize) -> f32, frames: usize) -> Vec<Vec<f32>> {
    thread_local! {
        static INPUT: std::cell::Cell<Option<fn(u64, usize) -> f32>> = const { std::cell::Cell::new(None) };
    }
    fn case_input(frame: u64, ch: usize, _rate: u32) -> f32 {
        INPUT.with(|i| i.get()).expect("an input")(frame, ch)
    }
    INPUT.with(|i| i.set(Some(input)));
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object().with("mode", Value::text(mode));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, case_input);
    bench.render(frames, 256, &[], false)
}

/// The mono input of one side, as the renderer reads it: little-endian f32
fn side_bytes(input: fn(u64, usize) -> f32, ch: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAMES * 4);
    for frame in 0..FRAMES as u64 {
        out.extend_from_slice(&input(frame, ch).to_le_bytes());
    }
    out
}

/// The references, read as the renderer wrote them: one side, f32
fn reference(name: &str, side: &str) -> Vec<f32> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/restoration/ab").join(format!("{name}.{side}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The A/B of every case and side: the largest difference of the port and the original, under 90 dB below the peak
#[test]
fn it_matches_the_original_on_every_case() {
    for case in CASES {
        let ours = render(case.mode, RATE, case.input, FRAMES);
        for (ch, side) in [(0usize, "left"), (1, "right")] {
            let theirs = reference(case.name, side);
            assert_eq!(theirs.len(), FRAMES, "{} {side}", case.name);
            let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.01, "{} {side}: the reference is silent", case.name);
            let worst = ours[ch].iter().zip(&theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
            let residue = 20.0 * (worst / peak).max(1e-12).log10();
            println!("{} {side}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
            assert!(residue < -90.0, "{} {side}: residue {residue} dB", case.name);
        }
    }
}

/// The declipper: what is within ±0.8 passes as it is; past it the curve rounds off and never leaves ±1, and it is
/// continuous at 0.8 (where the two laws meet at 0.8)
#[test]
fn declip_passes_the_quiet_and_rounds_the_hot() {
    for k in -79..=79 {
        let x = k as f32 / 100.0;
        assert_eq!(declip(x), x, "{x} passes as it is");
    }
    assert!((declip(0.8 + 1e-4) - 0.8).abs() < 1e-3, "continuous at +0.8: {}", declip(0.8 + 1e-4));
    assert!((declip(-0.8 - 1e-4) + 0.8).abs() < 1e-3, "continuous at -0.8: {}", declip(-0.8 - 1e-4));
    let mut last = 0.8f32;
    for k in 1..=1000 {
        let x = 0.8 + k as f32 * 0.01;
        let y = declip(x);
        assert!(y >= last && y < 1.0, "{x}: {y} rises and stays under 1");
        last = y;
    }
    assert!(declip(1000.0) > 0.999, "a huge peak comes to the ceiling: {}", declip(1000.0));
    // and the sign is odd
    for k in 1..=300 {
        let x = k as f32 / 100.0;
        assert_eq!(declip(-x), -declip(x));
    }
}

/// The processor's peak of a hot sine: under full scale, where the input is far past it
#[test]
fn declip_keeps_a_hot_sine_under_full_scale() {
    let out = render("declip", RATE, hot_sine, FRAMES);
    let peak = out[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak < 1.0 && peak > 0.95, "a 1.6 sine comes out at {peak}");
}

/// The DC remover takes an offset away and keeps the wave: the mean of the last half second is nothing and a 100 Hz
/// sine keeps its amplitude to 0.1 %
#[test]
fn dc_takes_the_offset_away_and_keeps_the_wave() {
    let frames = RATE as usize;
    let input = |frame: u64, ch: usize| -> f32 { if ch == 0 { 0.4 + sine(frame, 100.0) } else { 0.0 } };
    let out = render("dc", RATE, input, frames);
    let tail = &out[0][frames / 2..];
    let mean: f32 = tail.iter().sum::<f32>() / tail.len() as f32;
    let peak = tail.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(mean.abs() < 1e-3, "the mean is {mean}");
    // the high-pass at about 7.6 Hz has a gain of 1 / sqrt(1 + (7.6 / 100)^2) = 0.9971 at 100 Hz
    assert!((peak - 0.9971).abs() < 1e-3, "the 100 Hz wave keeps its amplitude: {peak}");
}

/// The cutoff is the same in Hz at any rate: a step's decay after the same time is the same at 48 and 96 kHz, and it
/// is the original's at 48 kHz (the pole 0.999 per sample)
#[test]
fn dc_cutoff_is_the_same_in_hertz_at_any_rate() {
    assert_eq!(dc_pole(48_000), 0.999f32, "the original's pole at 48 kHz");
    let at = |rate: u32, seconds: f64| {
        let frames = (f64::from(rate) * seconds) as usize + 1;
        let step = |_frame: u64, _ch: usize| 0.5;
        let out = render("dc", rate, step, frames);
        out[0][frames - 1]
    };
    for seconds in [0.02, 0.05] {
        let (a, b) = (at(48_000, seconds), at(96_000, seconds));
        println!("after {seconds} s: 48 kHz {a:.6}, 96 kHz {b:.6}");
        assert!((a - b).abs() < 2e-3, "{seconds} s: {a} against {b}");
    }
}

/// After a signal, silence settles to exact zero: the state is flushed before it reaches the denormal range
#[test]
fn dc_silence_settles_to_exact_zero() {
    let frames = 4 * RATE as usize;
    let input = |frame: u64, ch: usize| -> f32 { if frame < 2400 { 0.5 * noise(frame, ch) } else { 0.0 } };
    let out = render("dc", RATE, input, frames);
    assert!(out[0][frames - 1000..].iter().all(|x| *x == 0.0), "the tail of the silence is exact zero");
}

/// Writes the inputs and the renderer's command lines, for the references to be made again (behind an env var)
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_RESTORATION_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        for (ch, side) in [(0usize, "left"), (1, "right")] {
            let name = format!("{}.{side}", case.name);
            fs::write(dir.join(format!("{name}.in.f32")), side_bytes(case.input, ch)).unwrap();
            commands.push_str(&format!(
                "render <ladspa>/{lib} {label} 48000 {name}.in.f32 {name}.f32\n",
                lib = case.library,
                label = case.label
            ));
        }
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// A processor of `mode` on a stereo channel, built from the descriptor as the registry builds it
fn processor(mode: &str) -> Box<dyn lm_render::Processor> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object().with("mode", Value::text(mode));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    registry.build(d.id, &state, &cx).unwrap()
}

/// A NaN or an infinity from upstream passes once and does not stay in the DC remover's memory: the output is finite
/// from there on
#[test]
fn a_non_finite_sample_does_not_poison_the_dc_remover() {
    let frames = RATE as usize / 4;
    let input = |frame: u64, ch: usize| -> f32 {
        match (frame, ch) {
            (1000, 0) => f32::NAN,
            (2000, 1) => f32::INFINITY,
            _ => 0.3 * sine(frame, 100.0),
        }
    };
    let out = render("dc", RATE, input, frames);
    for side in &out {
        assert!(side.iter().all(|x| x.is_finite()), "a non-finite sample reached the output");
    }
}

/// A NaN or an infinity in the declipper is taken as silence, as in the DC remover: the output is finite
#[test]
fn declip_takes_a_non_finite_sample_as_silence() {
    assert_eq!(declip(f32::NAN), 0.0, "NaN comes out as silence");
    assert_eq!(declip(f32::INFINITY), 0.0, "+inf comes out as silence");
    assert_eq!(declip(f32::NEG_INFINITY), 0.0, "-inf comes out as silence");
    let input = |frame: u64, ch: usize| -> f32 {
        if frame == 500 && ch == 0 { f32::NAN } else { 1.2 * sine(frame, 300.0) }
    };
    let out = render("declip", RATE, input, FRAMES);
    assert!(out.iter().all(|side| side.iter().all(|x| x.is_finite())), "a non-finite sample reached the output");
}
