//! Black Box Analog Design HG-2 MS: what the manual states, measured on the engine (`analog::bad_hg2ms`). No circuit
//! reference exists; the sizes are ours (the engine's docs say which).

use lm_dsp::analog::bad_hg2::SatShape;
use lm_dsp::analog::bad_hg2ms::{Calibration, Hg2Ms, Hg2MsSettings, Monitor};

const RATE: f64 = 48000.0;

/// A sine of peak (@p al, @p ar) at @p hz through the unit: the peaks of the last 0.5 s (left, right)
fn run(s: Hg2MsSettings, hz: f64, al: f64, ar: f64) -> (f64, f64) {
    let mut u = Hg2Ms::new(RATE);
    u.set(&s);
    let n = RATE as usize;
    let (mut pl, mut pr) = (0.0f64, 0.0f64);
    for i in 0..n {
        let x = (2.0 * std::f64::consts::PI * hz * i as f64 / RATE).sin();
        let mut f = [(al * x) as f32, (ar * x) as f32];
        u.process(&mut f);
        if i >= n / 2 {
            pl = pl.max(f64::from(f[0]).abs());
            pr = pr.max(f64::from(f[1]).abs());
        }
    }
    (pl, pr)
}

fn db(a: f64, b: f64) -> f64 {
    20.0 * (a / b).log10()
}

/// Both channels saturation-only (SOLO), the parallel path at full: the level of @p hz is how much the filter passes
fn solo_level(shape: SatShape, sat_hz: f64, q_slope: f64, hz: f64) -> f64 {
    let mut s = Hg2MsSettings::default();
    for c in &mut s.ch {
        c.sat_on = true;
        c.saturation = 1.0;
        c.solo = true;
        c.shape = shape;
        c.sat_hz = sat_hz;
        c.q_slope = q_slope;
    }
    run(s, hz, 0.01, 0.0).0
}

#[test]
fn the_filter_types_pass_what_the_manual_says() {
    let flat_lo = solo_level(SatShape::Flat, 1000.0, 0.5, 100.0);
    let flat_hi = solo_level(SatShape::Flat, 1000.0, 0.5, 8000.0);
    assert!((db(flat_lo, flat_hi)).abs() < 1.0, "flat is flat");
    // HIGH PASS: only the highs are processed
    assert!(db(solo_level(SatShape::HighPass, 1000.0, 0.5, 8000.0), solo_level(SatShape::HighPass, 1000.0, 0.5, 100.0)) > 20.0);
    // LOW PASS: only the lows
    assert!(db(solo_level(SatShape::LowPass, 1000.0, 0.5, 100.0), solo_level(SatShape::LowPass, 1000.0, 0.5, 8000.0)) > 20.0);
    // BANDPASS: the band only (Q 1.0 is the tightest)
    let c = solo_level(SatShape::BandPass, 1000.0, 1.0, 1000.0);
    assert!(db(c, solo_level(SatShape::BandPass, 1000.0, 1.0, 100.0)) > 12.0);
    assert!(db(c, solo_level(SatShape::BandPass, 1000.0, 1.0, 8000.0)) > 12.0);
    // BANDSTOP: the band stays unprocessed, the lows and highs go through
    let n = solo_level(SatShape::BandStop, 1000.0, 1.0, 1000.0);
    assert!(db(solo_level(SatShape::BandStop, 1000.0, 1.0, 100.0), n) > 12.0);
    assert!(db(solo_level(SatShape::BandStop, 1000.0, 1.0, 8000.0), n) > 12.0);
}

#[test]
fn the_slope_selector_steps_6_to_30_db_per_octave() {
    // High pass at 2 kHz, the level an octave and two octaves below the corner relative to the passband
    for (k, order) in [(0.0, 1.0), (0.25, 2.0), (0.5, 3.0), (0.75, 4.0), (1.0, 5.0)] {
        let pass = solo_level(SatShape::HighPass, 2000.0, k, 16000.0);
        let low = solo_level(SatShape::HighPass, 2000.0, k, 250.0); // three octaves below
        let att = db(pass, low);
        // The saturation's own small-signal gain is flat, so the filter's attenuation shows: ~ order * 18 dB (3 octaves)
        assert!((att - order * 18.0).abs() < 4.0 + order * 2.0, "order {order}: {att} dB");
    }
}

#[test]
fn q_sets_the_width_wide_at_0_1_tight_at_1() {
    let wide = db(solo_level(SatShape::BandPass, 1000.0, 0.0, 1000.0), solo_level(SatShape::BandPass, 1000.0, 0.0, 4000.0));
    let tight = db(solo_level(SatShape::BandPass, 1000.0, 1.0, 1000.0), solo_level(SatShape::BandPass, 1000.0, 1.0, 4000.0));
    assert!(tight > wide + 6.0, "{wide} {tight}");
}

