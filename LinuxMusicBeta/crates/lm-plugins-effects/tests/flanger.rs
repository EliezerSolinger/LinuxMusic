//! Flanger: the contract, and the sound of its unit (a bucket-brigade studio flanger: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::flanger::DESCRIPTOR, "flanger");

use lm_plugins_effects::flanger::DESCRIPTOR;
use lm_plugin::testing::{Bench, Timed, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_render::{EventKind, ProcessSpec};
use lm_state::{PARAMS_KEY, Value};
use measure::{NOMINAL, RATE, Signal, db, harmonics, noise_dbfs, render, residue_dbfs, rms, sane, tone};

/// The delay of a steady tone, in ms, from its phase
fn delay_ms(out: &[f32], hz: f32, from: usize) -> f32 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in out[from..].iter().enumerate() {
        let p = f64::from(hz) * std::f64::consts::TAU * (i + from) as f64 / f64::from(RATE);
        s += f64::from(*v) * p.sin();
        c += f64::from(*v) * p.cos();
    }
    // x = sin(p - lag) = sin p cos lag - cos p sin lag
    let lag = (-c).atan2(s);
    (lag.rem_euclid(std::f64::consts::TAU) / (std::f64::consts::TAU * f64::from(hz)) * 1000.0) as f32
}

/// A tone at `hz` and 0 VU, the same on both sides, for `render_events`
fn tone_input(frame: u64, _ch: usize, rate: u32) -> f32 {
    NOMINAL * (frame as f64 * 1000.0 * std::f64::consts::TAU / f64::from(rate)).sin() as f32
}

/// The output of a stereo flanger on a 1 kHz tone at 0 VU, with parameter events
fn render_events(params: &[(&str, f64)], events: &[Timed], frames: usize) -> Vec<Vec<f32>> {
    let d: &'static Descriptor = &DESCRIPTOR;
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
    let mut bench = Bench::effect(processor, spec, 2, 0, tone_input);
    bench.render(frames, 256, events, false)
}

fn worst_jump(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max)
}

/// What it is for: the wet signal is the dry one delayed by the knob's time (the filters' and the stage's own
/// delay are taken off the line), at its level; the sweep adds its width on top
#[test]
fn it_delays_by_its_time() {
    // 1 kHz is a period of 1 ms: the delay is read modulo that
    for (time, ms) in [(0.0002, 0.2), (0.0006, 0.6), (0.0013, 0.3), (0.0042, 0.2)] {
        let out = render(&DESCRIPTOR, 2, &[("delayTime", time)], Signal::nominal(1000.0), 96_000);
        let lag = delay_ms(&out[0], 1000.0, 48_000);
        assert!((lag - ms).abs() < 0.01, "{time} s: {lag} ms against {ms}");
        let gain = db(tone(&out[0], 1000.0, 48_000) / NOMINAL);
        assert!(gain.abs() < 1.0, "{time} s: {gain} dB");
    }
    // the shortest time of the knob (0.1 ms) is 4.8 samples: the line, the filters and the clipping stage leave about
    // 0.13 ms of it
    let out = render(&DESCRIPTOR, 2, &[("delayTime", 0.0001)], Signal::nominal(1000.0), 96_000);
    assert!(delay_ms(&out[0], 1000.0, 48_000) < 0.15, "{}", delay_ms(&out[0], 1000.0, 48_000));
    // the sweep: a very slow one starts at its widest (the legacy form: time + width * (1 + sine))
    let still = [("delayTime", 0.001), ("lfoPeriod", 60.0)];
    let wide = [("delayTime", 0.001), ("lfoPeriod", 60.0), ("lfoAmount", 0.0025)];
    let a = delay_ms(&render(&DESCRIPTOR, 2, &still, Signal::nominal(300.0), 48_000)[0], 300.0, 40_000);
    let b = delay_ms(&render(&DESCRIPTOR, 2, &wide, Signal::nominal(300.0), 48_000)[0], 300.0, 40_000);
    // (300 Hz is a period of 3.33 ms; the sine is at 5 degrees by then: 2.5 ms * 1.09)
    let added = (b - a).rem_euclid(1000.0 / 300.0);
    assert!((added - 2.72).abs() < 0.1, "the sweep adds {added} ms");
}

