//! Sympathetic resonance and the sleeping-element rule (docs 2.4).
//!
//! Every element can be driven by the bridge, so a string whose damper is up rings when a harmonic is played on
//! another. Ticking all of a piano's 230 strings all the time is waste: an element sleeps when its own output
//! (a leaky peak follower of its bridge force) is below the sleep floor and nothing drives it, and wakes when
//! the drive reaching it from the bridge exceeds the wake threshold (-90 dBFS) or an exciter fires.
//!
//! [`SleepGate`] is the bookkeeping, usable inside any chain; [`SympatheticBank`] is the whole loop for a set of
//! resonators with their coupling: the building block a piano model uses and the test bench of this rule.

use super::bridge::{BridgeCoupling, BridgeParams};
use crate::numeric::{flush, is_finite_or_zero};
use crate::rate::SampleRate;
use crate::stage::{Coupling, Resonator, Stage};
use libm::{exp, pow};

/// Thresholds of the sleeping rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SleepParams {
    /// A drive above this wakes a sleeping element, dBFS.
    pub wake_db: f32,
    /// An element whose own output follower is below this (and is not driven) may sleep, dBFS.
    pub sleep_db: f32,
    /// Decay time of the follower (a few periods of the lowest string), seconds.
    pub follower_s: f32,
    /// An element stays awake at least this long after waking, seconds.
    pub hold_s: f32,
}

impl Default for SleepParams {
    fn default() -> Self {
        Self { wake_db: -90.0, sleep_db: -110.0, follower_s: 0.05, hold_s: 0.1 }
    }
}

fn db_to_lin(db: f32) -> f32 {
    pow(10.0, f64::from(db) / 20.0) as f32
}

/// Which elements are awake: per-element leaky peak follower, hold counter, wake and sleep thresholds.
#[derive(Debug)]
pub struct SleepGate {
    env: Vec<f32>,
    hold: Vec<u32>,
    decay: f32,
    wake: f32,
    sleep: f32,
    hold_len: u32,
}

impl SleepGate {
    /// Build for `n` elements (allocates). All start asleep.
    pub fn new(n: usize, p: &SleepParams, rate: SampleRate) -> Self {
        let mut g = Self { env: vec![0.0; n], hold: vec![0; n], decay: 0.0, wake: 0.0, sleep: 0.0, hold_len: 0 };
        g.retune(p, rate);
        g
    }

    /// New thresholds (allocation-free).
    pub fn retune(&mut self, p: &SleepParams, rate: SampleRate) {
        let fs = rate.hz_f64();
        self.decay = exp(-1.0 / (fs * f64::from(p.follower_s).max(1e-4))) as f32;
        self.wake = db_to_lin(p.wake_db);
        self.sleep = db_to_lin(p.sleep_db);
        self.hold_len = (fs * f64::from(p.hold_s)) as u32;
    }

    /// Everything asleep.
    pub fn reset(&mut self) {
        self.env.fill(0.0);
        self.hold.fill(0);
    }

    /// Wake an element for at least the hold time (a note-on, a drive above the threshold).
    #[inline]
    pub fn wake(&mut self, k: usize) {
        if let Some(h) = self.hold.get_mut(k) {
            *h = (*h).max(self.hold_len.max(1));
        }
    }

    /// Whether the element is awake.
    #[inline]
    pub fn is_awake(&self, k: usize) -> bool {
        self.hold.get(k).is_some_and(|&h| h > 0)
    }

    /// Does this drive wake a sleeper?
    #[inline]
    pub fn exceeds_wake(&self, drive: f32) -> bool {
        drive.abs() > self.wake
    }

    /// Feed an awake element's output and the drive it got: updates its follower and keeps it awake while it
    /// sounds or is driven; counts the hold down otherwise.
    #[inline]
    pub fn update(&mut self, k: usize, out: f32, drive: f32) {
        let e = flush(self.env[k] * self.decay).max(out.abs());
        self.env[k] = e;
        if e > self.sleep || drive.abs() > self.wake {
            self.hold[k] = self.hold[k].max(self.hold_len.max(1));
        } else if self.hold[k] > 0 {
            self.hold[k] -= 1;
        }
    }

