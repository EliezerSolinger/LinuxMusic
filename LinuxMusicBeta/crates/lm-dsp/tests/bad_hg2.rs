//! Black Box Analog Design HG-2: the behaviour the manual states (the parallel path's filter, the alt tube's voicing,
//! the AIR lift, the TRIM, the stages' drive), measured on the equations model. No circuit reference exists (the
//! manual publishes no schematic): these are the manual's claims, and the sizes are ours.

use lm_dsp::analog::bad_hg2::{Hg2, Hg2Settings, SatFreq};

const RATE: f64 = 48000.0;

/// Run a sine of @p amp at @p hz for @p seconds through a unit of @p settings; the last 0.5 s of channel @p c
fn run(settings: Hg2Settings, channels: usize, c: usize, hz: f64, amp: f64, seconds: f64) -> Vec<f64> {
    let mut unit = Hg2::new(RATE, channels);
    unit.set(&settings);
    let n = (RATE * seconds) as usize;
    let mut out = Vec::with_capacity(n / 2);
    let mut frame = vec![0.0f32; channels];
    for i in 0..n {
        let x = amp * (2.0 * std::f64::consts::PI * hz * i as f64 / RATE).sin();
        for f in frame.iter_mut() {
            *f = x as f32;
        }
        unit.process(&mut frame);
        if i >= n / 2 {
            out.push(f64::from(frame[c]));
        }
    }
    out
}

/// The amplitude of the harmonic @p k of @p hz in @p x (a DFT at that bin)
fn bin(x: &[f64], hz: f64, k: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let p = 2.0 * std::f64::consts::PI * hz * k * i as f64 / RATE;
        re += v * p.cos();
        im += v * p.sin();
    }
    2.0 * (re * re + im * im).sqrt() / x.len() as f64
}

/// Total harmonic distortion of a 1 kHz (or @p hz) sine, the harmonics 2 to 6
fn thd(x: &[f64], hz: f64) -> f64 {
    let fund = bin(x, hz, 1.0);
    let h: f64 = (2..=6).map(|k| bin(x, hz, k as f64).powi(2)).sum::<f64>().sqrt();
    h / fund
}