/// Its band is a bucket brigade's: the clock that sets the delay sets the top of the band, so a long delay is dark.
/// The expander doubles the filters' loss in decibels (the same 2:1 that hides the noise)
#[test]
fn its_band_follows_the_delay() {
    let through = |time: f64, hz: f32| {
        let out = render(&DESCRIPTOR, 2, &[("delayTime", time)], Signal::nominal(hz), 96_000);
        db(tone(&out[0], hz, 48_000) / NOMINAL)
    };
    assert!(through(0.001, 8000.0) > -2.5 && through(0.001, 12_000.0) < -8.0, "short: {} {}", through(0.001, 8000.0), through(0.001, 12_000.0));
    assert!(through(0.05, 4000.0) < through(0.001, 4000.0) - 2.0, "long: {} short: {}", through(0.05, 4000.0), through(0.001, 4000.0));
    assert!(through(0.05, 8000.0) < -20.0, "{}", through(0.05, 8000.0));
    // the lows: the coupling's 20 Hz does not touch the middle
    assert!(through(0.001, 100.0) > -1.0);
}

/// The line clips softly (a third harmonic, some 0.7 % at 0 VU, and much more when pushed), and the stage that
/// clips is the oversampled one: the harmonic is clean of folded tones
#[test]
fn its_color_is_the_lines() {
    let at = |db_in: f32| {
        let out = render(&DESCRIPTOR, 2, &[], Signal::at(1000.0, db_in), 96_000);
        harmonics(&out[0], 1000.0, 48_000)
    };
    let (h2, h3) = at(0.0);
    assert!((0.004..0.012).contains(&h3) && h3 > 10.0 * h2, "at 0 VU: {h2} {h3}");
    let (_, h3_hot) = at(12.0);
    assert!(h3_hot > 2.5 * h3, "12 dB hotter: {h3_hot} against {h3}");
    // the shoulder gives way: at +12 dB in the output is about 1.6 dB under the linear one
    let hot = render(&DESCRIPTOR, 2, &[], Signal::at(1000.0, 12.0), 96_000);
    let gain = db(tone(&hot[0], 1000.0, 48_000) / (NOMINAL * 4.0));
    assert!((-2.5..-0.8).contains(&gain), "the line gives way: {gain} dB");
}

/// The line's noise breathes with the compander: 5 dB more for each 10 dB of signal, and the floor with nothing
/// at the input is the buffer's hiss alone
#[test]
fn its_noise_breathes() {
    let residue = |db_in: f32| {
        let out = render(&DESCRIPTOR, 2, &[], Signal::at(1000.0, db_in), 96_000);
        residue_dbfs(&out[0], 1000.0, 48_000)
    };
    let (quiet, loud) = (residue(-40.0), residue(-20.0));
    assert!((loud - quiet - 9.0).abs() < 3.0, "{quiet} {loud}");
    assert!((-86.0..-80.0).contains(&quiet) && (-78.0..-70.0).contains(&loud), "{quiet} {loud}");
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-92.0..-88.0).contains(&floor), "{floor} dBFS");
    let silent = render(&DESCRIPTOR, 2, &[], Signal::SILENCE, 96_000);
    assert!(silent[0] != silent[1], "each side its own");
}

/// The defect of the legacy line: it read whole samples, so the sweep stepped. A line that truncated the delay of
/// this sweep would jump by 1.97 times the tone's own slope (measured on the formula); this one stays within the
/// 1.31 the sweep's own pitch change allows
#[test]
fn a_swept_line_does_not_step() {
    let slope = NOMINAL * std::f32::consts::TAU * 3000.0 / RATE as f32;
    let p = [("delayTime", 0.002), ("lfoAmount", 0.0025), ("lfoPeriod", 0.05)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(3000.0), 96_000);
    let worst = worst_jump(&out[0][9600..]);
    assert!(worst < 1.5 * slope, "the largest jump is {worst}, the tone's own slope {slope}");
    // what the legacy form gives on the same sweep
    let mut truncated = 0.0f32;
    let mut previous = 0.0f32;
    for n in 9600..96_000usize {
        let sweep = (n as f32 * std::f32::consts::TAU / (0.05 * RATE as f32)).sin();
        let d = 0.002 * RATE as f32 + 0.0025 * RATE as f32 * (1.0 + sweep);
        let v = NOMINAL * ((n as f32 - d.floor()) * 3000.0 * std::f32::consts::TAU / RATE as f32).sin();
        if n > 9600 {
            truncated = truncated.max((v - previous).abs());
        }
        previous = v;
    }
    assert!(truncated > 1.8 * slope, "the whole-sample line: {truncated}");
}

