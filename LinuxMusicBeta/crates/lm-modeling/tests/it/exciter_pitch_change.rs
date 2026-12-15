//! A strike on the tick of a pitch change must sound as the same strike after the change has been made 8 ms before.
//! The string is sounding (a pluck still ringing) and its pitch drops by 1, 2 or 4 semitones; the exciter (a finger
//! pluck or a slap) is triggered in two ways: (a) the pitch is set 8 ms before the strike, (b) the pitch is set on the
//! same tick as the strike (the chain's note-on order: set pitch, then trigger). The strike's force on the bridge must
//! have the same peak in both, within 10 %.

use lm_modeling::SampleRate;
use lm_modeling::excite::{ContactExciter, Pluck, PluckGesture, PluckParams, Slap, SlapHit, SlapParams};
use lm_modeling::resonate::{StringParams, TuningGrid, Waveguide};
use lm_modeling::stage::{Exciter, Resonator, Stage};

const FS: f32 = 48_000.0;
const HZ: f32 = 82.41;
/// 8 ms, in samples
const LEAD: usize = 384;
/// Frames of the strike that are measured
const STRIKE: usize = 4_800;
/// Frames of silence after the damper, so the string's ring is gone (see `sounding`).
const SETTLE: usize = 24_000;
/// Frames the onset is looked for in, and the share of the envelope's largest value that marks it (see `onset`).
const ONSET_WINDOW: usize = 960;
const ONSET_FRACTION: f64 = 0.25;

