//! The damper's landing thump: every release of a key gets its own noise (the audit's machine gun: the seed was per
//! key, so each thump of a key was identical), and the same sequence of releases renders the same bits.

use lm_modeling::SampleRate;
use lm_modeling::control::damper::{Damper, DamperParams};

const FS: f32 = 48_000.0;
const N: usize = 2_400;

/// Lift the key, land it again, and render the thump of that landing.
fn release_thump(d: &mut Damper) -> Vec<f32> {
    d.set_target(0.0);
    assert!(d.set_target(1.0), "the felt lands when the key comes back up to the string");
    (0..N).map(|_| d.thump_sample()).collect()
}

fn damper(key: u8) -> Damper {
    Damper::new(key, &DamperParams::default(), SampleRate::new(FS), 220.0)
}

/// A fixed sequence of releases of two keys, rendered end to end.
fn sequence() -> Vec<f32> {
    let mut a = damper(60);
    let mut b = damper(61);
    let mut out = Vec::new();
    for _ in 0..3 {
        out.extend(release_thump(&mut a));
        out.extend(release_thump(&mut b));
    }
    out
}

#[test]
fn two_successive_releases_of_the_same_key_differ() {
    let mut d = damper(60);
    let first = release_thump(&mut d);
    let second = release_thump(&mut d);
    assert!(first.iter().any(|&x| x.abs() > 1e-6), "the thump is audible");
    assert_ne!(first, second, "a repeated note must not repeat its thump sample for sample");
}

#[test]
fn consecutive_thumps_are_not_just_a_scaled_copy() {
    // different noise, not the same noise at another level
    let mut d = damper(72);
    let first = release_thump(&mut d);
    let second = release_thump(&mut d);
    let peak = |v: &[f32]| v.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
    let (p1, p2) = (peak(&first), peak(&second));
    let scaled_same = first.iter().zip(&second).all(|(a, b)| (a * p2 - b * p1).abs() < 1e-6 * p1 * p2 + 1e-12);
    assert!(!scaled_same, "the two thumps are the same noise scaled");
}

#[test]
fn the_same_sequence_of_releases_renders_identically() {
    let a = sequence();
    let b = sequence();
    assert_eq!(a.len(), b.len());
    assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()), "deterministic across runs");
}

#[test]
fn different_keys_do_not_share_a_thump() {
    let mut a = damper(60);
    let mut b = damper(61);
    assert_ne!(release_thump(&mut a), release_thump(&mut b));
}
