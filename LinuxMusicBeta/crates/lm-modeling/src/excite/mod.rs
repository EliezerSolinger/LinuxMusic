//! The exciters and nonlinear contacts (docs section 4.7 to 4.9 and 4.15): finger pluck, plectrum, piano hammer
//! (and the mallet, same law, other numbers), string-fret collision (slap and pop), bow friction and the hybrid
//! transient player. Each is a [`Stage`](crate::Stage) and an [`Exciter`](crate::Exciter).
//!
//! # Units and the contact with the resonator
//!
//! The exciters work in SI units (newton, metre, second, kilogram). The resonator interface is the existing
//! [`Feedback`](crate::Feedback) / [`ResonatorOut`](crate::ResonatorOut) pair: the exciter returns a force in
//! *wave units* (`F_wave = F_N * a`, with `a = 1 / (2 Z)` the string's admittance, `Z = sqrt(T mu)` in kg/s, the
//! `string_impedance` of every exciter's parameters), and the resonator's `contact_velocity` is then the string
//! velocity in m/s at the contact point: a point force adds `F_wave` to it. So the interface needs no extension:
//! the exciters that need the string *displacement* (pick, slap) integrate the velocity themselves, and the ones
//! that need the string's velocity *without* their own force subtract the force they gave one sample before.
//!
//! The contact with a waveguide is exact: the exciter gets a [`ContactState`] from the string before its force
//! of the sample (the contact velocity the string has without that force, and how much the force changes the
//! read-back: `coupling`, below 1 at a fractional contact position), so its force solves `v = free + coupling * a F`
//! with the string's own read-back, implicitly in the same sample ([`ContactExciter::force_at`]). The plain
//! [`Exciter::force`] has only the chain's feedback and takes the nominal coupling 1 (see `ContactState`).
//!
//! The contact laws are solved implicitly in the force (a scalar Newton iteration, a few steps, monotone), so a
//! contact stiffer than the sample rate can resolve is stable and passive. Contacts that are strongly nonlinear
//! (hammer felt, fret) are substepped locally (`oversample`, default 2), the rest of the chain stays at the base
//! rate. The position of the contact along the string is the resonator's excitation point
//! (`StringParams::excite_pos`); the pluck's `position` is an extra comb on top of it (see [`pluck`]).

pub mod bow;
pub mod hammer;
pub mod noise;
pub mod pick;
pub mod pluck;
pub mod slap;
pub mod transient;

use crate::stage::{Exciter, Feedback};
pub use crate::stage::ContactState;
pub use bow::{Bow, BowParams, BowStroke};
pub use hammer::{Hammer, HammerHit, HammerParams, Mallet};
pub use pick::{Pick, PickHit, PickParams};
pub use pluck::{Pluck, PluckGesture, PluckParams};
pub use slap::{FretContact, FretParams, Slap, SlapHit, SlapParams};
pub use transient::{Hybrid, HybridGesture, HybridParams, Transient, TransientGesture, TransientParams, TransientTable};

/// The contact state an exciter works from, given the feedback of the chain and its own previous wave-unit force:
/// the exact one when the resonator gives it, otherwise the read-back less the exciter's previous force at the
/// nominal coupling (the legacy path, exact for an integer contact point only).
pub(crate) fn contact_from(fb: &Feedback, prev_wave: f32) -> ContactState {
    match fb.coupling {
        Some(c) => ContactState { free_velocity: fb.contact_velocity, coupling: c },
        None => ContactState { free_velocity: fb.contact_velocity - prev_wave, coupling: 1.0 },
    }
}

/// An exciter that takes the exact contact state of the string for its force of the sample (see [`ContactState`]).
pub trait ContactExciter: Exciter {
    /// The wave-unit force of this sample given the string's state at the contact point.
    fn force_at(&mut self, s: ContactState) -> f32;
}

