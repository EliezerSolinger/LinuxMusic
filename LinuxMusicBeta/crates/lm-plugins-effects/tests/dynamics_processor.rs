//! Dynamics Processor: the contract, and the sound of its unit (a digital dynamics processor of the nineties: 20-bit
//! converters, a clean path, a detector that does not ripple on bass: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::dynamics_processor::DESCRIPTOR, "dynamicsprocessor");

use std::cell::Cell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::dynamics_processor::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, Signal, db, gain_db, harmonics, noise_dbfs, render, residue_dbfs, rms, sane, tone};

// The harness for what the measuring tools cannot do: a curve, a signal of its own on each side, parameter events

type Script = fn(u64, usize) -> f32;

thread_local! {
    static SCRIPT: Cell<Script> = Cell::new(|_, _| 0.0);
    static TONE: Cell<(f32, f32)> = const { Cell::new((1000.0, 0.1)) };
}

fn input(frame: u64, ch: usize, _rate: u32) -> f32 {
    SCRIPT.with(Cell::get)(frame, ch)
}

fn sine(frame: u64, hz: f32, peak: f32) -> f32 {
    peak * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(RATE)).sin() as f32
}

/// The curve as 200 points of `f` over the input level 0 to 1 (point i is the level (i + 1) / 200)
fn drawn(f: impl Fn(f64) -> f64) -> Vec<f64> {
    (1..=200).map(|i| f(i as f64 / 200.0).clamp(0.0, 1.0)).collect()
}

fn square_root() -> Vec<f64> {
    drawn(f64::sqrt)
}

fn run_with(
    channels: u16,
    curve: Option<Vec<f64>>,
    mode: &str,
    params: &[(&str, f64)],
    script: Script,
    frames: usize,
    events: &[Timed],
) -> Vec<Vec<f32>> {
    SCRIPT.with(|s| s.set(script));
    let d: &'static lm_plugin::Descriptor = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let mut state = Value::empty_object().with(PARAMS_KEY, p).with("stereoMode", Value::text(mode));
    if let Some(points) = curve {
        state = state.with("curve", Value::list(points.iter().map(|v| Value::real(*v).unwrap())));
    }
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    Bench::effect(processor, spec, usize::from(channels), 0, input).render(frames, 256, events, false)
}

fn run(curve: Option<Vec<f64>>, params: &[(&str, f64)], script: Script, frames: usize) -> Vec<Vec<f32>> {
    run_with(2, curve, "maximum", params, script, frames, &[])
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |a, v| a.max(v.abs()))
}

/// A sine of `hz` and `peak` on both sides, for [`run_tone`]
fn tone_script(frame: u64, _ch: usize) -> f32 {
    let (hz, peak) = TONE.with(Cell::get);
    sine(frame, hz, peak)
}

fn run_tone(curve: Option<Vec<f64>>, params: &[(&str, f64)], hz: f32, peak: f32, frames: usize) -> Vec<f32> {
    TONE.with(|t| t.set((hz, peak)));
    run(curve, params, tone_script, frames).remove(0)
}

// ---- the function

/// With its curve a straight line the box passes the signal: flat from the bass to the top, at the level it had
#[test]
fn a_straight_curve_passes_the_signal() {
    let d = &DESCRIPTOR;
    for hz in [30.0, 100.0, 1000.0, 10_000.0, 18_000.0] {
        let g = gain_db(d, &[], hz);
        assert!(g.abs() < 0.1, "{hz} Hz: {g} dB");
    }
    // (measured: -0.045 dB at 30 Hz, -0.098 at 20 Hz, -0.002 from 1 kHz up)
    let g = gain_db(d, &[("inputGain", 2.0), ("outputGain", 0.5)], 1000.0);
    assert!(g.abs() < 0.05, "gains of 2 and 0.5: {g} dB");
}

/// The drawn curve is read at the level of the signal: a square-root curve takes a sine of rms L to a peak
/// `peak / sqrt(L)` ... that is, the level goes to its square root
#[test]
fn the_drawn_curve_sets_the_level() {
    for peak_in in [0.02f32, 0.1, 0.4] {
        let out = run_tone(Some(square_root()), &[], 1000.0, peak_in, 96_000);
        let level = f64::from(peak_in) / 2f64.sqrt();
        let expected = f64::from(peak_in) * level.sqrt() / level;
        let got = f64::from(tone(&out, 1000.0, 48_000));
        let error = 20.0 * (got / expected).log10();
        assert!(error.abs() < 0.2, "peak {peak_in}: {got} against {expected} ({error} dB)");
    }
}

