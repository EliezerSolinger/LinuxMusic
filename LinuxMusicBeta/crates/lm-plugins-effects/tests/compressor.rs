//! Compressor: the contract, and the sound of its unit (a studio limiting amplifier of the seventies: a FET gain
//! cell that bends the signal more the more it takes away, an iron output transformer: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::compressor::DESCRIPTOR, "compressor");

use std::cell::Cell;

use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::compressor::DESCRIPTOR;
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, Signal, db, gain_db, harmonics, noise_dbfs, render, residue_dbfs, sane, tone};

// The harness for what the measuring tools cannot do: its own signal on each side, and parameter events

type Script = fn(u64, usize) -> f32;

thread_local! {
    static SCRIPT: Cell<Script> = Cell::new(|_, _| 0.0);
}

fn input(frame: u64, ch: usize, _rate: u32) -> f32 {
    SCRIPT.with(Cell::get)(frame, ch)
}

fn sine(frame: u64, hz: f32, peak: f32) -> f32 {
    peak * (frame as f64 * f64::from(hz) * std::f64::consts::TAU / f64::from(RATE)).sin() as f32
}

fn bench(channels: u16, params: &[(&str, f64)], script: Script) -> Bench {
    SCRIPT.with(|s| s.set(script));
    let d: &'static lm_plugin::Descriptor = &DESCRIPTOR;
    let registry = Registry::new(&[d]).unwrap();
    let mut p = Value::empty_object();
    for (key, value) in params {
        p = p.with(key, Value::real(*value).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, p);
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels, offline: false };
    let processor = registry.build(d.id, &state, &cx).unwrap();
    Bench::effect(processor, spec, usize::from(channels), 0, input)
}

fn run_with(channels: u16, params: &[(&str, f64)], script: Script, frames: usize, events: &[Timed]) -> Vec<Vec<f32>> {
    bench(channels, params, script).render(frames, 256, events, false)
}

/// The indices of the parameters the events set
const OUTPUT_GAIN: u32 = 14;
const LOOKAHEAD: u32 = 23;
/// The lookahead's delay at 48 kHz: its ring of 20 ms and three frames
const LATENCY: usize = 963;

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// The gain in decibels at 1 kHz of a signal `level` dB over 0 VU, with `params`
fn gain_at(params: &[(&str, f64)], level: f32) -> f32 {
    let out = render(&DESCRIPTOR, 2, params, Signal::at(1000.0, level), 96_000);
    db(tone(&out[0], 1000.0, 48_000) / (NOMINAL * 10f32.powf(level / 20.0)))
}

/// What the unit is for: it takes the loud away at the ratio asked and leaves what is under the threshold
#[test]
fn it_compresses_above_its_threshold() {
    // 0 VU is -21 dBFS of RMS: 9 dB over a threshold of -30, at 4:1 it comes out 2.25 over: 6.75 dB less (the knee
    // softens it a little)
    let loud = gain_at(&[("threshold", -30.0), ("ratio", 4.0)], 0.0);
    assert!((-8.0..-6.0).contains(&loud), "{loud}");
    // under the threshold nothing happens, and at 1:1 nothing happens anywhere
    let quiet = gain_at(&[("threshold", -30.0), ("ratio", 4.0)], -30.0);
    assert!(quiet.abs() < 0.3, "{quiet}");
    let flat = gain_at(&[("threshold", -60.0), ("ratio", 1.0)], 12.0);
    assert!(flat.abs() < 0.3, "{flat}");
    // the limiter holds the level wherever the input goes
    let held: Vec<f32> = [3.0, 6.0, 12.0, 18.0].iter().map(|l| gain_at(&LIMIT, *l) + l).collect();
    assert!(held.iter().all(|h| (h - held[0]).abs() < 0.3), "{held:?}");
    // its own mix: the dry comes back
    let mixed = gain_at(&[("threshold", -50.0), ("ratio", 20.0), ("mix", 0.0)], 0.0);
    assert!(mixed.abs() < 0.3, "{mixed}");
}

/// A limiter's settings: the threshold -20 dBFS of RMS, no knee, quick
const LIMIT: [(&str, f64); 5] = [("threshold", -20.0), ("limiter", 1.0), ("attack", 0.1), ("release", 50.0), ("knee", 0.0)];

