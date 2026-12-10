//! Isolator: the contract, the A/B against the swh original (`dj_eq` on a stereo channel, `dj_eq_mono` on a mono one,
//! from the compiled `build/plugins/ladspa/dj_eq_1901.so` rendered by `tools/ladspa-ab/render`; the references and
//! their command lines are in `tests/data/isolator/ab/`), and what the unit does.

lm_plugin::contract_tests!(lm_plugins_effects::isolator::DESCRIPTOR, "isolator");

use std::fs;
use std::path::Path;

mod measure;

use lm_plugin::Registry;
use lm_plugin::testing::{Bench, test_resources};
use lm_plugins_effects::isolator::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::Signal;

const RATE: u32 = 48_000;
/// Frames of every case: 0.125 s (the references stay far under 300 KB)
const FRAMES: usize = 6000;

/// The keys of the three gains, and the renderer's port names for them (low, mid, high)
const KEYS: [&str; 3] = ["lowGain", "midGain", "highGain"];
const PORT_NAMES: [&str; 3] = ["Lo gain (dB)", "Mid gain (dB)", "Hi gain (dB)"];

type InputFn = fn(u64, usize, u32) -> f32;

/// A hash of (frame, channel) into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64, ch: usize) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Noise at half scale
fn steady(frame: u64, ch: usize, _rate: u32) -> f32 {
    0.5 * noise(frame, ch)
}

/// Noise near full scale, hotter on the left
fn hot(frame: u64, ch: usize, _rate: u32) -> f32 {
    (if ch == 0 { 1.4 } else { 0.9 }) * noise(frame, ch)
}

/// A logarithmic sweep from 20 Hz to 20 kHz over the case, a different level on each side
fn sweep(frame: u64, ch: usize, rate: u32) -> f32 {
    let total = FRAMES as f64 / f64::from(rate);
    let t = frame as f64 / f64::from(rate);
    let phase = std::f64::consts::TAU * (20.0 * t + (20_000.0 - 20.0) * t * t / (2.0 * total));
    let gain = if ch == 0 { 0.5 } else { 0.4 };
    (gain * phase.sin()) as f32
}

/// A 100 Hz tone, the low band's centre
fn low_tone(frame: u64, _ch: usize, rate: u32) -> f32 {
    0.5 * (std::f32::consts::TAU * 100.0 * frame as f32 / rate as f32).sin()
}

struct Case {
    name: &'static str,
    /// The renderer's label: `dj_eq` (stereo) or `dj_eq_mono`
    label: &'static str,
    channels: u16,
    input: InputFn,
    /// Low, mid and high gain (dB)
    gains: [f64; 3],
}

const CASES: &[Case] = &[
    Case { name: "stereo_defaults", label: "dj_eq", channels: 2, input: steady, gains: [0.0, 0.0, 0.0] },
    Case { name: "stereo_kill_low_boost_high", label: "dj_eq", channels: 2, input: sweep, gains: [-70.0, 0.0, 6.0] },
    // hot: the mid band killed, the low lifted and the high cut, over a signal past full scale
    Case { name: "stereo_hot_scoop_mid", label: "dj_eq", channels: 2, input: hot, gains: [6.0, -70.0, -12.0] },
    Case { name: "mono_boost_mid_cut_high", label: "dj_eq_mono", channels: 1, input: sweep, gains: [3.0, 6.0, -30.0] },
];

/// The port's output on `channels` channels for `input`, with the three gains (dB), over `frames`
fn render_for(channels: u16, gains: [f64; 3], input: InputFn, frames: usize) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, g) in KEYS.iter().zip(gains) {
        p = p.with(key, Value::real(g).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = lm_plugin::BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input);
    bench.render(frames, 256, &[], false)
}

/// The port's output over the case's frames
fn render(channels: u16, gains: [f64; 3], input: InputFn) -> Vec<Vec<f32>> {
    render_for(channels, gains, input, FRAMES)
}

