//! A probe, not a test of record: each effect's delay at its defaults (the group delay between 300 Hz and 600 Hz of
//! a tone through it) beside the latency it reports. Run with `--nocapture` to read the table.

mod measure;

use lm_plugin::testing::test_resources;
use lm_plugin::{BuildContext, Registry};
use lm_render::ProcessSpec;
use measure::{NOMINAL, RATE, Signal, render};

fn phase(x: &[f32], hz: f32, from: usize) -> f64 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate().skip(from) {
        let p = f64::from(hz) * std::f64::consts::TAU * i as f64 / f64::from(RATE);
        s += f64::from(*v) * p.sin();
        c += f64::from(*v) * p.cos();
    }
    c.atan2(s)
}

#[test]
#[allow(clippy::print_stdout)]
fn the_delay_of_each_effect() {
    for d in lm_plugins_effects::ALL {
        let registry = Registry::new(&[d]).unwrap();
        let state = registry.defaults(d.id).unwrap();
        let complete = registry.complete(d.id, &state).unwrap();
        let resources = test_resources(registry.schemas(), &d.type_name(), &complete, RATE);
        let spec = ProcessSpec { sample_rate: RATE, max_block: 256 };
        let cx = BuildContext { spec, resources: &resources, channels: 2, offline: false };
        let reported = registry.build(d.id, &state, &cx).unwrap().latency();
        let (f1, f2) = (300.0f32, 600.0f32);
        let a = render(d, 2, &[], Signal { hz: f1, peak: NOMINAL * 0.1 }, 48_000);
        let b = render(d, 2, &[], Signal { hz: f2, peak: NOMINAL * 0.1 }, 48_000);
        // the group delay: minus the slope of the phase between the two tones
        let mut dp = phase(&b[0], f2, 24_000) - phase(&a[0], f1, 24_000);
        while dp > std::f64::consts::PI {
            dp -= std::f64::consts::TAU;
        }
        while dp < -std::f64::consts::PI {
            dp += std::f64::consts::TAU;
        }
        let delay = -dp / (std::f64::consts::TAU * f64::from(f2 - f1)) * f64::from(RATE);
        let level = measure::db(measure::tone(&a[0], f1, 24_000) / (NOMINAL * 0.1));
        println!("{:<22} reported {:>4}  measured {:>8.2} samples  gain {:>6.2} dB", d.id, reported, delay, level);
    }
}
