//! The unit, measured (docs/rack-sound.md): the box around the amp model and the cabinet. With nothing loaded it is
//! the input stage and the output stage, which these figures are of; with a model or an IR it is those and the file
//! (the file's own sound is the file's, and is compared with the legacy program's in `tests/ab.rs`).

use crate::measure;

use std::sync::Arc;

use lm_plugin::testing::Bench;
use lm_plugin::{BuildContext, Loaded, Registry, ResourceView};
use lm_plugins_ampandir::{DESCRIPTOR as D, STAGES_LATENCY};
use lm_render::{ProcessSpec, Processor, SampleData};
use lm_state::{PARAMS_KEY, Resource, Value};
use measure::{
    RATE, Signal, change, db, gain_db, harmonics, noise_dbfs, render, render_with, residue_dbfs, rms, sane, tone,
};

#[test]
fn nothing_loaded_is_a_clean_pass_at_the_level_of_the_knobs() {
    // 0 VU through at 0 dB (measured -0.03 dB), the knobs in dB (+6 and -12 within 0.1 dB on a small signal)
    assert!(gain_db(&D, &[], 1000.0).abs() < 0.1);
    let small = Signal::at(1000.0, -30.0);
    let out = render(&D, 2, &[("input", 6.0)], small, 96_000);
    let g = db(tone(&out[0], 1000.0, 48_000) / small.peak);
    assert!((g - 6.0).abs() < 0.1, "input +6: {g}");
    let out = render(&D, 2, &[("output", -12.0)], small, 96_000);
    let g = db(tone(&out[0], 1000.0, 48_000) / small.peak);
    assert!((g + 12.0).abs() < 0.1, "output -12: {g}");
    // both sides alike
    let both = render(&D, 2, &[], Signal::nominal(1000.0), 96_000);
    assert!((db(rms(&both[0], 48_000) / rms(&both[1], 48_000))).abs() < 0.1);
}

#[test]
fn the_input_stage_is_second_harmonic_and_grows_when_pushed() {
    // 0 VU: second harmonic 0.27 %, third 0.016 %; +12 dB: 1.06 % and 0.26 %
    let at = |d: f32| {
        let out = render(&D, 2, &[], Signal::at(1000.0, d), 96_000);
        harmonics(&out[0], 1000.0, 48_000)
    };
    let (h2, h3) = at(0.0);
    assert!(h2 > 0.0015 && h2 < 0.004, "h2 at 0 VU {h2}");
    assert!(h2 > 8.0 * h3, "the second leads: {h2} and {h3}");
    let (p2, p3) = at(12.0);
    assert!(p2 > 0.008 && p2 < 0.014 && p2 > 3.0 * h2, "pushed h2 {p2}");
    assert!(p3 > h3, "the third grows too: {p3}");
    // a small signal is clean: -20 dB, 0.027 %
    assert!(at(-20.0).0 < 0.0006);
    // hit hard (+30 dB, the stage at its clip): compressed by 10 dB and odd-harmonic
    let out = render(&D, 2, &[], Signal::at(1000.0, 30.0), 96_000);
    let g = db(tone(&out[0], 1000.0, 48_000) / Signal::at(1000.0, 30.0).peak);
    assert!(g < -8.0 && g > -12.0, "compression at +30 dB: {g}");
}

#[test]
fn the_floor_is_the_boxs_own_with_or_without_signal() {
    // -91.0 dBFS (input hiss -98, output floor -92), in the solid-state row of the guide's table
    let n = noise_dbfs(&D, &[]);
    assert!(n > -92.0 && n < -90.0, "floor {n}");
    // the two sides have their own noise
    let out = render(&D, 2, &[], Signal::SILENCE, 24_000);
    assert!(out[0].iter().zip(&out[1]).any(|(a, b)| a != b));
    // with the input knob at the top the hiss is the same: it is added after the trim
    let up = noise_dbfs(&D, &[("input", 24.0)]);
    assert!((up - n).abs() < 0.3, "input knob moved the floor: {up}");
    // and with a signal the floor is the same under it
    let r = residue_dbfs(&render(&D, 2, &[], Signal::at(1000.0, -20.0), 96_000)[0], 1000.0, 48_000);
    assert!(r < -90.0, "residue under a small tone {r}");
}