/// Left alone it is a wire: unity at the nominal level, in the middle of the band, with no gain added by the unit
#[test]
fn it_is_unity_at_rest() {
    let g = gain_at(&[], 0.0);
    assert!(g.abs() < 0.2, "{g}");
    // one channel as well as two
    let mono = render(&DESCRIPTOR, 1, &[], Signal::nominal(1000.0), 96_000);
    assert!(db(tone(&mono[0], 1000.0, 48_000) / NOMINAL).abs() < 0.2);
}

/// The band of a transformer-coupled solid-state box: the lows end near 20 Hz, the highs go past 20 kHz
#[test]
fn its_band_is_a_transformers() {
    let low = gain_db(&DESCRIPTOR, &[], 20.0);
    assert!((-3.0..-1.0).contains(&low), "20 Hz: {low}");
    assert!(gain_db(&DESCRIPTOR, &[], 5.0) < -10.0, "5 Hz: {}", gain_db(&DESCRIPTOR, &[], 5.0));
    assert!(gain_db(&DESCRIPTOR, &[], 20_000.0) > -1.0, "20 kHz: {}", gain_db(&DESCRIPTOR, &[], 20_000.0));
}

/// At 0 VU the box is nearly clean and its color is the iron's third harmonic (some 0.03 %); pushed, the input
/// amplifier and the iron bring it up, and the lows, which load the transformer more, bring it up first
#[test]
fn its_color_at_rest_is_the_irons() {
    let out = render(&DESCRIPTOR, 2, &[], Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!((1e-4..1e-3).contains(&h3) && h2 < 0.5 * h3, "at 0 VU: h2 {h2} h3 {h3}");
    let hot = render(&DESCRIPTOR, 2, &[], Signal::at(1000.0, 12.0), 96_000);
    let (_, h3_hot) = harmonics(&hot[0], 1000.0, 48_000);
    assert!(h3_hot > 5.0 * h3, "12 dB hotter: {h3_hot} against {h3}");
    let low = render(&DESCRIPTOR, 2, &[], Signal::nominal(50.0), 96_000);
    let (_, h3_low) = harmonics(&low[0], 50.0, 48_000);
    assert!(h3_low > 5.0 * h3, "50 Hz: {h3_low} against {h3}");
}

/// The gain cell: with no reduction it adds nothing, and the more it takes away at a given output level the more
/// second harmonic it makes (a FET's resistance moves with the signal across it)
#[test]
fn the_cell_bends_more_the_more_it_reduces() {
    let h2 = |level: f32| {
        let out = render(&DESCRIPTOR, 2, &LIMIT, Signal::at(1000.0, level), 96_000);
        let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
        (h2, h3)
    };
    let (none, _) = h2(0.0);
    let ((three, _), (six, h3_six), (twelve, _), (eighteen, _)) = (h2(3.0), h2(6.0), h2(12.0), h2(18.0));
    assert!(none < 1e-4, "no reduction: {none}");
    assert!(three > 1e-3 && six > 1.5 * three && twelve > 1.4 * six && eighteen > twelve, "{three} {six} {twelve} {eighteen}");
    assert!(six > 10.0 * h3_six, "the second harmonic leads: {six} against {h3_six}");
    assert!(eighteen < 0.02, "and stays in a few tenths of a percent: {eighteen}");
}

/// The box's own floor: some 90 dB under full scale, there with no signal, and the make-up amplifies the part of it
/// that comes before the output
#[test]
fn it_has_a_solid_state_floor() {
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-92.0..-86.0).contains(&floor), "{floor} dBFS");
    let made_up = noise_dbfs(&DESCRIPTOR, &[("outputGain", 12.0)]);
    assert!(made_up > floor + 3.0, "{made_up} dBFS against {floor}");
    let silent = render(&DESCRIPTOR, 2, &[], Signal::SILENCE, 96_000);
    assert!(silent[0] != silent[1], "each side its own hiss");
}

/// The detector hears what the cell gave in feedback, and not the output knob: the output knob moves the output by
/// what it says. (The old algorithm's detector heard the output after the knob, so 12 dB made less than 12 dB.)
#[test]
fn feedback_does_not_hear_the_output_knob() {
    let level = |og: f64| {
        let p = [("threshold", -30.0), ("ratio", 4.0), ("feedback", 1.0), ("attack", 1.0), ("outputGain", og)];
        let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 96_000);
        db(tone(&out[0], 1000.0, 48_000) / NOMINAL)
    };
    let step = level(12.0) - level(0.0);
    assert!((step - 12.0).abs() < 0.3, "{step}");
}

