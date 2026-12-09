//! Makes `src/analog/la2a_fit.rs` from the reference circuits (not a test: `LM_FIT=1 cargo test --release --test
//! la2a_fit -- --ignored --nocapture`): the input transformer's source resistance (the attenuator's equations against
//! the circuit's output as the cell darkens and lights), its EMF per input volt (the wiper's level), the amplifier's
//! response and gain, the sidechain's responses to V3's plates and from there to the panel.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::la2a::{
    La2a, La2aCircuit, La2aSettings, SIDECHAIN_NETLIST, attenuator, audio_taper, reference_responses,
};
use lm_dsp::analog::network::{Network, NetworkFilter, Part};
use lm_dsp::analog::sections::{Section, fit_many};
use lm_dsp::analog::t4::{T4, T4Params};
use lm_dsp::circuit::Circuit;
use lm_dsp::math::{cos, exp, log, sin};
use lm_dsp::math::{log10, pow};

/// The equations' rate
const RATE: f64 = 48000.0;
const SIDE_RATE: f64 = 48000.0;

fn frequencies() -> Vec<f64> {
    (0..48).map(|k| 20.0 * pow(1000.0, k as f64 / 47.0)).collect()
}

fn magnitude(c: (f64, f64)) -> f64 {
    (c.0 * c.0 + c.1 * c.1).sqrt()
}

