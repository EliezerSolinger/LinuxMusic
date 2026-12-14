//! API 550A / 550B: the equations against the reference circuit, and against the manuals' behaviour (the steps, the
//! stepped frequencies, the reciprocal curves, the proportional Q, the shelves, the 2520's limiting, the noise)

#![allow(clippy::print_stderr)]

use lm_dsp::analog::api550::{Api550, Api550Circuit, Api550Settings, BandSettings, Model, STEPS_DB, measure};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;

fn settings(bands: &[(usize, i8, bool)]) -> Api550Settings {
    let mut s = Api550Settings::default();
    for (i, (f, step, shelf)) in bands.iter().enumerate() {
        s.bands[i] = BandSettings { frequency: *f, step: *step, shelf: *shelf };
    }
    s
}

fn unit(model: Model) -> Api550 {
    Api550::new(model, 48000.0, None, 1)
}

const FREQS: [f64; 16] = [
    30.0, 60.0, 120.0, 250.0, 500.0, 1000.0, 2000.0, 3000.0, 4000.0, 6000.0, 8000.0, 10000.0, 12500.0, 14000.0, 18000.0, 20000.0,
];

/// The worst difference (dB) between the equations and the circuit's small-signal response at @p s
fn worst(model: Model, s: &Api550Settings, what: &str) -> f64 {
    let eq = unit(model);
    let circuit = measure(model, s, &FREQS);
    let w = FREQS.iter().zip(&circuit).map(|(f, c)| (eq.response_db(s, *f) - c).abs()).fold(0.0, f64::max);
    eprintln!("{what}: equations against circuit, worst {w:.3} dB");
    w
}

/// Every band at every frequency, +12 and -12 dB (peaks) and the shelves at +9 and -6, alone: within 0.5 dB
#[test]
fn equations_match_circuit_every_position() {
    for model in [Model::A, Model::B] {
        let bands = model.bands();
        let mut worst_all: f64 = 0.0;
        for (b, spec) in bands.iter().enumerate() {
            for k in 0..spec.frequencies.len() {
                for (step, shelf) in [(5i8, false), (-5, false), (4, true), (-3, true)] {
                    if shelf && spec.shelf == lm_dsp::analog::api550::Shelf::None {
                        continue;
                    }
                    let mut list = vec![(0usize, 0i8, false); b + 1];
                    list[b] = (k, step, shelf);
                    let w = worst(model, &settings(&list), &format!("{model:?} {} {k} {step} {shelf}", spec.name));
                    worst_all = worst_all.max(w);
                }
            }
        }
        // (the 15 to 20 kHz peaks, 4 octaves narrow: both discretizations, the circuit's at 384 kHz and the filter's at 192 kHz, warp
        // their skirts: 0.8 dB there, under 0.5 dB everywhere else)
        assert!(worst_all < 0.8, "{model:?}: {worst_all}");
    }
}

/// The bands together share the amplifier: the combinations (boosts and cuts at once) too
#[test]
fn equations_match_circuit_combinations() {
    let a = settings(&[(3, 5, false), (4, -3, false), (3, 4, true)]);
    assert!(worst(Model::A, &a, "A mixed") < 0.5);
    let b = settings(&[(3, 5, true), (3, 3, false), (4, -4, false), (4, 5, false)]);
    assert!(worst(Model::B, &b, "B mixed") < 0.5);
    let b = settings(&[(2, -5, true), (6, 5, false), (2, 5, false), (6, -5, true)]);
    assert!(worst(Model::B, &b, "B mixed 2") < 0.5);
}

/// The step switch: a lone peak's gain at its centre is the panel's step, for every band and every frequency,
/// boost and cut (the manual: 12 dB at most, five steps)
#[test]
fn steps_are_the_panels() {
    for model in [Model::A, Model::B] {
        let u = unit(model);
        for (b, spec) in model.bands().iter().enumerate() {
            for (k, f) in spec.frequencies.iter().enumerate() {
                for step in 1..=5i8 {
                    for sign in [1i8, -1] {
                        let mut list = vec![(0usize, 0i8, false); b + 1];
                        list[b] = (k, step * sign, false);
                        let s = settings(&list);
                        // the peak's centre: the largest response within +-15 % of the marked frequency
                        let g = (0..=60)
                            .map(|i| f * (0.85 + 0.005 * f64::from(i)))
                            .map(|x| u.response_db(&s, x))
                            .fold(0.0f64, |m, v| if v.abs() > m.abs() { v } else { m });
                        let want = STEPS_DB[step as usize] * f64::from(sign);
                        assert!((g - want).abs() < 0.2, "{model:?} {} {f} Hz step {step}: {g} want {want}", spec.name);
                    }
                }
            }
        }
    }
}

