//! Multitap Echo: the contract, and the sound of its unit (a 16-bit multitap of the late eighties: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::multitap_echo::DESCRIPTOR, "multitapecho");

use lm_plugins_effects::multitap_echo::DESCRIPTOR;
use measure::{NOMINAL, RATE, Signal, change, db, harmonics, noise_dbfs, render, render_with, residue_dbfs, rms, sane, tone};

/// Four taps 100 ms apart, the dry sound off
const FOUR: [(&str, f64); 3] = [("steps", 4.0), ("stepLength", 100.0), ("dryGain", -80.0)];

/// The level in dB against 0 VU of a 1 kHz tone between two times (in seconds; a whole number of cycles)
fn level(out: &[f32], from: f32, to: f32) -> f32 {
    let (a, b) = ((from * RATE as f32).round() as usize, (to * RATE as f32).round() as usize);
    db(tone(&out[..b], 1000.0, a) / NOMINAL)
}

/// It echoes: nothing before the first step, then one echo at the level of the input, and each following step
/// brings one more, in phase (a tone of whole cycles per step): 0, 6, 9.5 and 12 dB for one to four echoes
#[test]
fn each_step_brings_one_more_echo() {
    let out = render(&DESCRIPTOR, 2, &FOUR, Signal::nominal(1000.0), RATE as usize);
    let before = &out[0][..(0.09 * RATE as f32) as usize];
    assert!(db(rms(before, 0)) < -85.0, "silent before the first step: {}", db(rms(before, 0)));
    for (n, (from, to)) in [(0.1, 0.2), (0.2, 0.3), (0.3, 0.4), (0.4, 0.5), (0.6, 0.9)].into_iter().enumerate() {
        let want = db((n.min(3) + 1) as f32);
        let got = level(&out[0], from, to);
        assert!((got - want).abs() < 0.3, "{} echoes: {got} dB, wanted {want}", n.min(3) + 1);
    }
    // the steps knob counts the taps: seven in phase
    let p = [("steps", 7.0), ("stepLength", 50.0), ("dryGain", -80.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), RATE as usize);
    let got = level(&out[0], 0.5, 0.9);
    assert!((got - db(7.0)).abs() < 0.3, "seven taps: {got} dB");
}

/// The dry sound has its own level (0 dB: unity, the box's input and output at their calibration)
#[test]
fn the_dry_sound_is_at_its_gain() {
    let p = [("steps", 4.0), ("stepLength", 500.0)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), RATE as usize / 2);
    let got = level(&out[0], 0.1, 0.45);
    assert!(got.abs() < 0.3, "dry at 0 dB: {got} dB");
    let out = render(&DESCRIPTOR, 2, &[("steps", 4.0), ("stepLength", 500.0), ("dryGain", -12.0)], Signal::nominal(1000.0), RATE as usize / 2);
    let got = level(&out[0], 0.1, 0.45);
    assert!((got + 12.0).abs() < 0.3, "dry at -12 dB: {got} dB");
}

/// Sixteen bits at a 44.1 kHz clock: clean at 0 VU and 17 dB over it (a harmonic under 0.005 %, the residue the
/// word's noise and the box's hiss, near -91 dBFS), and past full scale the adder clips hard (third harmonic)
#[test]
fn it_is_clean_until_full_scale() {
    for push in [0.0, 17.0] {
        let out = render(&DESCRIPTOR, 2, &FOUR, Signal::at(1000.0, push), 48_000);
        let x = &out[0][..9600];
        let (h2, h3) = harmonics(x, 1000.0, 6000);
        assert!(h2 < 5e-5 && h3 < 5e-5, "{push} dB: {h2} {h3}");
        let residue = residue_dbfs(x, 1000.0, 6000);
        assert!((-95.0..-85.0).contains(&residue), "{push} dB: residue {residue} dBFS");
    }
    let out = render(&DESCRIPTOR, 2, &FOUR, Signal::at(1000.0, 20.0), 48_000);
    let (h2, h3) = harmonics(&out[0][..9600], 1000.0, 6000);
    assert!(h3 > 0.03 && h3 > 10.0 * h2, "clipped at full scale: {h2} {h3}");
    assert!(out[0].iter().all(|v| v.abs() <= 1.01), "no louder than full scale");
}

/// The box's own floor: its hiss under the quantization noise of sixteen taps (each carries the word's noise, and
/// they add), near -86 dBFS
#[test]
fn its_floor() {
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-90.0..-82.0).contains(&floor), "{floor} dBFS");
    let few = noise_dbfs(&DESCRIPTOR, &[("steps", 4.0)]);
    assert!((-96.0..-88.0).contains(&few), "four taps: {few} dBFS");
}

