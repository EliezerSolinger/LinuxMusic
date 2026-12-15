//! The desk's gain stages against what their datasheets publish: the triodes' operating points (Philips/JJ
//! ECC83, ECC81, ECC82 data: plate current, transconductance, plate resistance and amplification factor at the
//! datasheet's bias), the op-amps' slew rate (full power bandwidth) and noise. The tolerances are the models' honest
//! ones (Koren's fit is within a few per cent of the sheet at its bias, and worse elsewhere).
#![allow(clippy::print_stderr)]

use lm_dsp::gain_stage::{
    GainModel, VOLTS_PER_UNIT, closed_loop_bandwidth, full_power_bandwidth, op_amp_spec, tube_triode,
};

/// Plate current (A), transconductance (S), plate resistance (ohm) and mu of a triode at (vg, va), by differences
fn point(model: GainModel, vg: f64, va: f64) -> (f64, f64, f64, f64) {
    let t = tube_triode(model);
    let i = t.plate_current(vg, va).value;
    let h = 1e-3;
    let gm = (t.plate_current(vg + h, va).value - t.plate_current(vg - h, va).value) / (2.0 * h);
    let gp = (t.plate_current(vg, va + 10.0 * h).value - t.plate_current(vg, va - 10.0 * h).value) / (20.0 * h);
    (i, gm, 1.0 / gp, gm / gp)
}

/// The relative error of @p got against the datasheet's @p published
fn error(what: &str, got: f64, published: f64) -> f64 {
    let e = got / published - 1.0;
    eprintln!("{what}: model {got:.4e}, datasheet {published:.4e} ({:+.1} %)", 100.0 * e);
    e
}

/// The largest of the errors of a tube's four figures
fn worst(name: &str, model: GainModel, vg: f64, published: (f64, f64, f64, f64)) -> f64 {
    let (i, gm, rp, mu) = point(model, vg, 250.0);
    [
        error(&format!("{name} Ia"), i, published.0),
        error(&format!("{name} gm"), gm, published.1),
        error(&format!("{name} rp"), rp, published.2),
        error(&format!("{name} mu"), mu, published.3),
    ]
    .into_iter()
    .fold(0.0f64, |w, e| w.max(e.abs()))
}

/// ECC83 / 12AX7 at Va 250 V, Vg -2 V: 1.2 mA, 1.6 mA/V, 62.5 kohm, mu 100 (Philips). Koren's fit of the 12AX7 is
/// within 4 % of the sheet in gm, 14 % under it in rp and 10 % in mu, and 21 % under it in the plate current (it is a
/// fit of the whole family of curves, and runs cold at low current)
#[test]
fn the_12ax7_at_the_datasheets_point() {
    let (_, gm, rp, mu) = point(GainModel::Tube12AX7, -2.0, 250.0);
    assert!(error("12AX7 gm", gm, 1.6e-3).abs() < 0.06);
    assert!(error("12AX7 rp", rp, 62.5e3).abs() < 0.16);
    assert!(error("12AX7 mu", mu, 100.0).abs() < 0.12);
    assert!(worst("12AX7", GainModel::Tube12AX7, -2.0, (1.2e-3, 1.6e-3, 62.5e3, 100.0)) < 0.25);
}

/// ECC81 / 12AT7 at Va 250 V, Vg -2 V: 10 mA, 5.5 mA/V, 10.9 kohm, mu 60 (Philips): the model is 28 %
/// over the sheet's in the plate current, 31 % in gm and 28 % under it in rp here (Koren's 12AT7 fit is a compromise
/// over the curves)
#[test]
fn the_12at7_at_the_datasheets_point() {
    assert!(worst("12AT7", GainModel::Tube12AT7, -2.0, (10e-3, 5.5e-3, 10.9e3, 60.0)) < 0.35);
}

/// ECC82 / 12AU7 at Va 250 V, Vg -8.5 V: 10.5 mA, 2.2 mA/V, 7.7 kohm, mu 17 (Philips): within 13 %
#[test]
fn the_12au7_at_the_datasheets_point() {
    assert!(worst("12AU7", GainModel::Tube12AU7, -8.5, (10.5e-3, 2.2e-3, 7.7e3, 17.0)) < 0.15);
}

/// The slew rates are the datasheets' (RC4558 1.7 V/us, TL072 13, NE5534 13) and the full power bandwidth is SR / 2 pi V
#[test]
fn the_op_amps_slew_rates_and_bandwidths_are_the_datasheets() {
    for (model, sr, gbw) in [
        (GainModel::OpAmp4558, 1.7, 3e6),
        (GainModel::OpAmpTL072, 13.0, 3e6),
        (GainModel::OpAmp5534, 13.0, 10e6),
    ] {
        let spec = op_amp_spec(model);
        assert_eq!((spec.slew_rate, spec.gain_bandwidth), (sr, gbw), "{model:?}");
        let fpbw = full_power_bandwidth(model, 10.0);
        assert!((f64::from(fpbw) - f64::from(sr) * 1e6 / (2.0 * std::f64::consts::PI * 10.0)).abs() < 1.0);
        // a closed loop of gain G is GBW / G wide: 10 kHz at 60 dB for the 5534
        assert_eq!(closed_loop_bandwidth(model, 1000.0), gbw as f32 / 1000.0);
    }
    assert!((full_power_bandwidth(GainModel::OpAmp5534, 10.0) - 206.9e3).abs() < 1e3);
}

/// The model slews where the closed form says: a sine under the full power bandwidth passes the op-amp stage as it is
/// (the stage works on a signal's excess over the knee: below it, nothing), one far above it, driven past the knee, is
/// slew limited
#[test]
fn the_models_slew_limit_starts_where_the_closed_form_says() {
    use lm_dsp::gain_stage::GainStage;
    let rate = 48_000.0f32;
    for model in [GainModel::OpAmp4558, GainModel::OpAmp5534] {
        let spec = op_amp_spec(model);
        let volts = spec.knee * VOLTS_PER_UNIT * 1.5; // driven 3.5 dB past the knee
        // (the stage's rate is 4 x 48 kHz: its highest frequency is 20 kHz)
        let fpbw = full_power_bandwidth(model, volts);
        let out_of_band = fpbw < 20_000.0;
        let run = |hz: f32| {
            let mut stage = GainStage::new(rate);
            let mut f: Vec<[f32; 2]> = (0..4800)
                .map(|n| {
                    let v = 1.5 * spec.knee * lm_dsp::math::sinf(std::f32::consts::TAU * hz * n as f32 / rate);
                    [v, v]
                })
                .collect();
            stage.process(&mut f, model, false, 1.0);
            // the largest step per sample at the oversampled rate, in volts per microsecond, over the settled part
            f[2400..].windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max) * VOLTS_PER_UNIT * rate / 1e6
        };
        let slow = run(100.0);
        let fast = run(19_000.0);
        eprintln!("{model:?}: full power bandwidth at {volts:.1} V is {fpbw:.0} Hz; 100 Hz moves {slow:.3} V/us, 19 kHz {fast:.2} V/us");
        // (at 48 kHz the output steps are per output sample: the 19 kHz sine moves less than its true slope, so the
        // check is only that the limited op-amp's output does not exceed its slew rate per oversampled step)
        assert!(slow < fast);
        if out_of_band {
            assert!(fast <= spec.slew_rate * 4.0 + 0.5, "{model:?}: {fast}");
        }
    }
}