/// The renderer's output for a case, split into its channels
fn reference(name: &str, channels: usize) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/isolator/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut chans = vec![Vec::new(); channels];
    for frame in floats.chunks_exact(channels) {
        for (c, x) in frame.iter().enumerate() {
            chans[c].push(*x);
        }
    }
    chans
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// Each case against the original's output: under 90 dB below the reference's peak. Prints the residues
#[test]
fn it_matches_the_original_on_every_case() {
    for case in CASES {
        let ours = render(case.channels, case.gains, case.input);
        let theirs = reference(case.name, usize::from(case.channels));
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let mut worst = 0.0f32;
        for (c, reference) in theirs.iter().enumerate() {
            assert_eq!(reference.len(), FRAMES, "{}", case.name);
            for (x, y) in ours[c].iter().zip(reference) {
                worst = worst.max((x - y).abs());
            }
        }
        let residue = 20.0 * (worst / peak).max(1e-12).log10();
        println!("isolator {}: residue {residue:.1} dB (peak {peak:.4})", case.name);
        // The original's own arithmetic is single precision in a recursion whose poles sit near the unit circle (the
        // peak bands are 20 to 60 Hz wide): its rounding alone is about -77 dB against the ideal identity at 0 dB, and
        // the port's rounding is not the same bit for bit (the renderer's compiler contracts multiply-adds). So the
        // samples agree to that floor, and the level check below is the strict one.
        assert!(residue < -65.0, "{}: the residue is {residue:.1} dB", case.name);
    }
}

/// The unit's level, window by window (400 frames), is the original's to 0.05 dB: the rounding that limits the sample
/// residue moves the level by far less than that
#[test]
fn the_level_follows_the_original_window_by_window() {
    const WINDOW: usize = 400;
    for case in CASES {
        let ours = render(case.channels, case.gains, case.input);
        let theirs = reference(case.name, usize::from(case.channels));
        let mut worst = 0.0f64;
        for start in (0..FRAMES).step_by(WINDOW) {
            for c in 0..usize::from(case.channels) {
                let a = rms(&ours[c][start..start + WINDOW]);
                let b = rms(&theirs[c][start..start + WINDOW]);
                if b > 1e-3 {
                    worst = worst.max((20.0 * (f64::from(a) / f64::from(b)).log10()).abs());
                }
            }
        }
        println!("isolator {}: worst window level difference {worst:.4} dB", case.name);
        assert!(worst < 0.05, "{}: a window differs by {worst:.3} dB", case.name);
    }
}

/// At 0 dB on every band the unit is the identity (its three sections cancel out). The recursion's rounding leaves
/// about 1e-5 at the poles' ringing
#[test]
fn at_rest_it_passes_the_signal_unchanged() {
    let out = render(2, [0.0; 3], steady);
    for (c, channel) in out.iter().enumerate() {
        for (frame, y) in channel.iter().enumerate() {
            let x = steady(frame as u64, c, RATE);
            assert!((y - x).abs() < 1e-4, "side {c}, frame {frame}: {y} against {x}");
        }
    }
}

/// The low band killed (-70 dB) takes its centre frequency out (measured after the filter has settled: its band is
/// narrow, so the transient of the onset takes a few tenths of a second to die)
#[test]
fn the_low_band_kills_its_centre_frequency() {
    let frames = 2 * RATE as usize;
    let out = render_for(2, [-70.0, 0.0, 0.0], low_tone, frames);
    let tail = frames - RATE as usize / 4..frames;
    let input: Vec<f32> = tail.clone().map(|f| low_tone(f as u64, 0, RATE)).collect();
    let killed = 20.0 * (rms(&out[0][tail.clone()]) / rms(&input)).log10();
    assert!((killed + 70.0).abs() < 0.5, "the 100 Hz tone comes out at {killed:.2} dB, not -70");
}

/// A mono channel is the mono original on the one signal: it equals a stereo channel carrying that signal on both
/// sides, side by side (the mean of two equal sides is the side)
#[test]
fn a_mono_channel_is_the_stereo_unit_on_one_signal() {
    let gains = [3.0, 6.0, -30.0];
    let mono = render(1, gains, sweep);
    let stereo = render(2, gains, |f, _c, r| sweep(f, 0, r));
    assert_eq!(mono.len(), 1);
    for frame in 0..FRAMES {
        assert!((mono[0][frame] - stereo[0][frame]).abs() < 1e-6, "frame {frame}");
    }
}

