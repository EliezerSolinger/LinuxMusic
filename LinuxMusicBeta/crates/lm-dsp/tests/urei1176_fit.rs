//! Makes `src/analog/urei1176_fit.rs` from the reference circuits (not a test: `LM_FIT=1 cargo test --release --test
//! urei1176_fit -- --ignored --nocapture`): the responses (the input to the FET's drain, the preamplifier, the output
//! amplifier, the sidechain to the rectifiers for each ratio) fitted as sections, the gain reduction stage's law over
//! the control's range, the rectifiers' bias and the control's rest for each ratio, the output's swing; then the
//! rectifiers' drop, resistance and gain calibrated in the loop against the circuit's reduction.
#![allow(clippy::print_stderr, clippy::needless_range_loop)]

use lm_dsp::analog::sections::{Section, fit_many};
use lm_dsp::analog::urei1176::{
    DRAIN_KNEE, DRAIN_SPAN, DRAIN_TERMS, LAW_FROM, LAW_POINTS, LAW_STEP, Ratio, Urei1176, Urei1176Circuit,
    Urei1176Settings, drain_basis, drain_gain, drain_pairs, input_network, reference,
};
use lm_dsp::analog::urei1176_fit as current;
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{cos, exp, log, log10, pow, sin};

/// The equations' rate (twice 48 kHz)
const RATE: f64 = 96000.0;

fn frequencies() -> Vec<f64> {
    (0..48).map(|k| 20.0 * pow(1000.0, k as f64 / 47.0)).collect()
}

fn db(c: &(f64, f64)) -> f64 {
    10.0 * log10(c.0 * c.0 + c.1 * c.1)
}

fn fit2(f: &[f64], target: &[f64]) -> (Vec<Section>, f64) {
    let level = target.iter().sum::<f64>() / target.len() as f64;
    fit_many(f, target, &[Section { gain_db: level, ..Section::FLAT }, Section::FLAT], RATE)
}

/// The output's peak (dBu) and the reduction after @p seconds of a 1 kHz tone at @p dbu
fn settle(circuit: bool, s: &Urei1176Settings, dbu: f64, seconds: f64, cal: Option<[f64; 7]>) -> (f64, f64) {
    let a = 0.7746 * std::f64::consts::SQRT_2 * pow(10.0, dbu / 20.0) / f64::from(VOLTS_PER_UNIT);
    let n = (seconds * 48000.0) as usize;
    let mut peak = 0.0f64;
    let mut r = 0.0;
    let mut go = |process: &mut dyn FnMut(&mut [f32]) -> f64| {
        for i in 0..n {
            let mut x = [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48000.0)) as f32];
            r = process(&mut x);
            if i > n - 4800 {
                peak = peak.max(f64::from(x[0]).abs());
            }
        }
    };
    if circuit {
        let mut u = Urei1176Circuit::with_settings(48000.0, None, 1, s);
        go(&mut |x| {
            u.process(x);
            u.reduction(0)
        });
    } else {
        let mut u = Urei1176::new(48000.0, None, 1);
        u.set(s);
        if let Some(c) = cal {
            u.calibrate(c);
        }
        go(&mut |x| {
            u.process(x);
            u.reduction(0)
        });
    }
    (20.0 * log10(peak * f64::from(VOLTS_PER_UNIT) / std::f64::consts::SQRT_2 / 0.7746), r)
}

