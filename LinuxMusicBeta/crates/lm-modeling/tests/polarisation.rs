//! Two string polarisations, string age, false beats, dead spots (docs/baixo-lm-study-ends-aging.md).
//! The first test holds the single-polarisation waveguide to a stored render (`golden/polarisation_head_ref.f32`, taken
//! before the grid-independent excitation kernel replaced the two-tap linear split of the pluck and the contact) within
//! a small normalised residual; everything new is off by default and must give the same string as the plain one, bit
//! for bit.

use lm_modeling::resonate::{AgeLaw, FLEISCHER_STYLE_EXAMPLE, PolarisationParams, StringParams, T60Curve, TuningGrid, Waveguide};
use lm_modeling::stage::{FretContact, Resonator, Stage, TapReading};
use lm_modeling::SampleRate;

const RESIDUAL: f64 = 0.2;

fn fnv(bits: &mut u64, x: f32) {
    for b in x.to_bits().to_le_bytes() {
        *bits ^= u64::from(b);
        *bits = bits.wrapping_mul(0x100000001b3);
    }
}

/// A render with a pluck, taps, a fret contact with buzz, a bend and a damp: every path the polarisations touch.
fn legacy_samples(p: &StringParams) -> Vec<f32> {
    let mut w = Waveguide::new(p, SampleRate::new(48_000.0));
    w.set_taps(&[0.1, 0.3]);
    let mut h: Vec<f32> = Vec::new();
    let mut tr = TapReading::default();
    for n in 0..48_000 {
        if n == 6000 {
            w.set_fret_contact(&FretContact { gain: 0.97, cutoff_hz: 4000.0, buzz: 0.4, clearance: 2e-3 });
        }
        if n == 12_000 {
            w.set_pitch(p.pitch_hz * 1.05);
        }
        if n == 30_000 {
            w.damp(0.7);
        }
        let o = w.tick(if n == 0 { 1.0 } else if n == 20_000 { 0.5 } else { 0.0 });
        w.read_taps(&mut tr);
        h.push(o.bridge_force);
        h.push(o.contact_velocity);
        h.push(o.motion);
        h.push(tr.displacement[0]);
        h.push(tr.velocity[1]);
        h.push(tr.displacement_h[0]);
    }
    h
}

fn legacy_render(p: &StringParams) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for x in legacy_samples(p) {
        fnv(&mut h, x);
    }
    h
}

fn base() -> StringParams {
    StringParams {
        pitch_hz: 82.4,
        inharmonicity: 1.2e-4,
        sections: 4,
        t60: T60Curve::from_points(&[(82.4, 9.0), (400.0, 5.0), (1600.0, 2.7), (5000.0, 1.4)]),
        length_m: 0.8636,
        min_pitch_hz: 30.0,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    }
}

#[test]
fn single_polarisation_render_stays_within_a_residual_of_the_stored_one() {
    // the render of the code before the polarisations, the age and the dead spots existed, and before the excitation
    // point became a band-limited kernel (the pluck and the contact then took a two-tap linear split, whose same-sample
    // return swung with the sample grid): the kernel changes every sample a little, so the render is held to it by its
    // energy-normalised residual (the notes, the fret contact's buzz, the bend and the damp are all in it)
    let reference: Vec<f32> = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/polarisation_head_ref.f32"))
        .expect("reference")
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    let now = legacy_samples(&base());
    assert_eq!(now.len(), reference.len());
    let (mut num, mut den) = (0.0f64, 0.0f64);
    for (a, b) in now.iter().zip(&reference) {
        num += f64::from(a - b).powi(2);
        den += f64::from(*b).powi(2);
    }
    let residual = (num / den).sqrt();
    println!("residual against the stored render: {residual:.4}");
    assert!(residual < RESIDUAL, "the render moved {residual} (normalised) from the stored one");
    let pinned = legacy_render(&base());
    // the new fields at their defaults are the same string
    let p = StringParams {
        polarisation: PolarisationParams::OFF,
        age: 0.0,
        age_law: AgeLaw::NEW,
        dead_spots: None,
        ..base()
    };
    assert_eq!(legacy_render(&p), pinned);
    // an age law with age 0 changes nothing either (pitch ratio exactly 1, no beats, no loss)
    assert_eq!(legacy_render(&base().aged(0.0, &AgeLaw::USED_BASS)), pinned);
}

const FS: f64 = 48_000.0;

fn rate() -> SampleRate {
    SampleRate::new(FS as f32)
}