macro_rules! contact_exciter {
    ($($t:ty),*) => {$(
        impl ContactExciter for $t {
            fn force_at(&mut self, s: ContactState) -> f32 {
                <$t>::force_at(self, s)
            }
        }
    )*};
}
contact_exciter!(Hammer, Pluck, Pick, Bow, Slap, FretContact);

/// The string's admittance `1 / (2 Z)` (m/s of string velocity per newton), `z` in kg/s.
#[inline]
pub(crate) fn admittance(z: f32) -> f64 {
    0.5 / f64::from(z.max(1e-6))
}

/// Dispatch of the velocity `0..=1` to a physical range with a curve exponent.
#[inline]
pub(crate) fn lerp_curve(v: f32, lo: f32, hi: f32, gamma: f32) -> f32 {
    let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    lo + (hi - lo) * libm::powf(v, gamma.max(0.05))
}

/// A raised-cosine pulse of width `w` seconds, unit peak, at time `t` (0 outside).
#[inline]
pub(crate) fn raised_cosine(t: f64, w: f64) -> f64 {
    if t <= 0.0 || t >= w { 0.0 } else { 0.5 * (1.0 - libm::cos(core::f64::consts::TAU * t / w)) }
}

#[cfg(test)]
pub(crate) mod harness {
    //! Exciter against a waveguide string, the way the chain wires them.
    use crate::rate::SampleRate;
    use super::ContactExciter;
    use crate::resonate::{StringParams, Waveguide};
    use crate::stage::{Exciter, Feedback, Resonator, ResonatorOut, Stage};

    pub const FS: f32 = 48_000.0;

    pub fn string(hz: f32, excite_pos: f32) -> Waveguide {
        let p = StringParams { pitch_hz: hz, excite_pos, ..StringParams::default() };
        let mut w = Waveguide::new(&p, SampleRate::new(FS));
        w.set_pitch(hz);
        w
    }

    /// Runs `n` samples with the exact contact state; returns the outputs and the forces the exciter gave.
    pub fn run_contact<E: ContactExciter>(e: &mut E, w: &mut Waveguide, n: usize) -> (Vec<ResonatorOut>, Vec<f32>) {
        let mut outs = Vec::with_capacity(n);
        let mut forces = Vec::with_capacity(n);
        for _ in 0..n {
            let f = e.force_at(w.contact_state());
            let o = w.tick(f);
            forces.push(f);
            outs.push(o);
        }
        (outs, forces)
    }

    /// Runs `n` samples; returns the outputs and the wave-unit forces the exciter gave.
    pub fn run<E: Exciter>(e: &mut E, w: &mut Waveguide, n: usize) -> (Vec<ResonatorOut>, Vec<f32>) {
        let mut outs = Vec::with_capacity(n);
        let mut forces = Vec::with_capacity(n);
        let mut v = 0.0;
        for _ in 0..n {
            let f = e.force(&Feedback { contact_velocity: v, ..Default::default() });
            let o = w.tick(f);
            v = o.contact_velocity;
            forces.push(f);
            outs.push(o);
        }
        (outs, forces)
    }

    /// |DTFT| of `x` at `hz`.
    pub fn dtft(x: &[f32], hz: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        let w = core::f64::consts::TAU * hz / f64::from(FS);
        for (i, &v) in x.iter().enumerate() {
            re += f64::from(v) * libm::cos(w * i as f64);
            im -= f64::from(v) * libm::sin(w * i as f64);
        }
        libm::sqrt(re * re + im * im)
    }

    /// Spectral centroid of `x` over 0..`max_hz` on a 50 Hz grid.
    pub fn centroid(x: &[f32], max_hz: f64) -> f64 {
        let (mut num, mut den) = (0.0, 0.0);
        let mut f = 50.0;
        while f < max_hz {
            let m = dtft(x, f);
            num += f * m;
            den += m;
            f += 50.0;
        }
        num / den.max(1e-30)
    }

}
