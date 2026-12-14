//! The API 560's equations against the manual's/API's numbers (centers, range, flat at rest, IN/OUT, proportional Q) and
//! against its reference circuit.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::api560::{Api560, Api560Settings, FREQUENCIES, measure};
use lm_dsp::math::{log10, sin};

const RATE: f64 = 48000.0;

fn gain(u: &mut Api560, f: f64) -> f64 {
    let a = 0.1;
    let n = ((0.4 * RATE) as usize).max((12.0 * RATE / f) as usize);
    let mut peak = 0.0f64;
    for i in 0..2 * n {
        let mut x = [(a * sin(2.0 * std::f64::consts::PI * f * i as f64 / RATE)) as f32];
        u.process(&mut x);
        if i >= n {
            peak = peak.max(f64::from(x[0]).abs());
        }
    }
    20.0 * log10(peak / a)
}

fn one(band: usize, db: f64) -> Api560Settings {
    let mut s = Api560Settings::default();
    s.bands[band] = db;
    s
}

#[test]
fn flat_at_rest() {
    let mut u = Api560::new(RATE, None, 1);
    for f in [30.0, 100.0, 1000.0, 5000.0, 16000.0] {
        let g = gain(&mut u, f);
        eprintln!("flat {f}: {g:.3} dB");
        assert!(g.abs() < 0.25, "{f}: {g}");
    }
}

/// Each slider alone at full travel: +12 dB (-12 dB) at its center, to 0.3 dB, and the peak is at the center
#[test]
fn ranges_and_centers() {
    let u = Api560::new(RATE, None, 1);
    for (k, f) in FREQUENCIES.iter().enumerate() {
        for sign in [1.0, -1.0] {
            let s = one(k, 12.0 * sign);
            let g = u.response_db(&s, *f);
            eprintln!("band {k} {f} Hz: {g:+.2} dB");
            assert!((g - 12.0 * sign).abs() < 0.3, "{f}: {g}");
            // the extremum within a tenth of an octave of the center
            let (mut best, mut at) = (0.0f64, 0.0);
            for i in 0..400 {
                let x = f * 2f64.powf(-1.0 + i as f64 / 200.0);
                let v = u.response_db(&s, x) * sign;
                if v > best {
                    best = v;
                    at = x;
                }
            }
            assert!((at / f).log2().abs() < 0.1, "{f}: extremum at {at}");
        }
    }
}

/// The sliders in between: the dB marks hold (an isolated band at its center)
#[test]
fn marks_hold() {
    let u = Api560::new(RATE, None, 1);
    for k in [2, 5, 8] {
        for db in [-9.0, -4.0, -1.0, 2.0, 6.0, 10.0] {
            let g = u.response_db(&one(k, db), FREQUENCIES[k]);
            assert!((g - db).abs() < 0.3, "band {k} {db}: {g}");
        }
    }
}

/// Proportional Q: the half-gain width narrows with the setting; boost and cut alike (the shape in dB mirrors)
#[test]
fn proportional_q() {
    let u = Api560::new(RATE, None, 1);
    let width = |db: f64| {
        let s = one(5, db);
        let half = db / 2.0;
        let (mut lo, mut hi) = (1000.0, 1000.0);
        for i in 0..4000 {
            let f = 1000.0 * 2f64.powf(-3.0 + i as f64 / 666.0);
            let v = u.response_db(&s, f);
            if (v - half) * db.signum() >= 0.0 {
                if lo == 1000.0 && f < 1000.0 {
                    lo = f;
                }
                if f > 1000.0 {
                    hi = f;
                }
            }
        }
        (hi / lo).log2()
    };
    let (w3, w6, w12, wc12) = (width(3.0), width(6.0), width(12.0), width(-12.0));
    eprintln!("octaves at half gain: 3 dB {w3:.2}, 6 dB {w6:.2}, 12 dB {w12:.2}, -12 dB {wc12:.2}");
    assert!(w3 > w6 && w6 > w12, "{w3} {w6} {w12}");
    assert!(w12 > 0.7 && w12 < 1.3, "{w12}");
    assert!((w12 - wc12).abs() < 0.15, "boost {w12} cut {wc12}");
}

/// Neighbors combine: two adjacent sliders at +12 give more at the point between them than either alone
#[test]
fn interaction() {
    let u = Api560::new(RATE, None, 1);
    let mut s = Api560Settings::default();
    s.bands[4] = 12.0;
    s.bands[5] = 12.0;
    let between = 707.0;
    let both = u.response_db(&s, between);
    let alone = u.response_db(&one(5, 12.0), between);
    eprintln!("between: both {both:.2} dB, one {alone:.2} dB");
    assert!(both > alone + 3.0);
    // one slider up leaks into the neighbors (the octave's skirt) but not into the far bands
    let skirt = u.response_db(&one(5, 12.0), 500.0);
    let far = u.response_db(&one(5, 12.0), 62.5);
    eprintln!("skirt at an octave {skirt:.2} dB, far {far:.2} dB");
    assert!(skirt > 0.5 && skirt < 6.0 && far.abs() < 0.5);
}

#[test]
fn out_is_flat() {
    let mut s = one(5, 12.0);
    s.engaged = false;
    let mut u = Api560::new(RATE, None, 1);
    u.set(&s);
    let _ = gain(&mut u, 1000.0);
    for f in [300.0, 1000.0, 3000.0] {
        let g = gain(&mut u, f);
        assert!(g.abs() < 0.05, "{f}: {g}");
    }
}

