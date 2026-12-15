//! The cost of the Gates Sta-Level's equations, stereo at 48 kHz, in percent of one core (best of five runs):
//! `cargo test --release -p lm-dsp --test gates_sta_level_bench -- --ignored --nocapture`
#![allow(clippy::print_stderr)]

use lm_dsp::analog::gates_sta_level::GatesStaLevel;
use std::time::Instant;

#[test]
#[ignore]
fn cost() {
    for low in [false, true] {
        let mut best = f64::MAX;
        for _ in 0..5 {
            let mut e = GatesStaLevel::with_low_latency(48000.0, Some(1), 2, low);
            let n = 48000 * 4;
            let t = Instant::now();
            let mut acc = 0.0f32;
            for i in 0..n {
                let x = 0.2 * ((i % 109) as f32 / 109.0 - 0.5);
                let mut f = [x, -x];
                e.process(&mut f);
                acc += f[0] + f[1];
            }
            assert!(acc.is_finite());
            best = best.min(100.0 * t.elapsed().as_secs_f64() / 4.0);
        }
        eprintln!("gates-sta-level stereo, low latency {low}: {best:.2} % of a core");
    }
}