/// The band of a short train: the clock's (44.1 kHz) filters leave 10 kHz, 15 kHz and the corner near 19 kHz, and
/// the top is gone
#[test]
fn its_band_is_the_clocks() {
    let through = |hz: f32, extra: &[(&str, f64)]| {
        let mut p = FOUR.to_vec();
        p.extend_from_slice(extra);
        let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(hz), 48_000);
        db(tone(&out[0][..43_200], hz, 24_000) / NOMINAL) - db(4.0)
    };
    assert!(through(1000.0, &[]).abs() < 0.2 && through(10_000.0, &[]) > -0.5, "{} {}", through(1000.0, &[]), through(10_000.0, &[]));
    assert!((-5.0..-2.0).contains(&through(19_000.0, &[])), "{}", through(19_000.0, &[]));
    assert!(through(22_000.0, &[]) < -25.0, "{}", through(22_000.0, &[]));
}

/// The memory has so many words: a long train runs at a slower clock and loses its top (a train of 32 steps of
/// 500 ms, 16 s, ends near 7 kHz), while the same step with 4 taps keeps the band
#[test]
fn a_long_train_runs_at_a_slower_clock() {
    let first_echo = |steps: f64, hz: f32| {
        let p = [("steps", steps), ("stepLength", 500.0), ("dryGain", -80.0)];
        let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(hz), 96_000);
        db(tone(&out[0][..45_600], hz, 28_800) / NOMINAL)
    };
    assert!(first_echo(4.0, 10_000.0) > -0.5 && first_echo(32.0, 1000.0).abs() < 0.3);
    let (a, b) = (first_echo(32.0, 10_000.0), first_echo(32.0, 15_000.0));
    assert!((-9.0..-6.0).contains(&a) && b < -15.0, "{a} {b}");
}

/// The poles of a tap's low-pass cascade: four poles take more off the top than one (the legacy filtered the input
/// in each stage and played only the last, so one to four were the same: 7.3766 dB at 8 kHz for both)
#[test]
fn the_low_pass_stages_cascade() {
    let at = |stages: f64, hz: f32| {
        let mut p = FOUR.to_vec();
        p.push(("lowpassStages", stages));
        let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(hz), 48_000);
        db(tone(&out[0][..43_200], hz, 24_000) / NOMINAL)
    };
    assert!((at(4.0, 1000.0) - at(1.0, 1000.0)).abs() < 0.1, "the middle is not touched");
    let (one, four) = (at(1.0, 15_000.0), at(4.0, 15_000.0));
    assert!(one > -0.5 && four < one - 1.5 && four > -3.5, "one pole {one} dB, four poles {four} dB at 15 kHz");
}

/// A step that changes while the sound plays glides every echo to its new time: no click (the legacy wrote the new
/// echoes at the new offset beside the old: a jump of 0.137, over eight times the tone's slope; here the largest
/// jump is the slope of the sum of four tones, 0.062)
#[test]
fn a_turn_of_the_step_does_not_click() {
    let events = [change(&DESCRIPTOR, "stepLength", 100.25, 24_000)];
    let out = render_with(&DESCRIPTOR, 2, &FOUR, Signal::nominal(1000.5), 96_000, &events);
    let slope = NOMINAL * std::f32::consts::TAU * 1000.5 / RATE as f32;
    let worst = out[0][20_000..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(worst < 4.3 * slope, "the largest jump is {worst}, four tones' slope {}", 4.0 * slope);
}

/// The extremes (every control at its end, a tone 20 dB over 0 VU), on one and two channels: finite, and held at
/// full scale by the adder
#[test]
fn the_extremes_hold() {
    let loud = Signal::at(220.0, 20.0);
    let cases: [&[(&str, f64)]; 3] = [
        &[("steps", 32.0), ("stepLength", 500.0), ("dryGain", 20.0), ("swapInputs", 1.0), ("lowpassStages", 4.0)],
        &[("steps", 32.0), ("stepLength", 1.0), ("dryGain", 20.0), ("lowpassStages", 4.0)],
        &[("steps", 4.0), ("stepLength", 1.0), ("dryGain", -80.0), ("swapInputs", 1.0)],
    ];
    for channels in [1, 2] {
        for p in cases {
            let out = render(&DESCRIPTOR, channels, p, loud, 3 * RATE as usize);
            assert!(sane(&out), "{channels} channels, {p:?}");
            assert!(out.iter().all(|ch| ch.iter().all(|v| v.abs() <= 1.01)), "{channels} channels, {p:?}: past full scale");
        }
    }
}
