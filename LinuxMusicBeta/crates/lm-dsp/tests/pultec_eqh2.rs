//! The Pultec EQH-2 against its specifications: flat at rest, the low boost to 13.5 dB and attenuation to 17.5, the
//! peak boost to 18 dB at each of its frequencies, the 10 kcs shelf to 16 dB, 0.15 % at +10 dBm.
#![allow(clippy::print_stderr)]

use lm_dsp::analog::pultec_eqh2::{Eqh2, Eqh2Settings, HIGH_FREQUENCIES};
use lm_dsp::gain_stage::VOLTS_PER_UNIT;
use lm_dsp::math::{cos, log10, pow, sin};

#[test]
fn curves() {
    let u = Eqh2::new(48000.0, None, 1);
    let flat = Eqh2Settings::default();
    let d = |s: &Eqh2Settings, f: f64| u.response_db(s, f) - u.response_db(&flat, f);
    for f in [30.0, 1000.0, 15000.0] {
        assert!(u.response_db(&flat, f).abs() < 1.0, "{f}");
    }
    let boost = d(&Eqh2Settings { low_frequency: 0, low_boost: 10.0, ..flat }, 15.0);
    let cut = d(&Eqh2Settings { low_frequency: 0, low_atten: 10.0, ..flat }, 15.0);
    eprintln!("lows: +{boost:.1} / {cut:.1} dB");
    assert!((boost - 13.5).abs() < 2.0 && (cut + 17.5).abs() < 3.5, "{boost} {cut}");
    for (i, f) in HIGH_FREQUENCIES.iter().enumerate() {
        let s = Eqh2Settings { high_frequency: i, high_boost: 10.0, ..flat };
        let peak = (0..60).map(|k| d(&s, f * 1000.0 * pow(2.0, (f64::from(k) - 30.0) / 60.0))).fold(f64::MIN, f64::max);
        eprintln!("{f} kcs: +{peak:.1} dB");
        assert!((peak - 18.0).abs() < 2.0, "{f}: {peak}");
    }
    let atten = d(&Eqh2Settings { high_atten: 10.0, ..flat }, 16000.0);
    eprintln!("10 kcs shelf at 16 kHz: {atten:.1} dB");
    assert!(atten < -12.0 && atten > -20.0, "{atten}");
}

#[test]
fn distortion() {
    let rate = 48000.0;
    let mut u = Eqh2::new(rate, None, 1);
    let a = 3.47 / f64::from(VOLTS_PER_UNIT);
    let n = 48000;
    let mut y = Vec::with_capacity(n);
    for i in 0..n {
        let mut f = [(a * sin(2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate)) as f32];
        u.process(&mut f);
        y.push(f64::from(f[0]));
    }
    let h = |k: f64| {
        let (mut s, mut c) = (0.0, 0.0);
        for (i, v) in y[24000..].iter().enumerate() {
            let ph = 2.0 * std::f64::consts::PI * 1000.0 * k * (i + 24000) as f64 / rate;
            s += v * sin(ph);
            c += v * cos(ph);
        }
        (s * s + c * c).sqrt()
    };
    let thd = 100.0 * (2..6).map(|k| h(f64::from(k)) * h(f64::from(k))).sum::<f64>().sqrt() / h(1.0);
    eprintln!("+10 dBm: THD {thd:.3} %, gain {:.2} dB", 20.0 * log10(h(1.0) * 2.0 / 24000.0 / a));
    assert!((thd - 0.15).abs() < 0.05, "{thd}");
}
