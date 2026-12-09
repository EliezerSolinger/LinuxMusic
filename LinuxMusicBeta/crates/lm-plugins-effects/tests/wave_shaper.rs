//! Wave Shaper: the contract, and the sound of its unit (a hybrid saturator of the late seventies: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::wave_shaper::DESCRIPTOR, "waveshaper");

use lm_dsp::distortion_effects::{default_wave_shape, wave_shaper};
use lm_dsp::small_effects::Ramp;
use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::wave_shaper::{DESCRIPTOR, curve};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::*;
use std::cell::Cell;

thread_local! { static TONE: Cell<(f32, f32)> = const { Cell::new((0.0, 0.0)) }; }
thread_local! { static POISON: Cell<bool> = const { Cell::new(false) }; }
fn input(frame: u64, _c: usize, rate: u32) -> f32 {
    let (hz, peak) = TONE.with(Cell::get);
    if POISON.with(Cell::get) && (1000..1010).contains(&frame) {
        return f32::NAN;
    }
    peak * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

/// Like `render` (left side), with a drawn curve in the state
fn render_curve(shape: &[f64], params: &[(&str, f64)], hz: f32, peak: f32, frames: usize) -> Vec<f32> {
    TONE.with(|t| t.set((hz, peak)));
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object()
        .with(PARAMS_KEY, p)
        .with("shape", Value::list(shape.iter().map(|v| Value::real(*v).unwrap())));
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, input);
    bench.render(frames, 256, &[], false).remove(0)
}

/// A curve that rises straight to `knee` (0 to 1 of full scale) and stays flat at `top`
fn flat_top(knee: f64, top: f64) -> Vec<f64> {
    (1..=200).map(|i| (top * (i as f64 / 200.0) / knee).min(top)).collect()
}

/// What the legacy algorithm made of the same tone (gain, clip, curve), at the engine's rate: the reference for the
/// defects
fn legacy(shape: &[f64], gain: f32, clip: bool, hz: f32, peak: f32, frames: usize) -> Vec<f32> {
    let mut s = default_wave_shape();
    for (a, b) in s.iter_mut().zip(shape) {
        *a = *b as f32;
    }
    let mut x: Vec<[f32; 2]> = (0..frames)
        .map(|i| {
            let v = peak * (i as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(RATE)).sin() as f32;
            [v, v]
        })
        .collect();
    wave_shaper(&mut x, &s, Ramp::constant(gain), Ramp::constant(1.0), clip);
    x.iter().map(|f| f[0]).collect()
}

