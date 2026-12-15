//! What a BD-2 costs (not a test: `cargo test --release --test bd2_bench -- --ignored --nocapture`)

#![allow(clippy::print_stderr)]

use lm_dsp::analog::bd2::{Bd2, Bd2Settings};
use lm_dsp::math::sin;

fn best(mut run: impl FnMut() -> f64) -> f64 {
    (0..5).map(|_| run()).fold(f64::MAX, f64::min)
}

#[test]
#[ignore]
fn cost() {
    let rate = 48000.0;
    let n = 96000;
    for (gain, amp) in [(0.5, 0.01), (0.5, 0.1), (0.5, 0.6), (1.0, 0.1), (0.0, 0.1)] {
        let mut b = Bd2::new(rate);
        b.set(&Bd2Settings { gain, ..Default::default() });
        let us = best(|| {
            let t = std::time::Instant::now();
            for i in 0..n {
                let mut f = (amp * sin(2.0 * std::f64::consts::PI * 220.0 * i as f64 / rate)) as f32;
                b.process(&mut f);
            }
            t.elapsed().as_secs_f64() * 1e6
        });
        let core = us / (n as f64 / rate * 1e6);
        eprintln!("bd2 gain {gain} amp {amp}: {:.1} ns/sample, {:.2} % of a core per channel", us * 1e3 / n as f64, core * 100.0);
    }
}
