//! Binaural Pan: the contract, the A/B against CAPS's own code (`HRTF` from the compiled
//! `build/plugins/ladspa/caps.so`, rendered by `tools/ladspa-ab/render`; the references and their command lines are in
//! `tests/data/binauralpan/ab/`), and what the unit does: the side it puts the sound on, the mirror of the negative
//! steps, the audible defaults, and the mono channel's rest.
//!
//! The A/B feeds the port a stereo channel carrying the same signal on both sides (the input is summed to mono, so the
//! port's mono is the original's input exactly), and compares its two outputs with the original's two.

lm_plugin::contract_tests!(lm_plugins_effects::binaural_pan::DESCRIPTOR, "binauralpan");

mod measure;

use std::fs;
use std::path::Path;

use lm_plugin::Registry;
use lm_plugin::testing::{Bench, test_resources};
use lm_plugins_effects::binaural_pan::{BLOCK, DESCRIPTOR, impulse_response};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;
/// Frames of every case: 0.12 s (the references stay at 46 KB each)
const FRAMES: usize = 5760;

type InputFn = fn(u64, usize, u32) -> f32;

/// A hash of the frame into -1..1: the same noise for the port and for the file the renderer reads
fn noise(frame: u64) -> f32 {
    let mut x = frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xBF58_476D_1CE4_E5B9;
    x ^= x >> 31;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// A noise burst of 50 ms at half scale, then silence (the impulse responses show their whole length)
fn burst(frame: u64, _ch: usize, _rate: u32) -> f32 {
    if frame < 2400 { 0.5 * noise(frame) } else { 0.0 }
}

/// Noise near full scale, for a hot signal
fn hot(frame: u64, _ch: usize, _rate: u32) -> f32 {
    0.95 * noise(frame)
}

/// A 1 kHz tone at -10 dBFS peak
fn tone(frame: u64, _ch: usize, rate: u32) -> f32 {
    0.3 * (std::f32::consts::TAU * 1000.0 * frame as f32 / rate as f32).sin()
}

struct Case {
    name: &'static str,
    input: InputFn,
    /// The pan step (-36..36)
    pan: f64,
}

const CASES: &[Case] = &[
    Case { name: "defaults", input: burst, pan: 0.0 },
    Case { name: "left_30", input: tone, pan: -30.0 },
    Case { name: "right_12_hot", input: hot, pan: 12.0 },
    Case { name: "edge_plus36", input: burst, pan: 36.0 },
    Case { name: "edge_minus36", input: tone, pan: -36.0 },
];

/// The port's output over `frames` frames: a stereo channel carrying the input on both sides, with the pan step
fn render_for(channels: u16, pan: f64, input: InputFn, frames: usize) -> Vec<Vec<f32>> {
    render_at(RATE, channels, pan, input, frames)
}

/// [`render_for`] at a sample rate
fn render_at(rate: u32, channels: u16, pan: f64, input: InputFn, frames: usize) -> Vec<Vec<f32>> {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let p = Value::empty_object().with("pan", Value::real(pan).unwrap());
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = lm_plugin::BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, usize::from(channels), 0, input);
    bench.render(frames, 256, &[], false)
}

fn render(pan: f64, input: InputFn) -> Vec<Vec<f32>> {
    render_for(2, pan, input, FRAMES)
}

/// The renderer's output for a case, split into its two ears
fn reference(name: &str) -> Vec<Vec<f32>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/binauralpan/ab").join(format!("{name}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let floats: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut ears = vec![Vec::new(); 2];
    for frame in floats.chunks_exact(2) {
        ears[0].push(frame[0]);
        ears[1].push(frame[1]);
    }
    ears
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-12).log10()
}

/// Each case against CAPS's output: under 90 dB below the reference's peak. Prints the residues
#[test]
fn it_matches_the_original_on_every_case() {
    for case in CASES {
        let ours = render(case.pan, case.input);
        let theirs = reference(case.name);
        let peak = theirs.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.01, "{}: the reference is silent", case.name);
        let mut worst = 0.0f32;
        for (c, reference) in theirs.iter().enumerate() {
            assert_eq!(reference.len(), FRAMES, "{}", case.name);
            for (x, y) in ours[c].iter().zip(reference) {
                worst = worst.max((x - y).abs());
            }
        }
        let residue = db(worst / peak);
        println!("binauralpan {}: residue {residue:.1} dB (peak {peak:.4}, worst {worst:.3e})", case.name);
        assert!(residue < -90.0, "{}: residue {residue} dB", case.name);
    }
}

/// A source to the right (positive steps) is louder in the right ear, to the left in the left ear, and the sides
/// stay apart by more than 6 dB at 30 steps (150 degrees off the centre, where the far ear is in the head's shadow)
#[test]
fn the_sound_goes_to_its_side() {
    let right = render(30.0, tone);
    let left = render(-30.0, tone);
    let (l_r, r_r) = (rms(&right[0]), rms(&right[1]));
    let (l_l, r_l) = (rms(&left[0]), rms(&left[1]));
    assert!(db(r_r / l_r) > 6.0, "a source on the right: right {} dB over left", db(r_r / l_r));
    assert!(db(l_l / r_l) > 6.0, "a source on the left: left {} dB over right", db(l_l / r_l));
}

