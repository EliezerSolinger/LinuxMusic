//! Makes `src/analog/dbx160x_fit.rs` from the reference circuit (not a test: `LM_FIT=1 cargo test --release --test
//! dbx160x_fit -- --ignored --nocapture`): the control circuit's static curves on their grid.

use lm_dsp::analog::dbx160x::{CURVE_POINTS, reference_curves};

#[test]
#[ignore]
fn make() {
    if std::env::var_os("LM_FIT").is_none() {
        return;
    }
    let (easy, hard) = reference_curves();
    assert_eq!(easy.len(), CURVE_POINTS);
    let table = |v: &[f64]| {
        v.chunks(8)
            .map(|c| format!("    {},\n", c.iter().map(|x| format!("{x:.7}")).collect::<Vec<_>>().join(", ")))
            .collect::<String>()
    };
    let mut text = String::new();
    text += "//! The dbx 160X's control curves, measured from its reference circuit (`spice/dbx160x-control.cir`, THRESHOLD at\n";
    text +=
        "//! the middle of its travel; made by `tests/dbx160x_fit.rs` with `LM_FIT=1`: do not edit): the compression\n";
    text += "//! voltage at each point of the threshold amplifier's input (`dbx160x::CURVE_FROM` by `CURVE_STEP`).\n\n";
    text += &format!("/// The OverEasy knee's\npub static EASY: [f64; {CURVE_POINTS}] = [\n{}];\n\n", table(&easy));
    text += &format!("/// The hard knee's\npub static HARD: [f64; {CURVE_POINTS}] = [\n{}];\n", table(&hard));
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/dbx160x_fit.rs"), text).unwrap();
}