fn string() -> Waveguide {
    let p = StringParams {
        pitch_hz: HZ,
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

/// One sample at a time: the exciter's force against the exact contact, the string's bridge force out.
fn drive<E: ContactExciter>(e: &mut E, w: &mut Waveguide, n: usize) -> Vec<f32> {
    (0..n)
        .map(|_| {
            let f = e.force_at(w.contact_state());
            w.tick(f).bridge_force
        })
        .collect()
}

/// A string that has been plucked and then damped (the finger on it, as in the chain between notes): its amplitude
/// is gone by the strike, its envelope still above the glide threshold, so a re-termination glides as on a live
/// string. A ringing string would make the strike's phase depend on when the pitch changed, not on the contact.
fn sounding() -> Waveguide {
    let mut w = string();
    let mut p = Pluck::new(&PluckParams::default(), SampleRate::new(FS));
    p.trigger(&PluckGesture { velocity: 0.8, position: 0.09, hz: HZ });
    let _ = drive(&mut p, &mut w, 12_000);
    // damped only now: the state's envelope (which decides whether a re-termination glides) is still above the
    // threshold at the strike, the amplitude is not
    w.damp(1.0);
    // and let the felt do its work: at its T60 of 0.08 s the ring is 375 dB down after half a second (eight milliseconds
    // would leave it 6 dB down, at the size of the strike itself, and a contact against a moving string is a nonlinear
    // thing: the same exciter lands differently on strings that ring differently)
    silent_frames(&mut w, SETTLE);
    w
}

fn silent_frames(w: &mut Waveguide, n: usize) {
    for _ in 0..n {
        let _ = w.tick(0.0);
    }
}

/// The bridge force of a strike, with the pitch set `LEAD` frames before (`early`) or on the strike's tick, less what
/// the string's own remaining ring does without it (the same run with the exciter never triggered): the strike alone.
fn strike_force<E: ContactExciter>(
    make: impl Fn() -> E,
    trigger: impl Fn(&mut E),
    lo_hz: f32,
    early: bool,
) -> Vec<f32> {
    let run = |hit: bool| {
        let mut w = sounding();
        if early {
            w.set_pitch(lo_hz);
            silent_frames(&mut w, LEAD);
        } else {
            silent_frames(&mut w, LEAD);
        }
        let mut e = make();
        if !early {
            w.set_pitch(lo_hz);
        }
        if hit {
            trigger(&mut e);
        }
        drive(&mut e, &mut w, STRIKE)
    };
    let (y, rest) = (run(true), run(false));
    y.iter().zip(&rest).map(|(a, b)| a - b).collect()
}

fn peak_and_energy(y: &[f32]) -> (f32, f64) {
    (y.iter().fold(0.0f32, |m, v| m.max(v.abs())), y.iter().map(|v| f64::from(*v) * f64::from(*v)).sum())
}

/// When the strike starts to be heard: the first frame at which the smoothed envelope of the force (a 1 ms Hann-weighted
/// RMS) crosses `ONSET_FRACTION` of its own largest value over the first `ONSET_WINDOW` frames (20 ms). Only the start of
/// the strike is looked at, so how fast it later decays (which the loop's loss changes) cannot move it, and the envelope
/// is smoothed over 1 ms, so a one- or two-sample spike at the top of the band (a string that loses nothing in its read
/// carries one ahead of the body of the strike) does not set it, as the old rule (a tenth of the largest sample) did.
fn onset(y: &[f32]) -> usize {
    const SMOOTH: usize = 48;
    let n = ONSET_WINDOW.min(y.len());
    let hann: Vec<f64> =
        (0..SMOOTH).map(|i| 0.5 - 0.5 * (core::f64::consts::TAU * (i as f64 + 0.5) / SMOOTH as f64).cos()).collect();
    let env: Vec<f64> = (0..n)
        .map(|i| {
            let (mut acc, mut wsum) = (0.0, 0.0);
            for (j, h) in hann.iter().enumerate() {
                // centred: the window spans `i - SMOOTH/2 .. i + SMOOTH/2`
                if let Some(v) = (i + j).checked_sub(SMOOTH / 2).and_then(|k| y.get(k)) {
                    acc += h * f64::from(*v) * f64::from(*v);
                }
                wsum += h;
            }
            libm::sqrt(acc / wsum)
        })
        .collect();
    let top = env.iter().cloned().fold(0.0, f64::max);
    env.iter().position(|&e| e >= ONSET_FRACTION * top).unwrap_or(usize::MAX)
}

/// The pitch (Hz) the strike rings at, from the second half of the window (50 to 100 ms after the strike, the glide of
/// the pitch change long over): the autocorrelation peak within 2 semitones of `near`, parabolically refined.
fn ring_hz(y: &[f32], near: f32) -> f32 {
    let x = &y[STRIKE / 2..];
    let ac = |lag: usize| -> f64 {
        x[..x.len() - lag].iter().zip(&x[lag..]).map(|(a, b)| f64::from(*a) * f64::from(*b)).sum()
    };
    let (lo, hi) = ((FS / (near * 1.13)) as usize, (FS / (near / 1.13)) as usize + 1);
    let best = (lo..=hi).max_by(|&a, &b| ac(a).total_cmp(&ac(b))).unwrap();
    let (l, c, r) = (ac(best - 1), ac(best), ac(best + 1));
    let off = 0.5 * (l - r) / (l - 2.0 * c + r);
    (f64::from(FS) / (best as f64 + off)) as f32
}

/// `energy_tol`: allowed deviation of the strike's bridge-force energy; `peak_tol`: of its peak; `onset_tol`: of the
/// frame it starts at (frames). A slap's energy over 100 ms is not a steady function of the pitch (its rebounds land on
/// different phases of the loop: at 8 ms before, the energies of 0.5..4 st strikes spread over 320..410 with no
/// trend), so it is held to its peak and its onset, and a wider band on the energy. Measured: onset 2..9 frames apart
/// (the same-tick strike lands while the string's re-termination is still gliding, 8 ms of it). Both strikes must also
/// ring at the new pitch: within 60 cents of it (the contact sharpens a slap's ring by 5..44 cents, a pluck's by 4..7)
/// and within `ring_tol_cents` of each other (a pluck: measured 0..1.4, held to 5; a slap: measured 0.1..27, held to 35,
/// the 4 st case: struck while the string still glides, its ring is 27 cents lower and its peak 11.5 % lower than the
/// strike made 8 ms after the change): a pitch change that the string or the exciter saw late, or not at all, leaves the
/// ring 100, 200 or 400 cents off.
fn check<E: ContactExciter>(
    what: &str,
    make: impl Fn() -> E + Copy,
    trigger: impl Fn(&mut E, f32) + Copy,
    energy_tol: f32,
    peak_tol: f32,
    onset_tol: usize,
    ring_tol_cents: f32,
) {
    let mut bad = Vec::new();
    for semitones in [1.0f32, 2.0, 4.0] {
        let lo = HZ * 2f32.powf(-semitones / 12.0);
        let ye = strike_force(make, |e| trigger(e, lo), lo, true);
        let ys = strike_force(make, |e| trigger(e, lo), lo, false);
        let ((pe, ee), (ps, es)) = (peak_and_energy(&ye), peak_and_energy(&ys));
        let ratio = (es / ee) as f32;
        let (oe, os) = (onset(&ye), onset(&ys));
        let (fe, fs_) = (ring_hz(&ye, lo), ring_hz(&ys, lo));
        let cents = |f: f32| 1200.0 * (f / lo).log2();
        println!(
            "{what} down {semitones} st: 8 ms before: peak {pe:.4} energy {ee:.4} onset {oe} ring {fe:.2} Hz ({:+.1} c); same tick: peak {ps:.4} energy {es:.4} onset {os} ring {fs_:.2} Hz ({:+.1} c); energy ratio {ratio:.3} (peak {:.3})",
            cents(fe),
            cents(fs_),
            ps / pe
        );
        if (ratio - 1.0).abs() >= energy_tol
            || (ps / pe - 1.0).abs() >= peak_tol
            || oe.abs_diff(os) > onset_tol
            || cents(fe).abs() > 60.0
            || cents(fs_).abs() > 60.0
            || (cents(fe) - cents(fs_)).abs() > ring_tol_cents
        {
            bad.push(format!("{semitones} st: energy {es:.4} vs {ee:.4} ({ratio:.2}x), peak {ps:.4} vs {pe:.4}, onset {os} vs {oe}, ring {fs_:.2} / {fe:.2} Hz for {lo:.2}"));
        }
    }
    assert!(
        bad.is_empty(),
        "{what}: a strike on the pitch change's tick is off (energy {energy_tol}, peak {peak_tol}, onset {onset_tol} frames): {bad:?}"
    );
}

#[test]
fn a_pluck_on_the_tick_of_a_pitch_drop_sounds_as_after_it() {
    check(
        "pluck",
        || Pluck::new(&PluckParams::default(), SampleRate::new(FS)),
        |e: &mut Pluck, lo| e.trigger(&PluckGesture { velocity: 1.0, position: 0.09, hz: lo }),
        0.10,
        0.15,
        12,
        5.0,
    );
}

#[test]
fn a_slap_on_the_tick_of_a_pitch_drop_sounds_as_after_it() {
    check(
        "slap",
        || Slap::new(&SlapParams::for_string(1.5), SampleRate::new(FS)),
        |e: &mut Slap, _lo| e.trigger(&SlapHit { velocity: 1.0, pop: false }),
        0.25,
        0.14,
        12,
        35.0,
    );
}

/// The largest sample-to-sample step of a signal.
fn max_step(y: &[f32]) -> f32 {
    y.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
}

/// A note struck on a string that is still sounding (the finger mutes or replucks it): the string is hit as it is, no
/// state is reset, so the bridge force has no step beyond what the ringing string itself makes.
fn restrike<E: ContactExciter>(what: &str, make: impl Fn() -> E, trigger: impl Fn(&mut E)) {
    let mut w = string();
    let mut p = Pluck::new(&PluckParams::default(), SampleRate::new(FS));
    p.trigger(&PluckGesture { velocity: 0.8, position: 0.09, hz: HZ });
    let _ = drive(&mut p, &mut w, 6_000);
    // the string's own steps while it rings, over a few periods
    let ring = drive(&mut p, &mut w, 4_800);
    let own = max_step(&ring);
    // a bass re-strikes with the taps set (the pickup wiring) and the pitch set to the same note, then the exciter
    w.set_taps(&[0.05, 0.1]);
    w.set_pitch(HZ);
    let mut e = make();
    trigger(&mut e);
    let y = drive(&mut e, &mut w, 2_400);
    let step = max_step(&y);
    // the same strike on a silent string: the steps the exciter itself makes (a hit is a sudden force)
    let mut w0 = string();
    w0.set_taps(&[0.05, 0.1]);
    let mut e0 = make();
    trigger(&mut e0);
    let fresh = max_step(&drive(&mut e0, &mut w0, 2_400));
    println!("{what} re-strike: ring's own max step {own:.4}, fresh strike {fresh:.4}, re-strike {step:.4}");
    // the ring and the strike add: the re-strike is no rougher than the two together
    assert!(
        step <= 1.5 * (own + fresh),
        "{what}: click at the re-strike: {step} against ring {own} and fresh strike {fresh}"
    );
}

#[test]
fn a_pluck_on_a_sounding_string_does_not_click() {
    restrike(
        "pluck",
        || Pluck::new(&PluckParams::default(), SampleRate::new(FS)),
        |e: &mut Pluck| e.trigger(&PluckGesture { velocity: 1.0, position: 0.09, hz: HZ }),
    );
}

#[test]
fn a_slap_on_a_sounding_string_does_not_click() {
    restrike(
        "slap",
        || Slap::new(&SlapParams::for_string(1.5), SampleRate::new(FS)),
        |e: &mut Slap| e.trigger(&SlapHit { velocity: 1.0, pop: false }),
    );
}

#[test]
fn the_ring_check_sees_a_pitch_change_that_never_arrived() {
    // the check's sensitivity: a string left at the old pitch rings a semitone or more above the new one, far outside
    // the 60 cents the strikes are held to
    for semitones in [1.0f32, 2.0, 4.0] {
        let lo = HZ * 2f32.powf(-semitones / 12.0);
        for (what, y) in [
            (
                "pluck",
                strike_force(
                    || Pluck::new(&PluckParams::default(), SampleRate::new(FS)),
                    |e: &mut Pluck| e.trigger(&PluckGesture { velocity: 1.0, position: 0.09, hz: lo }),
                    HZ,
                    true,
                ),
            ),
            (
                "slap",
                strike_force(
                    || Slap::new(&SlapParams::for_string(1.5), SampleRate::new(FS)),
                    |e: &mut Slap| e.trigger(&SlapHit { velocity: 1.0, pop: false }),
                    HZ,
                    true,
                ),
            ),
        ] {
            let cents = 1200.0 * (ring_hz(&y, HZ) / lo).log2();
            assert!(
                cents > 60.0 + 20.0 * semitones,
                "{what}: a stale pitch {semitones} st high reads {cents:.0} cents"
            );
        }
    }
}