/// The tilt of the detector works in feedback too (the old algorithm's feedback took the detector's input from the
/// output, past the tilt filter)
#[test]
fn feedback_hears_the_tilt() {
    let level = |tilt: f64| {
        let p = [("threshold", -40.0), ("ratio", 8.0), ("feedback", 1.0), ("tilt", tilt), ("tiltFrequency", 1000.0)];
        let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(100.0), 96_000);
        db(tone(&out[0], 100.0, 48_000) / NOMINAL)
    };
    // a positive tilt makes the detector deaf to the lows: less reduction at 100 Hz
    assert!(level(6.0) > level(0.0) + 4.0, "{} {}", level(6.0), level(0.0));
}

/// The tilt's corner is where its knob says. With a limiter (the output is the threshold over the filter's gain),
/// the output's level against the frequency draws the filter: 6 dB of tilt around 1 kHz is -13.9, -4.8 and +3.0 dB
/// at 100, 300 and 1000 Hz and +5.9 at 8 kHz, so against 8 kHz the output is 19.9, 10.8 and 2.9 dB higher. (The
/// old filter's corner was at two thirds of the knob: 7.7 dB at 300 Hz.)
#[test]
fn the_tilts_corner_is_the_knobs() {
    let p = [
        ("limiter", 1.0),
        ("threshold", -50.0),
        ("knee", 0.0),
        ("rmsSize", 30.0),
        ("attack", 5.0),
        ("tilt", 6.0),
        ("tiltFrequency", 1000.0),
    ];
    let at = |hz: f32| {
        let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(hz), 96_000);
        db(tone(&out[0], hz, 48_000) / NOMINAL)
    };
    let top = at(8000.0);
    for (hz, expected) in [(100.0, 19.9), (300.0, 10.8), (1000.0, 2.9)] {
        let got = at(hz) - top;
        assert!((got - expected).abs() < 1.0, "{hz} Hz: {got} against {expected}");
    }
}

/// The lookahead sees the whole stretch it looks over, not two points of it: a burst shorter than the lookahead,
/// with a slow attack, is limited from its first cycle. (The old algorithm compared the detector's level now with
/// its level one lookahead later, which for a short burst was after it had gone.)
#[test]
fn the_lookahead_sees_a_short_burst_coming() {
    let burst: Script = |f, _| if (14_400..14_496).contains(&f) { sine(f, 2000.0, NOMINAL) } else { 0.0 };
    let p = |look: f64| {
        [
            ("limiter", 1.0),
            ("threshold", -50.0),
            ("knee", 0.0),
            ("peakMode", 1.0),
            ("attack", 2.0),
            ("release", 1.0),
            ("lookahead", look),
            ("lookaheadLength", 10.0),
        ]
    };
    let first_cycles = |look: f64| {
        let delay = if look > 0.5 { LATENCY } else { 0 };
        let out = run_with(2, &p(look), burst, 30_000, &[]);
        db(peak(&out[0][14_400 + delay..14_400 + delay + 48]))
    };
    let with = first_cycles(1.0);
    assert!(with < -44.0, "with lookahead the first cycle is held: {with} dBFS");
    assert!(first_cycles(0.0) > -30.0, "without it the first cycle goes through");
}

/// The lookahead's delay is the latency the plugin reports, and the signal comes out that late
#[test]
fn the_lookahead_delays_by_its_latency() {
    let click: Script = |f, _| if f == 1000 { 0.1 } else { 0.0 };
    let mut b = bench(2, &[("lookahead", 1.0)], click);
    let latency = b.processor_mut().latency() as usize;
    assert_eq!(latency, LATENCY);
    let out = b.render(4000, 256, &[], false);
    let first = out[0].iter().position(|v| v.abs() > 0.02).unwrap();
    assert!((first as i64 - (1000 + latency) as i64).abs() <= 12, "the click comes out at {first}");
    let off = bench(2, &[], click);
    assert_eq!(off.frame(), 0);
    let mut off = off;
    // (without the lookahead, the stages around the cell still delay the sound a little: that is reported too)
    assert_eq!(off.processor_mut().latency(), 8);
}

