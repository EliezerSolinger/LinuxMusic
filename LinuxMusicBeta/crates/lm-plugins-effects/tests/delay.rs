//! Delay: the contract, and the sound of its unit (a digital delay of the eighties: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::delay::DESCRIPTOR, "delay");

use lm_plugins_effects::delay::DESCRIPTOR;
use measure::{NOMINAL, RATE, Signal, db, noise_dbfs, render, residue_dbfs, rms, sane, tone};

/// It delays: nothing but its floor comes out before the delay time, the signal after it at its level
#[test]
fn it_delays_by_its_time() {
    let out = render(&DESCRIPTOR, 2, &[("delayTime", 0.25)], Signal::nominal(440.0), RATE as usize);
    let before = &out[0][..(0.24 * RATE as f32) as usize];
    assert!(db(rms(before, 0)) < -80.0, "silent before the delay: {}", db(rms(before, 0)));
    let after = tone(&out[0], 440.0, (0.6 * RATE as f32) as usize);
    assert!((db(after / NOMINAL)).abs() < 0.5, "the delayed level: {}", db(after / NOMINAL));
}

/// Sixteen bits at a 40 kHz clock: the top of the band is gone from the delayed sound, and what is left besides
/// the tone is the word's noise and the box's hiss, some 70 dB under 0 VU
#[test]
fn its_converters_are_heard() {
    let through = |hz: f32| {
        let out = render(&DESCRIPTOR, 2, &[("delayTime", 0.05)], Signal::nominal(hz), 96_000);
        db(tone(&out[0], hz, 48_000) / NOMINAL)
    };
    assert!(through(1000.0).abs() < 0.5 && through(10_000.0) > -3.0, "{} {}", through(1000.0), through(10_000.0));
    assert!(through(21_000.0) < -12.0, "the band ends under the clock's half: {}", through(21_000.0));
    let out = render(&DESCRIPTOR, 2, &[("delayTime", 0.05)], Signal::nominal(997.0), 96_000);
    let residue = residue_dbfs(&out[0], 997.0, 48_000);
    assert!((-100.0..-80.0).contains(&residue), "noise and distortion at 0 VU: {residue} dBFS");
    let floor = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-96.0..-88.0).contains(&floor), "{floor} dBFS");
}

/// The time glides (no step is heard when the LFO sweeps it): a swept tone has no clicks, only its vibrato
#[test]
fn a_swept_delay_does_not_step() {
    let p = [("delayTime", 0.05), ("lfoAmount", 0.004), ("lfoTime", 0.5)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 96_000);
    // a step in the delay is a jump between two samples far larger than the tone's own slope
    let slope = NOMINAL * std::f32::consts::TAU * 1000.0 / RATE as f32;
    let worst = out[0][9600..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(worst < 1.6 * slope, "the largest jump is {worst}, the tone's own slope {slope}");
}

/// Each repeat goes through the converters again, and a feedback of 1 holds at the converters' ceiling instead of
/// growing without end
#[test]
fn the_feedback_holds() {
    let p = [("delayTime", 0.02), ("feedback", 1.0)];
    for channels in [1, 2] {
        let out = render(&DESCRIPTOR, channels, &p, Signal::at(220.0, 12.0), 3 * RATE as usize);
        assert!(sane(&out), "{channels} channels");
        assert!(out[0].iter().all(|v| v.abs() <= 1.05), "no louder than full scale");
    }
}
