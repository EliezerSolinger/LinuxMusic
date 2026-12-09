//! The VX2000 against its panel's markings and its sections' estimated laws: the input's gain, the LO CUT, the
//! expander under its threshold, the compressor's ratios, the equalizer's bands, the de-esser on sibilance, the
//! master, and all of it transparent with every section out.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::vx2000::{Vx2000, Vx2000Settings};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{cos, log10, pow, sin};

const RATE: f64 = 48000.0;

fn amp(dbu: f64) -> f64 {
    0.7746 * 2f64.sqrt() * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT)
}

/// The gain (dB) at @p f for a sine at @p dbu, after @p seconds
fn gain(s: Vx2000Settings, f: f64, dbu: f64, seconds: f64) -> f64 {
    let mut u = Vx2000::new(RATE);
    u.set(&s);
    let a = amp(dbu);
    let n = (seconds * RATE) as usize;
    let m = (0.1 * RATE) as usize;
    let (mut ss, mut cc) = (0.0, 0.0);
    for i in 0..n {
        let ph = 2.0 * std::f64::consts::PI * f * i as f64 / RATE;
        let mut x = (a * sin(ph)) as f32;
        u.process(&mut x);
        if i >= n - m {
            ss += f64::from(x) * sin(ph);
            cc += f64::from(x) * cos(ph);
        }
    }
    20.0 * log10(2.0 * (ss * ss + cc * cc).sqrt() / m as f64 / a)
}

#[test]
fn transparent_and_input() {
    let s = Vx2000Settings::default();
    for f in [50.0, 1000.0, 10000.0] {
        assert!(gain(s, f, 0.0, 0.3).abs() < 0.05, "{f}");
    }
    let mic = gain(Vx2000Settings { line: false, gain_db: 30.0, ..s }, 1000.0, -40.0, 0.3);
    assert!((mic - 30.0).abs() < 0.1, "{mic}");
    let cut = gain(Vx2000Settings { lo_cut: true, lo_cut_hz: 120.0, ..s }, 120.0, 0.0, 0.5);
    eprintln!("LO CUT at 120 Hz: {cut:.2} dB there");
    assert!((cut + 3.0).abs() < 0.3, "{cut}");
}

#[test]
fn expander() {
    let s = Vx2000Settings { expander: true, exp_threshold: -20.0, exp_depth: 1.0, ..Default::default() };
    let above = gain(s, 1000.0, -10.0, 0.5);
    let under = gain(s, 1000.0, -30.0, 0.5);
    eprintln!("expander 1:4: {above:.1} dB over, {under:.1} dB 10 dB under");
    assert!(above.abs() < 0.5 && (under + 30.0).abs() < 2.0, "{above} {under}");
}

#[test]
fn compressor() {
    let s = Vx2000Settings { compressor: true, threshold: -20.0, ..Default::default() };
    let soft = gain(s, 1000.0, 0.0, 1.0) + 0.0;
    let hard = gain(Vx2000Settings { hard: true, ..s }, 1000.0, 0.0, 1.0);
    eprintln!("20 dB over: 3:1 {soft:.1} dB, HARD 10:1 {hard:.1} dB");
    assert!((soft + 13.3).abs() < 1.5 && (hard + 18.0).abs() < 1.5, "{soft} {hard}");
}

#[test]
fn equalizer_and_master() {
    let s = Vx2000Settings { eq: true, warmth: 8.0, eq_hz: 200.0, presence: -12.0, breath: 8.0, ..Default::default() };
    let (w, p, b) = (gain(s, 200.0, 0.0, 0.3), gain(s, 3500.0, 0.0, 0.3), gain(s, 18000.0, 0.0, 0.3));
    eprintln!("WARMTH +8 at 200 Hz: {w:.1}; PRESENCE -12: {p:.1}; BREATH +8: {b:.1}");
    assert!((w - 8.0).abs() < 1.0 && (p + 12.0).abs() < 1.0 && (b - 8.0).abs() < 1.0);
    let m = gain(Vx2000Settings { master_db: 6.0, ..Default::default() }, 1000.0, -10.0, 0.2);
    assert!((m - 6.0).abs() < 0.1, "{m}");
}

#[test]
fn deesser() {
    let s = Vx2000Settings { deesser: true, de_threshold: -20.0, de_hz: 5000.0, ..Default::default() };
    let ess = gain(s, 8000.0, 0.0, 0.5);
    let voice = gain(s, 500.0, 0.0, 0.5);
    let mut u = Vx2000::new(RATE);
    u.set(&s);
    for i in 0..4800 {
        let mut x = (amp(0.0) * sin(2.0 * std::f64::consts::PI * 8000.0 * f64::from(i) / RATE)) as f32;
        u.process(&mut x);
    }
    eprintln!("de-esser: 8 kHz {ess:.1} dB, 500 Hz {voice:.1} dB");
    assert!(ess < -6.0 && voice.abs() < 1.0, "{ess} {voice}");
    assert!(u.take_meters().deesser_active);
}
