//! Makes `src/strip_units_fit_plugged.rs` (not a test: `LM_FIT=1 cargo test --release --test strip_units_fit_plugged --
//! --ignored --nocapture`): the make-up gain of the strip's variable-mu units (Gates Sta-Level, Altec 436C, RCA BA-6A), from
//! each unit settled on a sine at +4 dBu RMS: RATIO at every quarter, COMP at every twentieth, speed NORM, release at
//! its middle.
#![allow(clippy::print_stderr)]

use lm_dsp::dynamics::{CompressorModel, CompressorSettings, CompressorSpeed, DBU_TO_DBFS};
use lm_dsp::math::{log10, pow, sin};
use lm_dsp::strip_units::{NOMINAL_DBU, PLUGGED_AMOUNTS, PLUGGED_RATIOS, Real, StripUnits};

const RATE: f32 = 48000.0;

fn net_gain_db(real: Real, s: &CompressorSettings, seconds: f64) -> f32 {
    let mut units = StripUnits::new(RATE);
    units.set(real, s);
    let peak = pow(10.0, (NOMINAL_DBU + f64::from(DBU_TO_DBFS) + 3.010_3) / 20.0) as f32;
    let n = (seconds * f64::from(RATE)) as usize;
    let window = (0.5 * f64::from(RATE)) as usize;
    let (mut input, mut output) = (0.0f64, 0.0f64);
    for i in 0..n {
        let x = peak * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / f64::from(RATE)) as f32;
        let mut frame = [x, x];
        units.process(real, &mut frame);
        if i >= n - window {
            input += f64::from(x) * f64::from(x);
            output += f64::from(frame[0]) * f64::from(frame[0]);
        }
    }
    (10.0 * log10(output / input)) as f32
}

fn table(real: Real, model: CompressorModel, seconds: f64) -> Vec<Vec<f32>> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..PLUGGED_RATIOS)
            .map(|r| {
                scope.spawn(move || {
                    (0..PLUGGED_AMOUNTS)
                        .map(|a| {
                            let s = CompressorSettings {
                                model,
                                amount: a as f32 / (PLUGGED_AMOUNTS - 1) as f32,
                                ratio: r as f32 / (PLUGGED_RATIOS - 1) as f32,
                                speed: CompressorSpeed::Norm,
                                release: 0.5,
                                fast: false,
                            };
                            -net_gain_db(real, &s, seconds)
                        })
                        .collect::<Vec<f32>>()
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

#[test]
#[ignore]
fn make() {
    if std::env::var("LM_FIT").as_deref() != Ok("1") {
        return;
    }
    let g = table(Real::GatesStaLevel, CompressorModel::GatesStaLevel, 30.0);
    let a = table(Real::Altec436, CompressorModel::Altec436, 12.0);
    let r = table(Real::RcaBa6a, CompressorModel::RcaBa6a, 12.0);
    let rows = |t: &[Vec<f32>]| -> String {
        t.iter()
            .map(|r| format!("    [{}],\n", r.iter().map(|x| format!("{x:.3}")).collect::<Vec<_>>().join(", ")))
            .collect()
    };
    for (name, t) in [("Gates", &g), ("Altec", &a), ("RCA", &r)] {
        for (i, row) in t.iter().enumerate() {
            eprintln!("{name} row {i}: {row:.1?}");
        }
    }
    let text = format!(
        "//! The channel strip's make-up tables for the variable-mu units (made by `tests/strip_units_fit_plugged.rs` with\n//! `LM_FIT=1`: do not edit): the gain (dB) that brings a sine at +4 dBu out where it went in, at each twentieth of COMP\n//! (columns) and each quarter of RATIO (rows), the speed NORM and the release at its middle (a settled sine is the\n//! same at every speed of the Gates and the BA-6A: the two time constants differ in how they get there).\n\nuse super::strip_units::{{PLUGGED_AMOUNTS, PLUGGED_RATIOS}};\n\n/// The Gates Sta-Level\npub static GATES: [[f32; PLUGGED_AMOUNTS]; PLUGGED_RATIOS] = [\n{}];\n/// The Altec 436C\npub static ALTEC: [[f32; PLUGGED_AMOUNTS]; PLUGGED_RATIOS] = [\n{}];\n/// The RCA BA-6A\npub static RCA: [[f32; PLUGGED_AMOUNTS]; PLUGGED_RATIOS] = [\n{}];\n",
        rows(&g),
        rows(&a),
        rows(&r)
    );
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/strip_units_fit_plugged.rs"), text).unwrap();
}