/// The negative steps are the positive ones mirrored: the left ear of -20 is the right ear of +20, bit for bit
#[test]
fn the_negative_steps_mirror_the_positive_ones() {
    let plus = render(20.0, burst);
    let minus = render(-20.0, burst);
    assert_eq!(minus[0], plus[1], "the left ear of -20 against the right ear of +20");
    assert_eq!(minus[1], plus[0], "the right ear of -20 against the left ear of +20");
}

/// The defaults are audible: a centred source comes out of both ears at about its level (the burst's level at the
/// peak of the response is well above -20 dBFS)
#[test]
fn the_defaults_are_audible_on_both_ears() {
    let out = render(0.0, burst);
    let input: Vec<f32> = (0..FRAMES as u64).map(|f| burst(f, 0, RATE)).collect();
    for (c, ear) in out.iter().enumerate() {
        let level = db(rms(ear) / rms(&input));
        assert!(level > -6.0 && level < 6.0, "ear {c}: {level:.1} dB against the input at the defaults");
    }
}

/// On a mono channel the pan is at rest: a mono channel at any step is the same as at 0 (the sound stays centred)
#[test]
fn a_mono_channel_stays_centred_whatever_the_pan() {
    let centre = render_for(1, 0.0, tone, FRAMES);
    let moved = render_for(1, 30.0, tone, FRAMES);
    assert_eq!(centre, moved);
}

/// The response of an ear at `hz`, in dB: the discrete-time Fourier transform of its impulse response at `rate`
fn response_db(h: &[f32], rate: u32, hz: f64) -> f64 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (n, v) in h.iter().enumerate() {
        let a = -std::f64::consts::TAU * hz * n as f64 / f64::from(rate);
        re += f64::from(*v) * a.cos();
        im += f64::from(*v) * a.sin();
    }
    20.0 * (re * re + im * im).sqrt().max(1e-12).log10()
}

/// The magnitude of a rate-true response matches the design-rate response within 0.5 dB, from 100 Hz to 18 kHz, at
/// 96 kHz, for both ears and steps across the range (the extremes and the mirrored side included)
#[test]
fn the_magnitude_at_96_khz_is_the_design_rate_response() {
    let mut worst = 0.0f64;
    for step in [-36, -30, -12, 0, 12, 30, 36] {
        for ear in 0..2 {
            let design = impulse_response(step, ear, 44_100);
            let at = impulse_response(step, ear, 96_000);
            for k in 0..60 {
                let hz = 100.0 + k as f64 * 300.0;
                let d = response_db(&design, 44_100, hz);
                let r = response_db(&at, 96_000, hz);
                worst = worst.max((d - r).abs());
                assert!(
                    (d - r).abs() < 0.5,
                    "step {step} ear {ear} at {hz} Hz: {r:.2} dB at 96 kHz, {d:.2} dB at the design rate"
                );
            }
        }
    }
    println!("binauralpan magnitude 96 kHz vs design: worst {worst:.3} dB over 7 steps, 2 ears, 100 Hz..18 kHz");
}

/// The interaural delay of a step, in microseconds: the lag (parabolic peak) that maximises the correlation of the two
/// ears' responses, at `rate`
fn itd_us(step: i32, rate: u32) -> f64 {
    let l = impulse_response(step, 0, rate);
    let r = impulse_response(step, 1, rate);
    let corr = |k: i64| -> f64 {
        (0..l.len() as i64)
            .filter_map(|n| {
                let m = n + k;
                (m >= 0 && m < r.len() as i64).then(|| f64::from(l[n as usize]) * f64::from(r[m as usize]))
            })
            .sum()
    };
    let span = (60.0 * f64::from(rate) / 44_100.0).ceil() as i64;
    let best = (-span..=span).max_by(|a, b| corr(*a).total_cmp(&corr(*b))).unwrap_or(0);
    let (cm, c0, cp) = (corr(best - 1), corr(best), corr(best + 1));
    let denom = cm - 2.0 * c0 + cp;
    let delta = if denom.abs() > 0.0 { 0.5 * (cm - cp) / denom } else { 0.0 };
    (best as f64 + delta) / f64::from(rate) * 1e6
}

/// The interaural delay in microseconds is the design rate's, at 96 kHz (within 10 us)
#[test]
fn the_interaural_delay_is_the_design_rate_delay() {
    for step in [-36, -30, -12, 12, 30, 36] {
        let design = itd_us(step, 44_100);
        let at = itd_us(step, 96_000);
        println!("binauralpan itd step {step}: {at:.1} us at 96 kHz, {design:.1} us at 44.1 kHz");
        assert!((design - at).abs() < 10.0, "step {step}: {at:.1} us at 96 kHz, {design:.1} us at the design rate");
    }
}

