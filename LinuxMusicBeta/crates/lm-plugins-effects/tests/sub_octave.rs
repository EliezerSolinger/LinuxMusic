//! Sub-Octave Divider against the original: the LADSPA `divider` (swh `divider_1186`), run by `tools/ladspa-ab/render`
//! from the compiled plugin (`build/plugins/ladspa/divider_1186.so`). The references are in `tests/data/suboctave/ab/`,
//! their command lines in the README there. The residue must be at least 90 dB under the reference's peak, on every
//! case.
//!
//! The port's denominator N (above 1) is the original's denominator N + 1: the original counts its crossings modulo
//! the denominator and never reaches it, so its N + 1 flips after N crossings, which is what the port does with N (see
//! the header of `sub_octave.rs`). The cases therefore call the original with the denominator one higher.
//!
//! The inputs are made here, by the functions below; `LM_SUBOCTAVE_REFS_OUT=<dir>` writes them (mono, as the renderer
//! reads them) and the renderer's command lines (`commands.txt`) for the references to be made again.

use std::cell::Cell;
use std::fs;
use std::path::Path;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::sub_octave::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};

lm_plugin::contract_tests!(lm_plugins_effects::sub_octave::DESCRIPTOR, "suboctave");

const RATE: u32 = 48_000;
/// The dead band's index among the schema's params
const DEAD_BAND_INDEX: u32 = 1;
/// 0.1 s: the references stay small (one channel, 4 bytes a sample)
const FRAMES: usize = 4800;
/// The residue's floor, dB under the reference's peak
const FLOOR_DB: f64 = 90.0;

/// A hash of the frame into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xBF58_476D_1CE4_E5B9;
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at the start, then silence
fn burst(frame: u64) -> f32 {
    if frame < 2400 { 0.5 * noise(frame) } else { 0.0 }
}

/// A bass note at 110 Hz, half scale
fn bass(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    (0.5 * (std::f64::consts::TAU * 110.0 * t).sin()) as f32
}

/// A sweep from 20 Hz to 20 kHz over the piece, half scale
fn sweep(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    let duration = FRAMES as f64 / f64::from(RATE);
    let (f0, f1) = (20.0, 20_000.0);
    let k = (f1 - f0) / duration;
    let phase = std::f64::consts::TAU * (f0 * t + k * t * t / 2.0);
    (0.5 * phase.sin()) as f32
}

/// Continuous noise near full scale (a hot signal, many crossings)
fn hot(frame: u64) -> f32 {
    0.9 * noise(frame)
}

/// One A/B case: its input, the port's denominator, and the original's (its port name's value, given explicitly)
struct Case {
    name: &'static str,
    input: fn(u64) -> f32,
    params: &'static [(&'static str, f64)],
    ladspa: &'static [(&'static str, &'static str)],
}

/// The dead band off: the original's detector (the cases are A/B'd against it, so the gate is set off explicitly)
const OFF: (&str, f64) = ("deadBand", -90.0);

const CASES: &[Case] = &[
    Case { name: "div1_defaults", input: bass, params: &[("denominator", 1.0), OFF], ladspa: &[("Denominator", "1")] },
    Case { name: "div1_burst", input: burst, params: &[("denominator", 1.0), OFF], ladspa: &[("Denominator", "1")] },
    Case { name: "div2_sweep", input: sweep, params: &[("denominator", 2.0), OFF], ladspa: &[("Denominator", "3")] },
    Case { name: "div4_hot", input: hot, params: &[("denominator", 4.0), OFF], ladspa: &[("Denominator", "5")] },
    Case { name: "div8_bass", input: bass, params: &[("denominator", 8.0), OFF], ladspa: &[("Denominator", "9")] },
];

/// The case's input as the renderer reads it: one channel of little-endian f32
fn input_bytes(case: &Case) -> Vec<u8> {
    (0..FRAMES as u64).flat_map(|frame| (case.input)(frame).to_le_bytes()).collect()
}

thread_local! {
    static INPUT: Cell<fn(u64) -> f32> = Cell::new(burst);
}

/// The port's output over an input, on both sides of a stereo channel (the same signal on each)
fn render_port(input: fn(u64) -> f32, params: &[(&str, f64)], frames: usize) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(input));
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, _c, _| INPUT.with(|i| i.get())(f));
    bench.render(frames, 256, &[], false)
}

fn port(case: &Case) -> Vec<Vec<f32>> {
    render_port(case.input, case.params, FRAMES)
}

