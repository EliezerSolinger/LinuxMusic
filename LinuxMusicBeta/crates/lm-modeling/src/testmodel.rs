//! One test model for the preset and golden machinery: a single "string" (the impulse test stages) whose level
//! and tail come from the resolved preset, so any change to a component, a variation or a control changes the
//! sound and the golden notices. Not an instrument.

use crate::chain::test_stages::{Hit, ImpulseParams, TestChain};
use crate::chain::{ChainOps, ChainParams};
use crate::components::*;
use crate::golden::{Phrase, PhraseEvent, render_phrase};
use crate::model_preset::{ControlSpec, ModelPreset, Pick, Tuned};
use crate::preset::Resolve;
use crate::rate::SampleRate;
use crate::stage::{NoParams, SumParams};
use crate::{Controls, Family};

/// The test model: aged-strings bass with a Precision-like pickup.
pub static TEST_MODEL: ModelPreset = ModelPreset {
    maker: "LinuxMusic test",
    year: 1960,
    blurb: "Plumbing test model, not an instrument.",
    strings: Pick::Use(&ROUNDWOUND_NICKEL_045_105),
    pickups: Pick::Use(&PRECISION_RIG),
    body: Pick::Use(&BODY_SOLID_ALDER_BASS),
    neck: Pick::Use(&NECK_MAPLE_BASS_34_20),
    bridge: Pick::Use(&BRIDGE_FENDER_BASS_STEEL),
    controls: Some(ControlSpec::ELECTRIC),
    revision: 2,
    ..ModelPreset::root("test.model", "Test model", Family::Bass)
};

/// A variation: flatwounds, with an own "dead" preset for the strings control.
pub static TEST_MODEL_FLAT: ModelPreset = ModelPreset {
    strings: Pick::Use(&FLATWOUND_SS),
    strings_old: Pick::Use(&ROUNDWOUND_NICKEL_DEAD),
    revision: 2,
    ..ModelPreset::over("test.model-flat", "Test model, flatwounds", &TEST_MODEL)
};

/// Build the chain for a tuned block: level from the pickup (inductance and gain), tail from the HF decay.
pub fn build(t: &Tuned, rate: SampleRate) -> TestChain {
    let mut level = 0.0;
    for (i, p) in t.params.pickups.used().iter().enumerate() {
        level += t.pickup_gain[i] * libm::sqrtf(p.def.inductance_h / 3.0);
    }
    let feedback = (0.2 + 0.1 * t.params.strings.t60_high_s).clamp(0.0, 0.85);
    let level = level * t.params.strings.tension_n / 180.0 * libm::sqrtf(t.tone_hz / 20_000.0);
    TestChain::new(
        &ChainParams {
            elements: 1,
            exciter: ImpulseParams { scale: level },
            resonator: NoParams,
            coupling: SumParams { weight: 1.0, feedback_gain: feedback },
            body: NoParams,
            pickup: NoParams,
            acoustic: NoParams,
        },
        rate,
    )
}

/// The fixed phrase of the golden: four notes of different velocity and a release.
pub fn phrase(rate_hz: f32) -> Phrase<Hit> {
    let step = (rate_hz * 0.25) as usize;
    let on =
        |i: usize, hz: f32, velocity: f32| (i * step, PhraseEvent::On { element: 0, hz, gesture: Hit { velocity } });
    Phrase {
        events: vec![
            on(0, 41.2, 0.9),
            on(1, 55.0, 0.5),
            on(2, 82.4, 0.7),
            on(3, 110.0, 0.3),
            (3 * step + step / 2, PhraseEvent::Off { element: 0, velocity: 0.2 }),
        ],
        frames: 4 * step + step / 2,
    }
}

/// Resolve, tune, build and render the golden phrase at 48 kHz.
pub fn render_golden(model: &'static ModelPreset, controls: &Controls) -> Vec<f32> {
    let rate = SampleRate::new(48_000.0);
    let tuned = model.try_resolve().expect("the test model resolves").tuned(controls);
    let mut chain = build(&tuned, rate);
    assert_eq!(chain.elements(), 1);
    render_phrase(&mut chain, &phrase(48_000.0), 128)
}