/// The rate-true unit is a partitioned FIR of its responses: an impulse comes out as the response of its ear, after the
/// unit's latency (one block of 256 frames)
#[test]
fn the_fir_plays_the_response_after_its_latency() {
    let rate = 96_000;
    let step = 20;
    let impulse = |f: u64, _c: usize, _r: u32| if f == 0 { 1.0 } else { 0.0 };
    let out = render_at(rate, 2, f64::from(step), impulse, 4096);
    let latency = BLOCK;
    assert_eq!(out[0][..latency].iter().filter(|v| v.abs() > 1e-6).count(), 0, "silence before the latency");
    for ear in 0..2 {
        let h = impulse_response(step, ear, rate);
        let worst = h.iter().zip(&out[ear][latency..]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        let peak = h.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        println!("binauralpan fir ear {ear}: worst difference from the response {worst:e} (peak {peak:.4})");
        assert!(worst < 2e-4 * peak.max(1.0), "ear {ear}: the output differs from the response by {worst:e}");
    }
}

/// A step change is a crossfade at 96 kHz: the output has no jump at the change beyond the steady sound's own
#[test]
fn a_step_change_crossfades_at_96_khz() {
    let rate = 96_000;
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object().with("pan", Value::real(-30.0).unwrap()));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = lm_plugin::BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let change_at = 20_000u64;
    let events = [measure::change(d, "pan", 30.0, change_at)];
    let mut bench = Bench::effect(processor, spec, 2, 0, tone);
    let out = bench.render(40_000, 256, &events, false);
    let jump = |a: usize, b: usize| -> f32 {
        (a..b).map(|n| (out[0][n + 1] - out[0][n]).abs().max((out[1][n + 1] - out[1][n]).abs())).fold(0.0, f32::max)
    };
    let steady = jump(5_000, 15_000);
    let around = jump(change_at as usize - 200, change_at as usize + 2_000);
    println!("binauralpan crossfade 96 kHz: largest sample step {around:e} at the change, {steady:e} steady");
    assert!(around < 2.0 * steady, "the change jumps by {around:e} against a steady {steady:e}");
}

/// Writes the input and the renderer's command lines for the references, behind `LM_BINAURAL_REFS_OUT=<dir>`
#[test]
fn write_references_inputs() {
    let Ok(dir) = std::env::var("LM_BINAURAL_REFS_OUT") else { return };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let mut commands = String::new();
    for case in CASES {
        let mut bytes = Vec::new();
        for frame in 0..FRAMES as u64 {
            bytes.extend_from_slice(&(case.input)(frame, 0, RATE).to_le_bytes());
        }
        fs::write(dir.join(format!("{}.in.f32", case.name)), bytes).unwrap();
        commands.push_str(&format!(
            "render <build>/caps.so HRTF 48000 {name}.in.f32 {name}.f32 \"pan={pan}\"\n",
            name = case.name,
            pan = case.pan
        ));
    }
    fs::write(dir.join("commands.txt"), commands).unwrap();
}

/// A pan swept across its whole range, one step every `every` frames (each step's crossfade ends before the next), with
/// the tone playing: the largest sample step of the sweep, and the tone's own steady step at the start
fn sweep_steps(rate: u32, every: u64) -> (f32, f32) {
    let d = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let state = Value::empty_object().with(PARAMS_KEY, Value::empty_object().with("pan", Value::real(-36.0).unwrap()));
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, rate);
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let cx = lm_plugin::BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    let frames = 72 * every as usize + 2000;
    let events: Vec<_> = (1..=72u64).map(|k| measure::change(d, "pan", -36.0 + k as f32, k * every)).collect();
    let mut bench = Bench::effect(processor, spec, 2, 0, tone);
    let out = bench.render(frames, 256, &events, false);
    let step = |n: usize| (out[0][n + 1] - out[0][n]).abs().max((out[1][n + 1] - out[1][n]).abs());
    let steady = (1000..1900).map(step).fold(0.0f32, f32::max);
    let worst = (1000..frames - 2).map(step).fold(0.0f32, f32::max);
    (steady, worst)
}

/// A control swept across its range while a tone plays gives no sample step beyond the tone's own (twice its steady
/// step, at 48 kHz and at 96 kHz, where the FIR's switch takes effect at its block)
#[test]
fn a_swept_pan_gives_no_step_beyond_the_tones() {
    for (rate, every) in [(RATE, 600u64), (96_000, 1200)] {
        let (steady, worst) = sweep_steps(rate, every);
        println!("binauralpan sweep {rate} Hz: largest sample step {worst:e} against a steady {steady:e}");
        assert!(worst < 2.0 * steady, "at {rate} Hz the sweep steps by {worst:e} against a steady {steady:e}");
    }
}
