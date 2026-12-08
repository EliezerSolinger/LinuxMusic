//! De-esser: the contract, and what the unit does (a dynamic filter on the top of the band: docs/rack-sound.md)

mod measure;

lm_plugin::contract_tests!(lm_plugins_effects::deesser::DESCRIPTOR, "deesser");

use lm_plugins_effects::deesser::{DESCRIPTOR, MAX_DEPTH};
use measure::{NOMINAL, Signal, db, gain_db, harmonics, noise_dbfs, render, sane, tone};

/// A loud "s" (a tone over TUNE, over the threshold) is turned down, by no more than DEPTH; what is under TUNE is
/// not touched, loud as it may be
#[test]
fn it_takes_the_s_down_and_leaves_the_rest() {
    let p = [("sense", 100.0), ("depth", 50.0), ("tune", 5000.0)];
    let s = gain_db(&DESCRIPTOR, &p, 9000.0);
    assert!((-MAX_DEPTH / 2.0 - 1.0..-MAX_DEPTH / 2.0 + 1.5).contains(&s), "an s at 0 VU, DEPTH at half: {s} dB");
    let voice = gain_db(&DESCRIPTOR, &p, 300.0);
    assert!(voice.abs() < 0.3, "the voice's body: {voice} dB");
    // DEPTH at nothing: nothing is done
    assert!(gain_db(&DESCRIPTOR, &[("sense", 100.0), ("depth", 0.0), ("tune", 5000.0)], 9000.0).abs() < 0.3);
}

/// SENSE is the threshold: the same "s" passes with SENSE down and is caught with SENSE up; and a quiet one passes
/// where a loud one is caught
#[test]
fn sense_is_the_threshold() {
    let at = |sense: f64, level: f32| {
        let p = [("sense", sense), ("depth", 100.0), ("tune", 5000.0)];
        let out = render(&DESCRIPTOR, 2, &p, Signal::at(9000.0, level), 96_000);
        db(tone(&out[0], 9000.0, 48_000) / (NOMINAL * 10f32.powf(level / 20.0)))
    };
    assert!(at(0.0, 0.0).abs() < 0.5, "SENSE down: {}", at(0.0, 0.0));
    assert!(at(100.0, 0.0) < -18.0, "SENSE up: {}", at(100.0, 0.0));
    assert!(at(50.0, -30.0).abs() < 0.5 && at(50.0, 6.0) < -6.0, "{} {}", at(50.0, -30.0), at(50.0, 6.0));
}

/// With nothing to catch the unit is a wire: flat across the band, the op-amp stage's color far under a tenth of a
/// percent, and a studio box's floor
#[test]
fn at_rest_it_is_transparent() {
    let p = [("sense", 0.0)];
    for hz in [50.0, 1000.0, 5000.0, 15_000.0] {
        assert!(gain_db(&DESCRIPTOR, &p, hz).abs() < 0.2, "{hz} Hz: {}", gain_db(&DESCRIPTOR, &p, hz));
    }
    let out = render(&DESCRIPTOR, 2, &p, Signal::nominal(1000.0), 96_000);
    let (h2, h3) = harmonics(&out[0], 1000.0, 48_000);
    assert!(h2 < 0.001 && h3 < 0.001, "{h2} {h3}");
    let floor = noise_dbfs(&DESCRIPTOR, &p);
    assert!((-96.0..-88.0).contains(&floor), "{floor} dBFS");
}

/// LISTEN gives the detector's band alone: the "s" passes, the body is gone
#[test]
fn listen_is_the_detectors_band() {
    let p = [("listen", 1.0), ("tune", 6000.0)];
    assert!(gain_db(&DESCRIPTOR, &p, 12_000.0) > -2.0);
    assert!(gain_db(&DESCRIPTOR, &p, 300.0) < -40.0);
}

/// SOFT rounds the threshold: it starts gently a little under it, where the hard one still does nothing, and far
/// over it the two do the same
#[test]
fn soft_rounds_the_threshold() {
    let at = |soft: f64, level: f32| {
        // SENSE at 50 % is a threshold of -33 dBFS, 15 dB under 0 VU
        let p = [("sense", 50.0), ("depth", 100.0), ("tune", 5000.0), ("soft", soft)];
        let out = render(&DESCRIPTOR, 2, &p, Signal::at(9000.0, level), 96_000);
        db(tone(&out[0], 9000.0, 48_000) / (NOMINAL * 10f32.powf(level / 20.0)))
    };
    // 1 dB under the threshold: the knee (8 dB wide) has begun, by (3 dB)^2 / 16 dB, about half a decibel
    let (hard, soft) = (at(0.0, -16.0), at(1.0, -16.0));
    assert!(hard.abs() < 0.15 && soft < -0.2 && soft > -1.0, "under the threshold: hard {hard}, soft {soft}");
    // 15 dB over it
    let (hard, soft) = (at(0.0, 0.0), at(1.0, 0.0));
    assert!((hard - soft).abs() < 0.5 && hard < -12.0, "far over it: hard {hard}, soft {soft}");
}

/// At the extremes nothing breaks, on one channel or two
#[test]
fn it_holds_at_the_extremes() {
    let all = [("sense", 100.0), ("depth", 100.0), ("tune", 12_000.0), ("soft", 1.0), ("stereo", 0.0)];
    for channels in [1, 2] {
        let out = render(&DESCRIPTOR, channels, &all, Signal::at(11_000.0, 20.0), 48_000);
        assert!(sane(&out), "{channels} channels");
    }
}
