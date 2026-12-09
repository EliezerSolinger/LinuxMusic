//! The Pultec EQP-1A's equations against its manual (the Manley reissue's, the same network): flat with the equalizer
//! at rest, the low boost and cut, the high boost (sharp and broad), the high cut, IN/OUT; and against its reference
//! circuit, between the fitted points and with the sections together.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::pultec_eqp1a::{EqP1a, EqP1aSettings, measure};
use lm_dsp::math::{log10, sin};

const RATE: f64 = 48000.0;

/// The gain (dB) at @p f of a -20 dBFS sine
fn gain(u: &mut EqP1a, f: f64) -> f64 {
    let a = 0.1;
    let n = ((0.15 * RATE) as usize).max((10.0 * RATE / f) as usize);
    let mut peak = 0.0f64;
    for i in 0..2 * n {
        let mut x = [(a * sin(2.0 * std::f64::consts::PI * f * i as f64 / RATE)) as f32];
        u.process(&mut x);
        if i >= n {
            peak = peak.max(f64::from(x[0]).abs());
        }
    }
    20.0 * log10(peak / a)
}

fn unit(s: EqP1aSettings) -> EqP1a {
    let mut u = EqP1a::new(RATE, None, 1);
    u.set(&s);
    u
}

#[test]
fn flat_at_rest() {
    let mut u = unit(EqP1aSettings::default());
    for f in [30.0, 100.0, 1000.0, 5000.0, 15000.0] {
        let g = gain(&mut u, f);
        eprintln!("flat {f} Hz: {g:.2} dB");
        assert!(g.abs() < 1.0, "{f}: {g}");
    }
}

#[test]
fn low_boost_and_cut() {
    for (i, f) in [20.0, 30.0, 60.0, 100.0].into_iter().enumerate() {
        let mut u = unit(EqP1aSettings { low_frequency: i, low_boost: 10.0, ..Default::default() });
        let b = gain(&mut u, f / 2.0);
        let mut u = unit(EqP1aSettings { low_frequency: i, low_atten: 10.0, ..Default::default() });
        let c = gain(&mut u, f / 2.0);
        eprintln!("{f} Hz: boost {b:.1} dB, cut {c:.1} dB (an octave under)");
        assert!(b > 10.0 && b < 17.0, "{b}");
        assert!(c < -10.0 && c > -25.0, "{c}");
    }
}

#[test]
fn high_boost() {
    for (i, f) in [3000.0, 5000.0, 10000.0].into_iter().zip([0, 2, 4]) {
        let mut sharp =
            unit(EqP1aSettings { high_frequency: f, high_boost: 10.0, bandwidth: 0.0, ..Default::default() });
        let mut broad =
            unit(EqP1aSettings { high_frequency: f, high_boost: 10.0, bandwidth: 10.0, ..Default::default() });
        let freq = lm_dsp::analog::pultec_eqp1a::HIGH_FREQUENCIES[f] * 1000.0;
        let (s, b) = (gain(&mut sharp, freq), gain(&mut broad, freq));
        eprintln!("{i} Hz boost: sharp {s:.1} dB, broad {b:.1} dB");
        assert!(s > 12.0 && s < 22.0, "{s}");
        assert!(b > 8.0 && b < s, "{b}");
    }
}

#[test]
fn high_cut() {
    for (sel, f) in [(0, 5000.0f64), (1, 10000.0), (2, 20000.0)] {
        let mut u = unit(EqP1aSettings { atten_select: sel, high_atten: 10.0, ..Default::default() });
        let at = gain(&mut u, f.min(18000.0));
        eprintln!("ATTEN SEL {f}: {at:.1} dB there");
        assert!(at < -6.0 && at > -22.0, "{at}");
    }
}

#[test]
fn out_is_flat() {
    let mut u = unit(EqP1aSettings {
        low_boost: 10.0,
        high_boost: 10.0,
        high_atten: 5.0,
        in_circuit: false,
        ..Default::default()
    });
    for f in [50.0, 1000.0, 10000.0] {
        let g = gain(&mut u, f);
        eprintln!("OUT {f}: {g:.2} dB");
        assert!(g.abs() < 1.0, "{f}: {g}");
    }
}

/// The equations against the circuit, the sections alone and together (the lows' boost and atten at once, the high
/// boost and atten), within 0.5 dB from 30 Hz to 8 kHz and 0.75 dB to 16 kHz
#[test]
fn equations_follow_the_circuit() {
    let f: Vec<f64> = (0..30).map(|k| 30.0 * lm_dsp::math::pow(16000.0 / 30.0, k as f64 / 29.0)).collect();
    let cases = [
        EqP1aSettings { low_frequency: 1, low_boost: 6.5, low_atten: 3.5, ..Default::default() },
        EqP1aSettings { low_frequency: 3, low_boost: 10.0, low_atten: 10.0, ..Default::default() },
        EqP1aSettings { high_frequency: 3, high_boost: 7.3, bandwidth: 2.6, ..Default::default() },
        EqP1aSettings {
            high_frequency: 6,
            high_boost: 4.0,
            bandwidth: 8.0,
            atten_select: 1,
            high_atten: 5.5,
            ..Default::default()
        },
        EqP1aSettings { high_frequency: 6, high_boost: 4.0, bandwidth: 8.0, ..Default::default() },
        EqP1aSettings { atten_select: 1, high_atten: 5.5, ..Default::default() },
        EqP1aSettings {
            low_frequency: 2,
            low_boost: 4.0,
            high_frequency: 1,
            high_boost: 5.0,
            atten_select: 2,
            high_atten: 3.0,
            ..Default::default()
        },
    ];
    let u = EqP1a::new(RATE, None, 1);
    let mut failures = 0;
    for s in cases {
        let circuit = measure(&s, &f);
        // (over 8 kHz the grids' input capacitance is an estimate's, Miller's: 0.75 dB)
        let worst = f
            .iter()
            .zip(&circuit)
            .map(|(x, c)| (u.response_db(&s, *x) - c).abs() / if *x > 8000.0 { 1.5 } else { 1.0 })
            .fold(0.0, f64::max);
        eprintln!("{s:?}: worst {worst:.2} dB");
        failures += usize::from(worst >= 0.5);
    }
    assert_eq!(failures, 0);
}
