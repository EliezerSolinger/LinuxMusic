//! The fretting hand (docs/lm-modeling-architecture.md 4.17): the finger on the pressed string is the string's
//! end condition at the fret, and its pressure is a continuous control.
//!
//! * Pressed firmly the string ends on the fret; the finger right behind it makes the end a little lossy and
//!   darker than the nut (a low-pass and a small loss per round trip).
//! * Between firm and light the string rattles on the fret (a one-sided limiter at the end, `buzz`).
//! * Light contact is the finger's flesh: a strong, frequency-dependent loss (highs first). At note-off the pressure
//!   falls over `release_s` to `rest_pressure` (a player keeps a light touch), so the note damps in 50-200 ms. An
//!   open string is muted the same way by a touching finger or the plucking hand. With `rest_pressure == 0` and an
//!   open pitch the finger lifts fully: the string rings on as the open string (pitch glides to it).
//! * A dead note is a touch without pressing: the loss is so strong that the pluck is one pass and a thud.
//! * Pressing stretches the string: a pitch rise of a few cents that grows with pressure and falls with the fret
//!   number, and with the action height.
//! * Vibrato is physical: lateral (push across the fret: tension, pitch only goes up), axial (rocking along the
//!   string: a little both ways), pressure (fretless-like contact: the pressure itself moves). Rate and depth
//!   jitter, an onset delay and a ramp.
//!
//! The hand outputs plain numbers ([`FretState`]): the [`FretContact`] for the string's end and the pitch to set
//! (a glide: the waveguide's own energy-correct one). [`FrettingHand::drive`] applies them to a resonator.

use crate::resonate::loss::LN_1000;
use crate::stage::{FretContact, Resonator};

