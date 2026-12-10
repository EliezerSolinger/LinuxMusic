//! The passive networks' equations (`analog::network`) against their own analog response, over many settings of the
//! Pultecs' controls: their filters (at 192 kHz) within 0.3 dB of it from 20 Hz to 16 kHz
#![allow(clippy::print_stderr)]

use lm_dsp::analog::network::{Network, NetworkFilter, Part};
use lm_dsp::analog::pultec_eqp1a::{EqP1aSettings, NETWORK_SHAPE as EQP, network as eqp};
use lm_dsp::analog::pultec_meq5::{Meq5Settings, NETWORK_SHAPE as MEQ, network as meq};
use lm_dsp::math::{log10, pow};

const RATE: f64 = 192000.0;

/// A deterministic draw in [0, 1)
fn draw(state: &mut u64) -> f64 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*state >> 11) as f64 / (1u64 << 53) as f64
}

fn worst(n: &Network) -> f64 {
    let mut filter = NetworkFilter::new(RATE);
    filter.set(n);
    (0..16)
        .map(|k| 20.0 * pow(800.0, k as f64 / 15.0))
        .map(|f| {
            let (re, im) = n.response(f);
            let analog = 10.0 * log10(re * re + im * im);
            let digital = 20.0 * log10(filter.magnitude(f));
            (analog - digital).abs()
        })
        .fold(0.0, f64::max)
}

#[test]
fn digital_follows_analog() {
    let mut state = 1951u64;
    let mut most = 0.0f64;
    for _ in 0..40 {
        let mut r = || draw(&mut state);
        let s = EqP1aSettings {
            low_frequency: (r() * 4.0) as usize,
            low_boost: 10.0 * r(),
            low_atten: 10.0 * r(),
            high_frequency: (r() * 7.0) as usize,
            high_boost: 10.0 * r(),
            bandwidth: 10.0 * r(),
            atten_select: (r() * 3.0) as usize,
            high_atten: 10.0 * r(),
            in_circuit: r() > 0.1,
        };
        let mut n = Network::new(EQP.0, EQP.1, EQP.2);
        eqp(&s, [1.0; 3], &mut n);
        let w = worst(&n);
        assert!(w < 0.3, "{s:?}: {w}");
        most = most.max(w);
        let m = Meq5Settings {
            low_frequency: (r() * 5.0) as usize,
            low_peak: 10.0 * r(),
            mid_frequency: (r() * 11.0) as usize,
            mid_dip: 10.0 * r(),
            high_frequency: (r() * 5.0) as usize,
            high_peak: 10.0 * r(),
            in_circuit: r() > 0.1,
        };
        let mut n = Network::new(MEQ.0, MEQ.1, MEQ.2);
        meq(&m, [1.0; 3], &mut n);
        let w = worst(&n);
        assert!(w < 0.3, "{m:?}: {w}");
        most = most.max(w);
    }
    eprintln!("worst over 80 settings: {most:.3} dB");
}

/// A prewarp makes the network's response exact at the frequency asked (a sharp resonance near the rate's half, which
/// the plain trapezoid moves down), and leaves the default as it was
#[test]
fn a_prewarp_makes_a_resonance_exact() {
    // A series L into a C with a load across it: a resonance at 12 kHz
    let l = 1e-3;
    let f0 = 12000.0;
    let w0 = 2.0 * std::f64::consts::PI * f0;
    let c = 1.0 / (l * w0 * w0);
    let mut net = Network::new(3, 1, 2);
    net.add(1, 2, Part::L(l));
    net.add(2, 0, Part::C(c));
    net.add(2, 0, Part::R(1000.0));
    let (re, im) = net.response(f0);
    let analog = (re * re + im * im).sqrt();
    let mut plain = NetworkFilter::new(48000.0);
    plain.set(&net);
    let mut warped = NetworkFilter::new(48000.0).with_prewarp(f0);
    warped.set(&net);
    let (at_plain, at_warped) = (plain.magnitude(f0), warped.magnitude(f0));
    eprintln!("at {f0} Hz: analog {analog:.3}, plain {at_plain:.3}, prewarped {at_warped:.3}");
    assert!((at_warped / analog - 1.0).abs() < 0.01, "{at_warped} {analog}");
    assert!((at_plain / analog - 1.0).abs() > 0.05, "the plain one is off: {at_plain} {analog}");
}
