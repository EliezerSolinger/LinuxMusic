//! Commuted synthesis (docs 4.11): the body folded into the excitation.
//!
//! After the bridge the chain is linear, so for a single string that is itself linear and time-invariant
//! `body(string(x)) = string(body(x))`: the body's impulse response, convolved with the pluck's force pulse, is
//! baked into one table that the string is excited with, and the body stage disappears (one string tick per
//! sample instead of string plus convolution). References: Smith, "Efficient synthesis of stringed musical
//! instruments", ICMC 1993; Karjalainen and Smith, "Body modeling techniques for string instrument synthesis",
//! ICMC 1996; Smith and Van Duyne, "Commuted piano synthesis", ICMC 1995.
//!
//! It is exact only while the string is time-invariant (also not in the few milliseconds after a `set_pitch` or
//! `damp`, while the loss gain slews to its target): a damp, a glide (legato, bend) or a nonlinear exciter that
//! reads the string's contact velocity breaks the identity, and a body that is outside every loop is required.
//! [`Commutability`] states the conditions; a model uses the commuted exciter for the gestures that allow it (a
//! plucked open string) and the explicit body otherwise.

use crate::MAX_ZONES;
use crate::numeric::flush;
use crate::rate::SampleRate;
use crate::stage::{Body, ContinuousControl, Exciter, Feedback, Stage};

/// What a chain must satisfy for the body to be commuted with the string.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Commutability {
    /// The string and everything between the exciter and the body is linear (no hammer-string contact feedback, no
    /// nonlinear bridge).
    pub linear: bool,
    /// Nothing changes while the note rings: no damper, no pitch glide, no retermination.
    pub time_invariant: bool,
    /// The body's output feeds nothing back (it is outside every loop).
    pub body_outside_loops: bool,
}

impl Commutability {
    /// True when the commuted form equals the explicit one.
    pub fn allowed(&self) -> bool {
        self.linear && self.time_invariant && self.body_outside_loops
    }
}

/// The impulse response of a body for one zone: feed `1, 0, 0, ...` and collect `len` samples. Allocates; the
/// body is reset before and after.
pub fn bake_ir<B: Body>(body: &mut B, zone: usize, len: usize) -> Vec<f32> {
    body.reset();
    let mut ir = Vec::with_capacity(len);
    let mut out = [0.0f32; MAX_ZONES];
    for n in 0..len {
        body.tick(if n == 0 { 1.0 } else { 0.0 }, &mut out);
        ir.push(out[zone.min(MAX_ZONES - 1)]);
    }
    body.reset();
    ir
}

/// The excitation table of a commuted synthesis: the body's impulse response convolved with the exciter's force
/// pulse (a unit impulse for an ideal pluck). Length `ir.len() + pulse.len() - 1`. Allocates.
pub fn bake_commuted(ir: &[f32], pulse: &[f32]) -> Vec<f32> {
    if ir.is_empty() || pulse.is_empty() {
        return Vec::new();
    }
    let mut t = vec![0.0f32; ir.len() + pulse.len() - 1];
    for (i, &p) in pulse.iter().enumerate() {
        if p != 0.0 {
            for (k, &h) in ir.iter().enumerate() {
                t[i + k] += p * h;
            }
        }
    }
    t
}

/// Parameters of the commuted exciter.
#[derive(Clone, Copy, Debug)]
pub struct CommutedParams {
    /// The baked table: body impulse response (convolved with the pluck pulse).
    pub table: &'static [f32],
    /// Gain.
    pub gain: f32,
}

/// Gesture of the commuted exciter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CommutedGesture {
    /// Velocity (scales the table), `0..=1`.
    pub velocity: f32,
}

/// An exciter that plays a baked table as the force into the string: the body is inside it. The table can be
/// replaced at run time by a baked `Vec` ([`CommutedExciter::from_table`]); the stage form uses a static table.
#[derive(Debug)]
pub struct CommutedExciter {
    table: Vec<f32>,
    pos: usize,
    amp: f32,
    gain: f32,
}

impl CommutedExciter {
    /// An exciter owning a table baked by [`bake_commuted`] (allocates).
    pub fn from_table(table: Vec<f32>, gain: f32) -> Self {
        Self { table, pos: usize::MAX, amp: 0.0, gain }
    }

    /// Samples of the table.
    pub fn len(&self) -> usize {
        self.table.len()
    }

    /// True with an empty table.
    pub fn is_empty(&self) -> bool {
        self.table.is_empty()
    }
}

impl Stage for CommutedExciter {
    type Params = CommutedParams;

    fn new(p: &CommutedParams, _rate: SampleRate) -> Self {
        Self::from_table(p.table.to_vec(), p.gain)
    }

    fn retune(&mut self, p: &CommutedParams, _rate: SampleRate) {
        self.gain = p.gain;
    }

    fn reset(&mut self) {
        self.pos = usize::MAX;
        self.amp = 0.0;
    }
}

impl Exciter for CommutedExciter {
    type Gesture = CommutedGesture;

    fn trigger(&mut self, g: &CommutedGesture) {
        self.pos = 0;
        self.amp = g.velocity;
    }

    fn release(&mut self, _velocity: f32) {}

    fn control(&mut self, _c: &ContinuousControl) {}

    fn force(&mut self, _feedback: &Feedback) -> f32 {
        match self.table.get(self.pos) {
            Some(&t) => {
                self.pos += 1;
                flush(t * self.amp * self.gain)
            }
            None => 0.0,
        }
    }
}
