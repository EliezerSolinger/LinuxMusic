//! Bitcrush: the contract, and the sound of its unit (a 12-bit sampler of the eighties: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::bitcrush::DESCRIPTOR, "bitcrush");
use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::bitcrush::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};
use measure::*;
use std::cell::Cell;

thread_local! { static TONE: Cell<(f32, f32)> = const { Cell::new((0.0, 0.0)) }; }
fn input(frame: u64, _c: usize, rate: u32) -> f32 {
    let (hz, peak) = TONE.with(Cell::get);
    peak * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}
/// Like `render`, with parameter changes (frame, index, value) on the way
fn render_with(params: &[(&str, f64)], hz: f32, peak: f32, frames: usize, changes: &[(u64, u32, f32)]) -> Vec<f32> {
    TONE.with(|t| t.set((hz, peak)));
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, input);
    let events: Vec<Timed> =
        changes.iter().map(|&(at, index, value)| Timed::new(at, EventKind::Param { index, value })).collect();
    bench.render(frames, 256, &events, false).remove(0)
}

const NO_DEPTH: (&str, f64) = ("depthEnabled", 0.0);

/// The function still works: at its defaults the box passes a tone at its level, the rate and the depth switches
/// take their reduction away, and fewer levels leave more of the signal's error behind
#[test]
fn it_is_still_a_bitcrusher() {
    for hz in [100.0, 1000.0, 5000.0] {
        assert!(gain_db(&DESCRIPTOR, &[], hz).abs() < 1.0, "{hz} Hz");
        assert!(gain_db(&DESCRIPTOR, &[("rateEnabled", 0.0)], hz).abs() < 1.0, "{hz} Hz, rate off");
    }
    let error = |p: &[(&str, f64)]| {
        let out = render(&DESCRIPTOR, 2, p, Signal::at(997.0, 10.0), 96_000);
        residue_dbfs(&out[0], 997.0, 48_000)
    };
    // 256 levels: -60 dBFS; 16: -36; 4: -22 (6 dB for each halving, the word's own rule)
    let (e256, e16, e4) = (error(&[]), error(&[("levels", 16.0)]), error(&[("levels", 4.0)]));
    assert!((-61.5..-58.0).contains(&e256), "{e256}");
    assert!((-38.0..-34.0).contains(&e16), "{e16}");
    assert!((-24.0..-20.0).contains(&e4), "{e4}");
    let twelve = error(&[("levels", 4.0), NO_DEPTH]);
    assert!(twelve < -70.0, "the depth switch off leaves the 12 bits only: {twelve}");
    // a slow clock: the hold's image of a 3 kHz tone, taken at 8 kHz, stands at 5 kHz only 7 dB under it
    let slow = render(&DESCRIPTOR, 2, &[NO_DEPTH, ("sampleRate", 8000.0)], Signal::nominal(3000.0), 96_000);
    let image = db(tone(&slow[0], 5000.0, 48_000) / tone(&slow[0], 3000.0, 48_000));
    assert!((-10.0..-4.0).contains(&image), "image at 5 kHz: {image} dB");
    // the stereo difference sets the two sides' clocks apart
    let side_apart = |diff: f64| {
        let out = render(
            &DESCRIPTOR,
            2,
            &[NO_DEPTH, ("sampleRate", 8000.0), ("stereoDifference", diff)],
            Signal::nominal(1000.0),
            96_000,
        );
        let d: Vec<f32> = out[0].iter().zip(&out[1]).map(|(a, b)| a - b).collect();
        db(rms(&d, 48_000))
    };
    assert!(side_apart(0.0) < -65.0 && side_apart(50.0) > -30.0, "{} {}", side_apart(0.0), side_apart(50.0));
}

/// The box's character in numbers: a 12-bit word (its error at 0 VU and its floor), clean op-amp stages that give
/// their third harmonic only when pushed, and a band that ends under the clock's half
#[test]
fn the_sampler_is_heard() {
    let out = render(&DESCRIPTOR, 2, &[NO_DEPTH], Signal::nominal(997.0), 96_000);
    let residue = residue_dbfs(&out[0], 997.0, 48_000);
    assert!((-74.0..-70.0).contains(&residue), "12 bits and the input hiss at 0 VU: {residue} dBFS");
    let (h2, h3) = harmonics(&out[0], 997.0, 48_000);
    assert!(h2 < 1e-4 && h3 < 1e-4, "clean at 0 VU: {h2} {h3}");
    let hot = render(&DESCRIPTOR, 2, &[NO_DEPTH], Signal::at(997.0, 18.0), 96_000);
    let (h2, h3) = harmonics(&hot[0], 997.0, 48_000);
    assert!(h3 > 0.02 && h3 < 0.03 && h3 > 10.0 * h2, "pushed to the input stage's clip: {h2} {h3}");
    // the floor: the input hiss through the converter; with the default depth the 256 levels swallow it and the
    // box's own -90 dBFS is what is left
    let floor = noise_dbfs(&DESCRIPTOR, &[NO_DEPTH]);
    assert!((-73.5..-71.0).contains(&floor), "{floor} dBFS");
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-91.0..-89.0).contains(&floor), "{floor} dBFS");
    // the band: two filters of two poles each at 0.45 of the 44.1 kHz clock
    let through = |hz: f32| gain_db(&DESCRIPTOR, &[NO_DEPTH], hz);
    assert!(through(1000.0).abs() < 0.3 && through(10_000.0) > -1.0, "{} {}", through(1000.0), through(10_000.0));
    assert!((-3.5..-1.5).contains(&through(15_000.0)), "{}", through(15_000.0));
    assert!(through(22_000.0) < -8.0, "{}", through(22_000.0));
    // the clock leaks into the output: 6 kHz at -82 dBFS, -86 after the reconstruction filter
    let quiet = render(&DESCRIPTOR, 2, &[NO_DEPTH, ("sampleRate", 6000.0)], Signal::SILENCE, 96_000);
    let leak = db(tone(&quiet[0], 6000.0, 48_000));
    assert!((-89.0..-84.0).contains(&leak), "{leak} dBFS");
}