/// Switching the lookahead on does not play what the ring held the last time it was on (the old algorithm only
/// wrote the ring while the switch was on)
#[test]
fn the_lookahead_plays_no_stale_sound() {
    // a loud sine while the lookahead is on, then off, with the sine going on; silence, then on again
    let stale: Script = |f, _| if f < 9600 { sine(f, 1000.0, 0.5) } else { 0.0 };
    let events = [
        Timed::new(9600, EventKind::Param { index: LOOKAHEAD, value: 0.0 }),
        Timed::new(19_200, EventKind::Param { index: LOOKAHEAD, value: 1.0 }),
    ];
    let out = run_with(2, &[("lookahead", 1.0)], stale, 24_000, &events);
    let after = db(peak(&out[0][19_200..21_000]));
    assert!(after < -70.0, "{after} dBFS");
}

/// A knob that sets a gain glides to it (the old algorithm's output knob stepped, which clicks)
#[test]
fn the_output_knob_does_not_click() {
    // (a quiet sine, 12 dB under 0 VU, so that the iron stays linear and the 12 dB more arrive whole)
    let hum: Script = |f, _| sine(f, 100.0, NOMINAL * 0.25);
    // 12 dB more, at a crest of the sine
    let events = [Timed::new(24_120, EventKind::Param { index: OUTPUT_GAIN, value: 12.0 })];
    let out = run_with(2, &[], hum, 48_000, &events);
    let step = out[0][24_000..25_000].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    let natural = 2.0 * std::f32::consts::PI * 100.0 * NOMINAL * 0.25 / RATE as f32;
    assert!(step < 6.0 * natural, "the largest step {step}, a sine's own {natural}");
    // and it gets there
    let end = tone(&out[0], 100.0, 40_000) / (NOMINAL * 0.25);
    assert!((db(end) - 12.0).abs() < 0.3, "{}", db(end));
}

/// A reset forgets the detector too: after it the same loud signal is not compressed from its first sample
/// (the old algorithm kept the RMS window, the crest and the tilt's memory, and the reduction went on)
#[test]
fn a_reset_forgets_the_detector() {
    let loud: Script = |f, _| sine(f, 1000.0, NOMINAL * 4.0);
    let events = [Timed::new(48_000, EventKind::AllSoundOff)];
    let p = [("threshold", -40.0), ("ratio", 8.0), ("rmsSize", 250.0), ("attack", 1.0)];
    let out = run_with(2, &p, loud, 56_000, &events);
    let before = db(peak(&out[0][47_000..48_000]) / NOMINAL);
    let after = db(peak(&out[0][48_000..48_100]) / NOMINAL);
    assert!(before < 0.0 && after > 10.0, "before {before} dB, after {after} dB re 0 VU (the input is +12)");
}

/// The sides: linked (the default, the lower gain of the two) they are reduced together; mid/side on a mono signal
/// reduces as the plain one does
#[test]
fn the_sides_link() {
    let lr: Script = |f, ch| sine(f, 1000.0, if ch == 0 { NOMINAL * 4.0 } else { NOMINAL * 0.4 });
    let levels = |extra: &[(&str, f64)]| {
        let mut p = vec![("threshold", -30.0), ("ratio", 4.0)];
        p.extend_from_slice(extra);
        let out = run_with(2, &p, lr, 96_000, &[]);
        (db(tone(&out[0], 1000.0, 48_000) / (4.0 * NOMINAL)), db(tone(&out[1], 1000.0, 48_000) / (0.4 * NOMINAL)))
    };
    let (left, right) = levels(&[]);
    assert!(left < -10.0 && (left - right).abs() < 0.3, "linked: {left} {right}");
    let both: Script = |f, _| sine(f, 1000.0, NOMINAL * 4.0);
    let plain = run_with(2, &[("threshold", -30.0), ("ratio", 4.0)], both, 96_000, &[]);
    let matrix = run_with(2, &[("threshold", -30.0), ("ratio", 4.0), ("midSide", 1.0)], both, 96_000, &[]);
    let gain = |o: &[Vec<f32>]| db(tone(&o[0], 1000.0, 48_000) / (4.0 * NOMINAL));
    assert!((gain(&plain) - gain(&matrix)).abs() < 0.3, "{} {}", gain(&plain), gain(&matrix));
}