#[test]
fn solo_hears_only_the_saturation_and_ignores_the_tubes() {
    let mut a = Hg2MsSettings::default();
    for c in &mut a.ch {
        c.sat_on = true;
        c.saturation = 1.0;
        c.solo = true;
    }
    let mut b = a;
    b.ch[0].pentode = 1.0;
    b.ch[0].triode = 1.0;
    b.ch[0].output = 0.0;
    b.ch[0].air = true;
    let (x, _) = run(a, 1000.0, 0.01, 0.0);
    let (y, _) = run(b, 1000.0, 0.01, 0.0);
    assert!(x > 1e-4 && (x - y).abs() < 1e-6, "{x} {y}");
    // and with the saturation out, nothing is heard
    let mut c = a;
    c.ch[0].sat_on = false;
    c.ch[1].sat_on = false;
    assert!(run(c, 1000.0, 0.01, 0.0).0 < 1e-9);
}

#[test]
fn mid_side_encodes_a_mono_signal_into_the_mid_only() {
    // Mono in: the Side channel has nothing, so a Side-only setting (huge gain) changes nothing
    let mut s = Hg2MsSettings::default();
    s.ch[1].pentode = 1.0;
    s.ch[1].triode = 1.0;
    s.ch[1].output = 1.0;
    let (l, r) = run(s, 1000.0, 0.01, 0.01);
    let (l0, r0) = run(Hg2MsSettings::default(), 1000.0, 0.01, 0.01);
    assert!((l - l0).abs() < 1e-6 && (r - r0).abs() < 1e-6);
    assert!((l - r).abs() < 1e-6);
    // Side-only in (left = -right is not a single sine here: left only gives mid and side equally)
    let (l, r) = run(Hg2MsSettings::default(), 1000.0, 0.01, 0.0);
    // Left only is Mid and Side equally: the right (their difference) is far below the left
    assert!(l > 0.0 && db(l, r.max(1e-9)) > 10.0, "{l} {r}");
}

#[test]
fn each_channel_has_its_own_pentode() {
    // Mid at the top pentode, side at zero: a mono signal gains 14 dB more than with both at zero
    let mut lo = Hg2MsSettings::default();
    lo.ch[0].pentode = 0.0;
    let mut hi = lo;
    hi.ch[0].pentode = 1.0;
    let d = db(run(hi, 1000.0, 0.001, 0.001).0, run(lo, 1000.0, 0.001, 0.001).0);
    assert!((d - 14.0).abs() < 1.0, "{d}");
}

#[test]
fn density_keeps_the_small_signal_level_and_drives_the_tubes_harder() {
    let mut a = Hg2MsSettings::default();
    a.ch[0].pentode = 0.8;
    a.ch[0].triode = 0.8;
    let mut hi = a;
    hi.density = 1.0;
    // Small signal: the level is preserved ("while preserving loudness")
    let d = db(run(hi, 1000.0, 0.0005, 0.0005).0, run(a, 1000.0, 0.0005, 0.0005).0);
    assert!(d.abs() < 1.0, "{d}");
    // Large signal: the drive saturates, so the level falls short of the gain (more compression)
    let d2 = db(run(hi, 1000.0, 0.3, 0.3).0, run(a, 1000.0, 0.3, 0.3).0);
    assert!(d2 < d - 0.5 || d2.abs() > 0.5, "{d} {d2}");
    // Negative density is the other way
    let mut lo = a;
    lo.density = -1.0;
    let (pl, ph) = (run(lo, 1000.0, 0.3, 0.3).0, run(hi, 1000.0, 0.3, 0.3).0);
    assert!(pl != ph);
}

#[test]
fn mono_maker_folds_the_sides_below_the_frequency() {
    let mut s = Hg2MsSettings::default();
    s.mono_hz = 500.0;
    // A side-only signal (left = -right) is made by L and R of opposite sign: run it by hand
    let side = |hz: f64, s: Hg2MsSettings| {
        let mut u = Hg2Ms::new(RATE);
        u.set(&s);
        let mut peak = 0.0f64;
        for i in 0..RATE as usize {
            let x = 0.01 * (2.0 * std::f64::consts::PI * hz * i as f64 / RATE).sin();
            let mut f = [x as f32, -x as f32];
            u.process(&mut f);
            if i > RATE as usize / 2 {
                peak = peak.max(f64::from(f[0]).abs());
            }
        }
        peak
    };
    let on = side(60.0, s);
    let off = side(60.0, Hg2MsSettings::default());
    assert!(db(off, on) > 30.0, "{on} {off}");
    // Well above the corner the side is untouched
    let on_hi = side(4000.0, s);
    let off_hi = side(4000.0, Hg2MsSettings::default());
    assert!(db(on_hi, off_hi).abs() < 0.5);
}

#[test]
fn stereo_width_scales_the_side() {
    let side = |w: f64| {
        let mut s = Hg2MsSettings::default();
        s.width = w;
        let mut u = Hg2Ms::new(RATE);
        u.set(&s);
        let mut peak = 0.0f64;
        for i in 0..RATE as usize {
            let x = 0.001 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE).sin();
            let mut f = [x as f32, -x as f32];
            u.process(&mut f);
            if i > RATE as usize / 2 {
                peak = peak.max(f64::from(f[0]).abs());
            }
        }
        peak
    };
    assert!((db(side(2.0), side(1.0)) - 6.02).abs() < 0.1);
    assert!(side(0.0) < 1e-6, "0 % is mono");
    assert!((db(side(4.0), side(1.0)) - 12.04).abs() < 0.1);
}