/// A gate drawn in the curve (nothing under a tenth) shuts a soft tone and leaves a loud one alone
#[test]
fn a_gate_curve_closes_under_its_threshold() {
    let gate = drawn(|x| if x < 0.1 { 0.0 } else { x });
    let soft = run_tone(Some(gate.clone()), &[], 1000.0, 0.05, 96_000);
    let loud = run_tone(Some(gate), &[], 1000.0, 0.4, 96_000);
    assert!(db(rms(&soft, 48_000)) < -90.0, "the soft one: {} dBFS", db(rms(&soft, 48_000)));
    assert!((db(tone(&loud, 1000.0, 48_000) / 0.4)).abs() < 0.1, "the loud one: {} dB", db(tone(&loud, 1000.0, 48_000) / 0.4));
}

fn two_levels(frame: u64, ch: usize) -> f32 {
    sine(frame, 1000.0, if ch == 0 { 0.4 } else { 0.04 })
}

/// The link: `maximum` and `average` give both sides one gain, `unlinked` gives each its own. A loud left and a
/// quiet right through a square-root curve: linked, the sides keep their 20 dB apart; unlinked, they close to 10 dB
#[test]
fn the_stereo_link_shares_the_gain_or_not() {
    let ratio = |mode: &str| {
        let out = run_with(2, Some(square_root()), mode, &[], two_levels, 96_000, &[]);
        db(tone(&out[0], 1000.0, 48_000) / tone(&out[1], 1000.0, 48_000))
    };
    let (maximum, average, unlinked) = (ratio("maximum"), ratio("average"), ratio("unlinked"));
    assert!((maximum - 20.0).abs() < 0.1 && (average - 20.0).abs() < 0.1, "{maximum} {average}");
    assert!((unlinked - 10.0).abs() < 0.2, "{unlinked}");
}

/// A step from soft to loud: a fast attack has taken the gain down within 20 ms, a slow one has not
#[test]
fn the_attack_and_the_release_are_the_knobs_times() {
    fn step(frame: u64, _ch: usize) -> f32 {
        sine(frame, 1000.0, if frame < 48_000 { 0.02 } else { 0.1 })
    }
    // the gain on the loud part, 20 ms in, against where it ends up (the curve is the square root; the step is kept
    // small enough for the output not to reach the converter's clip on the way)
    let gain_at = |attack: f64, from: usize| {
        let out = run_with(2, Some(square_root()), "maximum", &[("attackTime", attack)], step, 96_000, &[]);
        let at = 48_000 + from;
        let o = peak(&out[0][at..at + 480]);
        let i = peak(&out_input(at, 480));
        o / i
    };
    fn out_input(at: usize, n: usize) -> Vec<f32> {
        (at..at + n).map(|f| step(f as u64, 0)).collect()
    }
    let final_gain = 1.0 / (0.1f32 / 2f32.sqrt()).sqrt();
    let (fast, slow) = (gain_at(1.0, 960), gain_at(200.0, 960));
    assert!((fast / final_gain - 1.0).abs() < 0.1, "1 ms: {fast} against {final_gain}");
    assert!(slow > 1.5 * final_gain, "200 ms: {slow} against {final_gain}");
    // the release: back to soft, a short one has the gain up again in 100 ms, a long one has not
    fn back(frame: u64, _ch: usize) -> f32 {
        sine(frame, 1000.0, if frame < 48_000 { 0.6 } else { 0.02 })
    }
    let release = |ms: f64| {
        let out = run_with(2, Some(square_root()), "maximum", &[("releaseTime", ms)], back, 96_000, &[]);
        let at = 48_000 + 4_800;
        peak(&out[0][at..at + 480]) / 0.02
    };
    let up = 1.0 / (0.02f32 / 2f32.sqrt()).sqrt();
    assert!(release(5.0) > 0.9 * up && release(500.0) < 0.5 * up, "{} {} against {up}", release(5.0), release(500.0));
}

/// The box adds no latency: a click is out in the frame it came in
#[test]
fn the_click_is_out_in_its_own_frame() {
    fn click(frame: u64, _ch: usize) -> f32 {
        if frame == 4_000 { 0.5 } else { 0.0 }
    }
    let out = run(None, &[], click, 8_000);
    let at = out[0].iter().enumerate().fold(0, |m, (i, v)| if v.abs() > out[0][m].abs() { i } else { m });
    assert_eq!(at, 4_000);
    assert!((out[0][4_000] - 0.5).abs() < 0.01, "{}", out[0][4_000]);
}

// ---- the character: a clean digital box of twenty bits