/// The manuals' frequency tables: the centres (the response's extreme) sit at the marked frequencies
#[test]
fn centres_at_the_marked_frequencies() {
    for model in [Model::A, Model::B] {
        let u = unit(model);
        for (b, spec) in model.bands().iter().enumerate() {
            for (k, f) in spec.frequencies.iter().enumerate() {
                let mut list = vec![(0usize, 0i8, false); b + 1];
                list[b] = (k, 5, false);
                let s = settings(&list);
                let peak = (0..=400)
                    .map(|i| f * (0.7 + 0.001 * f64::from(i)))
                    .max_by(|x, y| u.response_db(&s, *x).total_cmp(&u.response_db(&s, *y)))
                    .unwrap();
                assert!((peak / f - 1.0).abs() < 0.04, "{model:?} {} {f}: peak at {peak}", spec.name);
            }
        }
    }
}

/// Reciprocal: the same step cut undoes the boost, at every frequency of every band, shelves included
#[test]
fn reciprocal() {
    for model in [Model::A, Model::B] {
        let u = unit(model);
        for (b, spec) in model.bands().iter().enumerate() {
            for shelf in [false, true] {
                if shelf && spec.shelf == lm_dsp::analog::api550::Shelf::None {
                    continue;
                }
                for step in 1..=5i8 {
                    let mut list = vec![(0usize, 0i8, false); b + 1];
                    list[b] = (2, step, shelf);
                    let up = settings(&list);
                    list[b] = (2, -step, shelf);
                    let down = settings(&list);
                    for f in FREQS {
                        let sum = u.response_db(&up, f) + u.response_db(&down, f);
                        assert!(sum.abs() < 1e-6, "{model:?} {} step {step} {f} Hz: {sum}", spec.name);
                    }
                }
            }
        }
    }
}

/// Proportional Q: the bandwidth (between the points at half the gain in dB) narrows as the boost or cut grows
#[test]
fn proportional_q() {
    let u = unit(Model::A);
    // the 800 Hz mid
    let q_of = |step: i8| {
        let s = settings(&[(0, 0, false), (3, step, false)]);
        let peak = u.response_db(&s, 800.0);
        let half = peak / 2.0;
        let mut lo = 800.0;
        while u.response_db(&s, lo) * half.signum() > half.abs() && lo > 20.0 {
            lo *= 0.999;
        }
        let mut hi = 800.0;
        while u.response_db(&s, hi) * half.signum() > half.abs() && hi < 20000.0 {
            hi *= 1.001;
        }
        800.0 / (hi - lo)
    };
    let qs: Vec<f64> = [1, 2, 3, 4, 5, -1, -3, -5].iter().map(|s| q_of(*s)).collect();
    eprintln!("Q at +2 +4 +6 +9 +12 and -2 -6 -12: {qs:.2?}");
    assert!(qs[0] < qs[1] && qs[1] < qs[2] && qs[2] < qs[3] && qs[3] < qs[4], "boost: {qs:?}");
    assert!(qs[4] > 2.0 * qs[0], "{qs:?}");
    // the cut is the boost's mirror: the same Q at the same step
    assert!((qs[5] - qs[0]).abs() / qs[0] < 0.02 && (qs[7] - qs[4]).abs() / qs[4] < 0.02, "{qs:?}");
}