/// The motion output of a string plucked at sample 0, `n` samples.
fn render(p: &StringParams, n: usize) -> Vec<f32> {
    let mut w = Waveguide::new(p, rate());
    (0..n).map(|i| w.tick(if i == 0 { 1.0 } else { 0.0 }).motion).collect()
}

/// Amplitude envelope of the partial at `hz`: complex demodulation, 60 ms Hann window, one point per 10 ms.
fn envelope(x: &[f32], hz: f64) -> Vec<f64> {
    let w = std::f64::consts::TAU * hz / FS;
    let (win, hop) = ((0.06 * FS) as usize, (0.01 * FS) as usize);
    let mut out = Vec::new();
    let mut s = 0;
    while s + win <= x.len() {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &v) in x[s..s + win].iter().enumerate() {
            let ph = w * (s + i) as f64;
            let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / win as f64).cos();
            re += f64::from(v) * hann * ph.cos();
            im -= f64::from(v) * hann * ph.sin();
        }
        out.push(4.0 * (re * re + im * im).sqrt() / win as f64);
        s += hop;
    }
    out
}

fn db(a: f64) -> f64 {
    20.0 * a.max(1e-12).log10()
}

/// Least-squares line `y = m x + c` over `(x, y)`.
fn fit(pts: &[(f64, f64)]) -> (f64, f64) {
    let n = pts.len() as f64;
    let (sx, sy): (f64, f64) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    let sxx: f64 = pts.iter().map(|p| p.0 * p.0).sum();
    let sxy: f64 = pts.iter().map(|p| p.0 * p.1).sum();
    let m = (n * sxy - sx * sy) / (n * sxx - sx * sx);
    (m, (sy - m * sx) / n)
}

/// T60 of the partial at `hz` from the slope of its envelope between -5 and -35 dB of its peak.
fn t60_of(x: &[f32], hz: f64) -> f64 {
    let e: Vec<f64> = envelope(x, hz).iter().map(|&a| db(a)).collect();
    let (pk, at) = e.iter().enumerate().fold((f64::MIN, 0), |a, (i, &v)| if v > a.0 { (v, i) } else { a });
    let pts: Vec<(f64, f64)> = e
        .iter()
        .enumerate()
        .skip(at)
        .filter(|&(_, &v)| v < pk - 5.0 && v > pk - 35.0)
        .map(|(i, &v)| (i as f64 * 0.01, v))
        .collect();
    assert!(pts.len() > 5, "partial {hz} Hz: no decay to measure");
    -60.0 / fit(&pts).0
}

fn partial_hz(p: &StringParams, k: f64) -> f64 {
    k * f64::from(p.pitch_hz) * ((1.0 + f64::from(p.inharmonicity) * k * k) / (1.0 + f64::from(p.inharmonicity))).sqrt()
}

#[test]
fn the_t60_of_every_partial_falls_monotonically_with_age_and_the_highs_fall_faster() {
    let new = base();
    let mut last = [f64::MAX; 3];
    let mut first = [0.0; 3];
    for (j, a) in [0.0f32, 0.25, 0.5, 0.75, 1.0].into_iter().enumerate() {
        let p = new.aged(a, &AgeLaw { pitch_cents: 0.0, beat_depth: 0.0, coupling_max: 0.0, beat_cents: 0.0, ..AgeLaw::USED_BASS });
        let x = render(&p, (6.0 * FS) as usize);
        for (i, k) in [1.0, 3.0, 8.0].into_iter().enumerate() {
            let t = t60_of(&x, partial_hz(&p, k));
            println!("age {a:.2} partial {k}: T60 {t:.2} s  (curve {:.2} s)", p.t60.at(partial_hz(&p, k)));
            assert!(t < last[i] * 1.02, "age {a}, partial {k}: T60 {t} did not fall from {}", last[i]);
            last[i] = t;
            if j == 0 {
                first[i] = t;
            }
        }
    }
    let ratio = |i: usize| last[i] / first[i];
    assert!(ratio(2) < ratio(0), "the high partial must lose more of its T60 than the low one: {} vs {}", ratio(2), ratio(0));
    assert!(ratio(0) < 0.8 && ratio(2) < 0.55, "{} {}", ratio(0), ratio(2));
    // the law itself
    let law = AgeLaw::SEGURA_EXTREME;
    assert!((law.loss_mult(1.0, 147.0) - 9.0).abs() < 0.01);
    assert_eq!(law.loss_mult(0.0, 3000.0), 1.0);
}

