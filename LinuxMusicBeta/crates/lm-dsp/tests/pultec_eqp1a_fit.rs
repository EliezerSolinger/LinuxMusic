//! Makes `src/analog/pultec_eqp1a_fit.rs` from the reference circuit (not a test: `LM_FIT=1 cargo test --release
//! --test pultec_eqp1a_fit -- --ignored --nocapture`): the amplifier's gain and the rest of the circuit's response
//! with the equalizer flat, once the passive network's own (its equations) is divided out, fitted as one section;
//! the amplifier's soft clip fitted to its THD.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::network::Network;
use lm_dsp::analog::pultec_eqp1a::{EqP1aCircuit, EqP1aSettings, NETWORK_SHAPE, measure, network};
use lm_dsp::analog::sections::{Section, fit};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{cos, exp, log, log10, pow, sin};

/// The rate the equations run at (twice 48 kHz)
const RATE: f64 = 96000.0;

fn frequencies() -> Vec<f64> {
    (0..56).map(|k| 20.0 * pow(2000.0, k as f64 / 55.0)).collect()
}

fn thd(y: &[f64], rate: f64) -> f64 {
    let h = |k: f64| {
        let (mut s, mut c) = (0.0, 0.0);
        for (i, v) in y.iter().enumerate() {
            let ph = 2.0 * std::f64::consts::PI * 1000.0 * k * i as f64 / rate;
            s += v * sin(ph);
            c += v * cos(ph);
        }
        (s * s + c * c).sqrt()
    };
    let f = h(1.0);
    (2..8).map(|k| h(k as f64)).map(|v| v * v).sum::<f64>().sqrt() / f
}

#[test]
#[ignore]
fn make() {
    if std::env::var_os("LM_FIT").is_none() {
        return;
    }
    let f = frequencies();
    let flat = EqP1aSettings::default();
    let circuit = measure(&flat, &f);
    // The network alone, as it plays (its digital biquads)
    let (nodes, input, output) = NETWORK_SHAPE;
    let mut n = Network::new(nodes, input, output);
    network(&flat, [1.0; 3], &mut n);
    let (b, count) = n.biquads(RATE);
    let rest: Vec<f64> = f
        .iter()
        .zip(&circuit)
        .map(|(x, c)| c - 20.0 * log10(b[..count].iter().map(|b| b.magnitude(*x, RATE)).product::<f64>()))
        .collect();
    let at_1k = {
        let i = f.iter().position(|x| *x >= 1000.0).unwrap();
        rest[i - 1] + (rest[i] - rest[i - 1]) * (log(1000.0) - log(f[i - 1])) / (log(f[i]) - log(f[i - 1]))
    };
    let relative: Vec<f64> = rest.iter().map(|r| r - at_1k).collect();
    // (fitted in the audio band only: above it the section would chase the transformers' droop with roots near
    // Nyquist, which move with the rate)
    let band: Vec<usize> = (0..f.len()).filter(|&i| f[i] <= 20000.0).collect();
    let fb: Vec<f64> = band.iter().map(|&i| f[i]).collect();
    let rb: Vec<f64> = band.iter().map(|&i| relative[i]).collect();
    let (base, err) = fit(&fb, &rb, Section::FLAT, RATE);
    for rate in [88200.0, 96000.0, 192000.0] {
        let b = base.biquad(rate);
        eprintln!(
            "base at {rate}: {:?}",
            fb.iter().step_by(8).map(|x| 20.0 * log10(b.magnitude(*x, rate))).collect::<Vec<_>>()
        );
    }
    eprintln!("amplifier {at_1k:.3} dB at 1 kHz; the rest {relative:.2?}; fitted {base:?} rms {err:.3} dB");
    // The soft clip: the circuit's THD at 1 kHz, +20 to +30 dBu
    let rate = 48000.0;
    let levels = [20.0, 24.0, 27.0, 30.0];
    let circuit: Vec<f64> = levels
        .iter()
        .map(|dbu| {
            let mut u = EqP1aCircuit::new(rate, None, 1);
            let a = 0.7746 * 2f64.sqrt() * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT);
            let y: Vec<f64> = (0..24000)
                .map(|i| {
                    let mut f = [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate)) as f32];
                    u.process(&mut f);
                    f64::from(f[0])
                })
                .collect();
            thd(&y[12000..], rate)
        })
        .collect();
    let model = |volts: f64, order: f64| -> Vec<f64> {
        levels
            .iter()
            .map(|dbu| {
                let a = 0.7746 * 2f64.sqrt() * pow(10.0, dbu / 20.0);
                let y: Vec<f64> = (0..4800)
                    .map(|i| {
                        let x = a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate);
                        x / exp(log(1.0 + pow((x / volts).abs(), order)) / order)
                    })
                    .collect();
                thd(&y, rate)
            })
            .collect()
    };
    let mut best = (f64::MAX, 30.0, 8.0);
    for v in (100..800).map(|k| k as f64 * 0.1) {
        for order in [2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 16.0] {
            let m = model(v, order);
            let e: f64 = m
                .iter()
                .zip(&circuit)
                .map(|(a, b)| {
                    let d = log10(a.max(1e-9)) - log10(b.max(1e-9));
                    d * d
                })
                .sum();
            if e < best.0 {
                best = (e, v, order);
            }
        }
    }
    eprintln!("THD circuit {circuit:?}, model {:?} (V {:.1}, N {})", model(best.1, best.2), best.1, best.2);
    let text = format!(
        "//! The Pultec EQP-1A's equations' measured parts, from its reference circuit (made by\n\
         //! `tests/pultec_eqp1a_fit.rs` with `LM_FIT=1`: do not edit).\n\nuse super::sections::Section;\n\n\
         /// The amplifier's gain (the circuit's over the passive network's, at 1 kHz with the equalizer flat)\npub const AMP_GAIN: f64 = {:.6};\n\
         /// The rest of the circuit's response (the transformers', the amplifier's), as one section\npub const BASE: Section = Section {{ gain_db: {:.4}, fz: {:.3}, qz: {:.5}, fp: {:.3}, qp: {:.5} }};\n\
         /// The amplifier's soft clip (fitted to the circuit's THD at 1 kHz, +20 to +30 dBu)\npub const CLIP_VOLTS: f64 = {:.1};\npub const CLIP_ORDER: f64 = {:.1};\n",
        pow(10.0, at_1k / 20.0),
        base.gain_db,
        base.fz,
        base.qz,
        base.fp,
        base.qp,
        best.1,
        best.2
    );
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/pultec_eqp1a_fit.rs"), text).unwrap();
}