#[test]
#[ignore]
fn make() {
    if std::env::var_os("LM_FIT").is_none() {
        return;
    }
    let f = frequencies();
    let s = Urei1176Settings::default();
    let controls: Vec<f64> = (0..LAW_POINTS).map(|k| LAW_FROM + LAW_STEP * k as f64).collect();
    let r0 = reference(&s, &f, &[]);
    let r = reference(&s, &f, &controls.iter().map(|c| c - r0.rest).collect::<Vec<_>>());
    eprintln!("rest {:.4}, FET {:?}", r.rest, r.fet);
    // The input transformer's core, linearized at rest, is not the core the circuit plays with: the whole path's
    // response from small tones through the circuit itself (GAIN REDUCTION off), against the linearized path's, goes
    // to the input's section (the transformer's place)
    let tones: Vec<f64> = std::thread::scope(|scope| {
        let h: Vec<_> = f
            .iter()
            .map(|hz| {
                let hz = *hz;
                scope.spawn(move || {
                    let mut u = Urei1176Circuit::with_settings(
                        48000.0,
                        None,
                        1,
                        &Urei1176Settings { off: true, ..Urei1176Settings::default() },
                    );
                    let a = 0.7746 * std::f64::consts::SQRT_2 * pow(10.0, -55.0 / 20.0) / f64::from(VOLTS_PER_UNIT);
                    let n = ((0.4 * 48000.0) as usize).max((12.0 * 48000.0 / hz) as usize);
                    let (mut s1, mut c1) = (0.0, 0.0);
                    for i in 0..2 * n {
                        let ph = 2.0 * std::f64::consts::PI * hz * i as f64 / 48000.0;
                        let mut x = [(a * sin(ph)) as f32];
                        u.process(&mut x);
                        if i >= n {
                            s1 += f64::from(x[0]) * sin(ph);
                            c1 += f64::from(x[0]) * cos(ph);
                        }
                    }
                    20.0 * log10(2.0 * (s1 * s1 + c1 * c1).sqrt() / n as f64 / a)
                })
            })
            .collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let linear: Vec<f64> = r.wiper.iter().zip(&r.output).map(|(w, o)| db(w) + db(o)).collect();
    let correction: Vec<f64> = tones.iter().zip(&linear).map(|(t, l)| t - l).collect();
    eprintln!(
        "the circuit's response against the linearized one: {:?}",
        correction.iter().step_by(6).map(|c| (c * 100.0).round() / 100.0).collect::<Vec<_>>()
    );
    // (the input's network, INPUT at 24 as measured, divided out: it plays as its own equations)
    let t = input_network(s.input);
    let (drain, e1) = fit2(
        &f,
        &r.drain
            .iter()
            .zip(&correction)
            .zip(&f)
            .map(|((d, c), hz)| {
                let (re, im) = t.response(*hz);
                db(d) + c - 10.0 * log10(re * re + im * im)
            })
            .collect::<Vec<_>>(),
    );
    let pre: Vec<f64> = r.preamp.iter().zip(&r.drain).map(|(p, d)| db(p) - db(d)).collect();
    let (preamp, e2) = fit2(&f, &pre);
    let (output, e3) = fit2(&f, &r.output.iter().map(db).collect::<Vec<_>>());
    eprintln!("fits rms: drain {e1:.3}, preamp {e2:.3}, output {e3:.3} dB");
    let mut a2 = Vec::new();
    let mut a3 = Vec::new();
    for (i, (x2, x3, bias, rest)) in r.sidechain.iter().enumerate() {
        let (s2, e2) = fit2(&f, &x2.iter().zip(&r.preamp).map(|(a, p)| db(a) - db(p)).collect::<Vec<_>>());
        let (s3, e3) = fit2(&f, &x3.iter().zip(&r.preamp).map(|(a, p)| db(a) - db(p)).collect::<Vec<_>>());
        eprintln!("ratio {i}: bias {bias:.4}, rest {rest:.4}, fits {e2:.3} {e3:.3} dB");
        a2.push(s2);
        a3.push(s3);
    }
    // The output's swing: GAIN REDUCTION off, the output's fundamental as the input rises
    let off = Urei1176Settings { off: true, ..s };
    let levels = [0.0, 6.0, 12.0, 16.0, 20.0, 24.0];
    let measured: Vec<(f64, f64)> = levels
        .iter()
        .map(|l| {
            let (out, _) = settle(true, &Urei1176Settings { input: 50.0, ..off }, *l - 30.0, 0.3, None);
            (*l - 30.0, out)
        })
        .collect();
    let gain = measured[0].1 - measured[0].0;
    let fundamental = |x: f64, v: f64, order: f64| {
        let (mut s1, n) = (0.0, 2000);
        for k in 0..n {
            let ph = 2.0 * std::f64::consts::PI * k as f64 / n as f64;
            let y = x * sin(ph);
            s1 += y * exp(-log(1.0 + pow((y / v).abs(), order)) / order) * sin(ph);
        }
        2.0 * s1 / n as f64
    };
    let mut swing = (f64::MAX, 30.0, 4.0);
    for k in 0..120 {
        let v = 5.0 * pow(20.0, k as f64 / 119.0);
        for order in [1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0] {
            let e: f64 = measured
                .iter()
                .map(|(i, o)| {
                    let peak_in = 0.7746 * std::f64::consts::SQRT_2 * pow(10.0, (i + gain) / 20.0);
                    let peak_out = 0.7746 * std::f64::consts::SQRT_2 * pow(10.0, o / 20.0);
                    let d = 20.0 * log10(fundamental(peak_in, v, order) / peak_out);
                    d * d
                })
                .sum();
            if e < swing.0 {
                swing = (e, v, order);
            }
        }
    }
    eprintln!(
        "output swing: {measured:.2?}; fitted V {:.1}, N {} (rms {:.3} dB)",
        swing.1,
        swing.2,
        (swing.0 / levels.len() as f64).sqrt()
    );
    // The FET's drain curve: the drain's signal against the linear one (the small signal's gain times the input), by
    // tones of rising amplitude: the gain's polynomial in the linear signal (relative weights: small signals count)
    let drain_curve = {
        let probe = Urei1176Settings { off: true, input: 40.0, ..s };
        let gain = drain_gain(&probe);
        // The curve's points: each bin of the linear signal from the smallest tone that reaches it (the means of a
        // tone's samples: the polynomial then follows the curve, not the scatter of a tone's dynamics)
        let width = 0.01;
        let bins = (2.0 * DRAIN_SPAN / width) as usize + 1;
        let mut points: Vec<Option<(f64, f64)>> = vec![None; bins];
        for share in [0.02, 0.05, 0.1, 0.2, 0.35, 0.5, 0.7, 1.0] {
            let reach = DRAIN_SPAN * share * 1.02;
            let (mut sum, mut count) = (vec![0.0; bins], vec![0usize; bins]);
            for (x, d) in drain_pairs(&probe, reach / gain) {
                let j = ((x + DRAIN_SPAN) / width + 0.5).floor();
                if j >= 0.0 && (j as usize) < bins && x.abs() <= reach * 0.995 {
                    sum[j as usize] += d;
                    count[j as usize] += 1;
                }
            }
            for j in 0..bins {
                if points[j].is_none() && count[j] > 2 {
                    points[j] = Some((j as f64 * width - DRAIN_SPAN, sum[j] / count[j] as f64));
                }
            }
        }
        // Least squares of the gain loss on the basis
        let mut normal = vec![vec![0.0; DRAIN_TERMS + 1]; DRAIN_TERMS];
        for (x, d) in points.iter().flatten().filter(|(x, d)| x.abs() > DRAIN_KNEE && d.abs() > 1e-6) {
            // (the target: the signal's gain loss, p = x / d - 1; relative to the signal's size)
            let weight = 1.0 / (x * x);
            let row = drain_basis(*x);
            for i in 0..DRAIN_TERMS {
                for j in 0..DRAIN_TERMS {
                    normal[i][j] += weight * row[i] * row[j];
                }
                normal[i][DRAIN_TERMS] += weight * row[i] * (x / d - 1.0);
            }
        }
        for c in 0..DRAIN_TERMS {
            let p = (c..DRAIN_TERMS).max_by(|a, b| normal[*a][c].abs().total_cmp(&normal[*b][c].abs())).unwrap();
            normal.swap(c, p);
            let pivot = normal[c][c];
            for j in c..=DRAIN_TERMS {
                normal[c][j] /= pivot;
            }
            for i in 0..DRAIN_TERMS {
                if i != c {
                    let f = normal[i][c];
                    for j in c..=DRAIN_TERMS {
                        let v = normal[c][j];
                        normal[i][j] -= f * v;
                    }
                }
            }
        }
        let a: Vec<f64> = (0..DRAIN_TERMS).map(|i| normal[i][DRAIN_TERMS]).collect();
        let at = |x: f64| {
            if x.abs() <= DRAIN_KNEE {
                return x;
            }
            let p: f64 = drain_basis(x).iter().zip(&a).map(|(b, a)| a * b).sum();
            x / (1.0 + p).max(0.2)
        };
        let worst = points.iter().flatten().map(|(x, d)| (at(*x) - d).abs()).fold(0.0, f64::max);
        eprintln!(
            "the drain's curve: gain {gain:.4}; at the linear +-0.1, 0.3, 0.5, 0.8, 1.2: {:?}; worst miss {worst:.4} V",
            [0.1, 0.3, 0.5, 0.8, 1.2]
                .map(|v: f64| ((at(v) * 1000.0).round() / 1000.0, (at(-v) * 1000.0).round() / 1000.0))
        );
        a
    };
    // The law
    let law: Vec<f64> = r.law.iter().map(|(_, g)| *g).collect();
    let write = |s: &Section| {
        format!(
            "Section {{ gain_db: {:.5}, fz: {:.4}, qz: {:.6}, fp: {:.4}, qp: {:.6} }}",
            s.gain_db, s.fz, s.qz, s.fp, s.qp
        )
    };
    let pair = |v: &[Section]| format!("[{}, {}]", write(&v[0]), write(&v[1]));
    let write_file = |cal: [f64; 7]| {
        let mut text = String::new();
        text += "//! The 1176's equations' measured parts, from its reference circuits (made by `tests/urei1176_fit.rs` with\n";
        text += "//! `LM_FIT=1`: do not edit).\n\nuse super::sections::Section;\n\n";
        text += &format!(
            "/// T1's primary to the FET's drain, at rest (the input's network before it plays as its equations)\npub static DRAIN: [Section; 2] = {};\n",
            pair(&drain)
        );
        text += &format!(
            "/// The drain to the preamplifier's output\npub static PREAMP: [Section; 2] = {};\n",
            pair(&preamp)
        );
        text += &format!(
            "/// The output amplifier (OUTPUT's wiper to the line)\npub static OUTPUT: [Section; 2] = {};\n",
            pair(&output)
        );
        text += &format!(
            "/// The preamplifier's output to the rectifiers' inputs, each ratio (4, 8, 12, 20, all)\npub static A2: [[Section; 2]; 5] = [{}];\npub static A3: [[Section; 2]; 5] = [{}];\n",
            a2.iter().map(|v| pair(v)).collect::<Vec<_>>().join(", "),
            a3.iter().map(|v| pair(v)).collect::<Vec<_>>().join(", ")
        );
        text += &format!(
            "/// The rectifiers' bias and the control's rest (the \"Q\" bias node), each ratio\npub static BIAS: [f64; 5] = [{}];\npub static REST: [f64; 5] = [{}];\n",
            r.sidechain.iter().map(|x| format!("{:.5}", x.2)).collect::<Vec<_>>().join(", "),
            r.sidechain.iter().map(|x| format!("{:.5}", x.3)).collect::<Vec<_>>().join(", ")
        );
        text += &format!(
            "/// The gain reduction stage's law: the preamplifier's level against its level at the reference's rest, the control\n/// from `LAW_FROM` by `LAW_STEP`\npub static LAW: [f64; {LAW_POINTS}] = [\n{}];\n",
            law.chunks(8)
                .map(|c| format!("    {},\n", c.iter().map(|x| format!("{x:.6e}")).collect::<Vec<_>>().join(", ")))
                .collect::<String>()
        );
        text += &format!(
            "/// The stages' swings: the preamplifier's (its rails'), the output's (fitted)\npub const PREAMP_SWING: f64 = 20.0;\npub const OUTPUT_SWING: f64 = {:.2};\npub const OUTPUT_ORDER: f64 = {:.1};\n",
            swing.1, swing.2
        );
        text += &format!(
            "/// The FET's threshold and beta (the netlist's), the control's rest the \"Q\" bias leaves (for the meter)\npub const FET_THRESHOLD: f64 = {:.6};\npub const FET_BETA: f64 = {:.6e};\npub const CALIBRATED_REST: f64 = {:.6};\n",
            r.fet.0, r.fet.1, r.rest
        );
        text += &format!(
            "/// The FET's drain curve: the drain's signal is its linear one over 1 plus these times `drain_basis`\npub static DRAIN_CURVE: [f64; {DRAIN_TERMS}] = [{}];\n",
            drain_curve.iter().map(|x| format!("{x:.6}")).collect::<Vec<_>>().join(", ")
        );
        text += "/// Each ratio's gain on the sidechain (4, 8, 12, 20, all), calibrated settled against the circuit\npub static RATIO_GAIN: [f64; 5] = [1.0; 5];\n";
        text += &format!(
            "/// Calibrated in the loop against the circuit: the sidechain's gain, the diodes' resistance, ATTACK's scale, the\n/// slow part's depth and time\npub const SIDECHAIN_GAIN: f64 = {:.5};\npub const DIODE_OHMS: f64 = {:.2};\npub const ATTACK_SCALE: f64 = {:.4};\npub const SLOW_DEPTH: f64 = {:.4};\npub const SLOW_TIME: f64 = {:.4};\n",
            cal[0], cal[1], cal[2], cal[3], cal[4]
        );
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/urei1176_fit.rs"), text).unwrap();
    };
    write_file([0.47, 200.0, 1.0, 0.0, 0.5, swing.1, swing.2]);
    eprintln!("written (the loop's calibration next: run again with LM_FIT=2)");
}

/// The output's level every 20 ms through a burst (0.5 s at -5 dBu) and the release after it (-35 dBu)
fn course(circuit: bool, s: &Urei1176Settings, cal: Option<[f64; 7]>) -> Vec<f64> {
    let (a, b) = (
        0.7746 * std::f64::consts::SQRT_2 * pow(10.0, -5.0 / 20.0) / f64::from(VOLTS_PER_UNIT),
        0.7746 * std::f64::consts::SQRT_2 * pow(10.0, -35.0 / 20.0) / f64::from(VOLTS_PER_UNIT),
    );
    let mut out = Vec::new();
    let mut peak = 0.0f32;
    let mut go = |process: &mut dyn FnMut(&mut [f32])| {
        for i in 0..72000 {
            let level = if i < 24000 { a } else { b };
            let mut x = [(level * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48000.0)) as f32];
            process(&mut x);
            peak = peak.max(x[0].abs());
            if i % 960 == 959 {
                out.push(20.0 * log10(f64::from(peak).max(1e-9)));
                peak = 0.0;
            }
        }
    };
    if circuit {
        let mut u = Urei1176Circuit::with_settings(48000.0, None, 1, s);
        go(&mut |x| u.process(x));
    } else {
        let mut u = Urei1176::new(48000.0, None, 1);
        u.set(s);
        if let Some(c) = cal {
            u.calibrate(c);
        }
        go(&mut |x| u.process(x));
    }
    out
}

/// The output's level (dBu) along the tests' upward sweep (0.3 s a step, -40 to +10 dBu), at @p ratio
fn sweep(circuit: bool, ratio: Ratio, cal: Option<[f64; 7]>) -> Vec<f64> {
    let s = Urei1176Settings { input: 50.0, output: 30.0, ratio, ..Urei1176Settings::default() };
    let mut out = Vec::new();
    let mut run = |process: &mut dyn FnMut(&mut [f32])| {
        let mut n = 0usize;
        for step in 0..=50 {
            let a =
                0.7746 * std::f64::consts::SQRT_2 * pow(10.0, (-40.0 + step as f64) / 20.0) / f64::from(VOLTS_PER_UNIT);
            let mut peak = 0.0f32;
            for i in 0..14400 {
                let mut x = [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * n as f64 / 48000.0)) as f32];
                process(&mut x);
                n += 1;
                if i >= 9600 {
                    peak = peak.max(x[0].abs());
                }
            }
            out.push(20.0 * log10(f64::from(peak) * f64::from(VOLTS_PER_UNIT) / std::f64::consts::SQRT_2 / 0.7746));
        }
    };
    if circuit {
        let mut u = Urei1176Circuit::with_settings(48000.0, None, 1, &s);
        run(&mut |x| u.process(x));
    } else {
        let mut u = Urei1176::new(48000.0, None, 1);
        u.set(&s);
        if let Some(c) = cal {
            u.calibrate(c);
        }
        run(&mut |x| u.process(x));
    }
    out
}