/// The peak of the left side after `from`
fn peak(x: &[f32], from: usize) -> f32 {
    x[from..].iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// The output stage's curve, for the expectation: unity for small signals, c = 22 dB over 0 VU
fn transistor(y: f32) -> f32 {
    let c = NOMINAL * 10f32.powf(22.0 / 20.0);
    y / (1.0 + (y / c) * (y / c)).sqrt()
}

/// A tone's products that are not its harmonics, against it: 13, 7 and 3 kHz are what the 7th, 11th and 9th
/// harmonics of 5 kHz fold to (an odd curve has no even ones)
fn folded(x: &[f32]) -> f32 {
    let f = tone(x, 5000.0, 48_000);
    db(tone(x, 13_000.0, 48_000).max(tone(x, 7_000.0, 48_000)).max(tone(x, 3_000.0, 48_000)) / f)
}

/// The function still works: the box passes a tone at its level, the gains scale it, a drawn curve shapes it, the
/// clip switch holds the input at full scale
#[test]
fn it_is_still_a_wave_shaper() {
    for hz in [100.0, 1000.0, 10_000.0] {
        assert!(gain_db(&DESCRIPTOR, &[], hz).abs() < 0.3, "{hz} Hz");
    }
    let quiet = |p: &[(&str, f64)]| {
        let out = render(&DESCRIPTOR, 2, p, Signal::at(1000.0, -30.0), 96_000);
        db(tone(&out[0], 1000.0, 48_000) / (NOMINAL * 10f32.powf(-30.0 / 20.0)))
    };
    assert!((quiet(&[("inputGain", 2.0)]) - 6.02).abs() < 0.1);
    assert!((quiet(&[("outputGain", 0.5)]) + 6.02).abs() < 0.1);
    assert!((quiet(&[("inputGain", 2.0), ("outputGain", 0.5)])).abs() < 0.1);
    let off = render(&DESCRIPTOR, 2, &[("outputGain", 0.0)], Signal::nominal(1000.0), 48_000);
    assert!(off[0].iter().all(|v| *v == 0.0));
    // a drawn curve (a line at slope 1.6 up to half scale, then flat at 0.8), at a low frequency so the peak is the
    // curve's: the output stage's compression is all that is added to it
    let shape = flat_top(0.5, 0.8);
    let out = render_curve(&shape, &[], 100.0, 0.3, 48_000);
    let expect = transistor(0.3 * 1.6);
    assert!((peak(&out, 24_000) / expect - 1.0).abs() < 0.01, "{} against {expect}", peak(&out, 24_000));
    let out = render_curve(&shape, &[], 100.0, 0.9, 48_000);
    let expect = transistor(0.8);
    assert!((peak(&out, 24_000) / expect - 1.0).abs() < 0.01, "{} against {expect}", peak(&out, 24_000));
    // the clip switch: gain 5 on a +12 dB tone, held at full scale before the straight curve
    let p = [("inputGain", 5.0), ("clipInput", 1.0)];
    let clipped = render(&DESCRIPTOR, 2, &p, Signal::at(100.0, 12.0), 48_000);
    let expect = transistor(1.0);
    assert!((peak(&clipped[0], 24_000) / expect - 1.0).abs() < 0.01, "{}", peak(&clipped[0], 24_000));
    let free = render(&DESCRIPTOR, 2, &[("inputGain", 5.0)], Signal::at(100.0, 12.0), 48_000);
    assert!(peak(&free[0], 24_000) > 1.1 * peak(&clipped[0], 24_000), "{}", peak(&free[0], 24_000));
}

/// The box's character in numbers: an op-amp front end and a transistor output (the third harmonic first, 0.08 % at
/// 0 VU, growing with the level), a floor of -90 dBFS that the level knob takes along, a band that is flat from 20 Hz
#[test]
fn the_saturator_is_heard() {
    let h = |db_: f32| {
        let out = render(&DESCRIPTOR, 2, &[], Signal::at(997.0, db_), 96_000);
        harmonics(&out[0], 997.0, 48_000)
    };
    let (h2, h3) = h(0.0);
    assert!((0.0005..0.0012).contains(&h3) && h2 < h3 / 100.0, "0 VU: {h2} {h3}");
    let (h2, h3) = h(8.0);
    assert!((0.003..0.007).contains(&h3) && h2 < h3 / 100.0, "+8 dB: {h2} {h3}");
    let (h2, h3) = h(18.0);
    assert!((0.03..0.05).contains(&h3) && h2 < h3 / 100.0, "full scale: {h2} {h3}");
    // the level at 0 VU is where the algorithm left it
    assert!(gain_db(&DESCRIPTOR, &[], 997.0).abs() < 0.1);
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-91.0..-89.0).contains(&floor), "{floor} dBFS");
    let louder = noise_dbfs(&DESCRIPTOR, &[("outputGain", 2.0)]);
    assert!((louder - floor - 6.0).abs() < 0.3, "{louder} dBFS with the level at 2");
    // the band: the coupling capacitor's 8 Hz, nothing at the top
    let through = |hz: f32| gain_db(&DESCRIPTOR, &[], hz);
    assert!((-2.6..-1.7).contains(&through(10.0)), "{}", through(10.0));
    assert!(through(20.0) > -0.9 && through(100.0) > -0.1, "{} {}", through(20.0), through(100.0));
    assert!(through(20_000.0) > -0.1, "{}", through(20_000.0));
}

