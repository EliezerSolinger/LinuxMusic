//! What every effect of the program costs in real time (percent of one core, stereo, 48 kHz, default state, a saw input):
//! `cargo test --release -p lm-session --test it plugin_costs -- --ignored --nocapture`. A list, worst first, to choose what to optimize.

use std::time::Instant;

use lm_plugin::testing::{Bench, test_input, test_resources};
use lm_plugin::{BuildContext, PluginKind, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;

const RATE: u32 = 48_000;
const SECONDS: usize = 4;

#[test]
#[ignore]
fn plugin_costs() {
    let descriptors = lm_session::internal_descriptors();
    let registry = Registry::new(&descriptors).unwrap();
    let mut rows: Vec<(f64, String)> = Vec::new();
    for d in descriptors.iter().filter(|d| d.kind == PluginKind::Effect) {
        let Ok(complete) = registry.complete(d.id, &Value::empty_object()) else { continue };
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let Ok(processor) = registry.build(d.id, &complete, &cx) else { continue };
        let mut bench = Bench::effect(processor, spec, 2, 0, test_input);
        let frames = RATE as usize * SECONDS;
        let _ = bench.render(RATE as usize / 4, 256, &[], false);
        let t = Instant::now();
        let _ = bench.render(frames, 256, &[], false);
        let percent = 100.0 * t.elapsed().as_secs_f64() / SECONDS as f64;
        rows.push((percent, d.id.to_string()));
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (p, id) in &rows {
        eprintln!("COST {p:7.2} % {id}");
    }
}
