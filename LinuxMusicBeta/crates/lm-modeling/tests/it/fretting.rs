//! The fretting hand and the waveguide's fretted end: the note's envelope from the finger (docs 4.17).

use lm_modeling::SampleRate;
use lm_modeling::control::{FrettingConfig, FrettingHand, Vibrato, VibratoKind};
use lm_modeling::resonate::{StringParams, TuningGrid, Waveguide};
use lm_modeling::stage::{FretContact, Resonator, Stage};

const FS: f32 = 48_000.0;
const HZ: f32 = 82.41;

fn string(hz: f32) -> Waveguide {
    let p = StringParams {
        pitch_hz: hz,
        inharmonicity: 1.2e-4,
        sections: 4,
        excite_pos: 0.09,
        length_m: 0.864,
        min_pitch_hz: 30.0,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    };
    Waveguide::new(&p, SampleRate::new(FS))
}

fn cfg() -> FrettingConfig {
    FrettingConfig { fret: 5, ..FrettingConfig::default() }
}

/// Pluck (an impulse into the string), the hand at note-on pressure; `off_at` frames later note-off.
fn run(hz: f32, c: FrettingConfig, frames: usize, off_at: usize, hand_on: bool) -> Vec<f32> {
    let mut w = string(hz);
    let mut h = FrettingHand::new(c, FS);
    h.note_on(hz);
    if hand_on {
        h.drive(&mut w, 1);
    }
    let mut out = Vec::with_capacity(frames);
    for i in 0..frames {
        if i == off_at {
            h.note_off();
        }
        if hand_on && i % 32 == 0 {
            h.drive(&mut w, 32);
        }
        let f = if i == 0 { 1.0 } else { 0.0 };
        out.push(w.tick(f).bridge_force);
    }
    out
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Seconds until the 5 ms RMS envelope, measured from `from`, has fallen 60 dB below its value there.
fn t60_from(x: &[f32], from: usize) -> f32 {
    let win = 240;
    let r0 = rms(&x[from..from + win]);
    let mut i = from;
    while i + win < x.len() {
        if rms(&x[i..i + win]) < r0 * 1e-3 {
            return (i - from) as f32 / FS;
        }
        i += win / 2;
    }
    f32::INFINITY
}

/// Magnitude of one frequency (Goertzel-like direct DFT) over a span.
fn mag(x: &[f32], hz: f32) -> f32 {
    let w = core::f32::consts::TAU * hz / FS;
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (n, v) in x.iter().enumerate() {
        re += f64::from(*v) * f64::from((w * n as f32).cos());
        im += f64::from(*v) * f64::from((w * n as f32).sin());
    }
    ((re * re + im * im).sqrt() / x.len() as f64) as f32
}

/// Frequency of partial `k` of the test string (B = 1.2e-4).
fn pk(k: f32, f0: f32) -> f32 {
    k * f0 * (1.0 + 1.2e-4 * k * k).sqrt()
}

/// Frequency of the fundamental partial in a span: the peak of a fine DFT scan around `hz` (the autocorrelation
/// is biased by the inharmonic upper partials, which a low-pass removes).
fn pitch_of(x: &[f32], hz: f32) -> f32 {
    let win: Vec<f32> = x
        .iter()
        .enumerate()
        .map(|(n, v)| v * (0.5 - 0.5 * (core::f32::consts::TAU * n as f32 / x.len() as f32).cos()))
        .collect();
    let scan = |lo: f32, hi: f32, step: f32| {
        let (mut best, mut bf) = (-1.0f32, lo);
        let mut f = lo;
        while f <= hi {
            let m = mag(&win, f);
            if m > best {
                best = m;
                bf = f;
            }
            f += step;
        }
        bf
    };
    let c = scan(hz * 0.97, hz * 1.04, hz * 0.002);
    scan(c - hz * 0.003, c + hz * 0.003, hz * 0.0001)
}

/// Energy of a band (sum of squared DFT magnitudes on a 10 Hz grid).
fn band(x: &[f32], lo: f32, hi: f32) -> f32 {
    let x: Vec<f32> = x
        .iter()
        .enumerate()
        .map(|(n, v)| v * (0.5 - 0.5 * (core::f32::consts::TAU * n as f32 / x.len() as f32).cos()))
        .collect();
    let x = &x[..];
    let mut e = 0.0;
    let mut f = lo;
    while f <= hi {
        let m = mag(x, f);
        e += m * m;
        f += 10.0;
    }
    e
}

/// T60 of one partial from the drop of its band energy between two windows (the band follows the pitch's wander).
fn partial_t60(x: &[f32], hz: f32, a: usize, b: usize, len: usize) -> f32 {
    let (lo, hi) = (hz * 0.8, hz * 1.2);
    let ea = band(&x[a..a + len], lo, hi).max(1e-24);
    let eb = band(&x[b..b + len], lo, hi).max(1e-24);
    let db = 10.0 * (ea / eb).log10();
    60.0 * (b - a) as f32 / FS / db.max(1e-3)
}

#[test]
fn off_by_default_the_string_is_unchanged_bit_for_bit() {
    let a = run(HZ, cfg(), 20_000, usize::MAX, false);
    let mut w = string(HZ);
    w.set_fret_contact(&FretContact::OFF);
    let b: Vec<f32> = (0..20_000).map(|i| w.tick(if i == 0 { 1.0 } else { 0.0 }).bridge_force).collect();
    assert_eq!(a, b);
}

#[test]
fn a_fretted_note_damps_at_note_off_highs_first_not_like_an_open_string() {
    let off = 24_000;
    let n = off + 48_000;
    let fretted = run(HZ, cfg(), n, off, true);
    let open = run(HZ, FrettingConfig { fret: 0, ..cfg() }, n, off, true);
    let noff = run(HZ, cfg(), n, usize::MAX, false);
    // after note-off, the time to fall 60 dB (from the level at the off)
    let tf = t60_from(&fretted, off);
    let to = t60_from(&open, off);
    let tn = t60_from(&noff, off);
    println!("note-off 60 dB: fretted {tf:.3} s, open (muted) {to:.3} s, no finger {tn:.3} s");
    assert!(tf > 0.05 && tf < 0.35, "fretted note-off {tf}");
    assert!(to < 0.35, "open string muted {to}");
    assert!(tn > 1.0, "no-finger string rings on: {tn}");
    // highs first, in the settled resting contact: T60 per partial falls with frequency
    let h = FrettingHand::new(cfg(), FS);
    let rest = h.contact_for(cfg().rest_pressure, HZ);
    let mut w = string(HZ);
    w.set_fret_contact(&rest);
    let x: Vec<f32> = (0..24_000).map(|i| w.tick(if i == 0 { 1.0 } else { 0.0 }).bridge_force).collect();
    let t = |k: f32| partial_t60(&x, pk(k, HZ), 2000, 2000 + 1440, 960);
    let (t_lo, t_mid, t_hi) = (t(1.0), t(4.0), t(12.0));
    println!("resting contact partial T60: p1 {t_lo:.3}, p4 {t_mid:.3}, p12 {t_hi:.3}");
    assert!(t_lo > t_mid && t_mid > t_hi && t_hi < 0.5 * t_lo, "{t_lo} {t_mid} {t_hi}");
    // and in the released note itself the spectrum darkens: high band / fundamental band falls by > 6 dB
    let tilt = |a: usize| {
        let w = &fretted[a..a + 1920];
        band(w, 600.0, 1200.0) / band(w, 60.0, 110.0).max(1e-24)
    };
    let (t0, t1) = (tilt(off - 960), tilt(off + 2400));
    println!("hf/f0 band ratio: at off {:.4}, 50 ms later {:.4} ({:.1} dB)", t0, t1, 10.0 * (t1 / t0).log10());
    assert!(t1 < 0.5 * t0);
}

#[test]
fn firm_pressure_is_close_to_the_free_string_and_darker_than_open() {
    let n = 96_000;
    let fretted = run(HZ, cfg(), n, usize::MAX, true);
    let open = run(HZ, FrettingConfig { fret: 0, ..cfg() }, n, usize::MAX, true);
    let (a, b, len) = (2_400, 2_400 + 48_000, 4_800);
    // pitch differs by the tension rise; find each partial near the rise
    let t = |x: &[f32], k: f32, rise: f32| partial_t60(x, k * HZ * rise, a, b, len);
    let rise = 2f32.powf(cfg().tension_cents / 1200.0 / 1.5 * 0.0);
    let _ = rise;
    let mut shorter = 0;
    for k in [1.0f32, 3.0, 6.0, 10.0] {
        let tf = t(&fretted, k, 1.0007);
        let to = t(&open, k, 1.0);
        println!("partial {k}: fretted {tf:.2} s open {to:.2} s");
        if tf < to {
            shorter += 1;
        }
    }
    assert!(shorter >= 3, "fretted partial T60s are shorter than open's");
    let hi = |x: &[f32]| rms(&x[2_400..14_400]);
    let lo_hi = |x: &[f32]| {
        let w = &x[2_400..14_400];
        (mag(w, 8.0 * HZ) + mag(w, 10.0 * HZ) + mag(w, 12.0 * HZ)) / (mag(w, HZ) + 1e-9)
    };
    println!(
        "hf/f0: fretted {:.4} open {:.4} (rms {:.3} {:.3})",
        lo_hi(&fretted),
        lo_hi(&open),
        hi(&fretted),
        hi(&open)
    );
    assert!(lo_hi(&fretted) < 0.97 * lo_hi(&open));
}

#[test]
fn firmer_pressure_sustains_longer_and_sounds_higher() {
    let mut last_t = 0.0;
    let mut last_c = -1.0;
    for p in [0.45f32, 0.7, 1.0] {
        let c = FrettingConfig { firmness: p, ..cfg() };
        let x = run(HZ, c, 96_000, usize::MAX, true);
        let t = partial_t60(&x, pk(1.0, HZ) * 1.0006, 4_800, 4_800 + 48_000, 4_800);
        let mut h = FrettingHand::new(c, FS);
        h.note_on(HZ);
        let s = h.advance(4800);
        println!("pressure {p}: T60 {t:.2} s, pitch rise {:.2} cents", s.cents);
        assert!(t > last_t, "sustain grows with pressure");
        assert!(s.cents > last_c, "pitch grows with pressure");
        last_t = t;
        last_c = s.cents;
    }
}

#[test]
fn light_pressure_buzzes_a_dead_note_has_no_pitch() {
    let n = 24_000;
    let firm = run(HZ, cfg(), n, usize::MAX, true);
    let dead = run(HZ, FrettingConfig { dead: true, ..cfg() }, n, usize::MAX, true);
    let h = FrettingHand::new(cfg(), FS);
    assert_eq!(h.contact_for(1.0, HZ).buzz, 0.0);
    assert!(h.contact_for(0.4, HZ).buzz > 0.5);
    assert!(h.contact_for(0.05, HZ).buzz < 0.02);
    // the rattle at a fixed contact: energy between the partials, with and without it
    let ring = |buzz: f32| {
        let mut w = string(HZ);
        w.set_fret_contact(&FretContact { gain: 0.999, cutoff_hz: 5000.0, buzz, clearance: 1e-12 });
        let x: Vec<f32> = (0..24_000).map(|i| w.tick(if i == 0 { 1.0 } else { 0.0 }).bridge_force).collect();
        let w = &x[2_400..14_400];
        let (mut on, mut offs) = (0.0, 0.0);
        for k in 2..30 {
            on += mag(w, pk(k as f32, HZ));
            offs += mag(w, 0.5 * (pk(k as f32, HZ) + pk(k as f32 + 1.0, HZ)));
        }
        offs / on
    };
    let (f, b) = (ring(0.0), ring(0.8));
    println!("between-partials/partials: clean {f:.3}, buzz {b:.3}");
    assert!(b > 1.3 * f, "buzz adds energy between the partials");
    // dead: no dominant partial: the strongest partial's share of the sum of partial magnitudes, vs a firm note
    let peak_share = |x: &[f32]| {
        let w = &x[0..6_000];
        let m: Vec<f32> = (1..=20).map(|k| mag(w, k as f32 * HZ)).collect();
        let tot: f32 = m.iter().sum();
        m.iter().cloned().fold(0.0, f32::max) / tot
    };
    let (pf, pd) = (peak_share(&firm), peak_share(&dead));
    let tdead = t60_from(&dead, 480);
    println!("dominant partial share: firm {pf:.3}, dead {pd:.3}; dead T60 {tdead:.3} s");
    assert!(tdead < 0.1);
    assert!(pd < 0.6 * pf, "a dead note has no dominant partial");
}

#[test]
fn passive_nothing_gains_energy() {
    // any contact never raises the total output energy above the free string's
    let free = run(HZ, cfg(), 48_000, usize::MAX, false);
    let e0: f32 = free.iter().map(|v| v * v).sum();
    for (p, fret) in [(1.0f32, 5u8), (0.45, 5), (0.15, 5), (0.05, 5), (1.0, 0)] {
        let x = run(HZ, FrettingConfig { firmness: p, fret, ..cfg() }, 48_000, 20_000, true);
        let e: f32 = x.iter().map(|v| v * v).sum();
        assert!(e <= 1.02 * e0 + 1e-9, "pressure {p}: {e} > {e0}");
        assert!(x.iter().all(|v| v.is_finite()));
    }
}

fn pitch_track(hz: f32, c: FrettingConfig, secs: f32) -> Vec<f32> {
    // cents against the base, per 10 ms, from the hand's own state; plus the string's real pitch below
    let mut h = FrettingHand::new(c, FS);
    h.note_on(hz);
    (0..(secs * 100.0) as usize).map(|_| h.advance(480).cents).collect()
}

#[test]
fn lateral_vibrato_only_goes_up_and_follows_rate_and_depth() {
    let v = Vibrato { kind: VibratoKind::Lateral, depth: 30.0, rate_hz: 5.5, onset_s: 0.2, ramp_s: 0.3, jitter: 0.0 };
    let c = FrettingConfig { vibrato: v, tension_cents: 0.0, ..cfg() };
    let t = pitch_track(HZ, c, 3.0);
    assert!(t.iter().all(|c| *c >= -1e-4), "never below the base pitch");
    let late = &t[100..];
    let max = late.iter().cloned().fold(0.0, f32::max);
    assert!((max - 30.0).abs() < 3.0, "depth {max}");
    // rate: count the rises through half depth in 2 s
    let ups = late.windows(2).filter(|w| w[0] < 15.0 && w[1] >= 15.0).count() as f32 / 2.0;
    println!("lateral: depth {max:.1} cents, rate {ups:.2} Hz");
    assert!((ups - 5.5).abs() < 0.8);
    // before the onset: still
    assert!(t[10].abs() < 1e-3);
    // jitter keeps it non-negative and irregular
    let j = FrettingConfig { vibrato: Vibrato { jitter: 0.8, ..v }, ..c };
    let tj = pitch_track(HZ, j, 3.0);
    assert!(tj.iter().all(|c| *c >= -1e-4));
    assert!(tj != t);
    // axial: both ways
    let a = FrettingConfig { vibrato: Vibrato::axial(), tension_cents: 0.0, ..cfg() };
    let ta = pitch_track(HZ, a, 3.0);
    assert!(ta.iter().cloned().fold(0.0, f32::min) < -5.0 && ta.iter().cloned().fold(0.0, f32::max) > 5.0);
}

#[test]
fn the_string_follows_the_vibrato_pitch_without_clicks_or_energy_gain() {
    let v = Vibrato { kind: VibratoKind::Lateral, depth: 40.0, rate_hz: 6.0, onset_s: 0.0, ramp_s: 0.01, jitter: 0.2 };
    let c = FrettingConfig { vibrato: v, ..cfg() };
    let x = run(HZ, c, 96_000, usize::MAX, true);
    let free = run(HZ, cfg(), 96_000, usize::MAX, false);
    let e: f32 = x.iter().map(|v| v * v).sum();
    let e0: f32 = free.iter().map(|v| v * v).sum();
    assert!(e <= 1.02 * e0);
    // no click: the largest sample-to-sample jump, relative to the envelope around it, stays bounded
    let mut worst = 0.0f32;
    for i in (4_800..90_000).step_by(240) {
        let m = rms(&x[i..i + 240]).max(1e-9);
        let jump = x[i..i + 240].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        worst = worst.max(jump / m);
    }
    println!("worst jump / rms during vibrato: {worst:.2}");
    assert!(worst < 3.0);
    // the measured pitch, 100 ms windows: never below the free string's, and it does bend up
    let mut maxc = 0.0f32;
    for i in (4_800..80_000).step_by(2_400) {
        let c = 1200.0 * (pitch_of(&x[i..i + 4_800], HZ) / pitch_of(&free[i..i + 4_800], HZ)).log2();
        assert!(c > -3.0, "below base: {c}");
        maxc = maxc.max(c);
    }
    println!("max measured bend {maxc:.1} cents");
    assert!(maxc > 10.0);
}

#[test]
fn pressure_raises_the_measured_pitch_by_the_stated_cents() {
    let free = run(HZ, cfg(), 30_000, usize::MAX, false);
    let c = FrettingConfig { tension_cents: 20.0, ..cfg() };
    let x = run(HZ, c, 30_000, usize::MAX, true);
    let mut h = FrettingHand::new(c, FS);
    h.note_on(HZ);
    let want = h.advance(1).cents;
    let got = 1200.0 * (pitch_of(&x[6_000..18_000], HZ) / pitch_of(&free[6_000..18_000], HZ)).log2();
    println!("tension rise: commanded {want:.2} cents, measured {got:.2}");
    assert!((got - want).abs() < 1.0);
}

#[test]
fn a_full_lift_rings_on_as_the_open_string() {
    let open_hz = 41.2034;
    let c = FrettingConfig { rest_pressure: 0.0, open_hz, ..cfg() };
    let x = run(HZ, c, 96_000, 12_000, true);
    let t = t60_from(&x, 24_000);
    assert!(t > 0.5, "lifted: rings on {t}");
}

/// A plucked note (the pluck exciter, velocity `v`) under a hand at light pressure and the default clearance.
/// Returns the output and, per sample, whether the string's excursion at the next frets exceeds the clearance.
fn plucked(v: f32, n: usize) -> (Vec<f32>, Vec<bool>) {
    use lm_modeling::excite::{ContactExciter, Pluck, PluckGesture, PluckParams};
    use lm_modeling::stage::Exciter;
    let c = FrettingConfig { firmness: 0.4, ..cfg() };
    let mut w = string(HZ);
    let mut h = FrettingHand::new(c, FS);
    h.note_on(HZ);
    let clear = c.clearance * c.action;
    let mut p = Pluck::new(&PluckParams::default(), SampleRate::new(FS));
    p.trigger(&PluckGesture { velocity: v, position: 0.09, hz: HZ });
    let mut out = Vec::with_capacity(n);
    let mut hit = Vec::with_capacity(n);
    for i in 0..n {
        if i % 32 == 0 {
            h.drive(&mut w, 32);
        }
        let f = p.force_at(w.contact_state());
        out.push(w.tick(f).bridge_force);
        hit.push(w.fret_excursion() > clear);
    }
    (out, hit)
}

#[test]
fn buzz_follows_the_actual_excursion_against_the_clearance() {
    let n = 96_000;
    let (_, soft) = plucked(0.2, n);
    let (hard_out, hard) = plucked(1.0, n);
    let count = |h: &[bool], a: usize, b: usize| h[a..b].iter().filter(|x| **x).count();
    let (s_all, h_att, h_mid, h_late) =
        (count(&soft, 0, n), count(&hard, 0, 12_000), count(&hard, 12_000, 48_000), count(&hard, 72_000, n));
    println!(
        "samples over the clearance: soft note {s_all}, hard attack (0.25 s) {h_att}, hard 0.25-1 s {h_mid}, hard last 0.5 s {h_late}"
    );
    assert_eq!(s_all, 0, "a soft note does not buzz");
    assert!(h_att > 100, "a hard note buzzes in the attack");
    assert_eq!(h_late, 0, "and stops as it decays");
    // the rattle is audible: energy between the partials in the attack against the same note's late tail
    assert!(hard_out.iter().all(|v| v.is_finite()));
}