/// Defect: the legacy curve ran at the engine's rate, so the hard clip's harmonics folded back: a 7 kHz tone clipped
/// by the input switch at gain 5 had the folded 13 kHz and 1 kHz products at -21 dB under it. The curve now runs at
/// 4 times the rate
#[test]
fn the_clip_does_not_fold() {
    let p = [("inputGain", 5.0), ("clipInput", 1.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::at(7000.0, 12.0), 96_000);
    let f = tone(&out[0], 7000.0, 48_000);
    let fold = |x: &[f32], f: f32| db(tone(x, 13_000.0, 48_000).max(tone(x, 1000.0, 48_000)).max(tone(x, 5000.0, 48_000)) / f);
    let new = fold(&out[0], f);
    let old = legacy(&line(), 5.0, true, 7000.0, NOMINAL * 3.98, 96_000);
    let was = fold(&old, tone(&old, 7000.0, 48_000));
    assert!(new < -60.0, "{new} dB");
    assert!(was > -30.0, "the legacy algorithm: {was} dB");
}

fn line() -> Vec<f64> {
    default_wave_shape().iter().map(|v| f64::from(*v)).collect()
}

/// Defect: the corners of a drawn curve (read by straight lines, at the engine's rate) folded back. A curve that
/// rises straight to 0.3 and stays flat at 0.9, and a folding one (a triangle of three teeth), with a 5 kHz tone
/// well into them: the folded products were -32 and -7 dB under the tone, now -60 and -40
#[test]
fn the_corners_of_a_drawn_curve_do_not_fold() {
    let teeth: Vec<f64> =
        (1..=200).map(|i| 0.9 * (1.0 - ((i as f64 / 200.0 * 3.0) % 1.0 * 2.0 - 1.0).abs())).collect();
    for (name, shape, at, new_max, old_min) in [("flat", flat_top(0.3, 0.9), 0.6, -55.0, -40.0), ("teeth", teeth, 0.6, -35.0, -20.0)] {
        let new = folded(&render_curve(&shape, &[], 5000.0, at, 96_000));
        let old = folded(&legacy(&shape, 1.0, false, 5000.0, at, 96_000));
        assert!(new < new_max && old > old_min, "{name}: now {new} dB, legacy {old} dB");
    }
}

/// Defect: past full scale the legacy curve went on at `value * last point`: a curve drawn flat at the top turned
/// back into a rising line (a tone of peak 2 came out at 1.6 where one of 0.5 came out at 0.8). The curve now goes
/// on with the slope it ended with, flat
#[test]
fn a_flat_top_stays_flat_past_full_scale() {
    let shape = flat_top(0.5, 0.8);
    let top = |at: f32| peak(&render_curve(&shape, &[], 500.0, at, 96_000), 48_000);
    let (inside, over) = (top(0.5), top(2.0));
    assert!(over < 1.02 * inside, "inside {inside}, over {over}");
    assert!(peak(&legacy(&shape, 1.0, false, 500.0, 2.0, 96_000), 48_000) > 1.5);
    // a straight line goes on straight (the legacy behaviour, kept): the output grows with the input
    let line_at = |at: f32| peak(&render_curve(&line(), &[], 500.0, at, 96_000), 48_000);
    assert!(line_at(1.0) > 1.15 * line_at(0.5) && line_at(1.0) > 0.0);
}

/// Defect: a sample that is not a number went through the legacy curve as it was; here a burst of them is taken as
/// silence and the filters stay clean
#[test]
fn a_bad_sample_does_not_stay() {
    POISON.with(|p| p.set(true));
    let bad = render_curve(&line(), &[], 200.0, 0.1, 24_000);
    POISON.with(|p| p.set(false));
    let good = render_curve(&line(), &[], 200.0, 0.1, 24_000);
    assert!(bad.iter().all(|v| v.is_finite()));
    let worst = bad[19_200..].iter().zip(&good[19_200..]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(worst < 1e-3, "{worst}");
}

/// A gain turned while the sound plays glides: no step of the size of the signal
#[test]
fn a_gain_change_does_not_click() {
    let events = [change(&DESCRIPTOR, "inputGain", 5.0, 24_064)];
    let out = render_with(&DESCRIPTOR, 2, &[], Signal { hz: 100.0, peak: 0.05 }, 48_000, &events);
    let worst = out[0][1000..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    // the tone at 100 Hz moves 0.0013 per frame at its steepest, 0.0065 at the new gain
    assert!(worst < 0.02, "{worst}");
}

/// Every control at its maximum, a signal 20 dB over 0 VU, on one channel and on two; and a curve of one point
#[test]
fn the_extremes_are_sane() {
    let max = [("inputGain", 5.0), ("outputGain", 5.0), ("clipInput", 1.0)];
    let loose = [("inputGain", 5.0), ("outputGain", 5.0)];
    for channels in [1, 2] {
        for p in [&max[..], &loose[..], &[("inputGain", 0.0)][..]] {
            for hz in [60.0, 8000.0] {
                let out = render(&DESCRIPTOR, channels, p, Signal::at(hz, 20.0), 96_000);
                assert!(sane(&out), "{channels} channels, {hz} Hz");
            }
        }
    }
    let out = render_curve(&[1.0], &[("inputGain", 5.0)], 1000.0, 1.0, 24_000);
    assert!(out.iter().all(|v| v.abs() < 64.0 && v.is_finite()));
}

#[test]
fn a_curve_of_another_length_is_resampled_over_the_same_range() {
    let line = curve(&[0.0, 1.0]);
    assert_eq!(line[0], 0.0);
    assert_eq!(line[199], 1.0);
    assert!((line[100] - 100.0 / 199.0).abs() < 1e-6);
    assert_eq!(curve(&[0.25]), [0.25; 200]);
    assert_eq!(curve(&[]), lm_dsp::distortion_effects::default_wave_shape());
}
