//! The acoustic body and the mic stage never allocate while processing (docs 2.8).

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use lm_microfones::model::IDEAL_CARDIOID;
use lm_modeling::acoustic::{AcousticBody, MicPlacement, MicStage, MicStageParams, presets, standard_zones};
use lm_modeling::rate::{MAX_MICS, MAX_ZONES};
use lm_modeling::{Acoustic, Body, SampleRate, Stage};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn body_and_mics_do_not_allocate() {
    let rate = SampleRate::new(48_000.0);
    let mut body = AcousticBody::new(&presets::CLASSICAL_GUITAR, rate);
    let params = MicStageParams {
        mics: [
            Some(MicPlacement { model: &IDEAL_CARDIOID, setting: 0, distance_m: 0.3, angle_rad: 0.0 }),
            Some(MicPlacement { model: &IDEAL_CARDIOID, setting: 0, distance_m: 0.5, angle_rad: 0.7 }),
            None,
            None,
        ],
        zones: standard_zones(0.08),
    };
    let mut mics = MicStage::new(&params, rate);
    let x: Vec<f32> = (0..700).map(|i| ((i * 7) % 13) as f32 / 13.0 - 0.5).collect();
    let mut zones = vec![[0.0f32; MAX_ZONES]; 700];
    let mut out = vec![[0.0f32; MAX_MICS]; 700];
    assert_no_alloc(|| {
        body.process_block(&x, &mut zones);
        mics.process_block(&zones, &mut out);
        body.retune(&presets::DOUBLE_BASS, rate);
        body.reset();
        mics.reset();
    });
    assert!(out.iter().all(|o| o[0].is_finite() && o[1].is_finite()));
}