/// Beat rate (Hz) and modulation depth (dB, standard deviation of the detrended envelope) of a partial.
fn beat_of(x: &[f32], hz: f64) -> (f64, f64) {
    let e: Vec<f64> = envelope(x, hz).iter().map(|&a| db(a)).collect();
    let pts: Vec<(f64, f64)> = e.iter().enumerate().skip(15).take(250).map(|(i, &v)| (i as f64 * 0.01, v)).collect();
    let (m, c) = fit(&pts);
    let d: Vec<f64> = pts.iter().map(|&(t, v)| v - (m * t + c)).collect();
    // smooth the ripple of the demodulator, then count rising zero crossings
    let sm: Vec<f64> = (0..d.len()).map(|i| (i.saturating_sub(1)..(i + 2).min(d.len())).map(|j| d[j]).sum::<f64>() / 3.0).collect();
    let mean = sm.iter().sum::<f64>() / sm.len() as f64;
    let dev = (sm.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / sm.len() as f64).sqrt();
    let ups = sm.windows(2).filter(|w| w[0] < mean && w[1] >= mean).count();
    (ups as f64 / (sm.len() as f64 * 0.01), dev)
}

fn beat_law() -> AgeLaw {
    // no loss and no drift: only the false beats move with age (12 cents detune at the very old end)
    AgeLaw { loss_low: 1.0, loss_high: 1.0, pitch_cents: 0.0, inharm_gain: 0.0, beat_cents: 12.0, coupling_max: 0.004, beat_depth: 0.5, ..AgeLaw::USED_BASS }
}

fn long() -> StringParams {
    StringParams { t60: T60Curve::two_point(80.0, 14.0, 4000.0, 9.0), inharmonicity: 0.0, ..base() }
}

fn check_beats(label: &str, mk: impl Fn(f32) -> StringParams) {
    let law = beat_law();
    let ks = [2.0, 4.0, 8.0];
    // below the onset: nothing, at any partial
    for a in [0.0f32, 0.5, 0.8] {
        let p = mk(a);
        let x = render(&p, (3.2 * FS) as usize);
        for k in ks {
            let (_, dev) = beat_of(&x, partial_hz(&p, k));
            assert!(dev < 0.35, "{label}: a = {a}, partial {k}: modulation {dev:.2} dB below the onset");
        }
    }
    // at the very old end: beats at the detune, growing with the partial number
    let p = mk(1.0);
    let x = render(&p, (3.2 * FS) as usize);
    let mut rates = Vec::new();
    for k in ks {
        let hz = partial_hz(&p, k);
        let want = hz * (2f64.powf(f64::from(law.beat_cents) / 1200.0) - 1.0);
        let (rate, dev) = beat_of(&x, hz);
        println!("{label}: partial {k} ({hz:.0} Hz): beat {rate:.2} Hz (detune {want:.2} Hz), modulation {dev:.2} dB");
        assert!(dev > 0.8, "{label}: partial {k}: no false beat ({dev:.2} dB)");
        assert!((rate / want - 1.0).abs() < 0.3, "{label}: partial {k}: beat {rate} Hz, detune {want} Hz");
        rates.push(rate);
    }
    assert!(rates[2] > 2.5 * rates[0], "{label}: the beat rate grows with the partial: {rates:?}");
    // smooth onset: at a = 0.9 the gate is 0.5, so the detune and the beat rate are about half of the very old end's
    let q = mk(0.9);
    let (rate_mid, _) = beat_of(&render(&q, (3.2 * FS) as usize), partial_hz(&q, 8.0));
    assert!(rate_mid > 0.2 * rates[2] && rate_mid < 0.75 * rates[2], "{label}: the onset is not smooth: {rate_mid} vs {}", rates[2]);
}

#[test]
fn false_beats_by_two_polarisations_are_absent_below_the_onset_and_beat_per_partial_above() {
    let law = beat_law();
    check_beats("two planes", |a| {
        StringParams {
            polarisation: PolarisationParams { enabled: true, detune_cents: 0.0, bridge_scale: 1.0, loss_scale: 1.0, coupling: 0.0, pluck_h: 0.5, read_h: 0.5 },
            ..long().aged(a, &law)
        }
    });
}

#[test]
fn false_beats_by_gated_parallel_resonators_are_absent_below_the_onset_and_beat_per_partial_above() {
    let law = beat_law();
    check_beats("beat bank", |a| long().aged(a, &law));
}