/// Pressure at and above which the string is firmly on the fret.
pub const FIRM: f32 = 0.6;
/// Pressure at and below which the finger is only flesh against the string.
pub const SOFT: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VibratoKind {
    None,
    /// Pushing across the fret: tension rises, pitch only goes up and back.
    Lateral,
    /// Rocking along the string: pitch both ways, small.
    Axial,
    /// The contact pressure itself moves (fretless-like contact); `depth` is percent of the pressure.
    Pressure,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vibrato {
    pub kind: VibratoKind,
    /// Cents (percent of pressure for [`VibratoKind::Pressure`]).
    pub depth: f32,
    pub rate_hz: f32,
    /// Seconds after the note-on before it starts.
    pub onset_s: f32,
    /// Seconds it takes to grow to full depth.
    pub ramp_s: f32,
    /// Irregularity of rate and depth, `0 ..= 1`.
    pub jitter: f32,
}

impl Vibrato {
    pub const NONE: Vibrato =
        Vibrato { kind: VibratoKind::None, depth: 0.0, rate_hz: 5.5, onset_s: 0.3, ramp_s: 0.4, jitter: 0.0 };
    /// A bass player's usual lateral vibrato.
    pub fn lateral() -> Self {
        Vibrato { kind: VibratoKind::Lateral, depth: 30.0, rate_hz: 5.5, onset_s: 0.25, ramp_s: 0.5, jitter: 0.25 }
    }
    pub fn axial() -> Self {
        Vibrato { kind: VibratoKind::Axial, depth: 10.0, rate_hz: 5.5, onset_s: 0.25, ramp_s: 0.5, jitter: 0.25 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrettingConfig {
    /// Pressure at a note-on, `0 ..= 1`.
    pub firmness: f32,
    /// Seconds (time constant) to press.
    pub press_s: f32,
    /// Seconds (time constant) of the release at note-off.
    pub release_s: f32,
    /// Pressure the finger settles to after note-off (a light touch); 0 lifts fully.
    pub rest_pressure: f32,
    /// How close the finger sits behind the fret, `0 ..= 1` (1 = right behind it).
    pub finger_offset: f32,
    /// Fret number (0 = open string: no fret, no tension rise).
    pub fret: u8,
    /// Action height, 1 = normal.
    pub action: f32,
    /// Pitch rise at full pressure at fret 1, cents, at normal action.
    pub tension_cents: f32,
    /// T60 of a fully soft (flesh) contact at the fundamental, seconds.
    pub flesh_t60_s: f32,
    /// T60 of the dead-note touch, seconds.
    pub dead_t60_s: f32,
    /// Dead-note mode: the finger touches without pressing.
    pub dead: bool,
    pub vibrato: Vibrato,
    /// Clearance over the next frets in the string's displacement-tap units (neck setup: action and relief; it
    /// scales with `action`). [guess] default; calibrate against the exciter's scale.
    pub clearance: f32,
    /// Pitch of the open string, Hz (needed only for a full lift).
    pub open_hz: f32,
}

impl Default for FrettingConfig {
    fn default() -> Self {
        Self {
            firmness: 1.0,
            press_s: 0.008,
            release_s: 0.015,
            rest_pressure: 0.15,
            finger_offset: 0.8,
            fret: 5,
            action: 1.0,
            tension_cents: 6.0,
            flesh_t60_s: 0.06,
            dead_t60_s: 0.012,
            dead: false,
            vibrato: Vibrato::NONE,
            clearance: 5.0e-4,
            open_hz: 0.0,
        }
    }
}

/// What the hand asks of the string right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FretState {
    pub pressure: f32,
    pub contact: FretContact,
    /// Pitch to set, Hz (base pitch plus the tension rise and the vibrato).
    pub pitch_hz: f32,
    /// Pitch offset in cents against the base pitch.
    pub cents: f32,
}

#[derive(Clone, Debug)]
pub struct FrettingHand {
    cfg: FrettingConfig,
    fs: f32,
    base_hz: f32,
    p: f32,
    target: f32,
    held: bool,
    age: f32,
    phase: f32,
    amount: f32,
    jit_rate: f32,
    jit_depth: f32,
    rng: u32,
    last_hz: f32,
    last_contact: Option<FretContact>,
}

#[inline]
fn smooth01(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl FrettingHand {
    pub fn new(cfg: FrettingConfig, sample_rate: f32) -> Self {
        Self {
            cfg,
            fs: sample_rate.max(1.0),
            base_hz: 0.0,
            p: 0.0,
            target: 0.0,
            held: false,
            age: 0.0,
            phase: 0.0,
            amount: 1.0,
            jit_rate: 0.0,
            jit_depth: 0.0,
            rng: 0x1234_5678,
            last_hz: 0.0,
            last_contact: None,
        }
    }

    pub fn config(&self) -> &FrettingConfig {
        &self.cfg
    }

    pub fn set_config(&mut self, cfg: FrettingConfig) {
        self.cfg = cfg;
        if self.held {
            self.target = self.press_target();
        }
    }

    fn press_target(&self) -> f32 {
        if self.cfg.dead {
            0.04
        } else {
            self.cfg.firmness.clamp(0.0, 1.0)
        }
    }

    /// A note starts at `hz` (the fretted pitch). The finger presses over `press_s`.
    pub fn note_on(&mut self, hz: f32) {
        self.base_hz = hz;
        self.held = true;
        self.age = 0.0;
        self.phase = 0.0;
        self.target = self.press_target();
        // the finger is already down (or the string is open): it starts at its pressed state, the press time is
        // the settling of a legato change, not a start from air
        self.p = if self.cfg.fret == 0 && !self.cfg.dead { 1.0 } else { self.target };
        self.last_contact = None;
    }

    /// Slide / hammer-on / pull-off: a new fretted pitch; the glide is the string's own.
    pub fn set_pitch(&mut self, hz: f32, fret: u8) {
        self.base_hz = hz;
        self.cfg.fret = fret;
    }

    /// The note ends: the pressure falls to the resting touch over `release_s`.
    pub fn note_off(&mut self) {
        self.held = false;
        self.target = self.cfg.rest_pressure.clamp(0.0, 1.0);
    }

    /// Continuous pressure (MPE pressure): replaces the note-on firmness while held.
    pub fn set_pressure(&mut self, p: f32) {
        self.cfg.firmness = p.clamp(0.0, 1.0);
        if self.held && !self.cfg.dead {
            self.target = self.cfg.firmness;
        }
    }

    /// A vibrato that begins now: `v`'s onset counts from this moment, not from the note's start (the performer starts
    /// the vibrato of a long note a while after its pluck).
    pub fn start_vibrato(&mut self, v: Vibrato) {
        self.cfg.vibrato = Vibrato { onset_s: v.onset_s + self.age, ..v };
        self.phase = 0.0;
    }

    /// The seconds since the note began (the press).
    pub fn age_s(&self) -> f32 {
        self.age
    }

    /// Vibrato amount (mod wheel, MPE timbre), `0 ..= 1`, scales the depth.
    pub fn set_vibrato_amount(&mut self, a: f32) {
        self.amount = a.clamp(0.0, 1.0);
    }

    pub fn pressure(&self) -> f32 {
        self.p
    }

    fn noise(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// The contact for pressure `p` at a fundamental of `hz` (a pure function of both and the config).
    pub fn contact_for(&self, p: f32, hz: f32) -> FretContact {
        let c = &self.cfg;
        let hz = hz.max(10.0);
        let open = c.fret == 0 && !c.dead;
        if open && p >= FIRM {
            return FretContact::OFF;
        }
        if c.rest_pressure <= 0.0 && c.open_hz > 0.0 && !c.dead && p < 0.05 {
            // fully lifted: the open string's rigid nut
            return FretContact::OFF;
        }
        let off = c.finger_offset.clamp(0.0, 1.0);
        let s = (1.0 - p / SOFT).clamp(0.0, 1.0);
        // fret and finger behind it: a mild loss per second, more when the pressure is lighter
        let t60_fret = if open { f32::INFINITY } else { 8.0 + 16.0 * off };
        let light = 1.0 - p.clamp(0.0, 1.0);
        let mut alpha = if open { 0.0 } else { LN_1000 as f32 / t60_fret * (1.0 + 6.0 * light * light) };
        let flesh_t60 = if c.dead { c.dead_t60_s } else { c.flesh_t60_s }.max(0.002);
        alpha += LN_1000 as f32 / flesh_t60 * s * s;
        let gain = libm::expf(-alpha / hz).clamp(0.0, 1.0);
        // corner: from the firm fret's (high, nearer when the finger is) down to the flesh's low one
        let fc_firm = 5000.0 * (0.4 + 0.6 * off);
        let fc_flesh = if c.dead { 120.0 } else { 150.0 };
        let fc = if open && s == 0.0 {
            f32::INFINITY
        } else {
            fc_firm * libm::powf(fc_flesh / fc_firm, libm::sqrtf(s))
        };
        // rattle: a bell between the firm and the soft ranges
        let up = smooth01((FIRM - p) / (FIRM - SOFT) * 1.0);
        let down = 1.0 - smooth01((SOFT - p) / (SOFT - 0.1));
        let buzz = if open || c.dead { 0.0 } else { up * down };
        FretContact { gain, cutoff_hz: fc, buzz, clearance: c.clearance * c.action.max(0.1) }
    }

    /// Advance `frames` samples and return what the string should be doing.
    pub fn advance(&mut self, frames: usize) -> FretState {
        let dt = frames as f32 / self.fs;
        let tau = if self.target >= self.p { self.cfg.press_s } else { self.cfg.release_s }.max(1e-4);
        self.p += (self.target - self.p) * (1.0 - libm::expf(-dt / tau));
        self.age += dt;
        // vibrato
        let v = self.cfg.vibrato;
        let mut cents = 0.0f32;
        let mut p_eff = self.p;
        if v.kind != VibratoKind::None && self.held {
            // slow irregularity: filtered noise at about 2 Hz
            let k = (dt * 2.0).min(1.0);
            let (n1, n2) = (self.noise(), self.noise());
            self.jit_rate += (n1 - self.jit_rate) * k;
            self.jit_depth += (n2 - self.jit_depth) * k;
            let j = v.jitter.clamp(0.0, 1.0);
            let rate = v.rate_hz * (1.0 + 0.3 * j * self.jit_rate * 2.0).max(0.2);
            self.phase += rate * dt;
            if self.phase > 1.0e4 {
                self.phase -= 1.0e4;
            }
            let env = smooth01((self.age - v.onset_s) / v.ramp_s.max(1e-3));
            let depth = v.depth * self.amount * env * (1.0 + 0.4 * j * self.jit_depth * 2.0).max(0.0);
            let ph = core::f32::consts::TAU * self.phase;
            match v.kind {
                VibratoKind::Lateral => cents = depth * 0.5 * (1.0 - libm::cosf(ph)),
                VibratoKind::Axial => cents = depth * libm::sinf(ph),
                VibratoKind::Pressure => p_eff = (self.p * (1.0 + depth * 0.01 * libm::sinf(ph))).clamp(0.0, 1.0),
                VibratoKind::None => {}
            }
        }
        // tension: pressing stretches the string
        let c = &self.cfg;
        if c.fret != 0 && !c.dead {
            let lifted = c.rest_pressure <= 0.0 && c.open_hz > 0.0 && !self.held && self.p < 0.05;
            if !lifted {
                cents += c.tension_cents * c.action * libm::powf(p_eff.clamp(0.0, 1.0), 1.5)
                    / (1.0 + 0.08 * f32::from(c.fret));
            }
        }
        let mut hz = self.base_hz * libm::exp2f(cents / 1200.0);
        if c.rest_pressure <= 0.0 && c.open_hz > 0.0 && !self.held && self.p < 0.05 && c.fret != 0 {
            hz = c.open_hz;
        }
        let mut contact = self.contact_for(p_eff, hz);
        if !self.held {
            // a lifting finger damps: the rattle belongs to a held, lightly pressed note
            contact.buzz = 0.0;
        }
        FretState { pressure: p_eff, contact, pitch_hz: hz, cents }
    }

    /// Advance and apply to a resonator. Sets the contact and the pitch only when they changed (a pitch set
    /// restarts the string's glide and keeps it awake).
    pub fn drive<R: Resonator>(&mut self, r: &mut R, frames: usize) -> FretState {
        let s = self.advance(frames);
        if self.last_contact != Some(s.contact) {
            r.set_fret_contact(&s.contact);
            self.last_contact = Some(s.contact);
        }
        if self.base_hz > 0.0 && (self.last_hz <= 0.0 || (s.pitch_hz / self.last_hz - 1.0).abs() > 1.0e-5) {
            r.set_pitch(s.pitch_hz);
            self.last_hz = s.pitch_hz;
        }
        s
    }
}