/// The equations and the played filter (bilinear at four times the rate behind half-band filters) against the circuit:
/// 0.3 dB up to 12.5 kHz; above it (the 8 kHz and 16 kHz bands' skirts, the resamplers' last 0.1 dB) 1.1 dB
#[test]
fn equations_follow_the_circuit() {
    let f: Vec<f64> = (0..40).map(|k| 30.0 * (16000.0f64 / 30.0).powf(k as f64 / 39.0)).collect();
    let flat = measure(&Api560Settings::default(), &f);
    let mut cases = vec![one(0, 12.0), one(3, -12.0), one(5, 7.0), one(9, 12.0), one(8, -6.0)];
    cases.push(Api560Settings { bands: [4.0, -3.0, 8.0, -12.0, 6.0, 12.0, -7.0, 3.0, -9.0, 5.0], engaged: true });
    cases.push(Api560Settings { bands: [12.0; 10], engaged: true });
    cases.push(Api560Settings { bands: [-12.0; 10], engaged: true });
    cases.push(Api560Settings { bands: [12.0, -12.0, 12.0, -12.0, 12.0, -12.0, 12.0, -12.0, 12.0, -12.0], engaged: true });
    let u = Api560::new(RATE, None, 1);
    let mut failures = 0;
    for s in cases {
        let circuit = measure(&s, &f);
        let mut played = Api560::new(RATE, None, 1);
        played.set(&s);
        let (mut worst_eq, mut worst_play, mut at, mut worst_top) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for (i, x) in f.iter().enumerate() {
            let c = circuit[i] - flat[i];
            worst_eq = worst_eq.max((u.response_db(&s, *x) - c).abs());
            if i % 3 == 0 {
                let e = (gain(&mut played, *x) - c).abs();
                if *x > 12500.0 {
                    worst_top = worst_top.max(e);
                } else if e > worst_play {
                    worst_play = e;
                    at = *x;
                }
            }
        }
        eprintln!("{:?}: equations {worst_eq:.2} dB, played {worst_play:.2} dB (to 12.5 kHz; worst at {at:.0} Hz), {worst_top:.2} dB above", s.bands);
        failures += usize::from(worst_eq >= 0.3 || worst_play >= 0.3 || worst_top >= 1.1);
    }
    assert_eq!(failures, 0);
}

/// Specs: the transformer's corner (30 Hz within 0.25 dB), the soft limit (clean at +20 dBu, limiting past +28 dBu),
/// the noise
#[test]
fn specs() {
    let mut u = Api560::new(RATE, None, 1);
    let g30 = gain(&mut u, 30.0);
    let g20k = gain(&mut u, 18000.0);
    eprintln!("30 Hz {g30:.3} dB, 18 kHz {g20k:.3} dB");
    assert!(g30 > -0.25 && g20k > -0.25);
    // +20 dBu: 0.7746 * 10 * sqrt 2 volts peak
    let units = |dbu: f64| 0.7746 * 10f64.powf(dbu / 20.0) * std::f64::consts::SQRT_2 / 13.8;
    let mut hot = Api560::new(RATE, None, 1);
    let a = units(20.0);
    let n = 48000;
    let (mut re, mut im, mut fund) = (0.0, 0.0, 0.0);
    let mut y = Vec::new();
    for i in 0..n {
        let mut x = [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE)) as f32];
        hot.process(&mut x);
        y.push(f64::from(x[0]));
    }
    let tail = &y[n / 2..];
    for h in [1usize, 2, 3, 4, 5] {
        let (mut r, mut m) = (0.0, 0.0);
        for (i, v) in tail.iter().enumerate() {
            let w = 2.0 * std::f64::consts::PI * 1000.0 * h as f64 * (i + n / 2) as f64 / RATE;
            r += v * w.cos();
            m += v * w.sin();
        }
        let mag = (r * r + m * m).sqrt();
        if h == 1 { fund = mag } else { re += mag * mag; }
        im += 0.0;
    }
    let thd = re.sqrt() / fund;
    let _ = im;
    eprintln!("THD at +20 dBu: {:.4} %", thd * 100.0);
    assert!(thd < 0.0005, "{thd}");
    // clipping: a +34 dBu sine tops out near +28 dBu (2.0 units)
    let mut clip = Api560::new(RATE, None, 1);
    let mut top = 0.0f64;
    for i in 0..9600 {
        let mut x = [(units(34.0) * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE)) as f32];
        clip.process(&mut x);
        top = top.max(f64::from(x[0]).abs());
    }
    eprintln!("clip level {:.2} units (2.0 = +28 dBu)", top);
    assert!(top > 1.8 && top < 2.2);
    // noise: silent input, -90 dBu RMS over 20..20 k (equalizer in), -95 out
    let rms_dbu = |engaged: bool| {
        let mut q = Api560::new(RATE, None, 1);
        q.set(&Api560Settings { engaged, ..Default::default() });
        let mut acc = 0.0;
        let n = 96000;
        for _ in 0..4800 {
            q.process(&mut [0.0]);
        }
        for _ in 0..n {
            let mut x = [0.0f32];
            q.process(&mut x);
            acc += f64::from(x[0]) * f64::from(x[0]);
        }
        let volts = (acc / n as f64).sqrt() * 13.8;
        // (the white band is 24 kHz here: scale to 20 kHz)
        20.0 * log10(volts * (20e3f64 / 24e3).sqrt() / 0.7746)
    };
    let (ni, no) = (rms_dbu(true), rms_dbu(false));
    eprintln!("noise in {ni:.1} dBu, out {no:.1} dBu");
    assert!((ni + 90.0).abs() < 1.0 && (no + 95.0).abs() < 1.0);
}