fn two_planes() -> StringParams {
    StringParams {
        polarisation: PolarisationParams { enabled: true, detune_cents: 10.0, bridge_scale: 0.97, loss_scale: 0.999, coupling: 0.3, pluck_h: 0.5, read_h: 0.5 },
        ..long()
    }
}

#[test]
fn two_planes_never_gain_energy_with_the_fret_contact_and_a_glide() {
    // no input after the pluck: the energy in the rails after the first few ms never rises, with a fretted end
    // (flesh low-pass and buzz), a bend down and a bend back (Doppler gain on both planes), strong coupling
    let mut w = Waveguide::new(&two_planes(), rate());
    assert!(w.polarisations_on());
    w.set_fret_contact(&FretContact { gain: 0.99, cutoff_hz: 6000.0, buzz: 0.3, clearance: 2e-3 });
    let mut e = Vec::new();
    for i in 0..(2.0 * FS) as usize {
        if i == 24_000 {
            w.set_pitch(82.4 * 0.97);
        }
        if i == 48_000 {
            w.set_pitch(82.4);
        }
        w.tick(if i == 0 { 1.0 } else { 0.0 });
        if i % 2400 == 2399 {
            e.push(w.rail_energy());
        }
    }
    // pitch going up gives energy back by the adiabatic rule (energy follows frequency): bound it by that ratio
    let up = (82.4f64 / (82.4 * 0.97)).max(1.0);
    for k in 2..e.len() {
        assert!(e[k] <= e[k - 1] * 1.002 * if k == 20 || k == 21 { up } else { 1.0 }, "energy rose at block {k}: {} -> {}", e[k - 1], e[k]);
    }
    assert!(e[e.len() - 1] < 0.5 * e[1], "and it decays: {} {}", e[1], e[e.len() - 1]);
    // the coupling really moves energy between the planes: with a vertical pluck only, the horizontal taps still fill
    let p = StringParams { polarisation: PolarisationParams { pluck_h: 0.0, ..two_planes().polarisation }, ..two_planes() };
    let mut w = Waveguide::new(&p, rate());
    w.set_taps(&[0.1]);
    let mut tr = TapReading::default();
    let mut peak_h = 0.0f32;
    let mut peak_v = 0.0f32;
    for i in 0..(1.0 * FS) as usize {
        w.tick(if i == 0 { 1.0 } else { 0.0 });
        w.read_taps(&mut tr);
        peak_h = peak_h.max(tr.displacement_h[0].abs());
        peak_v = peak_v.max(tr.displacement[0].abs());
    }
    assert!(peak_h > 0.05 * peak_v, "horizontal {peak_h} vs vertical {peak_v}");
    // and with the polarisations off nothing is horizontal
    let mut w = Waveguide::new(&long(), rate());
    w.set_taps(&[0.1]);
    for i in 0..4800 {
        w.tick(if i == 0 { 1.0 } else { 0.0 });
        w.read_taps(&mut tr);
        assert_eq!(tr.displacement_h[0], 0.0);
    }
}

#[test]
fn an_aged_string_has_less_energy_and_drifts_flat() {
    let new = long();
    let old = long().aged(1.0, &AgeLaw::USED_BASS);
    let en = |p: &StringParams| render(p, FS as usize).iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
    assert!(en(&old) < en(&new), "{} vs {}", en(&old), en(&new));
    // pitch: -3 cents at the very old end, and exactly 0 at a = 0
    let x = |p: &StringParams| render(p, (2.0 * FS) as usize);
    let hz = |x: &[f32]| {
        // refine the fundamental by the best correlation over a fine grid
        let mut best = (0.0, 0.0);
        for i in -40..=40 {
            let f = 82.4 + f64::from(i) * 0.01;
            let e = envelope(&x[4800..], f).iter().sum::<f64>();
            if e > best.0 {
                best = (e, f);
            }
        }
        best.1
    };
    let (a, b) = (hz(&x(&new)), hz(&x(&old)));
    let cents = 1200.0 * (b / a).log2();
    assert!((cents + 3.0).abs() < 1.0, "{cents} cents");
    // aging composes with a retune: it does not compound
    let mut w = Waveguide::new(&old, rate());
    for _ in 0..5 {
        w.retune(&old, rate());
    }
    assert!((w.pitch_hz() - 82.4).abs() < 1e-3);
}

