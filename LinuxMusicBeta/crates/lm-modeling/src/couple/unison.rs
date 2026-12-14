//! Piano unisons: 1 to 3 strings per note, tuned within a few cents, all ending on one shared bridge (docs 2.4).
//!
//! The strings are [`SympatheticBank`] elements with the bridge coupling of [`super::bridge`], so the two-stage decay
//! (Weinreich 1977: the in-phase motion loads the bridge and dies quickly, the out-of-phase motion leaves it at rest
//! and rings on as the aftersound) and the beating of detuned strings come out of the physics, not out of a table.
//!
//! * Mistuning: string `k` sounds `key_hz * 2^(mistune_cents[k] / 1200)`. Piano unisons are mistuned by a fraction
//!   of a cent to a few cents; the beat is the difference of the two frequencies.
//! * Una corda: the keyboard shifts so the hammers strike fewer strings. [`una_weights`] gives the share of the
//!   hammer's force that reaches each string: at 0 all strings are struck alike, at 1 the hammer strikes two of
//!   three strings (or one of two) at full force and the shifted string gets a light strike. Between, the contact
//!   slides across the strings with a linear ramp.
//!   A single string is not shifted (weight 1).
//!
//! The coupling is passive: the bridge only absorbs (see [`BridgeCoupling`]), and the strings are passive
//! waveguides, so the unison's energy never rises without input.

use super::bridge::BridgeParams;
use super::sympathetic::{SleepParams, SympatheticBank};
use crate::rate::SampleRate;
use crate::resonate::{StringParams, Waveguide};
use crate::stage::Resonator;

/// Most strings a piano note has.
pub const MAX_UNISON: usize = 3;

/// Parameters of one note's unison.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnisonParams {
    /// Strings per note, 1 to 3.
    pub strings: u8,
    /// The waveguide template of every string (its `pitch_hz` is the note's nominal pitch).
    pub string: StringParams,
    /// The shared bridge. Its `group` is set to `strings` by [`Unison::new`].
    pub bridge: BridgeParams,
    /// Mistuning of each string against the nominal pitch, cents (entries past `strings` are ignored).
    pub mistune_cents: [f32; MAX_UNISON],
}

impl Default for UnisonParams {
    fn default() -> Self {
        Self {
            strings: 2,
            string: StringParams { glide_s: 0.0, ..StringParams::default() },
            bridge: BridgeParams { conductance: 0.004, ..BridgeParams::default() },
            mistune_cents: [0.0; MAX_UNISON],
        }
    }
}

/// The share of the hammer's force each of `n` strings gets at una corda position `u` (`0..=1`).
///
/// Strings sit at lateral positions `x_k = k - (n-1)/2` (in string spacings). The hammer's felt is a box of half
/// width `h = n/2 - u/2` centred at `c = u/2`, with a linear edge one spacing wide; the geometric share of a string
/// is the felt's overlap with it, clamped to `0..=1`. At `u = 0` the weights are all 1 (a 3-string note: 1, 1, 1).
/// At `u = 1` the overlap is `0, 1, 1` for a 3-string note and `0, 1` for a 2-string note: the hammer hits the
/// strings that stay in the action.
///
/// The string the action shifts away from the hammer is not left silent. On a grand the felt still brushes it with
/// the softer, less-used groove of the felt, so it gets a light strike: the share not overlapped is filled to
/// `LIGHT_STRIKE * u` (half the force at full una corda). Hence `u = 1` gives `0.5, 1` for a 2-string note and
/// `0.5, 1, 1` for a 3-string note; `u = 0` is untouched. One string: always 1.
pub fn una_weights(n: usize, u: f32) -> [f32; MAX_UNISON] {
    let mut w = [0.0f32; MAX_UNISON];
    let n = n.clamp(1, MAX_UNISON);
    if n == 1 {
        w[0] = 1.0;
        return w;
    }
    let u = if u.is_finite() { u.clamp(0.0, 1.0) } else { 0.0 };
    let h = n as f32 * 0.5 - 0.5 * u;
    let c = 0.5 * u;
    let light = LIGHT_STRIKE * u;
    for (k, wk) in w.iter_mut().enumerate().take(n) {
        let x = k as f32 - 0.5 * (n as f32 - 1.0);
        let overlap = (h + 0.5 - (x - c).abs()).clamp(0.0, 1.0);
        *wk = overlap + (1.0 - overlap) * light;
    }
    w
}

/// Force share a string the una corda shifts away still gets at full una corda (the softer felt groove's light
/// strike), `0..=1`.
pub const LIGHT_STRIKE: f32 = 0.5;

