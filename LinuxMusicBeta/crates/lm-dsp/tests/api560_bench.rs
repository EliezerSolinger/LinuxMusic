//! The API 560's cost (percent of a core, stereo, 48 kHz): `cargo test --release -p lm-dsp --test api560_bench -- --ignored --nocapture`
#![allow(clippy::print_stderr)]

use lm_dsp::analog::api560::{Api560, Api560Settings};

#[test]
#[ignore]
fn cost() {
    let mut u = Api560::new(48000.0, Some(7), 2);
    let mut s = Api560Settings::default();
    for (k, b) in s.bands.iter_mut().enumerate() {
        *b = if k % 2 == 0 { 6.0 } else { -5.0 };
    }
    u.set(&s);
    let n = 48000 * 8;
    let mut best = f64::MAX;
    for _ in 0..5 {
        let t = std::time::Instant::now();
        let mut acc = 0.0f32;
        for i in 0..n {
            let x = ((i % 97) as f32 / 97.0 - 0.5) * 0.5;
            let mut f = [x, -x];
            u.process(&mut f);
            acc += f[0] + f[1];
        }
        std::hint::black_box(acc);
        best = best.min(100.0 * t.elapsed().as_secs_f64() / 8.0);
    }
    eprintln!("COST {best:.2} % of a core, stereo");
}
