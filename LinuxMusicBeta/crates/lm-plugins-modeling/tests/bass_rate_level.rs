//! The string model's level does not depend on the sample rate (the contact and the fractional excitation point are
//! grid independent) and is monotonic in velocity: every key of the four strings, the three techniques.

use lm_plugin::Registry;
use lm_plugin::testing::{Bench, note_on};
use lm_plugins_modeling::bass::{DESCRIPTOR, build_instrument};
use lm_render::ProcessSpec;
use lm_state::Value;

const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

fn state(technique: &str) -> Value {
    let mut v = Value::empty_object();
    v = v.with("technique", Value::text(technique)).with("playing_noises", Value::text("clean"));
    Registry::new(&[&DESCRIPTOR]).expect("registry").complete("baixo-lm", &v).expect("complete")
}

fn level_db(st: &Value, key: u8, vel: f32, rate: u32) -> f64 {
    let spec = ProcessSpec { sample_rate: rate, max_block: 1024 };
    let i = build_instrument(st, &spec).expect("build");
    let mut b = Bench::instrument(Box::new(i), spec, 2, 1);
    let r = f64::from(rate);
    let out = b.render((0.8 * r) as usize, 256, &[note_on(0, 1, key, vel)], false);
    let x = &out[0][(0.1 * r) as usize..(0.6 * r) as usize];
    let ms = x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64;
    10.0 * ms.max(1e-24).log10()
}

#[test]
fn the_level_of_every_key_is_the_same_at_every_rate() {
    let mut worst = 0.0f64;
    let mut bad = Vec::new();
    for tech in ["finger", "pick", "slap"] {
        let st = state(tech);
        for key in 28..=63u8 {
            let l: Vec<f64> = RATES.iter().map(|&r| level_db(&st, key, 0.8, r)).collect();
            let spread = l.iter().cloned().fold(f64::MIN, f64::max) - l.iter().cloned().fold(f64::MAX, f64::min);
            worst = worst.max(spread);
            if spread > 1.0 {
                bad.push(format!("{tech} key {key}: {spread:.2} dB {l:.1?}"));
            }
        }
    }
    println!("worst spread {worst:.2} dB");
    assert!(bad.is_empty(), "levels differ between rates by more than 1 dB:\n{}", bad.join("\n"));
}

#[test]
fn every_key_is_louder_at_a_higher_velocity() {
    let mut bad = Vec::new();
    for tech in ["finger", "pick", "slap"] {
        let st = state(tech);
        for key in 28..=63u8 {
            for rate in [48_000u32] {
                let l: Vec<f64> = [0.3f32, 0.5, 0.7, 0.85, 1.0].iter().map(|&v| level_db(&st, key, v, rate)).collect();
                if l.windows(2).any(|w| w[1] <= w[0]) {
                    bad.push(format!("{tech} key {key} at {rate}: {l:.1?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "the level does not grow with velocity:\n{}", bad.join("\n"));
}
