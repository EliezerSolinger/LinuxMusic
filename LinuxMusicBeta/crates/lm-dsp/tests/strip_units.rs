//! The channel strip's compressors that are the real units (`strip_units`): through the strip's own `ChannelCompressor`,
//! a sine at the nominal level (+4 dBu RMS, -21 dBFS RMS, a sample peak of -18) comes out where it went in at every setting (the make-up's
//! tables), a louder one is compressed, the meter shows the reduction, and the controls move the compression the
//! way their names say.
#![allow(clippy::print_stderr)]

use lm_dsp::dynamics::{ChannelCompressor, CompressorModel, CompressorSettings, CompressorSpeed, DBU_TO_DBFS};
use lm_dsp::math::{log10, pow, sin};

const RATE: f32 = 48000.0;
/// dBFS RMS of +4 dBu, the desk's nominal
const NOMINAL: f64 = 4.0 + DBU_TO_DBFS as f64;
const REAL: [CompressorModel; 4] =
    [CompressorModel::Dbx160, CompressorModel::Urei1176, CompressorModel::La2a, CompressorModel::Fairchild670];

fn settings(model: CompressorModel, amount: f32, ratio: f32) -> CompressorSettings {
    CompressorSettings { model, amount, ratio, speed: CompressorSpeed::Norm, release: 0.5, fast: false }
}

/// The gain (dB) and the meter after @p seconds of a sine at @p dbfs_rms (`NOMINAL` is the desk's)
fn run(s: CompressorSettings, dbfs_rms: f64, seconds: f64) -> (f64, f32) {
    let mut c = ChannelCompressor::new(RATE);
    c.begin(s);
    let peak = pow(10.0, (dbfs_rms + 3.0103) / 20.0) as f32;
    let n = (seconds * f64::from(RATE)) as usize;
    let window = (0.4 * f64::from(RATE)) as usize;
    let (mut input, mut output) = (0.0f64, 0.0f64);
    for i in 0..n {
        let x = peak * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / f64::from(RATE)) as f32;
        let (mut l, mut r) = (x, x);
        c.process(&mut l, &mut r);
        if i >= n - window {
            input += f64::from(x) * f64::from(x);
            output += f64::from(l) * f64::from(l);
        }
    }
    (10.0 * log10(output / input), c.reduction())
}

#[test]
fn the_nominal_level_comes_out_where_it_went_in() {
    for model in REAL {
        let seconds = if model == CompressorModel::La2a { 8.0 } else { 4.0 };
        for amount in [0.0, 0.15, 0.3, 0.5, 0.65, 0.8, 1.0] {
            for ratio in [0.2, 0.5, 0.8, 1.0] {
                let (gain, _) = run(settings(model, amount, ratio), NOMINAL, seconds);
                assert!(gain.abs() < 1.2, "{model:?} amount {amount} ratio {ratio}: {gain:.2} dB");
            }
        }
    }
}

#[test]
fn a_louder_signal_is_compressed_and_the_meter_shows_it() {
    for model in REAL {
        let seconds = if model == CompressorModel::La2a { 8.0 } else { 3.0 };
        let s = settings(model, 0.5, 0.6);
        let (nominal, _) = run(s, NOMINAL, seconds);
        let (loud, reduction) = run(s, NOMINAL + 10.0, seconds);
        eprintln!(
            "{model:?}: 10 dB over nominal comes out {:.1} dB over, the meter {reduction:.1} dB",
            loud - nominal + 10.0
        );
        // (the 670 limits harder than it compresses: all within the 10 dB's worth)
        assert!(loud - nominal < 8.0, "{model:?}: {loud} vs {nominal}");
        assert!(reduction > 1.0, "{model:?}: {reduction}");
    }
}

#[test]
fn more_comp_compresses_more() {
    for model in REAL {
        let seconds = if model == CompressorModel::La2a { 8.0 } else { 3.0 };
        let (_, low) = run(settings(model, 0.2, 0.6), NOMINAL, seconds);
        let (_, high) = run(settings(model, 0.8, 0.6), NOMINAL, seconds);
        eprintln!("{model:?}: the meter {low:.1} dB at COMP 0.2, {high:.1} dB at 0.8");
        assert!(high >= low, "{model:?}: {low} {high}");
    }
}

/// Changing the model at run time allocates nothing and stays finite (the strip's models all prepared at once)
#[test]
fn changing_models_stays_finite() {
    let mut c = ChannelCompressor::new(RATE);
    for (i, model) in CompressorModel::DISPLAY_ORDER.iter().cycle().take(40).enumerate() {
        c.begin(settings(*model, 0.5, 0.5));
        for n in 0..2000 {
            let x = 0.3 * sin(2.0 * std::f64::consts::PI * 440.0 * (i * 2000 + n) as f64 / f64::from(RATE)) as f32;
            let (mut l, mut r) = (x, -x);
            c.process(&mut l, &mut r);
            assert!(l.is_finite() && r.is_finite(), "{model:?}");
        }
    }
}

/// A hard onset into a unit that has not engaged (a switch of model on a hot signal, as `ab/cases.json`'s
/// comp-model-change: 0.8 of full scale into the 670 with its make-up on) never goes over full scale by more than the
/// ceiling's bend
#[test]
fn a_hard_onset_stays_under_the_ceiling() {
    for model in REAL {
        let mut c = ChannelCompressor::new(RATE);
        c.begin(settings(CompressorModel::Ssl, 0.7, 0.7));
        let sine = |n: usize| 0.8 * sin(2.0 * std::f64::consts::PI * 440.0 * n as f64 / f64::from(RATE)) as f32;
        for n in 0..12032 {
            let (mut l, mut r) = (sine(n), sine(n));
            c.process(&mut l, &mut r);
        }
        c.begin(settings(model, 0.7, 0.7));
        let mut peak = 0.0f32;
        for n in 12032..24000 {
            let (mut l, mut r) = (sine(n), sine(n));
            c.process(&mut l, &mut r);
            peak = peak.max(l.abs()).max(r.abs());
        }
        eprintln!("{model:?}: peak {peak:.2} after the switch");
        assert!(peak <= 1.0, "{model:?}: {peak}");
    }
}