fn rms(x: &[f64]) -> f64 {
    (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt()
}

/// The manual's neutral setting; the stages' drive varied from it
fn neutral() -> Hg2Settings {
    Hg2Settings::default()
}

/// The PENTODE drives harmonics: more harmonics at a higher gain, the same level in
#[test]
fn pentode_adds_harmonics_with_drive() {
    let clean = run(Hg2Settings { pentode: 0.0, triode: 0.0, ..neutral() }, 1, 0, 1000.0, 0.1, 1.0);
    let driven = run(Hg2Settings { pentode: 1.0, triode: 0.0, ..neutral() }, 1, 0, 1000.0, 0.25, 1.0);
    let (a, b) = (thd(&clean, 1000.0), thd(&driven, 1000.0));
    // Not zero: the stages are tube curves (6U8A pentode at the HG-2's bias), whose even part grows with level. Measured
    // clean (PENTODE 0, TRIODE 0, -20 dBFS) at 1 kHz: see `clean_thd_is_the_tubes` below; the old curve's was 0.37 %
    // Measured 0.57 % (it was 0.37 % with the old odd curve, bound 0.005 in c9357b43d): the tube's own 2nd harmonic
    // (about -45 dB at -20 dBFS through both stages at 0), which the old curve did not have; bound 0.008
    assert!(a < 0.008, "clean THD {a}");
    assert!(b > 10.0 * a && b > 0.01, "clean {a} driven {b}");
}

/// The parallel path adds level when mixed in (the manual: "the parallel saturation circuit will add both peak and RMS")
#[test]
fn saturation_adds_level_when_engaged() {
    let dry = run(neutral(), 1, 0, 300.0, 0.1, 1.0);
    let mixed = run(Hg2Settings { sat_on: true, saturation: 1.0, ..neutral() }, 1, 0, 300.0, 0.1, 1.0);
    assert!(rms(&mixed) > 1.05 * rms(&dry), "dry {} mixed {}", rms(&dry), rms(&mixed));
}

/// SAT. FREQ Low keeps the parallel path out of the highs: a 5 kHz tone is less in the output than with Flat
#[test]
fn sat_freq_low_keeps_highs_out_of_the_path() {
    // What the parallel path adds: the engaged output minus the disengaged one (the dry signal cancels)
    let on = |f| Hg2Settings { sat_on: true, saturation: 1.0, sat_freq: f, ..neutral() };
    let dry = run(neutral(), 1, 0, 5000.0, 0.1, 1.0);
    let added = |f| {
        let wet = run(on(f), 1, 0, 5000.0, 0.1, 1.0);
        wet.iter().zip(&dry).map(|(a, b)| a - b).collect::<Vec<f64>>()
    };
    let flat = added(SatFreq::Flat);
    let low = added(SatFreq::Low);
    let high = added(SatFreq::High);
    let d = |x: &[f64]| bin(x, 5000.0, 1.0);
    assert!(d(&low) < 0.5 * d(&flat), "flat {} low {}", d(&flat), d(&low));
    assert!(d(&high) > 0.5 * d(&flat), "flat {} high {}", d(&flat), d(&high));
}

/// ALT TUBE is voiced more aggressively: more distortion in the parallel path at the same setting
#[test]
fn alt_tube_is_more_aggressive() {
    let on = |alt| Hg2Settings { sat_on: true, saturation: 1.0, alt, pentode: 0.0, triode: 0.0, ..neutral() };
    let normal = run(on(false), 1, 0, 1000.0, 0.2, 1.0);
    let alt = run(on(true), 1, 0, 1000.0, 0.2, 1.0);
    assert!(thd(&alt, 1000.0) > 1.2 * thd(&normal, 1000.0), "normal {} alt {}", thd(&normal, 1000.0), thd(&alt, 1000.0));
}

/// The transformers saturate the low band first. At a hot level the stages clip alike at every frequency (THD is
/// ~0.4 at 60 Hz and 2 kHz alike), so the iron is isolated by the gain compression it adds: the level-dependent loss
/// at 60 Hz beyond that at 2 kHz (the stages' share is the same at both; the filters' shares cancel against the small
/// signal). Measured 0.19 dB at 0.8 of full scale
#[test]
fn low_band_saturates_first() {
    let h = Hg2Settings { pentode: 0.0, triode: 0.0, output: 1.0, ..neutral() };
    let comp = |hz: f64, amp: f64| {
        let g = |a: f64| bin(&run(h, 1, 0, hz, a, 1.0), hz, 1.0) / a;
        20.0 * (g(amp) / g(0.001)).log10()
    };
    let extra = comp(2000.0, 0.8) - comp(60.0, 0.8);
    assert!(extra > 0.1, "60 Hz compresses {extra} dB more than 2 kHz");
    // And at a small level it does not (the iron is linear there)
    let small = (comp(2000.0, 0.05) - comp(60.0, 0.05)).abs();
    assert!(small < 0.02, "small-signal difference {small} dB");
}

/// AIR lifts the top: 16 kHz comes out a few dB louder with AIR than without, 1 kHz the same
#[test]
fn air_lifts_the_top() {
    let base = |air| Hg2Settings { air, ..neutral() };
    let g = |air, hz| bin(&run(base(air), 1, 0, hz, 0.01, 1.0), hz, 1.0);
    let lift16 = 20.0 * (g(true, 16000.0) / g(false, 16000.0)).log10();
    let lift1 = 20.0 * (g(true, 1000.0) / g(false, 1000.0)).log10();
    assert!(lift16 > 2.5 && lift16 < 4.5, "16 kHz lift {lift16} dB");
    assert!(lift1.abs() < 0.2, "1 kHz lift {lift1} dB");
}

/// TRIM moves one side: +0.2 dB on the left is 0.2 dB louder than the right
#[test]
fn trim_moves_one_side() {
    let s = Hg2Settings { trim_db: [0.2, 0.0], ..neutral() };
    let mut unit = Hg2::new(RATE, 2);
    unit.set(&s);
    let (mut l, mut r) = (Vec::new(), Vec::new());
    for i in 0..RATE as usize {
        let x = 0.01 * (2.0 * std::f64::consts::PI * 800.0 * i as f64 / RATE).sin();
        let mut frame = [x as f32, x as f32];
        unit.process(&mut frame);
        if i > RATE as usize / 2 {
            l.push(f64::from(frame[0]));
            r.push(f64::from(frame[1]));
        }
    }
    let db = 20.0 * (rms(&l) / rms(&r)).log10();
    assert!((db - 0.2).abs() < 0.02, "{db}");
}

/// The VU reads the level: a settled sine reads its rms in dB (within the meter's 300 ms)
#[test]
fn vu_reads_the_output() {
    let mut unit = Hg2::new(RATE, 1);
    unit.set(&neutral());
    for i in 0..(RATE as usize * 2) {
        let mut f = [(0.05 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE).sin()) as f32];
        unit.process(&mut f);
    }
    let lin = 0.05 * 10f64.powf(2.2 / 20.0) / std::f64::consts::SQRT_2;
    let want = 20.0 * lin.log10();
    assert!((unit.vu_db(0) - want).abs() < 1.5, "vu {} want {want}", unit.vu_db(0));
}

