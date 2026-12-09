//! What a Fairchild 670 costs (not a test: `cargo test --release --test fairchild670_bench -- --ignored --nocapture`)

#![allow(clippy::print_stderr)]

use lm_dsp::analog::fairchild670::{Fairchild670, Fairchild670Settings};
use lm_dsp::math::sin;

#[test]
#[ignore]
fn cost() {
    let rate = 48000.0;
    let n = 48000;
    for channels in [1, 2] {
        for economy in [false, true] {
            let mut u = Fairchild670::new(rate, None, channels);
            u.set(&Fairchild670Settings { economy, ..Default::default() });
            let us = (0..3)
                .map(|_| {
                    let t = std::time::Instant::now();
                    for i in 0..n {
                        let x = (0.5 * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate)) as f32;
                        let mut f = [x, x];
                        u.process(&mut f[..channels]);
                    }
                    t.elapsed().as_secs_f64() * 1e6 / n as f64
                })
                .fold(f64::MAX, f64::min);
            eprintln!(
                "{channels} channel(s), economy {economy}: {us:.3} us per sample, {:.1} % of a core at 48 kHz (GR {:.1} dB)",
                us * rate / 1e4,
                u.reduction(0)
            );
        }
    }
    let t = std::time::Instant::now();
    let _ = Fairchild670::new(rate, Some(3), 2);
    eprintln!("a unit built (both engines) in {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
}
