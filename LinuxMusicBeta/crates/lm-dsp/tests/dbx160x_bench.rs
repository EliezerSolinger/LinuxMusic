//! What a dbx 160X costs (not a test: `cargo test --release --test dbx160x_bench -- --ignored --nocapture`)

#![allow(clippy::print_stderr)]

use lm_dsp::analog::dbx160x::{Dbx160x, Dbx160xSettings};
use lm_dsp::math::sin;

#[test]
#[ignore]
fn cost() {
    let rate = 48000.0;
    let n = 48000;
    for economy in [false, true] {
        let mut u = Dbx160x::new(rate, None, 1);
        u.set(&Dbx160xSettings { economy, ..Default::default() });
        let us = (0..3)
            .map(|_| {
                let t = std::time::Instant::now();
                for i in 0..n {
                    let mut f = [(0.5 * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate)) as f32];
                    u.process(&mut f);
                }
                t.elapsed().as_secs_f64() * 1e6 / n as f64
            })
            .fold(f64::MAX, f64::min);
        eprintln!("economy {economy}: {us:.3} us per sample, {:.1} % of a core at 48 kHz (GR {:.1} dB)", us * rate / 1e4, u.reduction(0));
    }
}
