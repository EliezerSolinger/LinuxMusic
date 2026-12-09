//! ReverbSC: the contract, and the sound of its unit (a digital reverb of the eighties: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::reverb_sc::DESCRIPTOR, "reverbsc");
use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::reverb_sc::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};
use measure::*;
use std::cell::Cell;

// A tone of `hz` and `peak` for the first `on` frames, then silence (the tail is what is heard)
thread_local! { static BURST: Cell<(f32, f32, u64)> = const { Cell::new((0.0, 0.0, 0)) }; }
fn input(frame: u64, _ch: usize, rate: u32) -> f32 {
    let (hz, peak, on) = BURST.with(Cell::get);
    if frame >= on {
        return 0.0;
    }
    peak * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}
fn burst(params: &[(&str, f64)], hz: f32, peak: f32, on: u64, frames: usize, events: &[Timed]) -> Vec<Vec<f32>> {
    BURST.with(|b| b.set((hz, peak, on)));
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
    let mut bench = Bench::effect(processor, spec, 2, 0, input);
    bench.render(frames, 256, events, false)
}

const R: usize = RATE as usize;

/// The level (dBFS RMS) of the left side from second `from` for half a second
fn level(out: &[Vec<f32>], from: f32) -> f32 {
    let a = (from * R as f32) as usize;
    db(rms(&out[0][a..a + R / 2], 0))
}

/// A reverb: a tone that stops leaves a tail that rings and dies, the bigger size the longer, and the dry tone
/// (440 Hz at 0 VU) comes out at the legacy algorithm's level (-19.8 dBFS measured; the legacy -19.75)
#[test]
fn it_reverberates() {
    let held = burst(&[], 440.0, NOMINAL, 100 * R as u64, 4 * R, &[]);
    let steady = db(rms(&held[0][R..], 0));
    assert!((steady + 19.75).abs() < 1.5, "the level while the tone plays: {steady} dBFS");
    let out = burst(&[], 440.0, NOMINAL, R as u64 / 2, 6 * R, &[]);
    let (early, later) = (level(&out, 0.6), level(&out, 1.6));
    assert!(early > -35.0 && later < early - 8.0, "rings and decays: {early} then {later}");
    let small = burst(&[("size", 0.5)], 440.0, NOMINAL, R as u64 / 2, 3 * R, &[]);
    assert!(level(&small, 1.6) < later - 20.0, "size 0.5 dies sooner: {} against {later}", level(&small, 1.6));
    let big = burst(&[("size", 0.97)], 440.0, NOMINAL, R as u64 / 2, 6 * R, &[]);
    assert!(level(&big, 3.0) > level(&out, 3.0) + 20.0, "size 0.97 rings longer");
}

/// Sixteen bits at a 32 kHz clock: the band ends under 16 kHz (the converters' four poles under 14.4 kHz), and
/// what is left in silence is the words' own noise and the box's hiss, near -91 dBFS
#[test]
fn its_converters_are_heard() {
    let through = |hz: f32| {
        let out = burst(&[("color", 15_000.0)], hz, NOMINAL, 100 * R as u64, 2 * R, &[]);
        db(rms(&out[0], R))
    };
    let (mid, high, over) = (through(1000.0), through(14_000.0), through(18_000.0));
    assert!(high < mid - 8.0 && over < mid - 40.0, "1 kHz {mid}, 14 kHz {high}, 18 kHz {over} dBFS");
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-95.0..-87.0).contains(&floor), "{floor} dBFS");
}

/// The tail is dark at the end: at the default tone 6 kHz is 16 dB under 1 kHz after a second and gone in the
/// floor when 1 kHz still sounds at 2.5 s (measured: -45.4 and -28.9 dBFS at 1 s; -91 and -52 at 2.5 s); a lower
/// tone knob darkens it more
#[test]
fn the_tail_goes_dark() {
    let tail = |hz: f32, color: f64, from: f32| {
        level(&burst(&[("color", color)], hz, NOMINAL, R as u64 / 2, 4 * R, &[]), from)
    };
    assert!(tail(6000.0, 10_000.0, 1.0) < tail(1000.0, 10_000.0, 1.0) - 12.0);
    assert!(tail(6000.0, 10_000.0, 2.5) < -88.0 && tail(1000.0, 10_000.0, 2.5) > -60.0);
    assert!(tail(1000.0, 500.0, 1.0) < tail(1000.0, 10_000.0, 1.0) - 30.0, "tone knob at 500 Hz");
}

/// The words are truncated in the network, so a size of 1 does not ring for ever: the legacy network (lossless
/// at a feedback of 1) held its level, here it falls (measured 10 dB between 3 s and 59 s)
#[test]
fn a_size_of_one_does_not_ring_for_ever() {
    let out = burst(&[("size", 1.0)], 440.0, NOMINAL, R as u64 / 2, 60 * R, &[]);
    assert!(sane(&out));
    assert!(level(&out, 59.0) < level(&out, 3.0) - 6.0, "{} against {}", level(&out, 59.0), level(&out, 3.0));
}

/// The size knob glides: turned from 0.89 to 0.5 in a ringing tail, the largest step between two samples stays at
/// what it was (the legacy network, which changed its feedback at once, stepped 7 times higher)
#[test]
fn a_turned_size_does_not_step() {
    let ev = [change(&DESCRIPTOR, "size", 0.5, R as u64)];
    let out = burst(&[], 100.0, NOMINAL, 4 * R as u64, 2 * R, &ev);
    let jump = |a: usize, b: usize| out[0][a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let (before, after) = (jump(R - 2400, R), jump(R, R + 2400));
    assert!(after < 1.5 * before, "before {before}, after {after}");
}

/// The DC blocker stands at 15 Hz, not 77 Hz: the low end of the tail is kept. A band of low tones against a band
/// of middle ones (the legacy was 2.8 dB under in the bass; measured here 2.3 dB over)
#[test]
fn the_low_end_is_kept() {
    let band = |hzs: &[f32]| {
        let sum: f32 = hzs
            .iter()
            .map(|&hz| {
                let out = burst(&[], hz, NOMINAL, 100 * R as u64, 3 * R, &[]);
                rms(&out[0], R).powi(2)
            })
            .sum();
        db((sum / hzs.len() as f32).sqrt())
    };
    let bass = band(&[33.0, 37.0, 41.0, 45.0, 49.0, 53.0]);
    let mid = band(&[400.0, 420.0, 440.0, 460.0, 480.0, 500.0]);
    assert!(bass > mid - 1.0, "bass {bass}, middle {mid}");
}

/// Every knob at its maximum, a signal 20 dB over 0 VU, one and two channels: finite, and held by the output stage
#[test]
fn the_extremes_hold() {
    let p = [("inputGain", 15.0), ("size", 1.0), ("color", 15_000.0), ("outputGain", 15.0)];
    for channels in [1, 2] {
        let out = render(&DESCRIPTOR, channels, &p, Signal::at(220.0, 20.0), 4 * R);
        assert!(sane(&out), "{channels} channels");
        let peak = out[0].iter().fold(0.0f32, |a, v| a.max(v.abs()));
        // the stage holds near 1.26 (20 dB over 0 VU); the oversampler's filters ring above a clipped wave (1.51 measured)
        assert!(peak <= 1.6, "held by the output stage: {peak}");
        let low = [("inputGain", -60.0), ("size", 0.0), ("color", 100.0), ("outputGain", -60.0)];
        assert!(sane(&render(&DESCRIPTOR, channels, &low, Signal::at(220.0, 20.0), R)));
    }
}