/// The reference, read as the renderer wrote it: one channel of f32
fn reference(name: &str) -> Vec<f32> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/suboctave/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// Every denominator's A/B: the largest difference of the port and the renderer, under 90 dB below the reference's
/// peak; and both sides of the port carry the same sound
#[test]
fn it_matches_its_original_on_every_case() {
    for case in CASES {
        let ours = port(case);
        assert_eq!(ours[0], ours[1], "{}: the two sides differ", case.name);
        let theirs = reference(case.name);
        let peak = theirs.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        assert_eq!(ours[0].len(), theirs.len(), "{}", case.name);
        let worst = ours[0].iter().zip(&theirs).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        let residue = 20.0 * (f64::from(worst) / f64::from(peak)).max(1e-12).log10();
        println!("{}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -FLOOR_DB, "{}: residue {residue} dB", case.name);
    }
}

/// The divider's whole job: its square wave comes at the input's pitch divided by the denominator. Over a second of
/// a 200 Hz sine the output flips 2 × 200 / N times (N = 1 is the input's own pitch; N = 2 an octave down, and so on)
#[test]
fn it_divides_the_pitch_by_its_denominator() {
    let tone = |frame: u64| (0.5 * (std::f64::consts::TAU * 200.0 * frame as f64 / f64::from(RATE)).sin()) as f32;
    let seconds = RATE as usize;
    for n in 1..=8u32 {
        let out = render_port(tone, &[("denominator", f64::from(n))], seconds);
        let flips = out[0].windows(2).filter(|w| (w[0] > 0.0) != (w[1] > 0.0) && w[1] != 0.0).count();
        let expected = 2.0 * 200.0 / f64::from(n);
        assert!((flips as f64 - expected).abs() <= 2.0, "N = {n}: {flips} flips, expected {expected}");
    }
}

/// Audible at its defaults: the default denominator makes a square wave at the input's pitch, level the input's
/// mean amplitude (0.5 sine: 0.32)
#[test]
fn it_is_audible_at_its_defaults() {
    let out = render_port(bass, &[], FRAMES);
    let peak = out[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!((0.25..=0.35).contains(&peak), "the default output peaks at {peak}");
}

/// A bass note at 55 Hz, half scale, with hiss 28 dB under it
fn noisy_bass(frame: u64) -> f32 {
    let t = frame as f64 / f64::from(RATE);
    (0.5 * (std::f64::consts::TAU * 55.0 * t).sin() + 0.02 * f64::from(noise(frame))) as f32
}

/// Sign changes of a signal, not counting the samples at zero
fn sign_changes(x: &[f32]) -> usize {
    x.windows(2).filter(|w| (w[0] > 0.0) != (w[1] > 0.0) && w[0] != 0.0 && w[1] != 0.0).count()
}

/// A noisy bass tracks at half its pitch with the dead band on (the defaults): one flip-flop period per two bass
/// periods, 55 flips a second, and the hiss near the zero crossings makes none of its own. With the band off the same
/// hiss makes flips of its own, so the band is what does it
#[test]
fn a_noisy_bass_tracks_at_half_with_the_dead_band_on() {
    let on = render_port(noisy_bass, &[], RATE as usize);
    let flips = sign_changes(&on[0]);
    assert!((flips as i64 - 55).abs() <= 2, "the dead band on: {flips} flips, expected 55");
    let off = render_port(noisy_bass, &[("deadBand", -90.0)], RATE as usize);
    let off_flips = sign_changes(&off[0]);
    assert!(off_flips > 3 * 55, "the hiss does not make flips with the band off: {off_flips}");
}

/// The dead band is a continuous control: swept during the noisy bass (-20 to -25 dB over the second, a step at every
/// block), the divider keeps tracking at half the pitch, 55 flips a second, and the square keeps its level (no sample
/// past it, no glitch where the threshold moves)
#[test]
fn a_dead_band_sweep_glides_and_keeps_tracking() {
    let seconds = RATE as usize;
    let events: Vec<Timed> = (0..seconds / 256)
        .map(|b| {
            let db = -20.0 - 5.0 * b as f32 / (seconds / 256) as f32;
            Timed::new((b * 256) as u64, EventKind::Param { index: DEAD_BAND_INDEX, value: db })
        })
        .collect();
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object());
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    INPUT.with(|i| i.set(noisy_bass));
    let mut bench = Bench::effect(processor, spec, 2, 0, |f, _c, _| INPUT.with(|i| i.get())(f));
    let out = bench.render(seconds, 256, &events, false).swap_remove(0);
    let flips = sign_changes(&out);
    assert!((flips as i64 - 55).abs() <= 2, "the sweep: {flips} flips, expected 55");
    let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak < 0.35, "the square's level jumped: {peak}");
}

/// A non-finite sample in the input (a NaN, an infinity from upstream) is silence to the divider: it does not reach the
/// output, nor the level of the next stretch, for any denominator
#[test]
fn a_non_finite_sample_does_not_reach_the_output() {
    fn poisoned(frame: u64) -> f32 {
        match frame {
            1000 => f32::NAN,
            2000 => f32::INFINITY,
            3000 => f32::NEG_INFINITY,
            _ => bass(frame),
        }
    }
    for den in [1.0, 2.0, 4.0] {
        let out = render_port(poisoned, &[("denominator", den), OFF], FRAMES);
        assert!(out[0].iter().all(|x| x.is_finite()), "denominator {den}: a non-finite output");
        let peak = out[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak < 0.5, "denominator {den}: the level ran away: {peak}");
    }
}

#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_SUBOCTAVE_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        fs::write(dir.join(format!("{}.in.f32", case.name)), input_bytes(case)).unwrap();
        let mut line = format!(
            "render /Users/castrot1/Desktop/LinuxMusic/build/plugins/ladspa/divider_1186.so divider 48000 {name}.in.f32 {name}.f32",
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
