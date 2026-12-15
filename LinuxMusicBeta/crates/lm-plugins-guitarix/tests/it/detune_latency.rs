//! The Detune (`gx-smbpitchshift`) reports the delay it really has, for each of its three latency settings: the delay
//! of a noise burst through it at no shift and all wet, found by correlation, equals `Processor::latency`.

use lm_plugin::testing::Bench;
use lm_plugin::{BuildContext, Registry, ResourceView};
use lm_plugins_guitarix::ALL;
use lm_render::ProcessSpec;
use lm_state::{PARAMS_KEY, Value};

fn noise(frame: u64, _ch: usize, _rate: u32) -> f32 {
    let mut x = frame.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(0x1234_5678_9abc_def1);
    x ^= x >> 31;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 29;
    0.3 * (((x >> 40) as f32 / (1u64 << 23) as f32) - 1.0)
}

/// (reported, measured) at `rate`, for a latency setting
fn delays(rate: u32, setting: &str) -> (usize, usize) {
    let d = ALL.iter().find(|(u, _)| *u == "smbPitchShift").unwrap().1;
    let registry = Registry::new(&[d]).unwrap();
    let schema = d.schema();
    let field = schema.fields.iter().find(|f| f.key.contains("atency")).expect("the latency field").key;
    let params = Value::empty_object()
        .with("smbPitchShift_wet", Value::real(100.0).unwrap())
        .with("smbPitchShift_dry", Value::real(0.0).unwrap());
    let state = registry.defaults(d.id).unwrap().with(PARAMS_KEY, params).with(field, Value::text(setting));
    let state = registry.complete(d.id, &state).unwrap();
    let spec = ProcessSpec { sample_rate: rate, max_block: 256 };
    let resources = ResourceView::new();
    let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
    let p = registry.build(d.id, &state, &cx).unwrap();
    let reported = p.latency() as usize;
    let total = 120_000;
    let out = Bench::effect(p, spec, 2, 0, noise).render(total, 256, &[], false);
    let input: Vec<f32> = (0..total as u64).map(|f| noise(f, 0, rate)).collect();
    let (n, from) = (6_000, 30_000);
    let mut best = (0usize, f64::MIN);
    for lag in 0..14_000 {
        let acc: f64 = (0..n).map(|i| f64::from(input[from + i - lag]) * f64::from(out[0][from + i])).sum();
        if acc > best.1 {
            best = (lag, acc);
        }
    }
    (reported, best.0)
}

#[test]
fn each_latency_setting_reports_its_measured_delay() {
    let d = ALL.iter().find(|(u, _)| *u == "smbPitchShift").unwrap().1;
    let field = d.schema().fields.iter().find(|f| f.key.contains("atency")).unwrap().clone();
    let lm_state::FieldKind::Choice(choices) = field.kind else { panic!("a choice") };
    for rate in [48_000, 44_100, 96_000] {
        for setting in choices {
            let (reported, measured) = delays(rate, setting);
            println!("detune {rate} Hz {setting}: reported {reported}, measured {measured}");
            assert_eq!(reported, measured, "{setting} at {rate}");
        }
    }
}
