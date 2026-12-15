//! Fits Koren's parameters of the desk's triodes to their datasheets' operating points (not a test, and it changes
//! nothing: `LM_FIT=1 cargo test --release -p lm-dsp --test triode_datasheet_fit -- --ignored --nocapture` prints the
//! fitted parameters and the deviations they would leave, for the user to decide whether the desk adopts them; the
//! default sound stays what `gain_stage.rs` has).
//!
//! A datasheet gives four figures at one bias (plate current, transconductance, plate resistance, mu) and Koren's model
//! has five parameters (mu, ex, kg1, kp, kvb), so the fit is the least squares of the figures' log errors plus a small
//! pull of each parameter's log towards its present value (the figures fix four combinations; the pull picks, of the
//! parameter sets that meet them, the one that moves the curves' shape the least). Levenberg-Marquardt, differences for
//! the Jacobian. Three pull settings are tried (weak, strong, and the exponent and kvb held). The grid-current and capacitance parameters are not touched.
#![allow(clippy::print_stderr, clippy::disallowed_methods)]

use lm_dsp::gain_stage::{GainModel, tube_triode};
use lm_dsp::tube::Triode;

/// Plate current (A), transconductance (S), plate resistance (ohm), mu at (vg, va), by differences
fn figures(t: &Triode, vg: f64, va: f64) -> [f64; 4] {
    let i = t.plate_current(vg, va).value;
    let h = 1e-3;
    let gm = (t.plate_current(vg + h, va).value - t.plate_current(vg - h, va).value) / (2.0 * h);
    let gp = (t.plate_current(vg, va + 10.0 * h).value - t.plate_current(vg, va - 10.0 * h).value) / (20.0 * h);
    [i, gm, 1.0 / gp, gm / gp]
}

fn params(t: &Triode) -> [f64; 5] {
    [t.mu, t.ex, t.kg1, t.kp, t.kvb]
}

fn with(t: &Triode, p: [f64; 5]) -> Triode {
    Triode { mu: p[0], ex: p[1], kg1: p[2], kp: p[3], kvb: p[4], ..*t }
}

/// The residuals: the four figures' log errors, then the parameters' pulls
fn residuals(base: &Triode, p: [f64; 5], vg: f64, sheet: [f64; 4], pull: [f64; 5]) -> [f64; 9] {
    let f = figures(&with(base, p), vg, 250.0);
    let p0 = params(base);
    let mut r = [0.0; 9];
    for k in 0..4 {
        r[k] = (f[k] / sheet[k]).ln();
    }
    for k in 0..5 {
        r[4 + k] = pull[k] * (p[k] / p0[k]).ln();
    }
    r
}