/// The level of the harmonic @p k of a 1 kHz tone relative to its fundamental (dB)
fn h_db(x: &[f64], k: f64) -> f64 {
    20.0 * (bin(x, 1000.0, k) / bin(x, 1000.0, 1.0) + 1e-12).log10()
}

fn fund_db(x: &[f64]) -> f64 {
    20.0 * bin(x, 1000.0, 1.0).log10()
}

/// The PENTODE makes EVEN harmonics (the manual: "even order", the 6U8A's curve at its bias is asymmetric): the 2nd
/// is well above the 3rd at moderate drive, and grows with the knob. Measured (1 kHz, -30 dBFS, PENTODE 1): H2 -42.8,
/// H3 -53.9 dB; the old curve (z|z|, an odd function) had H2 at the noise floor
#[test]
fn pentode_makes_even_harmonics() {
    let at = |p: f64, amp: f64| run(Hg2Settings { pentode: p, triode: 0.0, ..neutral() }, 1, 0, 1000.0, amp, 1.0);
    let x = at(1.0, 0.03);
    let (h2, h3) = (h_db(&x, 2.0), h_db(&x, 3.0));
    assert!(h2 > -50.0 && h2 < -35.0, "H2 {h2}");
    assert!(h2 > h3 + 6.0, "H2 {h2} H3 {h3}");
    // H2 grows with the knob
    let mut last = -200.0;
    for p in [0.3, 0.6, 1.0] {
        let h = h_db(&at(p, 0.03), 2.0);
        assert!(h > last + 3.0, "PENTODE {p}: H2 {h} after {last}");
        last = h;
    }
}

