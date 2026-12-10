//! The analog units' own noise against what their manuals state: each unit's output with the input silent, over the
//! band the manual measures, at its default settings. The same every render; a unit's seed gives its own.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::dbx_xl::{DbxXl, Model};
use lm_dsp::analog::dbx160x::Dbx160x;
use lm_dsp::analog::fairchild670::Fairchild670;
use lm_dsp::analog::urei1176::Urei1176;
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::log10;

const RATE: f64 = 48000.0;

/// The output's RMS (dBu) over 2 s of silence, after half a second, for a unit that @p run feeds
fn floor(mut run: impl FnMut(&mut [f32; 2])) -> f64 {
    let (mut sum, n) = (0.0, 96000);
    for i in 0..n + 24000 {
        let mut f = [0.0f32; 2];
        run(&mut f);
        if i >= 24000 {
            sum += f64::from(f[0]) * f64::from(f[0]);
        }
    }
    20.0 * log10((sum / n as f64).sqrt() * f64::from(VOLTS_PER_UNIT) / 0.7746)
}

/// 160X: equivalent input noise under -89 dBu over 20 kHz (the band of the 24 kHz one the rate holds: -89 to -88)
#[test]
fn the_160x() {
    let mut u = Dbx160x::new(RATE, None, 1);
    let a = floor(|f| u.process(&mut f[..1]));
    eprintln!("160X: {a:.2} dBu");
    assert!((a + 88.2).abs() < 1.0, "{a}");
}

/// 266XL: under -93 dBu over 22 kHz
#[test]
fn the_266xl() {
    let mut u = DbxXl::new(Model::Xl266, RATE, None);
    let a = floor(|f| u.process(&mut f[..2]));
    eprintln!("266XL: {a:.2} dBu");
    assert!((a + 93.0 + 0.4).abs() < 1.0, "{a}");
}

/// 670: 70 dB below +4 dBm
#[test]
fn the_670() {
    let mut u = Fairchild670::new(RATE, None, 1);
    let a = floor(|f| u.process(&mut f[..1]));
    eprintln!("670: {a:.2} dBu");
    assert!(a < -60.0 && a > -72.0, "{a}");
}

/// 1176: over 81 dB below the level at the threshold
#[test]
fn the_1176() {
    let mut u = Urei1176::new(RATE, None, 1);
    let a = floor(|f| u.process(&mut f[..1]));
    eprintln!("1176: {a:.2} dBu");
    assert!(a < -70.0 && a > -85.0, "{a}");
}

/// The same every render and its own per unit
#[test]
fn repeatable_and_own() {
    let run = |seed: Option<u64>| {
        let mut u = Dbx160x::new(RATE, seed, 1);
        let mut out = Vec::new();
        for _ in 0..64 {
            let mut f = [0.0f32];
            u.process(&mut f);
            out.push(f[0]);
        }
        out
    };
    assert_eq!(run(Some(5)), run(Some(5)));
    assert_ne!(run(Some(5)), run(Some(6)));
    let mut u = Dbx160x::new(RATE, Some(5), 1);
    let mut f = [0.0f32];
    u.process(&mut f);
    let first = f[0];
    for _ in 0..100 {
        f = [0.0];
        u.process(&mut f);
    }
    u.reset();
    f = [0.0];
    u.process(&mut f);
    assert_eq!(first, f[0]);
}
