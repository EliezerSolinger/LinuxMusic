//! The strip's plugged units (`strip_units::PLUGS`) allocate nothing when played, nor when the controls move or the
//! model is switched to them

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use lm_dsp::channel_strip::{ChannelStrip, InsertPoint, StripSettings};
use lm_dsp::dynamics::{CompressorModel, CompressorSettings, CompressorSpeed};
use lm_dsp::gain_stage::GainModel;
use lm_dsp::math::sinf;
use lm_dsp::strip_units::PLUGS;
use lm_dsp::tolerance::ChannelTolerance;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn a_plugged_unit_plays_and_is_set_without_allocating() {
    for plug in PLUGS.iter() {
        let mut strip = ChannelStrip::new(48_000.0);
        let mut frames = vec![[0.0f32; 2]; 256];
        for b in 0..60 {
            for (n, f) in frames.iter_mut().enumerate() {
                let v = 0.4 * sinf((b * 256 + n) as f32 * 0.03);
                *f = [v, 0.8 * v];
            }
            let s = StripSettings {
                drive: GainModel::Flat,
                compressor: CompressorSettings {
                    // (the model changes from the SSL's to the unit's at block 10: switching allocates nothing)
                    model: if b < 10 { CompressorModel::Ssl } else { plug.model },
                    amount: 0.3 + 0.01 * b as f32,
                    ratio: 0.1 + 0.014 * b as f32,
                    speed: CompressorSpeed::Norm,
                    release: 0.5,
                    fast: false,
                },
                ..StripSettings::default()
            };
            assert_no_alloc(|| {
                strip.process(&mut frames, &s, true, &ChannelTolerance::NONE, InsertPoint::PostEq, None);
            });
            assert!(frames.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
        }
    }
}

/// Every one of the nine models in turn, each switch while playing (a reset of the unit it goes to), the controls moving
#[test]
fn switching_through_every_model_while_playing_allocates_nothing() {
    let mut strip = ChannelStrip::new(48_000.0);
    let mut frames = vec![[0.0f32; 2]; 256];
    for b in 0..90 {
        for (n, f) in frames.iter_mut().enumerate() {
            let v = 0.4 * sinf((b * 256 + n) as f32 * 0.03);
            *f = [v, 0.8 * v];
        }
        let s = StripSettings {
            drive: GainModel::Flat,
            compressor: CompressorSettings {
                model: CompressorModel::DISPLAY_ORDER[b / 4 % CompressorModel::DISPLAY_ORDER.len()],
                amount: 0.3 + 0.005 * b as f32,
                ratio: 0.2 + 0.007 * b as f32,
                speed: [CompressorSpeed::Fast, CompressorSpeed::Norm, CompressorSpeed::Slow][b / 3 % 3],
                release: 0.2 + 0.008 * b as f32,
                fast: b % 7 == 0,
            },
            ..StripSettings::default()
        };
        assert_no_alloc(|| {
            strip.process(&mut frames, &s, true, &ChannelTolerance::NONE, InsertPoint::PostEq, None);
        });
        assert!(frames.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
    }
}