/// The shelves: the low shelf's gain reaches the step far below its frequency and is gone far above it, the high shelf's the
/// other way round, both undone by the peak switch
#[test]
fn shelves() {
    for (model, low, high) in [(Model::A, 1usize, 2usize), (Model::B, 3, 3)] {
        let u = unit(model);
        let n = model.bands().len();
        let mut list = vec![(0usize, 0i8, false); n];
        list[0] = (low, 5, true);
        let s = settings(&list);
        let f = model.bands()[0].frequencies[low];
        let (deep, near, far) = (u.response_db(&s, f / 10.0), u.response_db(&s, f), u.response_db(&s, f * 10.0));
        eprintln!("{model:?} low shelf {f} Hz +12: {deep:.2} {near:.2} {far:.2}");
        assert!(deep > 11.4 && near > 4.0 && near < 9.0 && far < 1.0, "{deep} {near} {far}");
        let peak = settings(&[(low, 5, false)]);
        assert!(u.response_db(&peak, f / 10.0) < 1.0);
        let mut list = vec![(0usize, 0i8, false); n];
        list[n - 1] = (high, 5, true);
        let s = settings(&list);
        let f = model.bands()[n - 1].frequencies[high];
        let (far_low, near, top) = (u.response_db(&s, f / 10.0), u.response_db(&s, f), u.response_db(&s, (f * 1.8).min(23000.0)));
        eprintln!("{model:?} high shelf {f} Hz +12: {far_low:.2} {near:.2} {top:.2}");
        assert!(far_low < 1.0 && near > 3.0 && top > near, "{far_low} {near} {top}");
    }
}

/// The 550A's band-pass switch: 50 Hz to 15 kHz
#[test]
fn band_pass() {
    let u = unit(Model::A);
    let mut s = Api550Settings::default();
    s.band_pass = true;
    let r = |f| u.response_db(&s, f);
    eprintln!("band-pass: 20 Hz {:.1}, 50 {:.1}, 1k {:.2}, 15k {:.1}", r(20.0), r(50.0), r(1000.0), r(15000.0));
    assert!(r(20.0) < -10.0 && (r(50.0) + 3.0).abs() < 0.5 && r(1000.0).abs() < 0.2 && (r(15000.0) + 3.0).abs() < 0.8);
    // the 550B has no such switch
    let b = unit(Model::B);
    assert!(b.response_db(&s, 20.0).abs() < 1e-9);
}

/// (fundamental volts peak, THD in percent) of a sine of @p volts peak at @p freq through @p process
fn sine_run(volts: f64, freq: f64, mut process: impl FnMut(&mut [f32])) -> (f64, f64) {
    let rate = 48000.0;
    let n = 48000;
    let mut out = Vec::new();
    for i in 0..n {
        let mut f = [(volts / f64::from(VOLTS_PER_UNIT) * (2.0 * std::f64::consts::PI * freq * i as f64 / rate).sin()) as f32];
        process(&mut f);
        out.push(f64::from(f[0]) * f64::from(VOLTS_PER_UNIT));
    }
    let tail = &out[n / 2..];
    let m = tail.len() as f64;
    let amp = |k: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in tail.iter().enumerate() {
            let w = 2.0 * std::f64::consts::PI * freq * k * (i + n / 2) as f64 / rate;
            re += v * w.cos();
            im += v * w.sin();
        }
        2.0 * (re * re + im * im).sqrt() / m
    };
    let f1 = amp(1.0);
    let harm: f64 = (2..10).map(|k| amp(f64::from(k)).powi(2)).sum::<f64>().sqrt();
    (f1, harm / f1 * 100.0)
}

/// The data sheet: nominal levels -15 to +15 dBu clean, distortion 0.07 % at most at +18 dBu out, clipping near +30 dBu
/// (+-16 V rails): the 2520's gentle limiting, past the spec's points
#[test]
fn limiting_and_distortion() {
    // +18 dBu is 6.16 V RMS, 8.7 V peak
    for model in [Model::A, Model::B] {
        let mut u = unit(model);
        let (f1, thd) = sine_run(8.7, 1000.0, |f| u.process(f));
        eprintln!("{model:?} +18 dBu: {f1:.3} V, THD {thd:.4} %");
        assert!((f1 - 8.7).abs() < 0.1 && thd < 0.07 && thd > 0.005, "{f1} {thd}");
        let mut u = unit(model);
        let (_, thd) = sine_run(1.736, 1000.0, |f| u.process(f)); // +4 dBu
        assert!(thd < 0.005, "{thd}");
        // way past it the output holds under the rails (the fundamental of a clipped wave may exceed its peak a little)
        let mut u = unit(model);
        let (f1, thd) = sine_run(40.0, 1000.0, |f| u.process(f));
        eprintln!("{model:?} 40 V in: {f1:.2} V, THD {thd:.1} %");
        assert!(f1 < 21.0 && f1 > 15.0 && thd > 5.0, "{f1} {thd}");
        // with 12 dB of boost the amplifier works harder: more distortion at the same input
        let mut flat = unit(model);
        let (_, thd_flat) = sine_run(4.0, 1000.0, |f| flat.process(f));
        let mut boosted = unit(model);
        let band = if model == Model::A { (1, 1usize) } else { (2, 0usize) };
        let mut list = vec![(0usize, 0i8, false); band.0 + 1];
        list[band.0] = (band.1, 5, false);
        boosted.set(&settings(&list));
        let (g, thd_boost) = sine_run(4.0, 1000.0, |f| boosted.process(f));
        eprintln!("{model:?} 4 V in with boost: {g:.2} V out, THD {thd_boost:.4} % (flat {thd_flat:.4} %)");
        assert!(thd_boost >= thd_flat);
    }
}

