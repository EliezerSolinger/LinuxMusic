//! Makes `src/analog/gates_sta_level_fit.rs` from the reference circuit (not a test: `LM_FIT=1 cargo test --release
//! --test gates_sta_level_fit -- --ignored --nocapture`): the audio path's three linear parts as sections fitted to
//! the linearized circuit's responses (T2 and the grids, the 6386 plates to the output stage's grids, the output stage's
//! plates to the line), and the two static curves (the 6386 pair's plates' differential against its grids', at each
//! control voltage; the output stage's plates against its grids) as binned sine sweeps of the circuit.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::gates_sta_level::{
    AUDIO_NETLIST, CONTROL_POINTS, CONTROL_STEP, N1_POINTS, N1_STEP, N2_POINTS, N2_STEP, reference_responses,
};
use lm_dsp::analog::sections::{Bounds, Section, fit_bounded};
use lm_dsp::circuit::Circuit;
use lm_dsp::math::{log10, pow};
use std::fmt::Write;

const RATE: f64 = 192000.0;
const CIRCUIT_RATE: f64 = 96000.0;

fn mag(c: (f64, f64)) -> f64 {
    (c.0 * c.0 + c.1 * c.1).sqrt()
}

fn sections(f: &[f64], h: &[(f64, f64)], at: usize) -> (Vec<Section>, f64, f64) {
    let db: Vec<f64> = h.iter().map(|c| 20.0 * log10(mag(*c))).collect();
    let level = db[at];
    let guesses = [
        Section { gain_db: level, fz: 5.0, qz: 0.7, fp: 30.0, qp: 0.7 },
        Section { gain_db: 0.0, fz: 29000.0, qz: 0.7, fp: 25000.0, qp: 0.7 },
        Section::FLAT,
    ];
    // (the sections inside the audio band, so that they play the same at every rate)
    let (s, e) = fit_bounded(f, &db, &guesses, RATE, Bounds { highest: 30000.0, lowest_q: 0.3 });
    (s, e, level)
}

/// Sine sweeps at 1 kHz of growing amplitude at control @p c: each amplitude's peak (x, y), the curve through them
fn static_map(c: f64, x_probe: &str, y_probe: &str, amplitudes: &[f64], step: f64, points: usize) -> Vec<f64> {
    let mut circuit = Circuit::from_text(AUDIO_NETLIST, CIRCUIT_RATE).unwrap();
    let (xi, yi) = (circuit.probe(x_probe).unwrap(), circuit.probe(y_probe).unwrap());
    let mut pr = vec![0.0; circuit.probes()];
    let per_cycle = (CIRCUIT_RATE / 1000.0) as usize;
    // (the control first, settled on a 1 mV tone)
    for i in 0..(0.08 * CIRCUIT_RATE) as usize {
        let ph = 2.0 * std::f64::consts::PI * i as f64 / per_cycle as f64;
        circuit.step(&[1e-3 * ph.sin(), c], &mut pr);
    }
    // (each amplitude's peak: the point (x, y) of the cycle's extremes, the curve through the amplitudes' peaks)
    let mut pts: Vec<(f64, f64)> = vec![(0.0, 0.0)];
    let mut t = 0usize;
    for a in amplitudes {
        let mut record: Vec<(f64, f64)> = Vec::new();
        for k in 0..per_cycle * 30 {
            let ph = 2.0 * std::f64::consts::PI * t as f64 / per_cycle as f64;
            t += 1;
            circuit.step(&[a * ph.sin(), c], &mut pr);
            if k >= per_cycle * 22 {
                record.push((pr[xi], pr[yi]));
            }
        }
        let peak = record.iter().map(|r| r.0.abs()).fold(0.0, f64::max);
        let near: Vec<f64> =
            record.iter().filter(|r| r.0.abs() >= 0.98 * peak).map(|r| if r.0 < 0.0 { -r.1 } else { r.1 }).collect();
        let x: f64 = record.iter().filter(|r| r.0.abs() >= 0.98 * peak).map(|r| r.0.abs()).sum::<f64>() / near.len() as f64;
        pts.push((x, near.iter().sum::<f64>() / near.len() as f64));
    }
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let _ = (step, points);
    let mut y = vec![0.0; points];
    for (i, slot) in y.iter_mut().enumerate() {
        let x = i as f64 * step;
        *slot = match pts.iter().position(|p| p.0 >= x) {
            Some(0) => 0.0,
            Some(k) => {
                let (a, b) = (pts[k - 1], pts[k]);
                a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0).max(1e-12)
            }
            None => pts.last().unwrap().1,
        };
    }
    y
}

