//! Per-mic CPU cost of the engine: nanoseconds per sample at 48 kHz, 256-frame blocks, for every model and setting
//! (the budget of microphone-simulation.md 5.5). Each mic hears a direct arrival and one image, so the proximity
//! filter, the band gains, the on-axis response and the electronics all run.
//!
//! Run: `cargo run --release -p lm-microfones --example mic_cpu`

use lm_microfones::{Arrival, MicEngine, N_BANDS, SampleRate, models};
use std::time::Instant;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
const SECONDS: usize = 10;

fn main() {
    // one fixed pseudo-random band signal per band, reused by every timed block
    let mut seed = 0x9e37_79b9_u32;
    let src: Vec<Vec<f32>> = (0..N_BANDS)
        .map(|b| {
            (0..BLOCK)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    0.05 / (b as f32 + 1.0) * (seed as f32 / u32::MAX as f32 - 0.5)
                })
                .collect()
        })
        .collect();
    let bands: [&[f32]; N_BANDS] = core::array::from_fn(|b| &src[b][..]);
    let arrivals = [
        Arrival::direct(1.0, [0.0, 1.0, 0.0]),
        Arrival { delay_s: 0.02, gain: 0.2, dir: [-1.0, 0.0, 0.0], bands: [0.9; N_BANDS] },
    ];
    let blocks = FS as usize * SECONDS / BLOCK;
    println!("{:<22} {:<14} {:>12}", "model", "setting", "ns/sample");
    for model in models::all() {
        for (si, setting) in model.settings.iter().enumerate() {
            let mut e = MicEngine::new(model, si as u8, SampleRate::new(FS));
            e.set_axis([0.0, 1.0, 0.0]);
            let mut out = vec![0.0f32; BLOCK];
            for _ in 0..50 {
                e.process(&bands, &arrivals, &mut out);
            }
            let t = Instant::now();
            for _ in 0..blocks {
                e.process(&bands, &arrivals, &mut out);
                std::hint::black_box(&out);
            }
            let ns = t.elapsed().as_nanos() as f64 / (blocks * BLOCK) as f64;
            println!("{:<22} {:<14} {:>12.1}", model.id, setting.name, ns);
        }
    }
}