/// The TRIODE stage (a hot-biased 12AX7, the manual: "third order", grittier) is more odd than the pentode: driven
/// from the pentode's gain (they are in series) its 3rd harmonic passes its 2nd. Measured (1 kHz, -40 dBFS, both at
/// 10): H2 -64.5, H3 -46.9 dB; PENTODE alone at the same level: H2 -50, H3 -77
#[test]
fn triode_is_more_odd_than_the_pentode() {
    let both = run(Hg2Settings { pentode: 1.0, triode: 1.0, ..neutral() }, 1, 0, 1000.0, 0.01, 1.0);
    assert!(h_db(&both, 3.0) > h_db(&both, 2.0) + 10.0, "H2 {} H3 {}", h_db(&both, 2.0), h_db(&both, 3.0));
    let pent = run(Hg2Settings { pentode: 1.0, triode: 0.0, ..neutral() }, 1, 0, 1000.0, 0.01, 1.0);
    assert!(h_db(&pent, 2.0) > h_db(&pent, 3.0) + 20.0, "H2 {} H3 {}", h_db(&pent, 2.0), h_db(&pent, 3.0));
    // And the distortion grows with the TRIODE knob (not monotonic in H2 alone: a hot-biased tube's 2nd harmonic passes
    // through a null as the 3rd takes over)
    let at = |t: f64| run(Hg2Settings { pentode: 0.5, triode: t, ..neutral() }, 1, 0, 1000.0, 0.03, 1.0);
    let thd_at = |t: f64| thd(&at(t), 1000.0);
    assert!(thd_at(1.0) > 2.0 * thd_at(0.4), "{} {}", thd_at(0.4), thd_at(1.0));
}

/// ALT TUBE (the other 12AX7 voicing, biased colder) puts more 2nd harmonic in the parallel path at the same level.
/// Measured (-30 dBFS, SATURATION 10, stages off): H2 -45.6 normal, -38.2 alt
#[test]
fn alt_tube_has_more_even_harmonics() {
    let on = |alt| Hg2Settings { sat_on: true, saturation: 1.0, alt, pentode: 0.0, triode: 0.0, ..neutral() };
    let normal = run(on(false), 1, 0, 1000.0, 0.03, 1.0);
    let alt = run(on(true), 1, 0, 1000.0, 0.03, 1.0);
    assert!(h_db(&alt, 2.0) > h_db(&normal, 2.0) + 5.0, "normal {} alt {}", h_db(&normal, 2.0), h_db(&alt, 2.0));
    assert!(h_db(&normal, 2.0) > h_db(&normal, 3.0) + 15.0, "the parallel path is even-led");
}

/// An even curve makes DC; the stages are AC coupled, so the output has none: below -80 dBFS at a hot level, for
/// every path (measured: below -115 dBFS)
#[test]
fn no_dc_at_the_output() {
    let cases = [
        neutral(),
        Hg2Settings { pentode: 1.0, triode: 1.0, output: 1.0, ..neutral() },
        Hg2Settings { sat_on: true, saturation: 1.0, alt: true, pentode: 1.0, ..neutral() },
    ];
    for s in cases {
        for amp in [0.05, 0.5, 0.95] {
            let x = run(s, 1, 0, 200.0, amp, 1.5);
            let dc = x.iter().sum::<f64>() / x.len() as f64;
            assert!(20.0 * (dc.abs() + 1e-12).log10() < -80.0, "DC {dc} at {amp}");
        }
    }
}

/// The small-signal gain is what it was before the tube curves (recorded from the previous engine, commit e9c163dea:
/// neutral settings, 1 kHz: -57.81 dB out for -60 dBFS in, -37.76 dB for -40 dBFS in)
#[test]
fn small_signal_gain_is_unchanged() {
    let at = |amp| fund_db(&run(neutral(), 1, 0, 1000.0, amp, 1.0));
    assert!((at(0.001) - (-57.81)).abs() < 0.05, "{}", at(0.001));
    assert!((at(0.01) - (-37.76)).abs() < 0.1, "{}", at(0.01));
}

/// Stable at every setting and a hot input: finite and bounded
#[test]
fn stays_bounded_at_every_setting() {
    for p in [0.0, 1.0] {
        for t in [0.0, 1.0] {
            for sat in [false, true] {
                let s = Hg2Settings { pentode: p, triode: t, output: 1.0, sat_on: sat, saturation: 1.0, alt: sat, air: true, ..neutral() };
                let x = run(s, 1, 0, 90.0, 1.0, 1.0);
                assert!(x.iter().all(|v| v.is_finite() && v.abs() < 4.0), "p {p} t {t} sat {sat}");
            }
        }
    }
}