/// The audition gives what the compression takes away: nothing when there is none
#[test]
fn the_audition_is_what_is_taken() {
    let quiet = render(&DESCRIPTOR, 2, &[("audition", 1.0)], Signal::nominal(1000.0), 96_000);
    let floor = db(measure::rms(&quiet[0], 48_000));
    assert!(floor < -80.0, "nothing taken: {floor} dBFS");
    let p = [("audition", 1.0), ("threshold", -30.0), ("ratio", 4.0)];
    let taken = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 96_000);
    // the signal 6.75 dB down at 0 VU is 0.46 of it: the rest is 0.54
    let level = tone(&taken[0], 1000.0, 48_000) / NOMINAL;
    assert!((0.45..0.62).contains(&level), "{level}");
}

/// The residue of a nearly clean passage (no reduction, 0 VU) is the box's floor and the iron's trace: some 85 dB
/// under the signal, so a clean compressor stays clean
#[test]
fn its_residue_at_rest_is_small() {
    let out = render(&DESCRIPTOR, 2, &[], Signal::nominal(1000.0), 96_000);
    let residue = residue_dbfs(&out[0], 1000.0, 48_000);
    assert!(residue < -80.0, "{residue} dBFS");
}

/// Every control at its top or its bottom, with a signal 20 dB over 0 VU or none, on one channel and on two: nothing
/// breaks, and the iron keeps the output from running away
#[test]
fn it_holds_at_the_extremes() {
    let top: [(&str, f64); 27] = [
        ("threshold", 0.0),
        ("ratio", 20.0),
        ("attack", 250.0),
        ("release", 2500.0),
        ("knee", 96.0),
        ("hold", 500.0),
        ("range", 0.0),
        ("rmsSize", 250.0),
        ("midSide", 1.0),
        ("peakMode", 1.0),
        ("lookaheadLength", 20.0),
        ("inputBalance", 1.0),
        ("outputBalance", -1.0),
        ("limiter", 1.0),
        ("outputGain", 30.0),
        ("inputGain", 30.0),
        ("blend", 3.0),
        ("stereoBalance", 1.0),
        ("autoMakeupGain", 1.0),
        ("audition", 0.0),
        ("feedback", 1.0),
        ("autoAttack", 100.0),
        ("autoRelease", 100.0),
        ("lookahead", 1.0),
        ("tilt", 6.0),
        ("tiltFrequency", 20_000.0),
        ("mix", 100.0),
    ];
    let bottom: [(&str, f64); 27] = [
        ("threshold", -60.0),
        ("ratio", 20.0),
        ("attack", 0.005),
        ("release", 1.0),
        ("knee", 0.0),
        ("hold", 0.0),
        ("range", -240.0),
        ("rmsSize", 0.0),
        ("midSide", 0.0),
        ("peakMode", 0.0),
        ("lookaheadLength", 0.0),
        ("inputBalance", -1.0),
        ("outputBalance", 1.0),
        ("limiter", 1.0),
        ("outputGain", -60.0),
        ("inputGain", -60.0),
        ("blend", 0.0),
        ("stereoBalance", -1.0),
        ("autoMakeupGain", 1.0),
        ("audition", 1.0),
        ("feedback", 1.0),
        ("autoAttack", 100.0),
        ("autoRelease", 100.0),
        ("lookahead", 0.0),
        ("tilt", -6.0),
        ("tiltFrequency", 20.0),
        ("mix", 0.0),
    ];
    let hardest: [(&str, f64); 5] =
        [("threshold", -60.0), ("ratio", 20.0), ("limiter", 1.0), ("autoMakeupGain", 1.0), ("outputGain", 30.0)];
    for channels in [1, 2] {
        for params in [&top[..], &bottom[..], &hardest[..]] {
            for signal in [Signal::at(60.0, 20.0), Signal::at(8000.0, 20.0), Signal::SILENCE] {
                let out = render(&DESCRIPTOR, channels, params, signal, 48_000);
                assert!(sane(&out), "{channels} channels");
                assert!(out[0].iter().all(|v| v.abs() < 4.0), "{channels} channels: the output runs away");
            }
        }
    }
}