/// The loop's calibration (`LM_FIT=2`, after `make`): the sidechain's gain, the diodes' resistance, ATTACK's scale and
/// the slow part's depth and time, against the circuit's output: settled (4:1, 8:1 and 20:1, from under the threshold
/// to 30 dB over it) and through a burst and its release
#[test]
#[ignore]
fn calibrate() {
    if std::env::var("LM_FIT").as_deref() != Ok("2") {
        return;
    }
    let points: Vec<(Ratio, f64)> = [Ratio::Four, Ratio::Eight, Ratio::Twenty]
        .iter()
        .flat_map(|r| [-34.0, -30.0, -26.0, -20.0, -15.0, -10.0, 0.0].map(|d| (*r, d)))
        .collect();
    // (as the tests: INPUT full, OUTPUT at 30)
    let s = Urei1176Settings { input: 50.0, output: 30.0, ..Urei1176Settings::default() };
    let targets: Vec<f64> = std::thread::scope(|scope| {
        let h: Vec<_> = points
            .iter()
            .map(|&(ratio, d)| scope.spawn(move || settle(true, &Urei1176Settings { ratio, ..s }, d, 1.0, None).0))
            .collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    });
    // GAIN REDUCTION off, a tone up the output stage's swing: the drain's curve and the output's clip together
    let off = Urei1176Settings { off: true, ..s };
    let off_levels = [-30.0, -24.0, -18.0, -14.0, -10.0, -6.0];
    let off_targets: Vec<f64> = off_levels.iter().map(|d| settle(true, &off, *d, 0.3, None).0).collect();
    let reference_course = course(true, &s, None);
    let reference_sweeps: Vec<Vec<f64>> = [Ratio::Four, Ratio::Twenty].iter().map(|r| sweep(true, *r, None)).collect();
    eprintln!("circuit: {targets:.2?}");
    // (ATTACK's scale held within a factor of two of the schematic's: the manual's 20 to 800 us are its)
    let decode = |v: &[f64; 7]| {
        [exp(v[0]), exp(v[1]), exp(v[2]).clamp(0.5, 2.0), v[3], exp(v[4]), exp(v[5]), v[6].clamp(1.0, 8.0)]
    };
    let error = |v: &[f64; 7]| -> f64 {
        let cal = decode(v);
        let settled: f64 = std::thread::scope(|scope| {
            let h: Vec<_> = points
                .iter()
                .zip(&targets)
                .map(|(&(ratio, d), t)| {
                    scope.spawn(move || {
                        let e = settle(false, &Urei1176Settings { ratio, ..s }, d, 1.0, Some(cal)).0 - t;
                        e * e
                    })
                })
                .collect();
            h.into_iter().map(|h| h.join().unwrap()).sum()
        });
        let c = course(false, &s, Some(cal));
        // (from the second window: the first's peak is the onset's overshoot, a matter of microseconds)
        let moving: f64 =
            c.iter().zip(&reference_course).skip(1).map(|(a, b)| (a - b) * (a - b)).sum::<f64>() / (c.len() - 1) as f64;
        let swept: f64 = [Ratio::Four, Ratio::Twenty]
            .iter()
            .zip(&reference_sweeps)
            .map(|(r, reference)| {
                let got = sweep(false, *r, Some(cal));
                got.iter().zip(reference).map(|(a, b)| (a - b) * (a - b)).sum::<f64>() / got.len() as f64
            })
            .sum();
        let high: f64 = off_levels
            .iter()
            .zip(&off_targets)
            .map(|(d, t)| {
                let e = settle(false, &off, *d, 0.3, Some(cal)).0 - t;
                e * e
            })
            .sum::<f64>()
            / off_levels.len() as f64;
        settled / points.len() as f64 + moving + swept + 2.0 * high
    };
    let start = [log(0.47), log(200.0), 0.0, 0.0, log(0.5), log(current::OUTPUT_SWING), current::OUTPUT_ORDER];
    let steps = [0.3, 1.0, 0.5, 0.2, 0.7, 0.3, 0.7];
    let mut simplex: Vec<([f64; 7], f64)> = (0..8)
        .map(|i| {
            let mut v = start;
            if i > 0 {
                v[i - 1] += steps[i - 1];
            }
            let e = error(&v);
            (v, e)
        })
        .collect();
    for _ in 0..160 {
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut c = [0.0; 7];
        for (v, _) in &simplex[..7] {
            for k in 0..7 {
                c[k] += v[k] / 7.0;
            }
        }
        let w = simplex[7].0;
        let at = |t: f64| -> [f64; 7] { core::array::from_fn(|k| c[k] + t * (w[k] - c[k])) };
        let r = at(-1.0);
        let fr = error(&r);
        if fr < simplex[0].1 {
            let e = at(-2.0);
            let fe = error(&e);
            simplex[7] = if fe < fr { (e, fe) } else { (r, fr) };
        } else if fr < simplex[6].1 {
            simplex[7] = (r, fr);
        } else {
            let k = at(0.5);
            let fk = error(&k);
            if fk < simplex[7].1 {
                simplex[7] = (k, fk);
            } else {
                let b = simplex[0].0;
                for (v, f) in simplex.iter_mut().skip(1) {
                    for j in 0..7 {
                        v[j] = b[j] + 0.5 * (v[j] - b[j]);
                    }
                    *f = error(v);
                }
            }
        }
    }
    simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
    let cal = decode(&simplex[0].0);
    let got: Vec<f64> =
        points.iter().map(|&(ratio, d)| settle(false, &Urei1176Settings { ratio, ..s }, d, 1.0, Some(cal)).0).collect();
    let c = course(false, &s, Some(cal));
    let worst = c.iter().zip(&reference_course).skip(1).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    eprintln!("equations: {got:.2?}; the course's worst {worst:.2} dB; calibration {cal:.4?}");
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/urei1176_fit.rs");
    let text = std::fs::read_to_string(path).unwrap();
    let mut out = String::new();
    for line in text.lines() {
        let line = if line.starts_with("pub const SIDECHAIN_GAIN") {
            format!("pub const SIDECHAIN_GAIN: f64 = {:.5};", cal[0])
        } else if line.starts_with("pub const DIODE_OHMS") {
            format!("pub const DIODE_OHMS: f64 = {:.2};", cal[1])
        } else if line.starts_with("pub const ATTACK_SCALE") {
            format!("pub const ATTACK_SCALE: f64 = {:.4};", cal[2])
        } else if line.starts_with("pub const SLOW_DEPTH") {
            format!("pub const SLOW_DEPTH: f64 = {:.4};", cal[3])
        } else if line.starts_with("pub const SLOW_TIME") {
            format!("pub const SLOW_TIME: f64 = {:.4};", cal[4])
        } else if line.starts_with("pub const OUTPUT_SWING") {
            format!("pub const OUTPUT_SWING: f64 = {:.3};", cal[5])
        } else if line.starts_with("pub const OUTPUT_ORDER") {
            format!("pub const OUTPUT_ORDER: f64 = {:.3};", cal[6])
        } else {
            line.to_string()
        };
        out += &line;
        out += "\n";
    }
    std::fs::write(path, out).unwrap();
    let _ = cos;
}