#[test]
fn the_band_is_a_guitars_from_the_coupling_to_the_cable() {
    // measured: 10 Hz -11.5 dB, 18 Hz -5.0, 30 Hz -2.1, 100 Hz -0.24, 1 kHz -0.03, 16 kHz -0.22, 20 kHz -3.0
    assert!(gain_db(&D, &[], 10.0) < -9.0);
    let low = gain_db(&D, &[], 30.0);
    assert!(low < -1.5 && low > -3.0, "30 Hz {low}");
    assert!(gain_db(&D, &[], 100.0) > -0.5);
    assert!(gain_db(&D, &[], 10_000.0) > -0.2);
    let top = gain_db(&D, &[], 20_000.0);
    assert!(top < -2.0 && top > -4.0, "20 kHz {top}");
}

#[test]
fn the_extremes_are_sane_on_one_and_two_channels_and_held_by_the_rails() {
    let all = [("input", 24.0), ("output", 24.0)];
    for channels in [1u16, 2, 3] {
        for params in [&all[..], &[("input", 24.0)][..], &[("input", -24.0), ("output", -24.0)][..]] {
            let out = render(&D, channels, params, Signal::at(200.0, 20.0), 48_000);
            assert!(sane(&out), "{channels} channels, {params:?}");
            // the line driver holds the swing to its rails (1.02 at most with the knobs alone); behind its output
            // capacitor a driven, lopsided wave (the input stage's) rides the rail's whole swing: 1.57 measured with
            // both knobs at +24 and 20 dB over 0 VU, never past the two rails' 2.0
            let peak = out.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak < 2.0, "peak {peak}, {channels} channels, {params:?}");
        }
    }
}

#[test]
fn a_knob_moving_does_not_click() {
    // 200 Hz at 0 VU, the output knob from -24 to 0 dB at frame 50 000. A step of the gain would jump by up to 0.118
    // in one sample (0.126 x (1 - 0.063)); smoothed over 5 ms the largest step is the sine's own, 0.0033
    let ev = [change(&D, "output", 0.0, 50_000)];
    let out = render_with(&D, 2, &[("output", -24.0)], Signal::nominal(200.0), 70_000, &ev);
    let jump = (49_000..60_000).map(|i| (out[0][i + 1] - out[0][i]).abs()).fold(0.0f32, f32::max);
    assert!(jump < 0.006, "jump {jump}");
    // the gain got there: 0 dB again after the smoothing
    let g = db(tone(&out[0][60_000..], 200.0, 0) / measure::NOMINAL);
    assert!(g.abs() < 0.2, "settled at {g}");
    // the same for the input knob going up: 24 dB in a step
    let ev = [change(&D, "input", 12.0, 50_000)];
    let out = render_with(&D, 2, &[("input", -12.0)], Signal::at(200.0, -20.0), 70_000, &ev);
    let jump = (49_000..60_000).map(|i| (out[0][i + 1] - out[0][i]).abs()).fold(0.0f32, f32::max);
    assert!(jump < 0.02, "input jump {jump}");
}

#[test]
fn a_non_finite_sample_in_is_a_silent_one_and_does_not_poison_the_box() {
    fn bad(frame: u64, ch: usize, _rate: u32) -> f32 {
        let tone = 0.1 * (frame as f32 * 0.05).sin();
        match (frame, ch) {
            (3_000, _) => f32::NAN,
            (3_100, 0) => f32::INFINITY,
            (3_200, 1) => f32::NEG_INFINITY,
            _ => tone,
        }
    }
    let registry = Registry::new(&[&D]).unwrap();
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let resources = ResourceView::new();
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let p = registry.build(D.id, &Value::empty_object(), &cx).unwrap();
    let out = Bench::effect(p, spec, 2, 0, bad).render(8_000, 256, &[], false);
    assert!(sane(&out));
    assert!(rms(&out[0][6_000..], 0) > 0.05, "the signal goes on after");
}

#[test]
fn the_latency_is_the_two_stages_and_what_is_loaded() {
    let registry = Registry::new(&[&D]).unwrap();
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let resources = ResourceView::new();
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let p = registry.build(D.id, &Value::empty_object(), &cx).unwrap();
    assert_eq!(p.latency(), STAGES_LATENCY);
    // what the clean path really delays: a 2 kHz tone (above the coupling's phase lead) comes out 7.6 samples late (the stages' 7, and the cable's low-pass)
    let out = render(&D, 2, &[], Signal::nominal(2000.0), 96_000);
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in out[0].iter().enumerate().skip(48_000) {
        let p = 2000.0 * std::f64::consts::TAU * i as f64 / 48_000.0;
        s += f64::from(*v) * p.sin();
        c += f64::from(*v) * p.cos();
    }
    let delay = (-c).atan2(s) / (std::f64::consts::TAU * 2000.0 / 48_000.0);
    assert!((delay - f64::from(STAGES_LATENCY)).abs() < 1.0, "delay {delay} samples");
}

