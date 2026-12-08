//! What an LA-2A costs (not a test: `cargo test --release --test la2a_bench -- --ignored --nocapture`)

#![allow(clippy::print_stderr)]

use lm_dsp::analog::la2a::{AUDIO_NETLIST, La2a, La2aSettings, SIDECHAIN_NETLIST};
use lm_dsp::analog::t4::T4Params;
use lm_dsp::circuit::Circuit;
use lm_dsp::math::sin;

fn best(mut run: impl FnMut() -> f64) -> f64 {
    (0..5).map(|_| run()).fold(f64::MAX, f64::min)
}

/// For a profiler: runs the circuit mode for a while
#[test]
#[ignore]
fn run_long() {
    let rate = 48000.0;
    let mut l = La2a::new(rate, T4Params::REFERENCE, None, 1);
    l.set(&La2aSettings { gain: 50.0, peak_reduction: 60.0, ..Default::default() });
    for i in 0..48000 * 20 {
        let mut f = [(0.1 * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate)) as f32];
        l.process(&mut f);
    }
}

#[test]
#[ignore]
fn cost() {
    let rate = 48000.0;
    let n = 48000;
    for economy in [false, true] {
        let mut l = La2a::new(rate, T4Params::REFERENCE, None, 1);
        l.set(&La2aSettings { gain: 50.0, peak_reduction: 60.0, economy, ..Default::default() });
        let us = best(|| {
            let t = std::time::Instant::now();
            for i in 0..n {
                let mut f = [(0.1 * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate)) as f32];
                l.process(&mut f);
            }
            t.elapsed().as_secs_f64() * 1e6 / n as f64
        });
        eprintln!(
            "economy {economy}: {us:.3} us per sample, {:.1} % of a core per mono unit at 48 kHz",
            us * rate / 1e4
        );
    }
    for (name, text, r) in [("audio at 96k", AUDIO_NETLIST, 96000.0), ("sidechain at 48k", SIDECHAIN_NETLIST, 48000.0)]
    {
        let mut c = Circuit::from_text(text, r).unwrap();
        let mut out = vec![0.0; c.probes()];
        let us = best(|| {
            let t = std::time::Instant::now();
            for i in 0..n {
                c.step(&[0.05 * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / r)], &mut out);
            }
            t.elapsed().as_secs_f64() * 1e6 / n as f64
        });
        eprintln!("{name}: {us:.3} us per step, {} iterations last, {} restarts", c.iterations, c.restarts);
        let mut c = Circuit::from_text(text, r).unwrap();
        c.linearize();
        let lin = best(|| {
            let t = std::time::Instant::now();
            for i in 0..n {
                c.step(&[0.05 * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / r)], &mut out);
            }
            t.elapsed().as_secs_f64() * 1e6 / n as f64
        });
        eprintln!("{name} linearized: {lin:.3} us per step; {}", c.shape());
    }
}
