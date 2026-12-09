//! The Pultec MEQ-5 against its manual: flat at rest, the low and high peaks and the mid dip at each of their
//! frequencies, IN/OUT, the economy mode.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::pultec_meq5::{HIGH_FREQUENCIES, LOW_FREQUENCIES, MID_FREQUENCIES, Meq5, Meq5Settings};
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

#[test]
fn economy_follows() {
    let s = Meq5Settings { low_peak: 5.0, mid_dip: 5.0, high_peak: 5.0, ..Default::default() };
    let (mut a, mut b) = (unit(s), unit(Meq5Settings { economy: true, ..s }));
    for f in [300.0, 1000.0, 3000.0] {
        let (x, y) = (gain(&mut a, f), gain(&mut b, f));
        eprintln!("{f}: circuit {x:.2}, economy {y:.2}");
        assert!((x - y).abs() < 0.5, "{f}: {x} {y}");
    }
}