    /// How many elements are awake.
    pub fn awake_count(&self) -> usize {
        self.hold.iter().filter(|&&h| h > 0).count()
    }
}

/// A set of resonators coupled through the bridge with the sleeping rule: the sympathetic piano string bed.
#[derive(Debug)]
pub struct SympatheticBank<R: Resonator> {
    elements: Vec<R>,
    coupling: BridgeCoupling,
    gate: SleepGate,
    forces: Vec<f32>,
    feedback: Vec<f32>,
    gating: bool,
}

impl<R: Resonator> SympatheticBank<R> {
    /// Build `n` resonators from one parameter block (allocates). The bridge's `elements` is set to `n`.
    pub fn new(n: usize, pr: &R::Params, bridge: &BridgeParams, sleep: &SleepParams, rate: SampleRate) -> Self {
        let b = BridgeParams { elements: n as u16, ..*bridge };
        Self {
            elements: (0..n).map(|_| R::new(pr, rate)).collect(),
            coupling: BridgeCoupling::new(&b, rate),
            gate: SleepGate::new(n, sleep, rate),
            forces: vec![0.0; n],
            feedback: vec![0.0; n],
            gating: true,
        }
    }

    /// Number of elements.
    pub fn len(&self) -> usize {
        self.elements.len()
    }

    /// True with no elements.
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// An element (pitch, damping, inspection); it is woken so a change is heard.
    pub fn element_mut(&mut self, k: usize) -> Option<&mut R> {
        self.gate.wake(k);
        self.elements.get_mut(k)
    }

    /// Read-only access to an element.
    pub fn element(&self, k: usize) -> Option<&R> {
        self.elements.get(k)
    }

    /// The bridge force an element pushed on the last sample (0 while it sleeps).
    pub fn last_force_of(&self, k: usize) -> f32 {
        self.forces.get(k).copied().unwrap_or(0.0)
    }

    /// The coupling (weights, bridge velocity).
    pub fn coupling_mut(&mut self) -> &mut BridgeCoupling {
        &mut self.coupling
    }

    /// The gate (awake counts).
    pub fn gate(&self) -> &SleepGate {
        &self.gate
    }

    /// Switch the sleeping rule off (every element ticks): the reference for tests and the pedal-down worst case.
    pub fn set_gating(&mut self, on: bool) {
        self.gating = on;
    }

    /// Damp an element (a damper falls or lifts); wakes it so the change takes effect.
    pub fn damp(&mut self, k: usize, amount: f32) {
        self.gate.wake(k);
        if let Some(e) = self.elements.get_mut(k) {
            e.damp(amount);
        }
    }

    /// Silence everything.
    pub fn reset(&mut self) {
        for e in &mut self.elements {
            e.reset();
        }
        self.coupling.reset();
        self.gate.reset();
        self.forces.fill(0.0);
        self.feedback.fill(0.0);
    }

    /// One sample. `excitation[k]` is the force into element `k` (zero for idle ones); returns the force on the body.
    pub fn tick(&mut self, excitation: &[f32]) -> f32 {
        for k in 0..self.elements.len() {
            let x = excitation.get(k).copied().unwrap_or(0.0);
            let fb = self.feedback[k];
            if x != 0.0 || self.gate.exceeds_wake(fb) {
                self.gate.wake(k);
            }
            if self.gating && !self.gate.is_awake(k) {
                self.forces[k] = 0.0;
                continue;
            }
            let el = &mut self.elements[k];
            el.drive(fb);
            let out = el.tick(x);
            let f = is_finite_or_zero(out.bridge_force);
            self.forces[k] = f;
            self.gate.update(k, f, fb);
        }
        self.coupling.tick(&self.forces, &mut self.feedback)
    }
}