/// The equations' limiting against the circuit's (the amplifier's compression): the level within 0.5 dB up to +24 dBu
/// out, the distortion at the spec's +18 dBu within a factor of 2 (the circuit's loop-gain compression is not
/// a static curve: documented in docs/analogicos.md)
#[test]
fn limiting_against_circuit() {
    for (volts, tolerance_db) in [(1.0, 0.1), (8.7, 0.1), (12.0, 0.3), (14.0, 0.3), (16.0, 0.5)] {
        let mut c = Api550Circuit::new(Model::A, 48000.0, 1);
        let (cf, cthd) = sine_run(volts, 1000.0, |f| c.process(f));
        let mut e = unit(Model::A);
        let (ef, ethd) = sine_run(volts, 1000.0, |f| e.process(f));
        let d = 20.0 * (ef / cf).log10();
        eprintln!("{volts} V in: circuit {cf:.3} V THD {cthd:.4} %, equations {ef:.3} V THD {ethd:.4} %  ({d:.2} dB)");
        assert!(d.abs() < tolerance_db, "{volts}: {d}");
        if volts == 8.7 {
            assert!(ethd / cthd > 0.5 && ethd / cthd < 2.0, "{ethd} {cthd}");
        }
    }
}

/// Noise: the data sheet's < -98 dBu (20 Hz to 20 kHz); a unit out of circuit is a wire
#[test]
fn noise_floor() {
    for model in [Model::A, Model::B] {
        let mut u = unit(model);
        let mut sum = 0.0;
        let n = 96000;
        for _ in 0..n {
            let mut f = [0.0f32];
            u.process(&mut f);
            let v = f64::from(f[0]) * f64::from(VOLTS_PER_UNIT);
            sum += v * v;
        }
        let rms = (sum / f64::from(n)).sqrt();
        // measured over 0 to 24 kHz; the band of 20 kHz carries 20/24 of the power
        let dbu = 20.0 * (rms * (20.0f64 / 24.0).sqrt() / 0.7746).log10();
        eprintln!("{model:?} noise {dbu:.1} dBu");
        assert!((dbu + 98.0).abs() < 1.0, "{dbu}");
    }
    let mut s = Api550Settings::default();
    s.in_circuit = false;
    let mut u = unit(Model::B);
    u.set(&s);
    let mut f = [0.25f32];
    u.process(&mut f);
    assert_eq!(f[0], 0.25);
}

/// Level alignment: +4 dBu (1.228 V RMS) in is -18 dBFS and comes out at the same level, flat
#[test]
fn alignment() {
    let mut u = unit(Model::B);
    let (f1, _) = sine_run(1.228 * std::f64::consts::SQRT_2, 1000.0, |f| u.process(f));
    assert!((f1 / (1.228 * std::f64::consts::SQRT_2) - 1.0).abs() < 0.002, "{f1}");
}

/// A unit's parts differ from the reference's by their tolerances, within 5 % of the frequency
#[test]
fn units_differ_a_little() {
    let reference = unit(Model::A);
    let other = Api550::new(Model::A, 48000.0, Some(12345), 1);
    let s = settings(&[(0, 0, false), (4, 5, false)]);
    let a = reference.response_db(&s, 1500.0);
    let b = other.response_db(&s, 1500.0);
    eprintln!("reference {a:.2} dB, unit {b:.2} dB at 1.5 kHz");
    assert!(a != b && (a - b).abs() < 3.0);
}