/// One piano note's strings on a shared bridge.
#[derive(Debug)]
pub struct Unison {
    bank: SympatheticBank<Waveguide>,
    n: usize,
    nominal_hz: f32,
    mistune: [f32; MAX_UNISON],
    una: f32,
    weights: [f32; MAX_UNISON],
    scratch: [f32; MAX_UNISON],
}

impl Unison {
    /// Build the strings (allocates). The sleeping rule is off: a unison's strings always tick, since they are
    /// the note itself. The bridge's `elements` and `group` follow `strings`.
    pub fn new(p: &UnisonParams, rate: SampleRate) -> Self {
        let n = usize::from(p.strings).clamp(1, MAX_UNISON);
        let bridge = BridgeParams { group: n as u8, ..p.bridge };
        let mut bank = SympatheticBank::<Waveguide>::new(n, &p.string, &bridge, &SleepParams::default(), rate);
        bank.set_gating(false);
        let mut u = Self {
            bank,
            n,
            nominal_hz: p.string.pitch_hz,
            mistune: p.mistune_cents,
            una: 0.0,
            weights: una_weights(n, 0.0),
            scratch: [0.0; MAX_UNISON],
        };
        u.set_pitch(p.string.pitch_hz);
        u
    }

    /// Number of strings.
    pub fn len(&self) -> usize {
        self.n
    }

    /// Always false: a note has at least one string.
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// The note's nominal pitch, Hz (the strings sit at this times their mistuning).
    pub fn nominal_hz(&self) -> f32 {
        self.nominal_hz
    }

    /// Set the note's nominal pitch; each string goes to its own mistuned pitch (control rate).
    pub fn set_pitch(&mut self, hz: f32) {
        self.nominal_hz = hz;
        for k in 0..self.n {
            let f = hz * libm::exp2(f64::from(self.mistune[k]) / 1200.0) as f32;
            if let Some(s) = self.bank.element_mut(k) {
                s.set_pitch(f);
            }
        }
    }

    /// Mistune string `k` by `cents` (against the nominal pitch) and re-tune the strings. Out of range: ignored.
    pub fn set_mistune(&mut self, k: usize, cents: f32) {
        if k < self.n && cents.is_finite() {
            self.mistune[k] = cents;
            self.set_pitch(self.nominal_hz);
        }
    }

    /// Mistuning of string `k`, cents.
    pub fn mistune(&self, k: usize) -> f32 {
        self.mistune.get(k).copied().unwrap_or(0.0)
    }

    /// Set the una corda position, `0..=1` (control rate, allocation-free).
    pub fn set_una_corda(&mut self, u: f32) {
        self.una = if u.is_finite() { u.clamp(0.0, 1.0) } else { 0.0 };
        self.weights = una_weights(self.n, self.una);
    }

    /// The una corda position.
    pub fn una_corda(&self) -> f32 {
        self.una
    }

    /// The share of the hammer force each string gets now.
    pub fn excitation_weights(&self) -> &[f32] {
        &self.weights[..self.n]
    }

    /// One sample with the hammer's force split over the strings by the una corda weights. Returns the force on
    /// the body.
    pub fn tick(&mut self, force: f32) -> f32 {
        for k in 0..self.n {
            self.scratch[k] = force * self.weights[k];
        }
        let x = self.scratch;
        self.bank.tick(&x[..self.n])
    }

    /// One sample with an explicit force per string (a damper's thump, a sympathetic test). Returns the force on
    /// the body.
    pub fn tick_strings(&mut self, forces: &[f32]) -> f32 {
        self.bank.tick(&forces[..forces.len().min(self.n)])
    }

    /// Damp every string (broadband, through the waveguide's own damping). Pianos use the damper rack instead.
    pub fn damp_all(&mut self, amount: f32) {
        for k in 0..self.n {
            self.bank.damp(k, amount);
        }
    }

    /// String `k`, for inspection and for a damper's contact.
    pub fn string(&self, k: usize) -> Option<&Waveguide> {
        self.bank.element(k)
    }

    /// String `k` mutably (wakes it).
    pub fn string_mut(&mut self, k: usize) -> Option<&mut Waveguide> {
        self.bank.element_mut(k)
    }

    /// The bank the strings live in.
    pub fn bank(&self) -> &SympatheticBank<Waveguide> {
        &self.bank
    }

    /// The bank the strings live in, mutably.
    pub fn bank_mut(&mut self) -> &mut SympatheticBank<Waveguide> {
        &mut self.bank
    }

    /// Silence everything.
    pub fn reset(&mut self) {
        self.bank.reset();
    }
}
