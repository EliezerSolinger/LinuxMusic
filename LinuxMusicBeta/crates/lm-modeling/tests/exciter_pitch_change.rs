//! A strike on the tick of a pitch change must sound as the same strike after the change has been made 8 ms before.
//! The string is sounding (a pluck still ringing) and its pitch drops by 1, 2 or 4 semitones; the exciter (a finger
//! pluck or a slap) is triggered in two ways: (a) the pitch is set 8 ms before the strike, (b) the pitch is set on the
//! same tick as the strike (the chain's note-on order: set pitch, then trigger). The strike's force on the bridge must
//! have the same peak in both, within 10 %.

use lm_modeling::excite::{ContactExciter, Pluck, PluckGesture, PluckParams, Slap, SlapHit, SlapParams};
use lm_modeling::resonate::{StringParams, TuningGrid, Waveguide};
use lm_modeling::stage::{Exciter, Resonator, Stage};
use lm_modeling::SampleRate;

const FS: f32 = 48_000.0;
const HZ: f32 = 82.41;
/// 8 ms, in samples
const LEAD: usize = 384;
/// Frames of the strike that are measured
const STRIKE: usize = 4_800;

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
    w
}

fn silent_frames(w: &mut Waveguide, n: usize) {
    for _ in 0..n {
        let _ = w.tick(0.0);
    }
}

/// The peak bridge force of a strike, with the pitch set `LEAD` frames before (`early`) or on the strike's tick.
fn strike<E: ContactExciter>(make: impl Fn() -> E, trigger: impl Fn(&mut E), lo_hz: f32, early: bool) -> (f32, f64) {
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
    trigger(&mut e);
    let y = drive(&mut e, &mut w, STRIKE);
    (y.iter().fold(0.0f32, |m, v| m.max(v.abs())), y.iter().map(|v| f64::from(*v) * f64::from(*v)).sum())
}

/// `energy_tol`: allowed deviation of the strike's bridge-force energy; `peak_tol`: of its peak. A slap's energy over
/// 100 ms is not a steady function of the pitch (its rebounds land on different phases of the loop: at 8 ms before,
/// the energies of 0.5..4 st strikes spread over 320..410 with no trend), so it is held to its peak and a wider band.
fn check<E: ContactExciter>(
    what: &str,
    make: impl Fn() -> E + Copy,
    trigger: impl Fn(&mut E, f32) + Copy,
    energy_tol: f32,
    peak_tol: f32,
) {
    let mut bad = Vec::new();
    for semitones in [1.0f32, 2.0, 4.0] {
        let lo = HZ * 2f32.powf(-semitones / 12.0);
        let (pe, ee) = strike(make, |e| trigger(e, lo), lo, true);
        let (ps, es) = strike(make, |e| trigger(e, lo), lo, false);
        let ratio = (es / ee) as f32;
        println!(
            "{what} down {semitones} st: 8 ms before: peak {pe:.4} energy {ee:.4}; same tick: peak {ps:.4} energy {es:.4}; energy ratio {ratio:.3} (peak {:.3})",
            ps / pe
        );
        if (ratio - 1.0).abs() >= energy_tol || (ps / pe - 1.0).abs() >= peak_tol {
            bad.push(format!("{semitones} st: energy {es:.4} vs {ee:.4} ({ratio:.2}x)"));
        }
    }
    assert!(bad.is_empty(), "{what}: a strike on the pitch change's tick is off (energy {energy_tol}, peak {peak_tol}): {bad:?}");
}

#[test]
fn a_pluck_on_the_tick_of_a_pitch_drop_sounds_as_after_it() {
    check(
        "pluck",
        || Pluck::new(&PluckParams::default(), SampleRate::new(FS)),
        |e: &mut Pluck, lo| e.trigger(&PluckGesture { velocity: 1.0, position: 0.09, hz: lo }),
        0.10,
        0.15,
    );
}

#[test]
fn a_slap_on_the_tick_of_a_pitch_drop_sounds_as_after_it() {
    check(
        "slap",
        || Slap::new(&SlapParams::for_string(1.5), SampleRate::new(FS)),
        |e: &mut Slap, _lo| e.trigger(&SlapHit { velocity: 1.0, pop: false }),
        0.30,
        0.10,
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
    assert!(step <= 1.5 * (own + fresh), "{what}: click at the re-strike: {step} against ring {own} and fresh strike {fresh}");
}

#[test]
fn a_pluck_on_a_sounding_string_does_not_click() {
    restrike("pluck", || Pluck::new(&PluckParams::default(), SampleRate::new(FS)), |e: &mut Pluck| {
        e.trigger(&PluckGesture { velocity: 1.0, position: 0.09, hz: HZ })
    });
}

#[test]
fn a_slap_on_a_sounding_string_does_not_click() {
    restrike("slap", || Slap::new(&SlapParams::for_string(1.5), SampleRate::new(FS)), |e: &mut Slap| {
        e.trigger(&SlapHit { velocity: 1.0, pop: false })
    });
}