#[test]
#[ignore]
fn make() {
    if std::env::var_os("LM_FIT").is_none() {
        return;
    }
    let f = frequencies();
    let at = f.iter().position(|x| *x >= 1000.0).unwrap();
    let s = La2aSettings { gain: 40.0, peak_reduction: 50.0, limit: false, emphasis: 0.0, link: true };
    let dark = 1e7;
    let reference = reference_responses(&s, dark, &f);
    let out_dark = magnitude(reference[0][at]);
    // The source's resistance: the output's fall as the cell lights, against the attenuator's equations
    let cells = [3e5, 1e5, 3e4, 1e4, 3e3, 1e3, 500.0];
    let measured: Vec<f64> =
        cells.iter().map(|c| magnitude(reference_responses(&s, *c, &f[at..=at])[0][0]) / out_dark).collect();
    let mut best = (f64::MAX, 0.0);
    for k in 0..400 {
        let ohms = 500.0 * pow(200.0, k as f64 / 399.0);
        let e: f64 = cells
            .iter()
            .zip(&measured)
            .map(|(c, m)| {
                let ratio = attenuator_with(*c, ohms).1 / attenuator_with(dark, ohms).1;
                let d = 20.0 * log10(ratio) - 20.0 * log10(*m);
                d * d
            })
            .sum();
        if e < best.0 {
            best = (e, ohms);
        }
    }
    let source = best.1;
    eprintln!("source {source:.0} ohms, rms {:.3} dB over the cell's range", (best.0 / cells.len() as f64).sqrt());
    // The EMF per input volt, from the wiper (PEAK REDUCTION at half: its fraction audio_taper(0.5))
    let peak = audio_taper(0.5);
    let (va, vb) = attenuator_with(dark, source);
    let emf = magnitude(reference[1][at]) / (va * peak);
    let gain = audio_taper(0.4);
    let amp_gain = out_dark / (emf * vb * gain);
    eprintln!("EMF {emf:.3} per volt, amplifier {amp_gain:.3}");
    let shape =
        |r: &[(f64, f64)], norm: f64| -> Vec<f64> { r.iter().map(|c| 20.0 * log10(magnitude(*c) / norm)).collect() };
    let (amp, e1) = fit_many(&f, &shape(&reference[0], out_dark), &[Section::FLAT; 3], RATE);
    // (the sidechain's reference runs at 48 kHz: near its Nyquist it is not the circuit's; to 16 kHz)
    let band = f.iter().position(|x| *x > 16000.0).unwrap_or(f.len());
    let fs = &f[..band];
    let side_db = shape(&reference[2], 1.0);
    let level = side_db[..band].iter().sum::<f64>() / band as f64;
    let (side, e2) =
        fit_many(fs, &side_db[..band], &[Section { gain_db: level, ..Section::FLAT }, Section::FLAT], SIDE_RATE);
    let plate_db: Vec<f64> =
        reference[3].iter().zip(&reference[2]).map(|(v, d)| 20.0 * log10(magnitude(*v) / magnitude(*d))).collect();
    // (from the target's own level: the simplex does not walk 28 dB from 0)
    let level = plate_db[..band].iter().sum::<f64>() / band as f64;
    let (plate, e3) =
        fit_many(fs, &plate_db[..band], &[Section { gain_db: level, ..Section::FLAT }, Section::FLAT], SIDE_RATE);
    eprintln!("fits rms: amplifier {e1:.3} dB, to V3 {e2:.3} dB, to V4's plate {e3:.3} dB");
    // V3's and V4's swing into the panel: the whole sidechain at 1 kHz, the panel's voltage against its linear
    // response's, as a soft clip y = x / (1 + |x / V|^N)^(1/N)
    let linear = magnitude(reference[4][at]);
    let mut chain = Circuit::from_text(SIDECHAIN_NETLIST, 48000.0).unwrap();
    let wiper = chain.resistor("Rwiper").unwrap();
    chain.set_resistance(wiper, 25e3);
    let el = chain.probe("el").unwrap();
    let mut probes = vec![0.0; chain.probes()];
    // (to 2 V: above, V4's bias is still drifting at the end of the tone, its screen's 6.6 s)
    let levels = [0.05, 0.1, 0.2, 0.4, 0.7, 1.0, 1.5, 2.0];
    let swing: Vec<(f64, f64)> = levels
        .iter()
        .map(|a| {
            chain.reset();
            let n = 24000;
            let (mut s1, mut c1) = (0.0, 0.0);
            for i in 0..n {
                let ph = 2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48000.0;
                chain.step(&[a * sin(ph)], &mut probes);
                if i >= n / 2 {
                    s1 += probes[el] * sin(ph);
                    c1 += probes[el] * cos(ph);
                }
            }
            let fundamental = 2.0 * (s1 * s1 + c1 * c1).sqrt() / (n / 2) as f64;
            (a * linear, fundamental)
        })
        .collect();
    // The clip fitted to what lights the panel: the T4's excitation, averaged over the tone, the circuit's (its
    // panel's current and voltage) against the model's (the fitted sections, the current from the panel's
    // capacitance, both through the clip)
    let t4 = T4::new(T4Params::REFERENCE, 48000.0);
    let panel_i = chain.probe("panel").unwrap();
    let circuit_light: Vec<f64> = levels
        .iter()
        .map(|a| {
            chain.reset();
            let n = 24000;
            let mut sum = 0.0;
            for i in 0..n {
                let ph = 2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48000.0;
                chain.step(&[a * sin(ph)], &mut probes);
                if i >= n / 2 {
                    sum += t4.excitation(probes[panel_i] / 1e3, probes[el]);
                }
            }
            sum / (n / 2) as f64
        })
        .collect();
    let bq: Vec<_> = side.iter().chain(plate.iter()).map(|s| s.biquad(SIDE_RATE)).collect();
    let mut net = Network::new(4, 1, 3);
    net.add(1, 2, Part::C(0.01e-6));
    net.add(2, 0, Part::R(2.2e6));
    net.add(2, 3, Part::R(1e3));
    net.add(3, 0, Part::C(1.5e-9));
    let model_light = |a: f64, (up, down): (f64, f64), order: f64| -> f64 {
        let mut panel = NetworkFilter::new(SIDE_RATE);
        panel.set(&net);
        let mut st = [[0.0f64; 2]; 4];
        let (mut last_v, mut last_i) = (0.0, 0.0);
        let k = 2.0 * SIDE_RATE * 1.5e-9;
        let n = 4800;
        let mut sum = 0.0;
        for i in 0..n {
            let mut x = a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / SIDE_RATE);
            for (b, s) in bq.iter().zip(st.iter_mut()) {
                let y = b.b0 * x + s[0];
                s[0] = b.b1 * x - b.a1 * y + s[1];
                s[1] = b.b2 * x - b.a2 * y;
                x = y;
            }
            let r = pow((x / if x > 0.0 { up } else { down }).abs(), order);
            let v = panel.process(x * exp(-log(1.0 + r) / order));
            let cur = k * (v - last_v) - last_i;
            last_v = v;
            last_i = cur;
            if i >= n / 2 {
                sum += t4.excitation(cur, v);
            }
        }
        sum / (n / 2) as f64
    };
    // (the plate's two sides apart: up to the supply, down to its knee)
    let mut best_swing = (f64::MAX, (147.0, 147.0), 2.0);
    for i in 0..30 {
        let up = 60.0 * pow(6.0, i as f64 / 29.0);
        for j in 0..30 {
            let down = 60.0 * pow(6.0, j as f64 / 29.0);
            for order in [1.0, 1.5, 2.0, 3.0, 4.0, 6.0] {
                let e: f64 = levels
                    .iter()
                    .zip(&circuit_light)
                    .map(|(a, c)| {
                        let d = 10.0 * log10(model_light(*a, (up, down), order).max(1e-30) / c.max(1e-30));
                        d * d
                    })
                    .sum();
                if e < best_swing.0 {
                    best_swing = (e, (up, down), order);
                }
            }
        }
    }
    eprintln!(
        "light per level (wiper V: circuit dB, model - circuit): {:?}",
        levels
            .iter()
            .zip(&circuit_light)
            .map(|(a, c)| format!(
                "{a}: {:.1}, {:+.2}",
                10.0 * log10(*c),
                10.0 * log10(model_light(*a, best_swing.1, best_swing.2) / c)
            ))
            .collect::<Vec<_>>()
    );
    eprintln!(
        "swing: {:?}; the panel's excitation fitted with V {:.1?}, N {:.2} (rms {:.3} dB of light)",
        swing.iter().map(|(x, y)| format!("{x:.1}->{y:.1}")).collect::<Vec<_>>(),
        best_swing.1,
        best_swing.2,
        (best_swing.0 / swing.len() as f64).sqrt()
    );
    let write = |s: &Section| {
        format!(
            "Section {{ gain_db: {:.5}, fz: {:.4}, qz: {:.6}, fp: {:.4}, qp: {:.6} }}",
            s.gain_db, s.fz, s.qz, s.fp, s.qp
        )
    };
    let pair = |v: &[Section]| format!("[\n    {},\n]", v.iter().map(write).collect::<Vec<_>>().join(",\n    "));
    let mut text = String::new();
    text += "//! The LA-2A's equations' measured parts, from its reference circuits (made by `tests/la2a_fit.rs` with `LM_FIT=1`:\n";
    text += "//! do not edit).\n\nuse super::sections::Section;\n\n";
    text += &format!(
        "/// The input transformer's source resistance, as the attenuator sees it\npub const SOURCE_OHMS: f64 = {source:.1};\n"
    );
    text += &format!("/// Its EMF per input volt\npub const EMF_PER_VOLT: f64 = {emf:.6};\n");
    text += &format!(
        "/// The amplifier's gain from the GAIN pot's wiper (at 1 kHz)\npub const AMP_GAIN: f64 = {amp_gain:.6};\n"
    );
    text += &format!(
        "/// The audio path's response (the transformers', the amplifier's), 0 dB at 1 kHz\npub static AMP: [Section; 3] = {};\n",
        pair(&amp)
    );
    text += &format!(
        "/// The sidechain's, from the wiper to V3's plates\npub static SIDE: [Section; 2] = {};\n",
        pair(&side)
    );
    text += &format!("/// From V3's plates to V4's\npub static PLATE: [Section; 2] = {};\n", pair(&plate));
    // Then the swing in the loop: the circuit's reduction, settled, COMPRESS and LIMIT from -10 to +5 dBu, against
    // the equations' (the light's fit the start)
    let points: Vec<(bool, f64)> =
        [false, true].iter().flat_map(|l| [-10.0, -5.0, 0.0, 5.0].map(|d| (*l, d))).collect();
    let settle = |circuit: bool, limit: bool, dbu: f64, swing: (f64, f64, f64)| -> f64 {
        let s = La2aSettings { gain: 30.0, peak_reduction: 60.0, limit, emphasis: 0.0, link: true };
        let a = 0.7746 * std::f64::consts::SQRT_2 * pow(10.0, dbu / 20.0) / 13.8;
        let mut r = 0.0;
        if circuit {
            let mut l = La2aCircuit::new(48000.0, T4Params::REFERENCE, None, 1);
            l.set(&s);
            for i in 0..72000 {
                let mut x = [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48000.0)) as f32];
                l.process(&mut x);
                r = l.reduction(0);
            }
        } else {
            let mut l = La2a::new(48000.0, T4Params::REFERENCE, None, 1);
            l.set(&s);
            l.set_swing(swing.0, swing.1, swing.2);
            for i in 0..72000 {
                let mut x = [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48000.0)) as f32];
                l.process(&mut x);
                r = l.reduction(0);
            }
        }
        r
    };
    let targets: Vec<f64> = std::thread::scope(|scope| {
        let handles: Vec<_> =
            points.iter().map(|&(l, d)| scope.spawn(move || settle(true, l, d, (0.0, 0.0, 0.0)))).collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let loop_error = |v: &[f64; 3]| -> f64 {
        let swing = (exp(v[0]), exp(v[1]), exp(v[2]).clamp(0.5, 16.0));
        points
            .iter()
            .zip(&targets)
            .map(|(&(l, d), t)| {
                let e = settle(false, l, d, swing) - t;
                e * e
            })
            .sum::<f64>()
    };
    let mut simplex: Vec<([f64; 3], f64)> = (0..4)
        .map(|i| {
            let mut v = [log(best_swing.1.0), log(best_swing.1.1), log(best_swing.2)];
            if i > 0 {
                v[i - 1] += 0.2;
            }
            let e = loop_error(&v);
            (v, e)
        })
        .collect();
    for _ in 0..60 {
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut c = [0.0; 3];
        for (v, _) in &simplex[..3] {
            for k in 0..3 {
                c[k] += v[k] / 3.0;
            }
        }
        let w = simplex[3].0;
        let at = |t: f64| [c[0] + t * (w[0] - c[0]), c[1] + t * (w[1] - c[1]), c[2] + t * (w[2] - c[2])];
        let r = at(-1.0);
        let fr = loop_error(&r);
        if fr < simplex[0].1 {
            let e = at(-2.0);
            let fe = loop_error(&e);
            simplex[3] = if fe < fr { (e, fe) } else { (r, fr) };
        } else if fr < simplex[2].1 {
            simplex[3] = (r, fr);
        } else {
            let k = at(0.5);
            let fk = loop_error(&k);
            if fk < simplex[3].1 {
                simplex[3] = (k, fk);
            } else {
                let b = simplex[0].0;
                for (v, f) in simplex.iter_mut().skip(1) {
                    for j in 0..3 {
                        v[j] = b[j] + 0.5 * (v[j] - b[j]);
                    }
                    *f = loop_error(v);
                }
            }
        }
    }
    simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
    let v = simplex[0].0;
    let best_swing = (simplex[0].1, (exp(v[0]), exp(v[1])), exp(v[2]).clamp(0.5, 16.0));
    eprintln!(
        "the loop: circuit {targets:.2?}; equations {:.2?} (V {:.1?}, N {:.2})",
        points
            .iter()
            .map(|&(l, d)| settle(false, l, d, (best_swing.1.0, best_swing.1.1, best_swing.2)))
            .collect::<Vec<_>>(),
        best_swing.1,
        best_swing.2
    );
    text += &format!(
        "/// V4's swing: a soft clip of its plate's voltage (V up, V down, its order), fitted to the panel's light and then\n/// to the reduction in the loop\npub const SWING_UP: f64 = {:.2};\npub const SWING_DOWN: f64 = {:.2};\npub const SWING_ORDER: f64 = {:.2};\n",
        best_swing.1.0, best_swing.1.1, best_swing.2
    );
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/la2a_fit.rs"), text).unwrap();
}

/// The attenuator's equations with a source resistance of @p ohms (the generator's search; COMPRESS, no emphasis)
fn attenuator_with(cell: f64, ohms: f64) -> (f64, f64) {
    let par = |x: f64, y: f64| x * y / (x + y);
    let zb = par(cell, 100e3);
    let zab = 0.05 + zb;
    let za = par(zab, 1.0 + 100e3);
    let zsa = 68e3 + za;
    let zs = par(zsa, 68e3);
    let vs = zs / (ohms + zs);
    let va = vs * za / zsa;
    let _ = attenuator;
    (va, va * zb / zab)
}