/// The filters do not follow a slow clock all the way down: a 10 kHz tone sampled at 8 kHz still gets through the
/// anti-alias filter (3.6 kHz, two poles: -18 dB) and folds to 2 kHz
#[test]
fn a_slow_clock_lets_the_top_fold() {
    let out = render(&DESCRIPTOR, 2, &[NO_DEPTH, ("sampleRate", 8000.0)], Signal::nominal(10_000.0), 96_000);
    let folded = db(tone(&out[0], 2000.0, 48_000) / NOMINAL);
    assert!((-24.0..-14.0).contains(&folded), "folded to 2 kHz: {folded} dB");
}

/// Defect: the legacy rate came back to the engine's by a short smoothing of the held values with no real filter
/// before the decimation, so at its own default clock (44.1 kHz) a 15 kHz tone left its image at 18.9 kHz only
/// 21 dB under it (and the tone itself 7 dB down). The path now runs at 8 times the rate and comes back through a
/// half-band filter: the image is gone (111 dB under)
#[test]
fn the_hold_does_not_fold_at_the_default_clock() {
    let out = render(&DESCRIPTOR, 2, &[NO_DEPTH], Signal::nominal(15_000.0), 96_000);
    let image = db(tone(&out[0], 18_900.0, 48_000) / tone(&out[0], 15_000.0, 48_000));
    assert!(image < -90.0, "{image} dB");
}

/// Defect: the legacy output clip came after the rate went back down, so its harmonics folded: a 7 kHz tone clipped
/// 12 dB down had its fifth harmonic (35 kHz) at 13 kHz only 30 dB under it. The clip is now at 8 times the rate
#[test]
fn the_clip_does_not_fold() {
    let p = [("outputClip", -12.0), NO_DEPTH, ("rateEnabled", 0.0), ("inputGain", 12.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(7000.0), 96_000);
    let f = tone(&out[0], 7000.0, 48_000);
    assert!(f > 0.25, "it clips at -12 dBFS: {f}");
    let folded = db(tone(&out[0], 13_000.0, 48_000).max(tone(&out[0], 1000.0, 48_000)) / f);
    assert!(folded < -55.0, "{folded} dB");
}

/// Defect: the legacy gains jumped from one value to the next (a click of the size of the signal itself, 0.14 on a
/// 0.1 tone), and a change of the rate restarted its counters. The gain now ramps over the piece, and the clock runs
/// on: a change of its speed just before a sample keeps the sample's place
#[test]
fn changes_do_not_click_or_restart() {
    let out = render_with(&[NO_DEPTH], 100.0, 0.1, 48_000, &[(24_064, 0, 12.0)]);
    let worst = out[1000..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(worst < 0.03, "the largest jump of a gain change of 12 dB: {worst}");
    // a clock of 100 Hz: its samples are 480 frames apart, and each shows as a step in the output
    let slow = [NO_DEPTH, ("sampleRate", 100.0)];
    let edges = |x: &[f32]| -> Vec<usize> {
        let mut e: Vec<usize> = Vec::new();
        for i in 1..x.len() {
            if (x[i] - x[i - 1]).abs() > 0.004 && e.last().is_none_or(|l| i > l + 100) {
                e.push(i);
            }
        }
        e
    };
    let base = render_with(&slow, 5.0, 0.3, 24_000, &[]);
    let e = edges(&base[2000..]);
    assert!(e.len() > 20, "{e:?}");
    let next = e[3] + 2000;
    // the clock goes from 100 to 105 Hz 40 frames before a sample
    let changed = render_with(&slow, 5.0, 0.3, 24_000, &[(next as u64 - 40, 4, 105.0)]);
    let at = edges(&changed[next - 100..]).first().map(|v| v + next - 100).unwrap();
    assert!((at as i64 - next as i64).abs() < 30, "the sample came at {at}, it was due at {next}");
}

/// A slow clock, the hardest stages and signals together: nothing blows up, on one channel and on two
#[test]
fn the_extremes_are_sane() {
    let max = [
        ("inputGain", 20.0),
        ("inputNoise", 100.0),
        ("outputGain", 20.0),
        ("outputClip", 20.0),
        ("sampleRate", 20.0),
        ("stereoDifference", 50.0),
        ("levels", 1.0),
    ];
    let min = [
        ("inputGain", -20.0),
        ("outputGain", -20.0),
        ("outputClip", -20.0),
        ("sampleRate", 20.0),
        ("stereoDifference", -50.0),
        ("levels", 1.0),
    ];
    for channels in [1, 2] {
        for p in [&max[..], &min[..]] {
            let out = render(&DESCRIPTOR, channels, p, Signal::at(220.0, 20.0), 96_000);
            assert!(sane(&out), "{channels} channels");
        }
        let out = render(
            &DESCRIPTOR,
            channels,
            &[("sampleRate", 44_100.0), ("levels", 256.0), ("outputGain", 20.0)],
            Signal::at(8000.0, 20.0),
            48_000,
        );
        assert!(sane(&out), "{channels} channels");
    }
}

/// On one channel the two sides' clocks stay together whatever the stereo difference says
#[test]
fn a_mono_channel_has_no_stereo_difference() {
    let one = |diff: f64| {
        render(&DESCRIPTOR, 1, &[("sampleRate", 8000.0), ("stereoDifference", diff)], Signal::nominal(1000.0), 24_000)
    };
    assert_eq!(one(0.0), one(50.0));
}
