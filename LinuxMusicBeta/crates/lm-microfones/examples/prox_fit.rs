//! Fits, per measured setting, the near-field gradient constant `k_prox` and the capsule roll-off (corner `f0`, quality
//! `Q`) to the setting's own measured on-axis curves at 0.5 m and 1.25 m relative to 5 m (`PROX_*` of the Surrey
//! data, 80..500 Hz, 1 kHz referenced). The model is the engine's free-field one: near/far = `1 + (1 - a) Delta(j omega)`
//! with `Delta = G(r) - G(5 m)`, `G = (s^2 + wz s) / (s^2 + (w0/Q) s + w0^2)`, `a` the setting's nominal `a_ref`.
//!
//! Run: `cargo run --release -p lm-microfones --example prox_fit`. The printed `k f0 q` go into the
//! `surrey_setting!` calls of `src/models/mod.rs`.

use lm_microfones::models;
use lm_microfones::proximity::near_difference_analog;

/// The predicted near-minus-far curve (1 kHz referenced, dB) at `r` for the free-field path: the far-field table is
/// 1 on axis, the near-field add-on `1 + (1 - a) Delta_r(j omega)` is relative to 5 m (where Delta is zero).
fn predict(a: f32, k: f32, f0: f32, q: f32, r: f32, f: f32) -> f64 {
    let level = |hz: f32| {
        let omega = 2.0 * std::f64::consts::PI * f64::from(hz);
        let (dr, di) = near_difference_analog(k, r, f0, q, omega);
        let g = f64::from(1.0 - a);
        let (re, im) = (1.0 + g * dr, g * di);
        10.0 * (re * re + im * im).log10()
    };
    level(f) - level(1000.0)
}

fn main() {
    for model in models::all() {
        for s in model.settings.iter() {
            if s.prox_data.is_empty() {
                continue;
            }
            let a = s.a_ref;
            // the measured points at 80..500 Hz, per distance
            let mut data: Vec<(f32, f32, f64)> = Vec::new();
            for pc in s.prox_data {
                for p in pc.points.iter().filter(|p| p.hz >= 80.0 && p.hz <= 500.0) {
                    data.push((pc.r_m, p.hz, f64::from(p.db)));
                }
            }
            let mut best = (f64::MAX, 0.0f32, 0.0f32, 0.0f32);
            for fi in 0..90 {
                let f0 = 3.0f32 * (400.0f32 / 3.0).powf(fi as f32 / 89.0);
                for &q in &[0.5f32, 0.6, 0.707, 0.85, 1.0] {
                    for ki in 0..=80 {
                        let k = ki as f32 * 0.02;
                        let mut sse = 0.0;
                        for &(r, hz, want) in &data {
                            let d = predict(a, k, f0, q, r, hz) - want;
                            sse += d * d;
                        }
                        if sse < best.0 {
                            best = (sse, k, f0, q);
                        }
                    }
                }
            }
            let (sse, k, f0, q) = best;
            let mut worst = 0.0f64;
            for &(r, hz, want) in &data {
                worst = worst.max((predict(a, k, f0, q, r, hz) - want).abs());
            }
            println!(
                "{:<20} {:<14} k {:.2} f0 {:.1} q {:.2}  rms {:.3} dB  worst {:.2} dB  (points {})",
                model.id,
                s.name,
                k,
                f0,
                q,
                (sse / data.len() as f64).sqrt(),
                worst,
                data.len()
            );
        }
    }
}
