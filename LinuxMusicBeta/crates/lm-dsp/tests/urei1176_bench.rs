//! What a 1176LN costs (not a test: `cargo test --release --test urei1176_bench -- --ignored --nocapture`)

#![allow(clippy::print_stderr)]

use lm_dsp::analog::urei1176::{Urei1176, Urei1176Settings};
use lm_dsp::math::sin;

fn best(mut run: impl FnMut() -> f64) -> f64 {
    (0..5).map(|_| run()).fold(f64::MAX, f64::min)
}

#[test]
#[ignore]
fn cost() {
    let rate = 48000.0;
    let n = 48000;
    for channels in [1, 2] {
        for economy in [false, true] {
            let mut u = Urei1176::new(rate, None, channels);
            u.set(&Urei1176Settings { input: 40.0, output: 30.0, economy, ..Default::default() });
            let us = best(|| {
                let t = std::time::Instant::now();
                for i in 0..n {
                    let x = (0.1 * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate)) as f32;
                    let mut f = [x, x];
                    u.process(&mut f[..channels]);
                }
                t.elapsed().as_secs_f64() * 1e6 / n as f64
            });
            eprintln!(
                "{channels} channel(s), economy {economy}: {us:.3} us per sample, {:.1} % of a core at 48 kHz (GR {:.1} dB)",
                us * rate / 1e4,
                u.reduction(0)
            );
        }
    }
    let t = std::time::Instant::now();
    let _ = Urei1176::new(rate, Some(7), 2);
    eprintln!("a stereo pair built (both engines, calibrated) in {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
}