/// Solves the 5x5 system a x = b (Gauss with partial pivoting)
fn solve(mut a: [[f64; 5]; 5], mut b: [f64; 5]) -> [f64; 5] {
    for c in 0..5 {
        let pivot = (c..5).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap();
        a.swap(c, pivot);
        b.swap(c, pivot);
        for r in c + 1..5 {
            let f = a[r][c] / a[c][c];
            for k in c..5 {
                a[r][k] -= f * a[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = [0.0; 5];
    for r in (0..5).rev() {
        let mut s = b[r];
        for k in r + 1..5 {
            s -= a[r][k] * x[k];
        }
        x[r] = s / a[r][r];
    }
    x
}

fn fit(base: &Triode, vg: f64, sheet: [f64; 4], pull: [f64; 5]) -> Triode {
    let mut p = params(base);
    let mut lambda = 1e-3;
    let cost = |p: [f64; 5]| residuals(base, p, vg, sheet, pull).iter().map(|r| r * r).sum::<f64>();
    let mut current = cost(p);
    for _ in 0..200 {
        // Jacobian by the parameters' logs
        let r0 = residuals(base, p, vg, sheet, pull);
        let mut jac = [[0.0; 5]; 9];
        for k in 0..5 {
            let mut q = p;
            q[k] *= 1.0 + 1e-6;
            let r1 = residuals(base, q, vg, sheet, pull);
            for i in 0..9 {
                jac[i][k] = (r1[i] - r0[i]) / 1e-6;
            }
        }
        let mut a = [[0.0; 5]; 5];
        let mut g = [0.0; 5];
        for i in 0..9 {
            for j in 0..5 {
                g[j] -= jac[i][j] * r0[i];
                for k in 0..5 {
                    a[j][k] += jac[i][j] * jac[i][k];
                }
            }
        }
        for j in 0..5 {
            a[j][j] *= 1.0 + lambda;
        }
        let step = solve(a, g);
        let mut q = p;
        for k in 0..5 {
            q[k] *= step[k].clamp(-0.5, 0.5).exp();
        }
        let c = cost(q);
        if c < current {
            p = q;
            current = c;
            lambda = (lambda * 0.3).max(1e-9);
        } else {
            lambda *= 5.0;
        }
    }
    with(base, p)
}

#[test]
#[ignore = "a generator: LM_FIT=1"]
fn fit_the_triodes_to_their_datasheets() {
    if std::env::var("LM_FIT").is_err() {
        return;
    }
    // (model, name, Vg at the sheet's bias, [Ia, gm, rp, mu] of the sheet) at Va 250 V
    let sheets = [
        (GainModel::Tube12AX7, "12AX7 / ECC83 (Philips)", -2.0, [1.2e-3, 1.6e-3, 62.5e3, 100.0]),
        (GainModel::Tube12AT7, "12AT7 / ECC81 (Philips)", -2.0, [10e-3, 5.5e-3, 10.9e3, 60.0]),
        (GainModel::Tube12AU7, "12AU7 / ECC82 (Philips)", -8.5, [10.5e-3, 2.2e-3, 7.7e3, 17.0]),
    ];
    let names = ["Ia", "gm", "rp", "mu"];
    // the pull of each parameter's log towards its present value, [mu, ex, kg1, kp, kvb]: weak on all five; strong on
    // all five; and the exponent and kvb held (Koren's shape) with mu, kg1 and kp free
    for pull in [[0.02; 5], [0.2; 5], [0.02, 100.0, 0.02, 0.02, 100.0]] {
        eprintln!("\n=== pulls {pull:?}");
        for (model, name, vg, sheet) in sheets {
            let now = tube_triode(model);
            let fitted = fit(&now, vg, sheet, pull);
            eprintln!("{name}, Vg {vg} V, Va 250 V");
            eprintln!(
                "  now:    mu {:.4} ex {:.4} kg1 {:.2} kp {:.3} kvb {:.2}",
                now.mu, now.ex, now.kg1, now.kp, now.kvb
            );
            eprintln!(
                "  fitted: mu {:.4} ex {:.4} kg1 {:.2} kp {:.3} kvb {:.2}",
                fitted.mu, fitted.ex, fitted.kg1, fitted.kp, fitted.kvb
            );
            let (a, b) = (figures(&now, vg, 250.0), figures(&fitted, vg, 250.0));
            for k in 0..4 {
                eprintln!(
                    "  {}: sheet {:.4e}  now {:+.1} %  fitted {:+.1} %",
                    names[k],
                    sheet[k],
                    100.0 * (a[k] / sheet[k] - 1.0),
                    100.0 * (b[k] / sheet[k] - 1.0)
                );
            }
            // how far the curves move elsewhere: the plate current at other biases, fitted over now
            let moves: Vec<String> = [(vg + 1.0, 250.0), (vg - 1.0, 250.0), (vg, 150.0), (vg, 330.0)]
                .iter()
                .map(|&(g, p)| {
                    format!("({g:.1} V, {p:.0} V) {:+.1} %", 100.0 * (fitted.plate_current(g, p).value / now.plate_current(g, p).value - 1.0))
                })
                .collect();
            eprintln!("  plate current, fitted over now: {}", moves.join(", "));
            eprintln!("  as code: mu {:?}, ex {:?}, kg1 {:?}, kp {:?}, kvb {:?}", fitted.mu, fitted.ex, fitted.kg1, fitted.kp, fitted.kvb);
        }
    }
}
