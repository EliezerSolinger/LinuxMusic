//! CPU of the excitation point's kernel (`cargo test -p lm-modeling --release --test kernel_cpu -- --ignored --nocapture`).
//! The contact exciters read the point's field and inject a force at it on every sample while they touch the string.

use lm_modeling::SampleRate;
use lm_modeling::resonate::{StringParams, TuningGrid, Waveguide};
use lm_modeling::stage::{Resonator, Stage};
use std::time::Instant;

fn string() -> Waveguide {
    let p = StringParams {
        pitch_hz: 82.41,
        inharmonicity: 1.2e-4,
        sections: 4,
        excite_pos: 0.09,
        length_m: 0.864,
        min_pitch_hz: 30.0,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    };
    Waveguide::new(&p, SampleRate::new(48_000.0))
}

/// Nanoseconds per sample: the contact state read and a force injected on every sample (a pad or a pick in contact),
/// and a glide (the kernel's position moving every sample).
fn ns_per_sample(glide: bool) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..7 {
        let mut w = string();
        let n = 480_000;
        let t = Instant::now();
        let mut acc = 0.0f32;
        for i in 0..n {
            if glide && i % 48_000 == 0 {
                w.set_pitch(82.41 * if (i / 48_000) % 2 == 0 { 0.97 } else { 1.0 });
            }
            let s = w.contact_state();
            acc += w
                .tick(0.001 * (s.free_velocity - 0.5 * s.coupling).sin() + if i % 4_800 == 0 { 0.5 } else { 0.0 })
                .bridge_force;
        }
        std::hint::black_box(acc);
        best = best.min(t.elapsed().as_secs_f64() * 1e9 / n as f64);
    }
    best
}

#[test]
#[ignore]
fn kernel_cpu() {
    println!("contact every sample: {:.1} ns/sample", ns_per_sample(false));
    println!("contact + glides:     {:.1} ns/sample", ns_per_sample(true));
}
