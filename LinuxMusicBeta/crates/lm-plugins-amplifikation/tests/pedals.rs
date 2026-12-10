//! The Kuassa pedals: the plugin contract for each, and that each is the amp fixed on its channel

mod clean {
    lm_plugin::contract_tests!(lm_plugins_amplifikation::pedals::CLEAN, "kuassa-clean");
}
mod rhythm {
    lm_plugin::contract_tests!(lm_plugins_amplifikation::pedals::RHYTHM, "kuassa-rhythm");
}
mod lead {
    lm_plugin::contract_tests!(lm_plugins_amplifikation::pedals::LEAD, "kuassa-lead");
}

use lm_plugin::testing::{Bench, test_input, test_resources};
use lm_plugin::{BuildContext, Descriptor, Registry};
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

const RATE: u32 = 48_000;

/// What @p d renders for the shared test input, with @p fields (the amp's `channel` or none)
fn render(d: &'static Descriptor, fields: &[(&str, &str)]) -> Vec<Vec<f32>> {
    let mut state = Value::empty_object().with(PARAMS_KEY, Value::empty_object());
    for (k, v) in fields {
        state = state.with(k, Value::text(*v));
    }
    let registry = Registry::new(&[d]).unwrap();
    let complete = registry.complete(d.id, &state).unwrap();
    let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
    let spec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let p = registry.build(d.id, &complete, &cx).unwrap();
    Bench::effect(p, spec, 2, 0, test_input).render(8000, 100, &[], true)
}

/// Each pedal sounds exactly as the amp on its channel
#[test]
fn each_pedal_is_the_amp_on_its_channel() {
    use lm_plugins_amplifikation::{DESCRIPTOR, pedals};
    for (pedal, channel) in [(&pedals::CLEAN, "clean"), (&pedals::RHYTHM, "rhythm"), (&pedals::LEAD, "lead")] {
        let a = render(&DESCRIPTOR, &[("channel", channel)]);
        let b = render(pedal, &[]);
        assert!(b[0][3000..].iter().any(|x| x.abs() > 0.01), "{channel}: silent");
        assert_eq!(a, b, "{channel}");
    }
    // and the three differ from each other
    let (c, r) = (render(&pedals::CLEAN, &[]), render(&pedals::RHYTHM, &[]));
    assert_ne!(c, r);
}