fn model() -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ab/data/wavenet-48000.nam")).unwrap()
}

/// A processor with an IR of `sides` (None for no IR) and the model when `with_model`
fn loaded(sides: Option<Vec<Vec<f32>>>, with_model: bool, channels: u16) -> Box<dyn Processor> {
    let mut resources = ResourceView::new();
    let mut state = Value::empty_object().with(PARAMS_KEY, Value::empty_object());
    if let Some(sides) = sides {
        let key = Resource::of_content("audio", &sides[0].iter().map(|x| *x as u8).collect::<Vec<_>>()).unwrap();
        resources.insert(key.clone(), Loaded::Audio(Arc::new(SampleData::from_channels(RATE, sides).unwrap())));
        state = state.with("ir", Value::resource(key));
    }
    if with_model {
        let bytes = model();
        let key = Resource::of_content("nam", &bytes).unwrap();
        resources.insert(key.clone(), Loaded::Bytes(Arc::from(bytes.into_boxed_slice())));
        state = state.with("nam", Value::resource(key));
    }
    let registry = Registry::new(&[&D]).unwrap();
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    registry.build(D.id, &state, &cx).unwrap()
}

fn delta(at: usize, gain: f32) -> Vec<f32> {
    let mut v = vec![0.0; 300];
    v[at] = gain;
    v
}

fn sine(frame: u64, _ch: usize, _rate: u32) -> f32 {
    0.1259 * (frame as f64 * 1000.0 * std::f64::consts::TAU / f64::from(RATE)).sin() as f32
}

#[test]
fn the_latency_with_an_ir_and_with_a_model() {
    // the IR's block (256), the stages (7); the model at 48 kHz on a 48 kHz engine adds nothing
    assert_eq!(loaded(Some(vec![delta(0, 1.0)]), false, 2).latency(), 256 + STAGES_LATENCY);
    assert_eq!(loaded(None, true, 2).latency(), STAGES_LATENCY);
    assert_eq!(loaded(Some(vec![delta(0, 1.0)]), true, 2).latency(), 256 + STAGES_LATENCY);
}

#[test]
fn a_stereo_ir_keeps_its_two_sides_and_a_mono_ir_serves_both() {
    let level = |p: Box<dyn Processor>| {
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let out = Bench::effect(p, spec, 2, 0, sine).render(48_000, 256, &[], false);
        (db(tone(&out[0], 1000.0, 24_000) / 0.1259), db(tone(&out[1], 1000.0, 24_000) / 0.1259))
    };
    // two deltas of 1 and 0.5: normalized together to unit energy per side, +2.04 and -3.98 dB
    let (l, r) = level(loaded(Some(vec![delta(10, 1.0), delta(10, 0.5)]), false, 2));
    assert!((l - 2.04).abs() < 0.15 && (r + 3.98).abs() < 0.15, "{l} {r}");
    // a mono IR: both sides alike, unit energy: 0 dB
    let (l, r) = level(loaded(Some(vec![delta(10, 0.3)]), false, 2));
    assert!(l.abs() < 0.15 && (l - r).abs() < 1e-3, "{l} {r}");
}

#[test]
fn a_model_and_an_ir_give_finite_sound_and_the_floor_is_not_denormal() {
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let out =
        Bench::effect(loaded(Some(vec![delta(10, 1.0)]), true, 2), spec, 2, 0, sine).render(24_000, 256, &[], false);
    assert!(sane(&out) && rms(&out[0], 12_000) > 1.0e-3);
    let silent = |_: u64, _: usize, _: u32| 0.0;
    let out =
        Bench::effect(loaded(Some(vec![delta(10, 1.0)]), true, 2), spec, 2, 0, silent).render(24_000, 256, &[], false);
    assert!(sane(&out));
    assert!(out.iter().flatten().all(|x| *x == 0.0 || x.is_normal()), "a subnormal sample");
}