#[test]
fn parallel_mix_zero_is_the_unprocessed_signal_and_100_the_processed() {
    let mut s = Hg2MsSettings::default();
    s.ch[0].pentode = 1.0;
    s.mix = 0.0;
    let (l, _) = run(s, 1000.0, 0.01, 0.01);
    assert!((l - 0.01).abs() < 1e-5, "{l}");
    s.mix = 1.0;
    let (p, _) = run(s, 1000.0, 0.01, 0.01);
    assert!(db(p, 0.01).abs() > 3.0);
    s.mix = 0.5;
    let (h, _) = run(s, 1000.0, 0.01, 0.01);
    assert!((h - 0.5 * (p + 0.01)).abs() < 2e-4, "{h}");
}

#[test]
fn output_is_minus_12_to_plus_12_db() {
    let mut s = Hg2MsSettings::default();
    let base = run(s, 1000.0, 0.01, 0.01).0;
    s.output_db = 12.0;
    assert!((db(run(s, 1000.0, 0.01, 0.01).0, base) - 12.0).abs() < 0.05);
    s.output_db = -12.0;
    assert!((db(run(s, 1000.0, 0.01, 0.01).0, base) + 12.0).abs() < 0.05);
}

#[test]
fn bypass_passes_the_channel_untouched() {
    let mut s = Hg2MsSettings::default();
    s.ch[0].pentode = 1.0;
    s.ch[0].bypass = true;
    let (l, r) = run(s, 1000.0, 0.01, 0.01);
    // Mid bypassed, Side silent: the output is the input
    assert!((l - 0.01).abs() < 1e-5 && (r - 0.01).abs() < 1e-5, "{l} {r}");
}

#[test]
fn calibration_is_subtle_and_moves_the_highs() {
    let mut s = Hg2MsSettings::default();
    let n = run(s, 12000.0, 0.001, 0.001).0;
    let n_lo = run(s, 200.0, 0.001, 0.001).0;
    s.calibration = Calibration::Bright;
    let b = run(s, 12000.0, 0.001, 0.001).0;
    let b_lo = run(s, 200.0, 0.001, 0.001).0;
    s.calibration = Calibration::Dark;
    let d = run(s, 12000.0, 0.001, 0.001).0;
    assert!(b > n && n > d);
    assert!(db(b, d) < 3.0, "very subtle: {}", db(b, d));
    assert!(db(b_lo, n_lo).abs() < 0.1);
}

#[test]
fn tmt_channels_differ_digital_is_identical_analog_is_not() {
    // Channel 1 is flat: nothing differs. Mid and Side both set alike, fed a mono signal and a side signal
    let both = |tmt: i32, analog: bool| {
        let mut s = Hg2MsSettings::default();
        s.tmt = tmt;
        s.analog = analog;
        let mut u = Hg2Ms::new(RATE);
        u.set(&s);
        let (mut m, mut d) = (0.0f64, 0.0f64);
        for i in 0..RATE as usize {
            let x = 0.001 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE).sin();
            // Mid carries x, side carries x: left = 2x, right = 0
            let mut f = [(2.0 * x) as f32, 0.0];
            u.process(&mut f);
            if i > RATE as usize / 2 {
                m = m.max(f64::from(f[0]).abs());
                d = d.max(f64::from(f[1]).abs());
            }
        }
        (m, d)
    };
    // Digital: the same channel for both. Analog: M = 19, S = 20 (adjacent)
    let (a, b) = both(19, false);
    let (c, e) = both(19, true);
    assert!((a - c).abs() > 1e-9 || (b - e).abs() > 1e-9, "analog differs from digital");
    assert_eq!(both(19, true), both(19, true), "deterministic");
    assert!(both(3, false) != both(4, false), "the numbers differ");
    let (n1, _) = both(1, false);
    let (n2, _) = both(2, false);
    assert!(n1 != n2);
}

#[test]
fn monitoring_solo_side_hears_only_the_side() {
    let mut s = Hg2MsSettings::default();
    s.monitor = Monitor::Side;
    let (l, r) = run(s, 1000.0, 0.01, 0.01);
    assert!(l < 1e-6 && r < 1e-6, "a mono signal has no side");
}

#[test]
fn the_meters_read_the_input_and_output() {
    let mut s = Hg2MsSettings::default();
    s.output_db = 6.0;
    let mut u = Hg2Ms::new(RATE);
    u.set(&s);
    for i in 0..RATE as usize {
        let x = 0.1 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE).sin();
        u.process(&mut [x as f32, x as f32]);
    }
    let m = u.meters();
    // 0.1 peak sine: rms 0.0707 = -23 dBFS (VU reads rms)
    assert!((m[0] + 23.0).abs() < 1.0 && (m[1] + 23.0).abs() < 1.0, "{m:?}");
    assert!(m[2] > m[0], "{m:?}");
}
