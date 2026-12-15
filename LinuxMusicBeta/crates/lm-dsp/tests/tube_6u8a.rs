//! The 6U8A (a medium-mu triode and a sharp-cutoff beam-tetrode "pentode" in one bulb; the Black Box HG-2's pentode
//! stage), fitted to its published figures; the models are in `circuit/devices.rs` as `6U8A_T` and `6U8A_P`.
//!
//! The data (downloaded to a scratch folder, treated as data; see the module header of `analog/bad_hg2.rs`):
//! - GE's 6U8A (TubeDatabase, TubePad "6U8A" row): pentode 125 V plate, 110 V screen, -1 V: 9.5 mA, screen 3.5 mA
//!   (TubePad), gm 5.0 mA/V, rp 200 k; triode 125 V, -1 V: 13.5 mA, gm 7.5 mA/V, rp 5.3 k, mu 40.
//! - TungSol's 6U8 (TubePad; the 6U8A "differs slightly", heater and warm-up): pentode 250 V, 110 V, 68 ohm cathode
//!   (so -0.92 V at 13.5 mA of cathode current): 10 mA, screen 3.5 mA, gm 5.2 mA/V, rp 400 k; triode 150 V, 56 ohm
//!   (18 mA: -1.0 V): gm 8.5 mA/V, rp 5 k, mu 40.
//! Only these operating points exist for it in what was found: no plate-characteristic curves were tabulated, so the
//! shape away from them is Koren's. The fit generator is `LM_FIT=1 cargo test --release -p lm-dsp --test tube_6u8a --
//! --ignored --nocapture`: it prints the parameters to paste into `devices.rs`.
#![allow(clippy::print_stderr, clippy::disallowed_methods)]

use lm_dsp::circuit::devices::{PENTODES, Pentode, TRIODES};
use lm_dsp::tube::Triode;

/// (Ip A, gm S, rp ohm) of a triode at (vg, va)
fn triode_figures(t: &Triode, vg: f64, va: f64) -> [f64; 3] {
    let i = t.plate_current(vg, va).value;
    let h = 1e-3;
    let gm = (t.plate_current(vg + h, va).value - t.plate_current(vg - h, va).value) / (2.0 * h);
    let gp = (t.plate_current(vg, va + 10.0 * h).value - t.plate_current(vg, va - 10.0 * h).value) / (20.0 * h);
    [i, gm, 1.0 / gp]
}

/// (Ip A, Is A, gm S, rp ohm) of a pentode at (vg1, vg2, va)
fn pentode_figures(t: &Pentode, vg1: f64, vg2: f64, va: f64) -> [f64; 4] {
    let c = t.currents(vg1, vg2, va);
    let h = 1e-3;
    let gm = (t.currents(vg1 + h, vg2, va).plate - t.currents(vg1 - h, vg2, va).plate) / (2.0 * h);
    let gp = (t.currents(vg1, vg2, va + 10.0 * h).plate - t.currents(vg1, vg2, va - 10.0 * h).plate) / (20.0 * h);
    [c.plate, c.screen, gm, 1.0 / gp]
}

/// The sheets: (vg1, vg2 or 0, va, figures)
const PENTODE_POINTS: [(f64, f64, f64, [f64; 4]); 2] =
    [(-0.92, 110.0, 250.0, [10e-3, 3.5e-3, 5.2e-3, 400e3]), (-1.0, 110.0, 125.0, [9.5e-3, 3.5e-3, 5.0e-3, 200e3])];
const TRIODE_POINTS: [(f64, f64, [f64; 3]); 2] = [(-1.0, 150.0, [18e-3, 8.5e-3, 5.0e3]), (-1.0, 125.0, [13.5e-3, 7.5e-3, 5.3e3])];
/// The triode sheets also give mu 40 (gm * rp: 42.5 and 39.8)
const TRIODE_MU: f64 = 40.0;

fn tri(p: &[f64]) -> Triode {
    Triode { mu: p[0], ex: p[1], kg1: p[2], kp: p[3], kvb: p[4], grid_to_plate: 1.8e-12, grid_to_cathode: 2.5e-12 }
}
fn pen(p: &[f64]) -> Pentode {
    Pentode {
        mu: p[0], ex: p[1], kg1: p[2], kg2: p[3], kp: p[4], kvb: p[5],
        grid_to_cathode: 5.0e-12, plate_to_cathode: 2.6e-12, grid_to_plate: 0.01e-12,
    }
}

fn triode_cost(p: &[f64]) -> f64 {
    let t = tri(p);
    let mut c = 0.0;
    for (vg, va, sheet) in TRIODE_POINTS {
        let f = triode_figures(&t, vg, va);
        for k in 0..3 {
            c += (f[k] / sheet[k]).ln().powi(2);
        }
        c += (f[1] * f[2] / TRIODE_MU).ln().powi(2);
    }
    c
}
fn pentode_cost(p: &[f64]) -> f64 {
    let t = pen(p);
    let mut c = 0.0;
    for (vg1, vg2, va, sheet) in PENTODE_POINTS {
        let f = pentode_figures(&t, vg1, vg2, va);
        for k in 0..4 {
            // a NaN or a dead tube costs a lot
            let e = (f[k] / sheet[k]).ln();
            // rp is the loosest figure (the two sheets are different tubes' families: 6U8 and 6U8A), half weight
            let w = if k == 3 { 0.25 } else { 1.0 };
            c += if e.is_finite() { w * e * e } else { 1e3 };
        }
    }
    // Koren's kp is a few tens to a few hundred in every published fit; keep it there
    if p[1] > 1.5 {
        c += (p[1] / 1.5).ln().powi(2) * 100.0;
    }
    if p[4] > 300.0 {
        c += (p[4] / 300.0).ln().powi(2) * 100.0;
    }
    c
}

