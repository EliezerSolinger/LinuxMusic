//! Stereo Matrix: the contract, and the sound of its unit (a broadcast matrix in iron: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::stereo_matrix::DESCRIPTOR, "stereomatrix");

use lm_plugins_effects::stereo_matrix::DESCRIPTOR;
use measure::{NOMINAL, Signal, change, db, gain_db, harmonics, noise_dbfs, render, render_with, rms, sane, tone};

/// What the unit is for: straight through it is a wire, with both sides summed into one output the level rises
/// 6 dB, with one side turned over the other it nulls (the test signal is the same on both sides)
#[test]
fn it_sums_and_subtracts() {
    let level = |p: &[(&str, f64)], side: usize| {
        let out = render(&DESCRIPTOR, 2, p, Signal::nominal(1000.0), 96_000);
        db(tone(&out[side], 1000.0, 48_000) / NOMINAL)
    };
    assert!(level(&[], 0).abs() < 0.2, "straight: {}", level(&[], 0));
    // (gain 0.5 on each input into the left output: the mono sum at unity)
    let half = [("leftToLeft", 0.5), ("rightToLeft", 0.5), ("leftToRight", 0.0), ("rightToRight", 0.0)];
    assert!(level(&half, 0).abs() < 0.2, "mono sum: {}", level(&half, 0));
    assert!(level(&half, 1) < -80.0, "the shut side is silent");
    // the sum into one output is 6 dB over a side (the one output keeps its own side's gain of 1)
    let both = [("rightToLeft", 1.0)];
    assert!((level(&both, 0) - 5.9).abs() < 0.4, "sum: {}", level(&both, 0));
    // the difference nulls: down to the floor of the box
    let diff = [("rightToLeft", -1.0)];
    let out = render(&DESCRIPTOR, 2, &diff, Signal::nominal(1000.0), 96_000);
    assert!(db(rms(&out[0], 48_000)) < -85.0, "difference: {}", db(rms(&out[0], 48_000)));
    // a gain of -1 turns a side over
    let out = render(&DESCRIPTOR, 2, &[("leftToLeft", -1.0)], Signal::nominal(1000.0), 96_000);
    let plain = render(&DESCRIPTOR, 2, &[], Signal::nominal(1000.0), 96_000);
    assert!(out[0][60_000] * plain[0][60_000] < 0.0);
    assert!((tone(&out[0], 1000.0, 48_000) - tone(&plain[0], 1000.0, 48_000)).abs() < 0.001);
}

/// A matrix of transformers: the band ends at about 20 Hz and 22 kHz, flat between (measured: -6.1 dB at 20 Hz,
/// -14 dB at 10 Hz, -0.05 dB at 1 kHz, -0.5 dB at 20 kHz)
#[test]
fn its_band_is_iron() {
    let mid = gain_db(&DESCRIPTOR, &[], 1000.0);
    assert!(mid.abs() < 0.3, "{mid}");
    assert!((gain_db(&DESCRIPTOR, &[], 15_000.0) - mid).abs() < 0.3);
    let low = gain_db(&DESCRIPTOR, &[], 20.0) - mid;
    assert!((-8.0..-4.0).contains(&low), "20 Hz: {low}");
    assert!(gain_db(&DESCRIPTOR, &[], 10.0) < mid - 11.0);
    let high = gain_db(&DESCRIPTOR, &[], 20_000.0) - mid;
    assert!((-1.2..-0.2).contains(&high), "20 kHz: {high}");
}

/// The iron's color: third harmonic (a core is symmetric), under 0.2 % at 0 VU on a plain side, more on the sum of
/// two sides (6 dB into the output core), and far more pushed; second harmonic nowhere (measured: 0.095 % straight,
/// 0.27 % summed, 1.5 % straight at +12 dB, 4.5 % summed at +12 dB)
#[test]
fn its_color_is_iron() {
    let third = |p: &[(&str, f64)], db_over: f32| {
        let out = render(&DESCRIPTOR, 2, p, Signal::at(1000.0, db_over), 96_000);
        harmonics(&out[0], 1000.0, 48_000)
    };
    let (h2, h3) = third(&[], 0.0);
    assert!((0.0004..0.002).contains(&h3) && h2 < 0.1 * h3, "straight: {h2} {h3}");
    let (_, summed) = third(&[("rightToLeft", 1.0)], 0.0);
    assert!(summed > 2.0 * h3 && summed < 0.006, "summed: {summed}");
    let (_, hot) = third(&[], 12.0);
    assert!(hot > 8.0 * h3, "pushed: {hot}");
    let (_, hot_sum) = third(&[("rightToLeft", 1.0)], 12.0);
    assert!(hot_sum > 2.0 * hot && hot_sum < 0.1, "pushed and summed: {hot_sum}");
}

/// A passive box with a line amplifier: a hiss near -90 dBFS, each side its own, there without signal
#[test]
fn it_has_a_floor() {
    let noise = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-92.0..-88.0).contains(&noise), "{noise} dBFS");
    let silent = render(&DESCRIPTOR, 2, &[], Signal::SILENCE, 96_000);
    assert!(silent[0] != silent[1]);
}

/// The defect of the old matrix: a gain taken from its knob at once, so a knob turned during the sound stepped the
/// output (a click; here a 1 kHz sine whose left gain goes from 1 to -1 in one frame jumped by twice its peak). Now
/// the gains glide: the biggest step is 0.131 of the peak (the sine's own slope, 2 pi / 48), against 2.0 before
#[test]
fn a_knob_turned_in_the_sound_makes_no_click() {
    let peak = NOMINAL;
    let out = render_with(&DESCRIPTOR, 2, &[], Signal::nominal(1000.0), 48_000, &[change(&DESCRIPTOR, "leftToLeft", -1.0, 24_000)]);
    let worst = out[0][2_000..].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    assert!(worst < 0.2 * peak, "the biggest step is {} of the peak", worst / peak);
    // and it did turn over (the gain gliding through zero in about 5 ms)
    assert!(tone(&out[0], 1000.0, 40_000) > 0.9 * peak);
}

/// At the extremes nothing breaks: every gain at the most, a signal 20 dB over 0 VU, one channel or two; the iron
/// holds the sum below its clipping
#[test]
fn it_holds_at_the_extremes() {
    let all = [("leftToLeft", 1.0), ("leftToRight", 1.0), ("rightToLeft", 1.0), ("rightToRight", 1.0)];
    let inverted = [("leftToLeft", -1.0), ("leftToRight", 1.0), ("rightToLeft", 1.0), ("rightToRight", -1.0)];
    for channels in [1, 2] {
        for p in [&all[..], &inverted[..]] {
            let out = render(&DESCRIPTOR, channels, p, Signal::at(60.0, 20.0), 48_000);
            assert!(sane(&out), "{channels} channels");
            assert!(out[0].iter().all(|v| v.abs() < 20.0 * NOMINAL), "the output stays within the iron's ceiling");
        }
    }
}
