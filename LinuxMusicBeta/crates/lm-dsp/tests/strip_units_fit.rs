//! Makes `src/strip_units_fit.rs` (not a test: `LM_FIT=1 cargo test --release --test strip_units_fit -- --ignored
//! --nocapture`): the make-up gain of the strip's real units, from each unit settled on a sine at +4 dBu RMS.
#![allow(clippy::print_stderr)]

use lm_dsp::dynamics::{CompressorModel, CompressorSettings, CompressorSpeed, DBU_TO_DBFS};
use lm_dsp::math::{log10, pow, sin};
use lm_dsp::strip_units::{
    AMOUNTS, DBX_RATIOS, FAIRCHILD_SHAPES, LA2A_MODES, NOMINAL_DBU, Real, StripUnits, UREI_RATIOS,
};

const RATE: f32 = 48000.0;

/// The gain (dB) of @p real's unit at @p s on a settled sine at the nominal level
fn net_gain_db(real: Real, s: &CompressorSettings) -> f32 {
    let mut units = StripUnits::new(RATE);
    units.set(real, s);
    // (the desk's nominal level: +4 dBu RMS, a sample peak of -18 dBFS)
    let peak = pow(10.0, (NOMINAL_DBU + f64::from(DBU_TO_DBFS) + 3.010_3) / 20.0) as f32;
    let seconds = if real == Real::La2a { 8.0 } else { 4.0 };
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

fn settings(model: CompressorModel, amount: f32, ratio: f32) -> CompressorSettings {
    CompressorSettings { model, amount, ratio, speed: CompressorSpeed::Norm, release: 0.5, fast: false }
}

fn table(rows: usize, row_ratio: impl Fn(usize) -> f32, real: Real, model: CompressorModel) -> Vec<Vec<f32>> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..rows)
            .map(|r| {
                let ratio = row_ratio(r);
                scope.spawn(move || {
                    (0..AMOUNTS)
                        .map(|a| -net_gain_db(real, &settings(model, a as f32 / (AMOUNTS - 1) as f32, ratio)))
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
    // (the middle of each step of the 1176's RATIO; the LA-2A's COMPRESS and LIMIT; the 670's three shapes)
    let dbx = table(DBX_RATIOS, |r| r as f32 / (DBX_RATIOS - 1) as f32, Real::Dbx160, CompressorModel::Dbx160);
    let urei = table(UREI_RATIOS, |r| (r as f32 + 0.5) / UREI_RATIOS as f32, Real::Urei1176, CompressorModel::Urei1176);
    let la2a = table(LA2A_MODES, |r| if r == 0 { 0.25 } else { 0.75 }, Real::La2a, CompressorModel::La2a);
    let fair = table(
        FAIRCHILD_SHAPES,
        |r| r as f32 / (FAIRCHILD_SHAPES - 1) as f32,
        Real::Fairchild670,
        CompressorModel::Fairchild670,
    );
    let rows = |t: &[Vec<f32>]| -> String {
        t.iter()
            .map(|r| format!("    [{}],\n", r.iter().map(|x| format!("{x:.3}")).collect::<Vec<_>>().join(", ")))
            .collect()
    };
    for (name, t) in [("160X", &dbx), ("1176", &urei), ("LA-2A", &la2a), ("670", &fair)] {
        for (i, r) in t.iter().enumerate() {
            eprintln!("{name} row {i}: {r:.1?}");
        }
    }
    let text = format!(
        "//! The channel strip's make-up tables for the real units (made by `tests/strip_units_fit.rs` with `LM_FIT=1`: do\n//! not edit): the gain (dB) that brings a sine at +4 dBu out where it went in, at each tenth of COMP.\n\nuse super::strip_units::{{AMOUNTS, DBX_RATIOS, FAIRCHILD_SHAPES, LA2A_MODES, UREI_RATIOS}};\n\n/// The 160X: RATIO at 0 and every eighth\npub static DBX: [[f32; AMOUNTS]; DBX_RATIOS] = [\n{}];\n/// The 1176: its four ratio buttons and all four in\npub static UREI: [[f32; AMOUNTS]; UREI_RATIOS] = [\n{}];\n/// The LA-2A: COMPRESS, LIMIT\npub static LA2A: [[f32; AMOUNTS]; LA2A_MODES] = [\n{}];\n/// The 670: RATIO at every quarter\npub static FAIRCHILD: [[f32; AMOUNTS]; FAIRCHILD_SHAPES] = [\n{}];\n",
        rows(&dbx),
        rows(&urei),
        rows(&la2a),
        rows(&fair)
    );
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/strip_units_fit.rs"), text).unwrap();
}
