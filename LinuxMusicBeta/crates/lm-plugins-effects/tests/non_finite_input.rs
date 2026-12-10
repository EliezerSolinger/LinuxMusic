//! A sample that is not a number never reaches an effect (`EffectProcessor` replaces it with silence), so a bad
//! upstream sample cannot poison a feedback memory: a NaN/infinity burst into a delay with feedback leaves the output
//! finite, and the effect recovers (the tail after the burst is the burst's silence, then the signal again)

use lm_plugin::testing::{Bench, test_resources};
use lm_plugin::{BuildContext, Registry};
use lm_plugins_effects::delay::DESCRIPTOR;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;

fn input(frame: u64, _c: usize, _rate: u32) -> f32 {
    match frame {
        1000..1100 => f32::NAN,
        1100..1150 => f32::INFINITY,
        1150..1200 => f32::NEG_INFINITY,
        _ => 0.25 * (frame as f32 * 0.05).sin(),
    }
}

#[test]
fn a_non_finite_burst_into_a_feedback_effect_leaves_the_output_finite_and_recovers() {
    let registry = Registry::new(&[&DESCRIPTOR]).unwrap();
    let mut params = Value::empty_object();
    for (k, v) in [("feedback", 0.8), ("delayTime", 0.01)] {
        params = params.with(k, Value::real(v).unwrap());
    }
    let state = Value::empty_object().with(PARAMS_KEY, params);
    let complete = registry.complete(DESCRIPTOR.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &DESCRIPTOR.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let processor = registry.build(DESCRIPTOR.id, &state, &cx).unwrap();
    let mut bench = Bench::effect(processor, spec, 2, 0, input);
    let out = bench.render(96_000, 256, &[], false);
    for (c, ch) in out.iter().enumerate() {
        assert!(ch.iter().all(|x| x.is_finite()), "channel {c} has a sample that is not finite");
        let tail = &ch[90_000..];
        assert!(tail.iter().all(|x| x.abs() < 4.0), "channel {c} did not settle");
    }
}