/// The ratios' gains (`LM_FIT=3`, after `calibrate`): each ratio's settled levels against the circuit's, the rest of
/// the calibration held
#[test]
#[ignore]
fn ratios() {
    if std::env::var("LM_FIT").as_deref() != Ok("3") {
        return;
    }
    let ratios = [Ratio::Four, Ratio::Eight, Ratio::Twelve, Ratio::Twenty, Ratio::All];
    let levels = [-30.0, -24.0, -20.0, -16.0, -12.0, -8.0, -4.0, 0.0];
    let base = Urei1176Settings { input: 50.0, output: 30.0, ..Urei1176Settings::default() };
    let gains: Vec<f64> = std::thread::scope(|scope| {
        let h: Vec<_> = ratios
            .iter()
            .map(|&ratio| {
                scope.spawn(move || {
                    let s = Urei1176Settings { ratio, ..base };
                    let targets: Vec<f64> = levels.iter().map(|d| settle(true, &s, *d, 1.0, None).0).collect();
                    let error = |g: f64| -> f64 {
                        levels
                            .iter()
                            .zip(&targets)
                            .map(|(d, t)| {
                                let a =
                                    0.7746 * std::f64::consts::SQRT_2 * pow(10.0, d / 20.0) / f64::from(VOLTS_PER_UNIT);
                                let mut u = Urei1176::new(48000.0, None, 1);
                                u.set(&s);
                                u.calibrate_ratio(g);
                                let mut peak = 0.0f32;
                                for i in 0..48000 {
                                    let mut x =
                                        [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48000.0)) as f32];
                                    u.process(&mut x);
                                    if i > 43200 {
                                        peak = peak.max(x[0].abs());
                                    }
                                }
                                let out = 20.0
                                    * log10(
                                        f64::from(peak) * f64::from(VOLTS_PER_UNIT) / std::f64::consts::SQRT_2 / 0.7746,
                                    );
                                (out - t) * (out - t)
                            })
                            .sum()
                    };
                    // a golden section on the gain's logarithm, a factor of two either way
                    let (mut a, mut b) = (-0.7f64, 0.7f64);
                    let phi = 0.618_034;
                    for _ in 0..24 {
                        let (c, d) = (b - phi * (b - a), a + phi * (b - a));
                        if error(exp(c)) < error(exp(d)) { b = d } else { a = c }
                    }
                    let g = exp(0.5 * (a + b));
                    eprintln!("{ratio:?}: gain {g:.4}, rms {:.3} dB", (error(g) / levels.len() as f64).sqrt());
                    g
                })
            })
            .collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/analog/urei1176_fit.rs");
    let text = std::fs::read_to_string(path).unwrap();
    let mut out = String::new();
    for line in text.lines() {
        if line.starts_with("pub static RATIO_GAIN") {
            out += &format!(
                "pub static RATIO_GAIN: [f64; 5] = [{}];\n",
                gains.iter().map(|g| format!("{g:.5}")).collect::<Vec<_>>().join(", ")
            );
        } else {
            out += line;
            out += "\n";
        }
    }
    std::fs::write(path, out).unwrap();
}
