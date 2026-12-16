//! The latency every plugin of the program reports (frames and ms), at 48 kHz stereo, default state:
//! `cargo test --release -p lm-session --test it plugin_latency -- --ignored --nocapture`

use lm_plugin::testing::test_resources;
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use lm_state::Value;

const RATE: u32 = 48_000;

#[test]
#[ignore]
fn plugin_latency() {
    let descriptors = lm_session::internal_descriptors();
    let registry = Registry::new(&descriptors).unwrap();
    let mut rows: Vec<(u32, String)> = Vec::new();
    for d in &descriptors {
        let Ok(complete) = registry.complete(d.id, &Value::empty_object()) else { continue };
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let Ok(processor) = registry.build(d.id, &complete, &cx) else { continue };
        let l = processor.latency();
        if l > 0 {
            rows.push((l, d.id.to_string()));
        }
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    for (l, id) in &rows {
        eprintln!("LAT {l:6} frames {:7.2} ms {id}", f64::from(*l) / f64::from(RATE) * 1000.0);
    }
    eprintln!("LAT total {} plugins with latency", rows.len());
}