/// What it adds at 0 VU: nothing to hear. Harmonics under 0.001 %, and the rest is the box's noise
#[test]
fn it_is_clean_at_nominal_level() {
    let out = render(&DESCRIPTOR, 2, &[], Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!(h2 < 1e-5 && h3 < 1e-5, "{h2} {h3}");
    // (measured: 3e-7 both)
    let rest = residue_dbfs(&out[0], 1000.0, 48_000);
    assert!((rest + 102.4).abs() < 0.5, "{rest} dBFS");
    // pushed 15 dB (a 0.71 peak) it is as clean: no stage here saturates
    let out = render(&DESCRIPTOR, 2, &[], Signal::at(1000.0, 15.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!(h2 < 1e-5 && h3 < 1e-5, "{h2} {h3}");
}

/// The floor is the twenty-bit box's: -102.4 dBFS (the analog front end's hiss and the converters' dither); the
/// input gain raises the front end's hiss as it does in the real box
#[test]
fn the_noise_floor_is_a_twenty_bit_boxs() {
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((floor + 102.4).abs() < 0.5, "{floor} dBFS");
    let hot = noise_dbfs(&DESCRIPTOR, &[("inputGain", 5.0)]);
    assert!(hot > floor + 12.0 && hot < floor + 15.0, "{hot} dBFS with the input at 5");
    // each side its own noise, and the same for a second run (a fixed seed)
    let out = render(&DESCRIPTOR, 2, &[], Signal::SILENCE, 4_800);
    assert!(out[0] != out[1]);
    assert_eq!(out, render(&DESCRIPTOR, 2, &[], Signal::SILENCE, 4_800));
}

/// A twenty-bit converter clips at full scale, hard: a signal 15 dB hot with the output at 5 is cut at 1.0, and
/// the converter on the way in cuts a signal that was past full scale before the input gain
#[test]
fn the_converters_clip_at_full_scale() {
    let out = render(&DESCRIPTOR, 2, &[("outputGain", 5.0)], Signal::at(1000.0, 15.0), 48_000);
    // (the output gain is past the D/A: the converter's clip is the one before it, so the peak is gain times 1.0 at most)
    assert!(peak(&out[0]) <= 5.0);
    let out = render(&DESCRIPTOR, 2, &[], Signal::at(1000.0, 24.0), 48_000);
    // (the output's own hiss comes after the D/A, so the peak is 1.0 and a few millionths)
    assert!(peak(&out[0]) < 1.0001, "{}", peak(&out[0]));
    assert!(peak(&out[0]) > 0.99, "{}", peak(&out[0]));
}

// ---- the defects of the legacy algorithm

/// The legacy RMS window was 1.45 ms and ripples at twice a bass note's frequency, bending it: a 37 Hz tone through a
/// square-root curve came out with 0.58 % third harmonic at the defaults. The window now follows the attack time
#[test]
fn a_bass_note_is_not_bent_by_the_detector() {
    let out = run_tone(Some(square_root()), &[], 37.0, 0.1, 96_000);
    let (_, h3) = harmonics(&out, 37.0, 48_000);
    assert!(h3 < 0.003, "{h3}");
    // (measured: 0.15 % here, the legacy plugin 0.58 %; at 50 ms attack 0.05 % against 0.24 %)
    let slow = run_tone(Some(square_root()), &[("attackTime", 50.0), ("releaseTime", 200.0)], 37.0, 0.1, 96_000);
    let (_, h3) = harmonics(&slow, 37.0, 48_000);
    assert!(h3 < 0.001, "{h3}");
}

/// The legacy detector read a true rms too low (the follower leaned on the ripple): a sine of 0.1 peak is a level
/// of 0.0707, which the curve answers at
#[test]
fn the_level_read_is_the_rms() {
    let out = run_tone(Some(square_root()), &[], 100.0, 0.1, 96_000);
    let expected = 0.1 * (0.1f32 / 2f32.sqrt()).sqrt() / (0.1 / 2f32.sqrt());
    let error = db(tone(&out, 100.0, 48_000) / expected);
    assert!(error.abs() < 0.2, "{error} dB");
}

/// The legacy running sum was single precision, added to and taken from, and it drifted under zero: after a loud
/// passage the root of it was NaN, and the detector froze at the last level (a 1 kHz burst at 0.5 left it
/// frozen). Here a loud burst, a second of silence and a soft tone: the gain is the soft tone's (3.76, 7 dB over where
/// the frozen one stayed)
#[test]
fn the_detector_lets_go_after_a_loud_burst() {
    fn burst(frame: u64, _ch: usize) -> f32 {
        match frame {
            0..48_000 => sine(frame, 1000.0, 0.5),
            48_000..96_000 => 0.0,
            _ => sine(frame, 1000.0, 0.1),
        }
    }
    let out = run(Some(square_root()), &[], burst, 144_000);
    let level = 0.1 / 2f32.sqrt();
    let expected = 0.1 * level.sqrt() / level;
    let got = tone(&out[0], 1000.0, 120_000);
    assert!(db(got / expected).abs() < 0.3, "{got} against {expected}");
    assert!(out[0].iter().all(|v| v.is_finite()));
}

/// A sample that is not a number (a broken host, a plugin before this one) is a zero, and the box goes on working:
/// the legacy sum kept a NaN for good
#[test]
fn a_non_finite_sample_is_forgiven() {
    fn broken(frame: u64, _ch: usize) -> f32 {
        match frame {
            20_000 => f32::NAN,
            20_001 => f32::INFINITY,
            _ => sine(frame, 1000.0, 0.1),
        }
    }
    let out = run(Some(square_root()), &[], broken, 96_000);
    assert!(out.iter().all(|c| c.iter().all(|v| v.is_finite())));
    let clean = run_tone(Some(square_root()), &[], 1000.0, 0.1, 96_000);
    assert!(db(tone(&out[0], 1000.0, 48_000) / tone(&clean, 1000.0, 48_000)).abs() < 0.1);
}

/// A DC offset is not a level: the converter's servo takes it away before the detector (the legacy plugin counted it
/// and passed it)
#[test]
fn a_dc_offset_is_taken_away() {
    fn offset(_frame: u64, _ch: usize) -> f32 {
        0.2
    }
    let out = run(Some(square_root()), &[], offset, 96_000);
    assert!(out[0][90_000..].iter().all(|v| v.abs() < 0.003), "{}", peak(&out[0][90_000..]));
}

/// A knob moved while it plays glides: the legacy plugin took the output gain from 1 to 4 in one sample (a step of
/// 0.3 on this tone); here the largest step between two samples is a tone's own
#[test]
fn the_gains_do_not_click() {
    let d = &DESCRIPTOR;
    for key in ["inputGain", "outputGain"] {
        let out = measure::render_with(
            d,
            2,
            &[],
            Signal { hz: 100.0, peak: 0.1 },
            9_600,
            &[measure::change(d, key, 4.0, 4_800)],
        );
        let step = out[0].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        // (a 0.4 peak at 100 Hz moves 0.0052 a sample)
        assert!(step < 0.01, "{key}: {step}");
        assert!(peak(&out[0][8_000..]) > 0.3);
    }
}

// ---- the extremes

/// Every knob at its end, a signal 20 dB over 0 VU, a curve that asks the most of the gain: finite and bounded, on
/// one channel and on two
#[test]
fn the_extremes_hold() {
    let all = [("inputGain", 5.0), ("outputGain", 5.0), ("attackTime", 1.0), ("releaseTime", 500.0)];
    let slow = [("inputGain", 5.0), ("outputGain", 5.0), ("attackTime", 500.0), ("releaseTime", 1.0)];
    let zero = [("inputGain", 0.0), ("outputGain", 0.0)];
    let boost = drawn(|_| 1.0);
    for channels in [1u16, 2] {
        for params in [&all[..], &slow[..], &zero[..]] {
            for curve in [None, Some(boost.clone()), Some(square_root())] {
                TONE.with(|t| t.set((220.0, NOMINAL * 10.0)));
                let out = run_with(channels, curve, "unlinked", params, tone_script, 48_000, &[]);
                assert!(sane(&out), "{channels} channels {params:?}");
                assert_eq!(out.len(), usize::from(channels));
            }
        }
        // (and the silence under every one: no runaway from the gain a boost curve asks at the floor)
        let out = run_with(channels, Some(boost.clone()), "maximum", &all, |_, _| 0.0, 48_000, &[]);
        assert!(sane(&out) && peak(&out[0]) <= 1.0 * 5.0);
    }
}

/// A mono channel is the same box: the tone comes out at the gain of a stereo one
#[test]
fn a_mono_channel_is_the_same_box() {
    TONE.with(|t| t.set((1000.0, 0.1)));
    let mono = run_with(1, Some(square_root()), "maximum", &[], tone_script, 96_000, &[]);
    let stereo = run_with(2, Some(square_root()), "maximum", &[], tone_script, 96_000, &[]);
    assert!(db(tone(&mono[0], 1000.0, 48_000) / tone(&stereo[0], 1000.0, 48_000)).abs() < 0.05);
}