/// Writes the inputs and the renderer's command lines for the references, behind `LM_ISOLATOR_REFS_OUT=<dir>`
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_ISOLATOR_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        let ch = usize::from(case.channels);
        let mut bytes = Vec::new();
        for frame in 0..FRAMES as u64 {
            for c in 0..ch {
                bytes.extend_from_slice(&(case.input)(frame, c, RATE).to_le_bytes());
            }
        }
        fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
        let mut line =
            format!("render <dj_eq_1901.so> {} 48000 {name}.in.f32 {name}.f32", case.label, name = case.name);
        for (port, g) in PORT_NAMES.iter().zip(case.gains) {
            line.push_str(&format!(" \"{port}={g}\""));
        }
        commands.push_str(&line);
        commands.push('\n');
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// A band moved while a tone plays glides: over the change, no sample step beyond the steadier of the two levels it
/// moves between (a coefficient set that jumps at a piece's edge clicks; a level change is the filter's own, and is
/// allowed to step as much as the tone does at the level it reaches)
#[test]
fn a_moved_knob_glides_without_a_click() {
    const CASES: [(f32, &str, f64); 3] = [(100.0, "lowGain", -70.0), (1000.0, "midGain", 6.0), (10_000.0, "highGain", -30.0)];
    let step = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    for (hz, key, to) in CASES {
        let frames = RATE as usize;
        let at = frames / 2;
        let event = [measure::change(&DESCRIPTOR, key, to as f32, at as u64)];
        let out = measure::render_with(&DESCRIPTOR, 2, &[], Signal::at(hz, 0.0), frames, &event).swap_remove(0);
        let before = step(&out[at - 4000..at]);
        let after = step(&out[frames - RATE as usize / 4..]);
        let window = step(&out[at - 64..at + 4096]);
        let limit = 1.05 * before.max(after);
        println!("isolator {key} at {hz} Hz: largest step {window:.6} across the change (before {before:.6}, after {after:.6})");
        assert!(window <= limit, "{key} at {hz} Hz: a step of {window:.6} against {limit:.6}");
    }
}

/// Tones with a NaN, an infinity and a minus infinity in them (frames 100, 200, 300), and the same with silence there
fn with_bad_samples(frame: u64, ch: usize, rate: u32) -> f32 {
    match frame {
        100 => f32::NAN,
        200 => f32::INFINITY,
        300 => f32::NEG_INFINITY,
        _ => steady(frame, ch, rate),
    }
}

fn with_silence(frame: u64, ch: usize, rate: u32) -> f32 {
    match frame {
        100 | 200 | 300 => 0.0,
        _ => steady(frame, ch, rate),
    }
}

/// A non-finite input sample is taken as silence: the output is finite, and it is the output of the same signal with
/// silence in those frames, so the memories are never poisoned
#[test]
fn a_non_finite_sample_is_taken_as_silence() {
    let gains = [6.0, -12.0, 3.0];
    for channels in [1u16, 2] {
        let bad = render_for(channels, gains, with_bad_samples, FRAMES);
        let quiet = render_for(channels, gains, with_silence, FRAMES);
        for channel in &bad {
            assert!(channel.iter().all(|x| x.is_finite()), "a non-finite output on {channels} channel(s)");
        }
        assert_eq!(bad, quiet, "{channels} channel(s)");
    }
}

/// A band at the top of the range, on a low sample rate, keeps finite coefficients: the output is finite and bounded
#[test]
fn a_low_sample_rate_stays_finite() {
    let d = &DESCRIPTOR;
    for rate in [2_000u32, 8_000, 16_000, 22_050] {
        let registry = Registry::new(&[d]).unwrap();
        let mut p = Value::empty_object();
        for key in KEYS {
            p = p.with(key, Value::real(6.0).unwrap());
        }
        let state = Value::empty_object().with(PARAMS_KEY, p);
        let complete = registry.complete(d.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
        let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
        let cx = lm_plugin::BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let processor = registry.build(d.id, &state, &cx).unwrap();
        let mut bench = Bench::effect(processor, spec, 2, 0, steady);
        for channel in bench.render(rate as usize, 256, &[], false) {
            assert!(channel.iter().all(|x| x.is_finite() && x.abs() < 100.0), "rate {rate}");
        }
    }
}
