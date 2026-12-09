//! The Pultec MEQ-5's equations against its manual: flat at rest, the low and high peaks and the mid dip at each of
//! their frequencies, IN/OUT; and against its reference circuit's sections, the shapes (the circuit's response at rest
//! divided out: its amplifier is the EQP-1A's, not the MEQ-5's).
#![allow(clippy::print_stderr)]

use lm_dsp::analog::pultec_meq5::{HIGH_FREQUENCIES, LOW_FREQUENCIES, MID_FREQUENCIES, Meq5, Meq5Settings, measure};
use lm_dsp::math::{log10, sin};

const RATE: f64 = 48000.0;

fn gain(u: &mut Meq5, f: f64) -> f64 {
    let a = 0.1;
    let n = ((0.12 * RATE) as usize).max((10.0 * RATE / f) as usize);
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

fn unit(s: Meq5Settings) -> Meq5 {
    let mut u = Meq5::new(RATE, None, 1);
    u.set(&s);
    u
}

#[test]
fn flat_at_rest() {
    let mut u = unit(Meq5Settings::default());
    for f in [50.0, 500.0, 1000.0, 5000.0, 15000.0] {
        let g = gain(&mut u, f);
        eprintln!("flat {f}: {g:.2} dB");
        assert!(g.abs() < 0.5, "{f}: {g}");
    }
}

#[test]
fn peaks_and_dip() {
    for (i, f) in LOW_FREQUENCIES.iter().enumerate() {
        let g = gain(&mut unit(Meq5Settings { low_frequency: i, low_peak: 10.0, ..Default::default() }), *f);
        eprintln!("LOW PEAK {f}: {g:.1} dB");
        assert!(g > 7.0 && g < 16.0, "{f}: {g}");
    }
    for (i, f) in MID_FREQUENCIES.iter().enumerate() {
        let g = gain(&mut unit(Meq5Settings { mid_frequency: i, mid_dip: 10.0, ..Default::default() }), *f);
        eprintln!("MID DIP {f}: {g:.1} dB");
        assert!(g < -7.0 && g > -20.0, "{f}: {g}");
    }
    for (i, f) in HIGH_FREQUENCIES.iter().enumerate() {
        let g = gain(&mut unit(Meq5Settings { high_frequency: i, high_peak: 10.0, ..Default::default() }), *f);
        eprintln!("HIGH PEAK {f}: {g:.1} dB");
        assert!(g > 7.0 && g < 18.0, "{f}: {g}");
    }
}

#[test]
fn out_is_flat() {
    let mut u =
        unit(Meq5Settings { low_peak: 10.0, mid_dip: 10.0, high_peak: 10.0, in_circuit: false, ..Default::default() });
    for f in [300.0, 1000.0, 3000.0] {
        let g = gain(&mut u, f);
        eprintln!("OUT {f}: {g:.2} dB");
        assert!(g.abs() < 0.5, "{f}: {g}");
    }
}

/// The equations against the circuit's sections: alone and together, within 0.5 dB from 30 Hz to 16 kHz
#[test]
fn equations_follow_the_circuit() {
    let f: Vec<f64> = (0..30).map(|k| 30.0 * lm_dsp::math::pow(16000.0 / 30.0, k as f64 / 29.0)).collect();
    let rest = Meq5Settings::default();
    let flat = measure(&rest, &f);
    let cases = [
        Meq5Settings { low_frequency: 0, low_peak: 10.0, ..Default::default() },
        Meq5Settings { mid_frequency: 6, mid_dip: 7.5, ..Default::default() },
        Meq5Settings { high_frequency: 4, high_peak: 6.3, ..Default::default() },
        Meq5Settings {
            low_frequency: 3,
            low_peak: 8.0,
            mid_frequency: 4,
            mid_dip: 10.0,
            high_frequency: 2,
            high_peak: 10.0,
            ..Default::default()
        },
    ];
    let u = Meq5::new(RATE, None, 1);
    let mut failures = 0;
    for s in cases {
        let circuit = measure(&s, &f);
        let worst = f
            .iter()
            .zip(circuit.iter().zip(&flat))
            .map(|(x, (c, fl))| ((u.response_db(&s, *x) - u.response_db(&rest, *x)) - (c - fl)).abs())
            .fold(0.0, f64::max);
        eprintln!("{s:?}: worst {worst:.2} dB");
        failures += usize::from(worst >= 0.5);
    }
    assert_eq!(failures, 0);
}
