//! Bass Booster: the contract, and the sound of its unit (a tube broadcast box: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::bass_booster::DESCRIPTOR, "bassbooster");

use lm_plugins_effects::bass_booster::DESCRIPTOR;
use measure::{NOMINAL, Signal, db, gain_db, harmonics, noise_dbfs, render, sane, tone};

/// What the unit is for: it lifts the lows around its frequency and leaves the middle where it was
#[test]
fn it_boosts_the_bass() {
    let flat = [("ratio", 0.1)];
    let boost = [("ratio", 4.0), ("frequency", 100.0)];
    assert!((gain_db(&DESCRIPTOR, &boost, 2000.0) - gain_db(&DESCRIPTOR, &flat, 2000.0)).abs() < 1.5);
    assert!(gain_db(&DESCRIPTOR, &boost, 60.0) > gain_db(&DESCRIPTOR, &boost, 2000.0) + 6.0);
}

/// A transformer-coupled tube box: its band ends near 25 Hz and 16 kHz, and it is a little under unity nowhere
#[test]
fn its_band_is_a_transformers() {
    let p = [("ratio", 0.1)];
    let mid = gain_db(&DESCRIPTOR, &p, 1000.0);
    assert!((-0.5..2.5).contains(&mid), "{mid}");
    assert!(gain_db(&DESCRIPTOR, &p, 12.0) < gain_db(&DESCRIPTOR, &p, 100.0) - 4.0, "the lows end");
    assert!(gain_db(&DESCRIPTOR, &p, 20_000.0) < mid - 3.0, "the highs end");
}

/// A triode's color: the second harmonic leads, a fraction of a percent at 0 VU, several times more 12 dB hotter
#[test]
fn its_color_is_a_triodes() {
    let p = [("ratio", 0.1)];
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!(h2 > 0.001 && h2 < 0.02 && h2 > 2.0 * h3, "at 0 VU: {h2} {h3}");
    let hot = render(&DESCRIPTOR, 2, &p, Signal::at(1000.0, 12.0), 96_000);
    let (h2_hot, _) = harmonics(&hot[0], 1000.0, 48_000);
    assert!(h2_hot > 2.5 * h2, "12 dB hotter: {h2_hot} against {h2}");
    // and the boost drives it: more color with the lows lifted
    let boosted = render(&DESCRIPTOR, 2, &[("ratio", 6.0)], Signal::nominal(80.0), 96_000);
    let (h2_boost, _) = harmonics(&boosted[0], 80.0, 48_000);
    assert!(h2_boost > 1.5 * h2, "boosted: {h2_boost}");
}

/// A tube box's floor: hiss and a trace of hum, there without signal, far under 0 VU
#[test]
fn it_has_a_tube_boxs_floor() {
    let noise = noise_dbfs(&DESCRIPTOR, &[]);
    assert!((-86.0..-74.0).contains(&noise), "{noise} dBFS");
    let silent = render(&DESCRIPTOR, 2, &[], Signal::SILENCE, 96_000);
    assert!(db(tone(&silent[0], 60.0, 48_000)) > -100.0, "the hum is there");
    assert!(silent[0] != silent[1], "each side its own hiss");
}

/// At the extremes nothing breaks: full boost, a signal 20 dB over 0 VU, one channel or two
#[test]
fn it_holds_at_the_extremes() {
    let all = [("ratio", 10.0), ("gain", 5.0), ("frequency", 200.0)];
    for channels in [1, 2] {
        let out = render(&DESCRIPTOR, channels, &all, Signal::at(60.0, 20.0), 48_000);
        assert!(sane(&out), "{channels} channels");
        // the tube stage holds the output near its ceiling instead of letting the boost run away
        assert!(out[0].iter().all(|v| v.abs() < 40.0 * NOMINAL));
    }
}