#[test]
fn a_dead_spot_fret_kills_the_partial_on_the_neck_mode_and_off_is_exactly_off() {
    // partial 2 of 82.4 Hz sits on the example's 165 Hz neck mode, which couples strongly at fret 7 and hardly at 3
    let p = StringParams { dead_spots: Some(&FLEISCHER_STYLE_EXAMPLE), ..long() };
    let t = |fret: u8| {
        let mut w = Waveguide::new(&p, rate());
        w.set_fret(fret);
        let x: Vec<f32> = (0..(5.0 * FS) as usize).map(|i| w.tick(if i == 0 { 1.0 } else { 0.0 }).motion).collect();
        t60_of(&x, partial_hz(&p, 2.0))
    };
    let (t3, t7) = (t(3), t(7));
    println!("partial 2 T60: fret 3 {t3:.2} s, fret 7 {t7:.2} s");
    assert!(t7 < 0.6 * t3, "{t7} vs {t3}");
    // an open string and no table: untouched
    let plain = |p: &StringParams| render(p, 24_000);
    let none = plain(&long());
    let with_open = {
        let mut w = Waveguide::new(&p, rate());
        w.set_fret(0);
        (0..24_000).map(|i| w.tick(if i == 0 { 1.0 } else { 0.0 }).motion).collect::<Vec<f32>>()
    };
    assert!(none == with_open, "fret 0 has no depth in the example: bit for bit the plain string");
}

#[test]
fn a_flatwound_variation_and_age_come_from_one_string_set_call() {
    use lm_modeling::components::{FLATWOUND_SS, ROUNDWOUND_NICKEL_045_105};
    use lm_modeling::preset::Resolve;
    let round = ROUNDWOUND_NICKEL_045_105.try_resolve().unwrap();
    let flat = FLATWOUND_SS.try_resolve().unwrap();
    let b = base();
    // the reference set at age 0 is the base string, bit for bit
    assert_eq!(legacy_render(&round.string_params(&b, &round, 0.0)), legacy_render(&b));
    // flats: the highs lose far more decay than the lows, the lows a little, inharmonicity is scaled
    let f = flat.string_params(&b, &round, 0.0);
    let hi = f.t60.at(3000.0) / b.t60.at(3000.0);
    let lo = f.t60.at(90.0) / b.t60.at(90.0);
    println!("flat/round T60: low {lo:.2}, high {hi:.2}");
    assert!(hi < 0.5 * lo && lo < 1.0, "{lo} {hi}");
    assert!(f.inharmonicity > b.inharmonicity);
    // age on top: lower again, and flats age less than rounds at the very old end
    let (ar, af) = (round.string_params(&b, &round, 1.0), flat.string_params(&b, &round, 1.0));
    assert!(ar.t60.at(3000.0) < b.t60.at(3000.0));
    assert!(af.t60.at(3000.0) / f.t60.at(3000.0) > ar.t60.at(3000.0) / b.t60.at(3000.0));
    assert_eq!((ar.age, af.age), (1.0, 1.0));
    // and the rendered flat string is darker: less energy in the 5th partial against the 1st
    let ratio = |p: &StringParams| {
        let x = render(p, FS as usize / 2);
        envelope(&x, partial_hz(p, 12.0)).iter().sum::<f64>() / envelope(&x, partial_hz(p, 1.0)).iter().sum::<f64>()
    };
    assert!(ratio(&f) < ratio(&b));
}

mod no_alloc {
    use super::*;
    use assert_no_alloc::{AllocDisabler, assert_no_alloc};

    #[global_allocator]
    static ALLOCATOR: AllocDisabler = AllocDisabler;

    #[test]
    fn toggling_the_polarisations_and_the_age_at_retune_allocates_nothing() {
        let off = long();
        let on = StringParams { polarisation: PolarisationParams::BASS, ..long() }.aged(0.95, &AgeLaw::USED_BASS);
        let old_off = long().aged(1.0, &AgeLaw::USED_BASS);
        let mut w = Waveguide::new(&off, rate());
        w.set_taps(&[0.1, 0.3]);
        let mut tr = TapReading::default();
        assert_no_alloc(|| {
            for round in 0..4 {
                for p in [&on, &off, &old_off, &on] {
                    w.retune(p, rate());
                    for i in 0..2000 {
                        w.tick(if i == 0 { 1.0 } else { 0.0 });
                        w.read_taps(&mut tr);
                    }
                    w.set_fret(round);
                }
            }
        });
    }
}