/// A turn of the delay knob glides instead of jumping: half a period of 1 kHz in one step would jump by up to twice
/// the tone's peak
#[test]
fn a_turned_knob_glides() {
    let events = [Timed::new(48_000, EventKind::Param { index: 0, value: 0.0015 })];
    let out = render_events(&[("delayTime", 0.001)], &events, 96_000);
    let slope = NOMINAL * std::f32::consts::TAU * 1000.0 / RATE as f32;
    let worst = worst_jump(&out[0][9600..]);
    assert!(worst < 1.3 * slope, "the largest jump is {worst}, the tone's own slope {slope}");
    // and the width and the stereo phase likewise
    let events = [
        Timed::new(48_000, EventKind::Param { index: 2, value: 0.0025 }),
        Timed::new(60_000, EventKind::Param { index: 3, value: 270.0 }),
    ];
    let out = render_events(&[("delayTime", 0.001), ("lfoPeriod", 4.0)], &events, 96_000);
    let worst = worst_jump(&out[0][9600..]);
    assert!(worst < 1.3 * slope, "width and phase: {worst}, slope {slope}");
}

/// The invert switch crosses the regeneration and nothing else: with no feedback it changes nothing (the legacy one
/// swapped the sides' inputs, so it moved the sweeps even then), with feedback the two sides are not the same
#[test]
fn invert_crosses_the_feedback() {
    let base = [("delayTime", 0.002), ("lfoAmount", 0.002), ("stereoPhase", 90.0), ("lfoPeriod", 0.3)];
    let run = |feedback: f64, invert: f64| {
        let mut p = base.to_vec();
        p.push(("feedback", feedback));
        p.push(("invert", invert));
        render(&DESCRIPTOR, 2, &p, Signal::nominal(700.0), 48_000)
    };
    let (a, b) = (run(0.0, 0.0), run(0.0, 1.0));
    assert!(a[0] == b[0] && a[1] == b[1], "no feedback, no difference");
    let (a, b) = (run(0.8, 0.0), run(0.8, 1.0));
    let diff = a[0].iter().zip(&b[0]).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    assert!(diff > 0.01, "the crossed feedback sounds different: {diff}");
}

/// Full feedback, either way, rings but never grows: the loop's clipping and its coupling hold it, and a silent
/// input stays at the floor with no DC
#[test]
fn the_feedback_holds() {
    for feedback in [1.0, -1.0] {
        for invert in [0.0, 1.0] {
            let p = [("delayTime", 0.001), ("feedback", feedback), ("invert", invert)];
            let out = render(&DESCRIPTOR, 2, &p, Signal::at(1000.0, 20.0), 96_000);
            assert!(sane(&out) && out[0].iter().all(|v| v.abs() < 1.05), "{feedback} {invert}");
            let silent = render(&DESCRIPTOR, 2, &p, Signal::SILENCE, 96_000);
            assert!(db(rms(&silent[0], 48_000)) < -85.0, "{feedback} {invert}: {}", db(rms(&silent[0], 48_000)));
            let mean = silent[0][48_000..].iter().sum::<f32>() / 48_000.0;
            assert!(mean.abs() < 1e-6, "DC {mean}");
        }
    }
}

/// Every control at its extreme and a signal 20 dB over 0 VU, on one channel and on two
#[test]
fn it_holds_at_the_extremes() {
    let all = [
        ("delayTime", 0.05),
        ("lfoPeriod", 0.01),
        ("lfoAmount", 0.0025),
        ("stereoPhase", 360.0),
        ("feedback", 1.0),
        ("noise", 0.05),
        ("invert", 1.0),
    ];
    for channels in [1, 2] {
        let out = render(&DESCRIPTOR, channels, &all, Signal::at(150.0, 20.0), 96_000);
        assert!(sane(&out), "{channels} channels");
        assert!(out[0].iter().all(|v| v.abs() < 1.1), "{channels} channels: the output stage holds");
        let shortest = [("delayTime", 0.0001), ("lfoPeriod", 0.01), ("lfoAmount", 0.0025), ("feedback", -1.0)];
        let out = render(&DESCRIPTOR, channels, &shortest, Signal::at(5000.0, 20.0), 96_000);
        assert!(sane(&out), "{channels} channels, shortest");
    }
}
