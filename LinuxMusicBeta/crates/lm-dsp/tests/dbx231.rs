//! The dbx 231 against its manual and specifications: flat at rest, each band's +-12 and +-6 dB at its centre, a
//! third of an octave wide at any setting (constant Q), the LOW CUT (50 Hz, 12 dB/octave), INPUT GAIN, EQ BYPASS,
//! the +21 dBu ceiling.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::dbx231::{BANDS, ChannelSettings, Dbx231};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{log10, pow, sin};

const RATE: f64 = 48000.0;

fn gain(u: &mut Dbx231, f: f64, a: f64) -> f64 {
    u.reset();
    let n = ((0.1 * RATE) as usize).max((12.0 * RATE / f) as usize);
    let (mut s, mut c) = (0.0, 0.0);
    for i in 0..2 * n {
        let ph = 2.0 * std::f64::consts::PI * f * i as f64 / RATE;
        let mut x = [(a * sin(ph)) as f32];
        u.process(&mut x);
        if i >= n {
            s += f64::from(x[0]) * sin(ph);
            c += f64::from(x[0]) * lm_dsp::math::cos(ph);
        }
    }
    20.0 * log10(2.0 * (s * s + c * c).sqrt() / n as f64 / a)
}

fn unit(s: ChannelSettings) -> Dbx231 {
    let mut u = Dbx231::new(RATE, 1);
    u.set(0, &s);
    u
}

#[test]
fn flat_at_rest() {
    let mut u = unit(ChannelSettings::default());
    for f in [20.0, 100.0, 1000.0, 10000.0, 20000.0] {
        let g = gain(&mut u, f, 0.1);
        assert!(g.abs() < 0.1, "{f}: {g}");
    }
}

#[test]
fn bands_at_their_centres() {
    for (i, f) in BANDS.iter().enumerate() {
        for (wide, full) in [(true, 12.0), (false, 6.0)] {
            for side in [1.0, -1.0] {
                let mut bands = [0.0; 31];
                bands[i] = side;
                let g = gain(&mut unit(ChannelSettings { bands, wide, ..Default::default() }), *f, 0.05);
                assert!((g - side * full).abs() < 0.3, "{f} {full} {side}: {g}");
            }
        }
    }
}

/// Constant Q: the -3 dB points (under the peak) a third of an octave apart at +12 and at +6
#[test]
fn constant_q() {
    for (wide, full) in [(true, 12.0), (false, 6.0)] {
        let mut bands = [0.0; 31];
        bands[17] = 1.0;
        let mut u = unit(ChannelSettings { bands, wide, ..Default::default() });
        let mut edge = |lower: bool| {
            let mut f = 1000.0;
            loop {
                f *= if lower { 0.995 } else { 1.005 };
                if gain(&mut u, f, 0.05) < full - 3.0 {
                    return f;
                }
            }
        };
        let (lo, hi) = (edge(true), edge(false));
        let octaves = lm_dsp::math::log2(hi / lo);
        eprintln!("+{full} dB at 1 kHz: -3 dB from {lo:.0} to {hi:.0} Hz, {octaves:.2} octave");
        assert!((octaves - 1.0 / 3.0).abs() < 0.08, "{octaves}");
    }
}

#[test]
fn low_cut() {
    let mut u = unit(ChannelSettings { low_cut: true, ..Default::default() });
    let at = gain(&mut u, 50.0, 0.1);
    let under = gain(&mut u, 25.0, 0.1);
    eprintln!("LOW CUT: {at:.2} dB at 50 Hz, {under:.2} dB at 25 Hz");
    assert!((at + 3.0).abs() < 0.3 && (under - at + 9.0).abs() < 2.5, "{at} {under}");
}

#[test]
fn gain_bypass_and_ceiling() {
    let mut bands = [0.0; 31];
    bands[17] = 1.0;
    let mut u = unit(ChannelSettings { gain_db: 6.0, bypass: true, bands, ..Default::default() });
    let g = gain(&mut u, 1000.0, 0.05);
    eprintln!("INPUT GAIN +6, bypassed: {g:.2} dB");
    assert!((g - 6.0).abs() < 0.1, "{g}");
    // +30 dBu in: the output held at +21 dBu
    let a = 0.7746 * 2f64.sqrt() * pow(10.0, 30.0 / 20.0) / f64::from(VOLTS_PER_UNIT);
    let mut v = unit(ChannelSettings::default());
    let mut peak = 0.0f64;
    for i in 0..4800 {
        let mut x = [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * f64::from(i) / RATE)) as f32];
        v.process(&mut x);
        peak = peak.max(f64::from(x[0]).abs());
    }
    let out = 20.0 * log10(peak * f64::from(VOLTS_PER_UNIT) / 2f64.sqrt() / 0.7746);
    eprintln!("+30 dBu in: {out:.1} dBu out (as a sine's rms at its peak)");
    assert!(v.meter(0).1, "CLIP");
    assert!(out > 20.0 && out < 22.0, "{out}");
    assert!(u.meter(0).0.is_finite());
}