fn array(v: &[f64]) -> String {
    let mut s = String::from("[");
    for (i, x) in v.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        write!(s, "{x:.5}").unwrap();
    }
    s.push(']');
    s
}

fn section_list(name: &str, s: &[Section]) -> String {
    let mut out = format!("pub static {name}: [Section; {}] = [\n", s.len());
    for x in s {
        writeln!(
            out,
            "    Section {{ gain_db: {:.5}, fz: {:.4}, qz: {:.6}, fp: {:.4}, qp: {:.6} }},",
            x.gain_db, x.fz, x.qz, x.fp, x.qp
        )
        .unwrap();
    }
    out.push_str("];\n");
    out
}

#[test]
#[ignore]
fn make() {
    if std::env::var_os("LM_FIT").is_none() {
        return;
    }
    let f: Vec<f64> = (0..48).map(|k| 20.0 * pow(1000.0, k as f64 / 47.0)).collect();
    let at = f.iter().position(|x| *x >= 1000.0).unwrap();
    let r = reference_responses(0.0, &f);
    let div = |a: &[(f64, f64)], b: &[(f64, f64)]| -> Vec<(f64, f64)> {
        a.iter()
            .zip(b)
            .map(|(a, b)| {
                let d = b.0 * b.0 + b.1 * b.1;
                ((a.0 * b.0 + a.1 * b.1) / d, (a.1 * b.0 - a.0 * b.1) / d)
            })
            .collect()
    };
    let (front, e1, l1) = sections(&f, &r[0], at);
    let (mid, e2, l2) = sections(&f, &div(&r[2], &r[1]), at);
    let (back, e3, l3) = sections(&f, &div(&r[4], &r[3]), at);
    eprintln!("fits rms: front {e1:.3} dB ({l1:.1} dB), mid {e2:.3} ({l2:.1}), back {e3:.3} ({l3:.1})");
    let gain_a = 10f64.powf(l1 / 20.0);
    // The static curves: the input's amplitudes that carry the grids to the table's span
    let span1 = N1_STEP * (N1_POINTS - 1) as f64;
    let amps1: Vec<f64> = (0..70).map(|k| span1 * 1.1 / gain_a * pow(0.003, 1.0 - k as f64 / 69.0)).collect();
    let mut n1 = Vec::new();
    for row in 0..CONTROL_POINTS {
        let c = -(row as f64) * CONTROL_STEP;
        n1.push(static_map(c, "grid", "p1", &amps1, N1_STEP, N1_POINTS));
        eprintln!("N1 row {row} (control {c}): slope at 0 {:.3}, at 10 V {:.3}", n1[row][1] / N1_STEP, n1[row][20] / 10.0);
    }
    // The output stage: its grids' span from the stage's own gain at rest
    let gain_b = 10f64.powf(l1 / 20.0) * 1.0;
    let _ = gain_b;
    let amps2: Vec<f64> = (0..80).map(|k| 4.0 * pow(3e-4, 1.0 - k as f64 / 79.0)).collect();
    let n2 = static_map(0.0, "g3", "pd", &amps2, N2_STEP, N2_POINTS);
    let mut text = String::from(
        "//! The Gates Sta-Level's equations' measured parts, from its reference circuit (made by\n//! `tests/gates_sta_level_fit.rs` with `LM_FIT=1`: do not edit).\n\nuse super::gates_sta_level::{CONTROL_POINTS, N1_POINTS, N2_POINTS};\nuse super::sections::Section;\n\n",
    );
    text.push_str("/// T2 and the grids: the input's volts to the 6386s' grids' differential\n");
    text.push_str(&section_list("FRONT", &front));
    text.push_str("/// The 6386s' plates' differential to the output stage's grids'\n");
    text.push_str(&section_list("MID", &mid));
    text.push_str("/// The output stage's plates' differential to the line\n");
    text.push_str(&section_list("BACK", &back));
    text.push_str("/// The 6386 pair: plates' differential against the grids', one side of an odd curve, a row per control voltage\n");
    text.push_str("pub static N1: [[f64; N1_POINTS]; CONTROL_POINTS] = [\n");
    for row in &n1 {
        writeln!(text, "    {},", array(row)).unwrap();
    }
    text.push_str("];\n/// The output stage: the plates' differential against the grids'\n");
    writeln!(text, "pub static N2: [f64; N2_POINTS] = {};", array(&n2)).unwrap();
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/gates_sta_level_fit.rs"), text).unwrap();
}
