//! Makes `src/analog/neve33609_fit.rs` from the reference circuit (not a test: `LM_FIT=1 cargo test --release --test
//! neve33609_fit -- --ignored --nocapture`): the diode bridge's attenuation against its control voltage, the control
//! stage's voltage against C13 and C14, the limiter's detector chain (TR11, TR7, D9) against the rectifier's node, the
//! audio path's gain, the wiper's and the tap's, the output's swing, the splitter's gain and offset.
#![allow(clippy::print_stderr, clippy::needless_range_loop)]

use lm_dsp::analog::neve33609::{audio_netlist, control_netlist, limiter_netlist};
use lm_dsp::circuit::Circuit;

const RATE: f64 = 96000.0;

fn rms_of(f: impl FnMut(usize) -> f64, n: usize) -> f64 {
    let mut f = f;
    let mut acc = 0.0;
    for i in 0..n {
        let v = f(i);
        acc += v * v;
    }
    (acc / n as f64).sqrt()
}

/// The audio path with the control at @p ctl: gains (out, wiper, tap) to the input, a sine of @p volts peak at 1 kHz
fn audio(c: &mut Circuit, ctl: f64, volts: f64) -> [f64; 4] {
    c.settle(&[0.0, ctl]).expect("operating point");
    let mut out = [0.0; 3];
    let n = (0.03 * RATE) as usize;
    let mut sums = [0.0f64; 3];
    let mut peak = 0.0f64;
    for i in 0..n * 2 {
        let x = volts * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE).sin();
        c.step(&[x, ctl], &mut out);
        if i >= n {
            for k in 0..3 {
                sums[k] += out[k] * out[k];
            }
            peak = peak.max(out[0].abs());
        }
    }
    let rms_in = volts / 2f64.sqrt();
    [sums[0], sums[1], sums[2]].map(|s| (s / n as f64).sqrt() / rms_in).into_iter().chain([peak]).collect::<Vec<_>>().try_into().unwrap()
}

fn array(name: &str, doc: &str, values: &[f64]) -> String {
    let mut s = format!("/// {doc}\npub static {name}: [f64; {}] = [\n", values.len());
    for chunk in values.chunks(8) {
        s += "    ";
        s += &chunk.iter().map(|v| format!("{v:.6e},")).collect::<Vec<_>>().join(" ");
        s += "\n";
    }
    s + "];\n"
}

