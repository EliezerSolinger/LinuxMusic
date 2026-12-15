//! Golden renders of the test model and its variation (docs 3.5). A deliberate sound change: bump the model's
//! `revision`, then run once with `LM_BLESS=1` and commit the files in `tests/golden/`.

use std::path::Path;

use lm_modeling::Controls;
use lm_modeling::golden::check_golden;
use lm_modeling::testmodel::{TEST_MODEL, TEST_MODEL_FLAT, render_golden};

fn dir() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden"))
}

fn check(model: &'static lm_modeling::ModelPreset, tag: &str, c: &Controls) {
    let x = render_golden(model, c);
    assert!(x.iter().any(|v| v.abs() > 1e-3), "{tag}: silence");
    let key = format!("{}.{tag}", model.key);
    if let Err(m) = check_golden(dir(), &key, model.revision, &x, 48_000.0) {
        panic!("{m}");
    }
}

#[test]
fn test_model_default_controls() {
    check(&TEST_MODEL, "default", &Controls::default());
}

#[test]
fn test_model_dead_strings_and_dark_tone() {
    check(&TEST_MODEL, "old-dark", &Controls { strings: 1.0, tone: 0.2, ..Controls::default() });
}

#[test]
fn test_variation_flatwounds_with_dead_preset() {
    check(&TEST_MODEL_FLAT, "default", &Controls::default());
    check(&TEST_MODEL_FLAT, "old", &Controls { strings: 1.0, ..Controls::default() });
}

#[test]
fn controls_and_variations_change_the_sound() {
    let a = render_golden(&TEST_MODEL, &Controls::default());
    let b = render_golden(&TEST_MODEL, &Controls { strings: 1.0, ..Controls::default() });
    let c = render_golden(&TEST_MODEL_FLAT, &Controls::default());
    assert_ne!(a, b);
    assert_ne!(a, c);
    assert_eq!(a, render_golden(&TEST_MODEL, &Controls::default()), "deterministic");
}