/// Nelder-Mead on the parameters' logs
fn nelder_mead(cost: &dyn Fn(&[f64]) -> f64, start: &[f64], rounds: usize) -> Vec<f64> {
    let n = start.len();
    let eval = |x: &[f64]| cost(&x.iter().map(|v| v.exp()).collect::<Vec<_>>());
    let mut best: Vec<f64> = start.iter().map(|v| v.ln()).collect();
    for round in 0..rounds {
        let size = 0.3 / (1.0 + round as f64);
        let mut sim: Vec<Vec<f64>> = vec![best.clone()];
        for i in 0..n {
            let mut v = best.clone();
            v[i] += size;
            sim.push(v);
        }
        let mut f: Vec<f64> = sim.iter().map(|v| eval(v)).collect();
        for _ in 0..4000 {
            let mut idx: Vec<usize> = (0..=n).collect();
            idx.sort_by(|&a, &b| f[a].total_cmp(&f[b]));
            sim = idx.iter().map(|&i| sim[i].clone()).collect();
            f = idx.iter().map(|&i| f[i]).collect();
            let centroid: Vec<f64> = (0..n).map(|j| sim[..n].iter().map(|v| v[j]).sum::<f64>() / n as f64).collect();
            let pt = |t: f64| -> Vec<f64> { (0..n).map(|j| centroid[j] + t * (sim[n][j] - centroid[j])).collect() };
            let r = pt(-1.0);
            let fr = eval(&r);
            if fr < f[0] {
                let e = pt(-2.0);
                let fe = eval(&e);
                if fe < fr { sim[n] = e; f[n] = fe } else { sim[n] = r; f[n] = fr }
            } else if fr < f[n - 1] {
                sim[n] = r;
                f[n] = fr;
            } else {
                let c = if fr < f[n] { pt(-0.5) } else { pt(0.5) };
                let fc = eval(&c);
                if fc < f[n].min(fr) {
                    sim[n] = c;
                    f[n] = fc;
                } else {
                    for i in 1..=n {
                        for j in 0..n {
                            sim[i][j] = sim[0][j] + 0.5 * (sim[i][j] - sim[0][j]);
                        }
                        f[i] = eval(&sim[i]);
                    }
                }
            }
        }
        let k = (0..=n).min_by(|&a, &b| f[a].total_cmp(&f[b])).unwrap();
        best = sim[k].clone();
    }
    best.iter().map(|v| v.exp()).collect()
}

#[test]
#[ignore = "a generator: LM_FIT=1"]
fn fit_the_6u8a() {
    if std::env::var("LM_FIT").is_err() {
        return;
    }
    let t = nelder_mead(&triode_cost, &[40.0, 1.35, 400.0, 200.0, 300.0], 12);
    eprintln!("triode: mu {:?}, ex {:?}, kg1 {:?}, kp {:?}, kvb {:?}  cost {:e}", t[0], t[1], t[2], t[3], t[4], triode_cost(&t));
    for (vg, va, s) in TRIODE_POINTS {
        eprintln!("  {vg} V {va} V: {:?} sheet {s:?}", triode_figures(&tri(&t), vg, va));
    }
    let p = nelder_mead(&pentode_cost, &[20.0, 1.3, 2000.0, 8000.0, 150.0, 40.0], 12);
    eprintln!(
        "pentode: mu {:?}, ex {:?}, kg1 {:?}, kg2 {:?}, kp {:?}, kvb {:?}  cost {:e}",
        p[0], p[1], p[2], p[3], p[4], p[5], pentode_cost(&p)
    );
    for (a, b, c, s) in PENTODE_POINTS {
        eprintln!("  {a} V {b} V {c} V: {:?} sheet {s:?}", pentode_figures(&pen(&p), a, b, c));
    }
}

#[test]
fn the_6u8a_meets_its_sheets() {
    let (_, t) = TRIODES.iter().find(|(n, _)| *n == "6U8A_T").expect("6U8A_T");
    for (vg, va, sheet) in TRIODE_POINTS {
        let f = triode_figures(t, vg, va);
        for (k, name) in ["Ip", "gm", "rp"].iter().enumerate() {
            eprintln!("triode {va} V {name}: model {:.4e} sheet {:.4e} ({:+.1} %)", f[k], sheet[k], 100.0 * (f[k] / sheet[k] - 1.0));
            assert!((f[k] / sheet[k] - 1.0).abs() < 0.10, "triode {va} V {name}: {} vs {}", f[k], sheet[k]);
        }
        let mu = f[1] * f[2];
        assert!((mu / TRIODE_MU - 1.0).abs() < 0.10, "mu {mu}");
    }
    let (_, p) = PENTODES.iter().find(|(n, _)| *n == "6U8A_P").expect("6U8A_P");
    for (vg1, vg2, va, sheet) in PENTODE_POINTS {
        let f = pentode_figures(p, vg1, vg2, va);
        for (k, name) in ["Ip", "Is", "gm", "rp"].iter().enumerate() {
            eprintln!("pentode {va} V {name}: model {:.4e} sheet {:.4e} ({:+.1} %)", f[k], sheet[k], 100.0 * (f[k] / sheet[k] - 1.0));
            // Ip, Is and gm within 10 %; rp (the loosest: see devices.rs) within 40 %
            let tol = if k == 3 { 0.40 } else { 0.10 };
            assert!((f[k] / sheet[k] - 1.0).abs() < tol, "pentode {va} V {name}: {} vs {}", f[k], sheet[k]);
        }
    }
}