#[test]
#[ignore]
fn make() {
    if std::env::var_os("LM_FIT").is_none() {
        return;
    }
    let text = audio_netlist();
    let mut c = Circuit::from_text(&text, RATE).expect("audio netlist");
    // --- the bridge: the gain against the control voltage, small signal (-30 dBu)
    let small = 0.7746 * 2f64.sqrt() * 10f64.powf(-30.0 / 20.0);
    let ctl_from = 0.0;
    let ctl_step = 0.01;
    let points = 181;
    let first = audio(&mut c, 0.0, small);
    let unity = first[0];
    let wiper = first[1];
    let tap_ratio = first[2] / first[0];
    eprintln!("unity {unity:.5} ({:.2} dB), wiper {wiper:.5} ({:.2} dB), tap/out {tap_ratio:.4}", 20.0 * unity.log10(), 20.0 * wiper.log10());
    let mut bridge = Vec::new();
    for k in 0..points {
        let ctl = ctl_from + ctl_step * k as f64;
        let g = audio(&mut c, ctl, small);
        bridge.push(20.0 * (g[0] / unity).log10());
    }
    eprintln!("bridge dB at ctl 0.5/0.7/0.9/1.1: {:.2} {:.2} {:.2} {:.2}", bridge[50], bridge[70], bridge[90], bridge[110]);
    // --- the output's swing: input levels at no reduction
    let mut swings = Vec::new();
    for dbu in [10.0, 20.0, 24.0, 28.0, 32.0] {
        let v = 0.7746 * 2f64.sqrt() * 10f64.powf(dbu / 20.0);
        let g = audio(&mut c, 0.0, v);
        eprintln!("in {dbu} dBu: out rms gain {:.3}, peak {:.2} V (linear {:.2} V)", g[0], g[3], v * unity);
        swings.push((v * unity, g[3]));
    }
    // --- the control stage
    let text = control_netlist();
    let mut cc = Circuit::from_text(&text, RATE).expect("control netlist");
    let (from, step, n) = (0.4, 0.1, 77usize);
    let mut control = Vec::with_capacity(n * n);
    let mut out = [0.0; 2];
    for i in 0..n {
        for j in 0..n {
            let (a, b) = (from + step * i as f64, from + step * j as f64);
            cc.settle(&[0.0, a, b]).expect("control point");
            cc.step(&[0.0, a, b], &mut out);
            control.push(out[0]);
        }
    }
    eprintln!("control at (2.0,0.6) {:.3} (2.6,0.6) {:.3} (3.4,0.6) {:.3} (0.6,3.4) {:.3} (0.6,4.4) {:.3}", control[16 * n + 2], control[22 * n + 2], control[30 * n + 2], control[2 * n + 30], control[2 * n + 40]);
    // --- the limiter's detector chain
    let text = limiter_netlist();
    let mut lc = Circuit::from_text(&text, RATE).expect("limiter netlist");
    let (lfrom, lstep, lpoints) = (0.0, 0.005, 1201usize);
    let mut limb = Vec::with_capacity(lpoints);
    let mut o = [0.0; 1];
    for k in 0..lpoints {
        let rb = lfrom + lstep * k as f64;
        if lc.settle(&[0.0, rb]).is_err() {
            limb.push(f64::NAN);
            continue;
        }
        lc.step(&[0.0, rb], &mut o);
        limb.push(o[0]);
    }
    // (the few points inside the detector's near vertical step that the operating point solver misses: between the neighbours)
    for k in 0..limb.len() {
        if limb[k].is_nan() {
            let a = (0..k).rev().find(|j| !limb[*j].is_nan()).unwrap_or(0);
            let b = (k + 1..limb.len()).find(|j| !limb[*j].is_nan()).unwrap_or(limb.len() - 1);
            limb[k] = limb[a] + (limb[b] - limb[a]) * (k - a) as f64 / (b - a).max(1) as f64;
        }
    }
    eprintln!("limb at rb 1.0/2.0/3.0/4.0: {:.3} {:.3} {:.3} {:.3}", limb[200], limb[400], limb[600], limb[800]);
    // --- the splitter and the rectifier: rb's peak against the tap's (T3's primary through the limit switch, R39)
    let mut text = lm_dsp::analog::neve33609::NETLIST.to_string();
    for (n, node) in [("i39", "i39"), ("rb", "rb"), ("a9", "a9"), ("a8", "a8")] {
        text += &format!("*@ output n_{n} {node} 0\n");
    }
    let mut pairs = Vec::new();
    for dbu in [-18.0, -14.0, -10.0, -6.0, -2.0, 2.0] {
        let mut full = Circuit::from_text(&text, 192000.0).expect("full netlist");
        for (name, ohms) in [("RCIN", 1e12), ("RLIM", 0.1), ("RMK", 1e12)] {
            let id = full.resistor(name).expect("resistor");
            full.set_resistance(id, ohms);
        }
        full.settle(&[0.0]).expect("operating point");
        let v = 0.7746 * 2f64.sqrt() * 10f64.powf(dbu / 20.0);
        let mut o = vec![0.0; full.probes()];
        let mut pk = [0.0f64; 4];
        let n = (0.06 * 192000.0) as usize;
        for i in 0..n {
            full.step(&[v * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 192000.0).sin()], &mut o);
            if i + 3840 >= n {
                for k in 0..4 {
                    pk[k] = pk[k].max(if k == 1 { o[7] } else { o[6 + k].abs() });
                }
            }
        }
        eprintln!("splitter at {dbu} dBu: i39 {:.4} rb {:.3} a9 {:.3} a8 {:.3}", pk[0], pk[1], pk[2], pk[3]);
        pairs.push((pk[0], pk[1]));
    }
    // rb = split * i39 - offset over the points that conduct: least squares
    let used: Vec<_> = pairs.iter().filter(|p| p.1 > 0.2).collect();
    let (sx, sy): (f64, f64) = (used.iter().map(|p| p.0).sum(), used.iter().map(|p| p.1).sum());
    let m = used.len() as f64;
    let sxx: f64 = used.iter().map(|p| p.0 * p.0).sum();
    let sxy: f64 = used.iter().map(|p| p.0 * p.1).sum();
    let split = (m * sxy - sx * sy) / (m * sxx - sx * sx);
    let offset = (split * sx - sy) / m;
    eprintln!("split {split:.3}, offset {offset:.3}");
    // the output swing: the plateau of the peak
    let swing = swings.last().map_or(24.0, |s| s.1);
    let mut s = String::from("//! The 33609's equations' measured parts, from its reference circuit (made by `tests/neve33609_fit.rs` with\n//! `LM_FIT=1`: do not edit).\n\n");
    s += &format!("pub const BRIDGE_FROM: f64 = {ctl_from:?};\npub const BRIDGE_STEP: f64 = {ctl_step:?};\n");
    s += &array("BRIDGE", "The diode bridge's gain (dB, 0 at no control) against its control voltage, small signal", &bridge);
    s += &format!("pub const CONTROL_FROM: f64 = {from:?};\npub const CONTROL_STEP: f64 = {step:?};\npub const CONTROL_POINTS: usize = {n};\n");
    s += &array("CONTROL", "The control line's voltage against C13 (row) and C14 (column)", &control);
    s += &format!("pub const LIMB_FROM: f64 = {lfrom:?};\npub const LIMB_STEP: f64 = {lstep:?};\n");
    s += &array("LIMB", "TR12's base against the limiter rectifier's node", &limb);
    s += &format!("/// The audio gain at no control, make-up 0 (linear), the wiper's, T3's secondary to its primary\npub const UNITY: f64 = {unity:.6};\npub const WIPER: f64 = {wiper:.6};\npub const TAP: f64 = {tap_ratio:.6};\n");
    s += &format!("/// The output's swing (volts peak)\npub const OUTPUT_SWING: f64 = {swing:.3};\n");
    s += &format!("/// The splitter and rectifier: the rectifier node's peak is SPLIT times the sidechain input's less LIMIT_OFFSET\npub const SPLIT: f64 = {split:.4};\npub const LIMIT_OFFSET: f64 = {offset:.4};\n");
    s += "pub const VBE_COMPRESS: f64 = 0.65;\npub const VBE_LIMIT: f64 = 0.65;\n";
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/neve33609_fit.rs"), s).expect("writes");
    let _ = rms_of(|_| 0.0, 1);
}
