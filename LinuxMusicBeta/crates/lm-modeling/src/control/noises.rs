//! The playing-noise controller (study 4.6): one "playing noise" amount that turns the events of the fretting hand
//! and the router (a note starts, a slide moves, a finger leaves, a palm touches) into [`NoiseEvent`]s of the
//! [`NoiseExciter`], which gives them to the string as forces.
//!
//! `amount` 0 is clean: no event reaches the exciter and its force is exactly 0 (bit-identical to a chain without
//! it); 1 is a pronounced noise; the default is subtle. MIDI-mappable later through [`NoiseController::set_amount`].
//! A *ghost note* is a played note, not a noise: it is never silenced by the amount.
//!
//! The base amplitudes are `[guess]` values relative to a normal fingerstyle pluck, calibrated so that at the
//! default amount and full pressure a slide's squeak peaks about 30 dB under a fingerstyle note at the pickup
//! (`tests/noises.rs` states and checks the numbers; the practitioner descriptions the study cites give no level).

use crate::components::Winding;
use crate::excite::noise::{MIN_SLIDE_MPS, NoiseEvent, NoiseExciter};
use crate::stage::Exciter;

/// Base amplitude of the squeak pulses at amount 1 and full pressure, relative to a fingerstyle pluck's force.
pub const BASE_SQUEAK: f32 = 0.10;
/// Fret click.
pub const BASE_CLICK: f32 = 0.10;
/// Finger landing.
pub const BASE_LANDING: f32 = 0.07;
/// Finger lift (pull-off).
pub const BASE_LIFT: f32 = 0.13;
/// Palm / hand clatter.
pub const BASE_CLATTER: f32 = 0.25;
/// Ghost strike at velocity 1.
pub const BASE_GHOST: f32 = 0.55;

/// The winding pitch in metres of a string of this winding and gauge: `None` for a plain string (no squeak).
/// `[guess]`: the wrap wire of a roundwound bass string is about a fifth of the string's gauge (0.25 mm on a
/// 1.14 mm E string, the study's figure); a flat-wound string is ground smooth and rubs less (same pitch, a lower
/// level: `NoiseConfig::squeak_gain`); tape-wound and plain strings do not squeak.
pub fn winding_pitch_m(winding: Winding, gauge_mm: f32) -> Option<f32> {
    match winding {
        Winding::Round | Winding::Flat => Some((0.22 * gauge_mm * 1e-3).clamp(0.15e-3, 0.45e-3)),
        _ => None,
    }
}

/// Settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoiseConfig {
    /// The one amount, `0 ..= 1`.
    pub amount: f32,
    /// Winding pitch of the string, metres; 0 = no squeak (plain or tape-wound string).
    pub winding_m: f32,
    /// Level of the squeak on this winding, `0..=1` (1 round, flat-wound lower).
    pub squeak_gain: f32,
    /// Scale length, metres (the slide speed comes from the finger's travel along it).
    pub scale_length_m: f32,
}

impl Default for NoiseConfig {
    fn default() -> Self {
        Self { amount: 0.35, winding_m: 0.25e-3, squeak_gain: 1.0, scale_length_m: 0.864 }
    }
}

impl NoiseConfig {
    /// For a string of the set: its winding and gauge.
    pub fn for_string(winding: Winding, gauge_mm: f32, scale_length_m: f32) -> Self {
        let gain = if winding == Winding::Flat { 0.4 } else { 1.0 };
        Self { winding_m: winding_pitch_m(winding, gauge_mm).unwrap_or(0.0), squeak_gain: gain, scale_length_m, ..Self::default() }
    }
}

/// Turns hand events into noise events.
#[derive(Clone, Copy, Debug)]
pub struct NoiseController {
    cfg: NoiseConfig,
    fret_pos: f32,
    sliding: bool,
}

impl NoiseController {
    pub fn new(cfg: NoiseConfig) -> Self {
        Self { cfg, fret_pos: 0.0, sliding: false }
    }

    pub fn config(&self) -> &NoiseConfig {
        &self.cfg
    }

    pub fn set_config(&mut self, cfg: NoiseConfig) {
        self.cfg = cfg;
    }

    /// The playing-noise amount (a MIDI-mapped control), `0 ..= 1`.
    pub fn set_amount(&mut self, a: f32) {
        self.cfg.amount = if a.is_finite() { a.clamp(0.0, 1.0) } else { 0.0 };
    }

    pub fn amount(&self) -> f32 {
        self.cfg.amount
    }

    /// Distance of fret position `f` (fractional fret) from the nut along the scale, metres.
    fn dist(&self, f: f32) -> f32 {
        self.cfg.scale_length_m * (1.0 - libm::exp2f(-f / 12.0))
    }

    /// A note starts with the finger on `fret` (0 = open): a fretted note lands a finger.
    pub fn note_on(&mut self, ex: &mut NoiseExciter, velocity: f32, pressure: f32, fret: u8) {
        self.fret_pos = f32::from(fret);
        self.sliding = false;
        if self.cfg.amount > 0.0 && fret > 0 {
            let a = self.cfg.amount * BASE_LANDING * pressure.clamp(0.0, 1.0) * (0.4 + 0.6 * velocity.clamp(0.0, 1.0));
            ex.trigger(&NoiseEvent::Landing { amp: a });
        }
    }

    /// The finger leaves the string (a pull-off, or the note ends): the lift. `pressure` is the finger's pressure
    /// just before it goes.
    pub fn note_off(&mut self, ex: &mut NoiseExciter, pressure: f32) {
        self.stop_squeak(ex);
        if self.cfg.amount > 0.0 && self.fret_pos >= 1.0 {
            ex.trigger(&NoiseEvent::Lift { amp: self.cfg.amount * BASE_LIFT * pressure.clamp(0.0, 1.0) });
        }
    }

    /// The finger is at fractional fret `fret_pos` after `dt_s` seconds of moving from where it was, with
    /// `pressure`: the squeak at `v / p` while it slides on a wound string, and a click per fret crossed.
    pub fn slide(&mut self, ex: &mut NoiseExciter, fret_pos: f32, dt_s: f32, pressure: f32) {
        let prev = self.fret_pos;
        self.fret_pos = fret_pos;
        if self.cfg.amount <= 0.0 || dt_s <= 0.0 || !fret_pos.is_finite() {
            self.stop_squeak(ex);
            return;
        }
        let speed = (self.dist(fret_pos) - self.dist(prev)).abs() / dt_s;
        let p = pressure.clamp(0.0, 1.0);
        if speed >= MIN_SLIDE_MPS && self.cfg.winding_m > 0.0 && p > 0.0 {
            let amp = self.cfg.amount * BASE_SQUEAK * self.cfg.squeak_gain * p * (speed / 0.1).min(1.0);
            ex.trigger(&NoiseEvent::Squeak { speed_mps: speed, winding_m: self.cfg.winding_m, amp });
            self.sliding = true;
        } else {
            self.stop_squeak(ex);
        }
        // one click per fret boundary between prev and now
        let (lo, hi) = if prev <= fret_pos { (prev, fret_pos) } else { (fret_pos, prev) };
        let mut n = libm::ceilf(lo);
        let mut guard = 0;
        while n <= hi && guard < 8 {
            let inside = if prev <= fret_pos { n > lo } else { n < hi };
            if inside {
                ex.trigger(&NoiseEvent::FretClick { speed_mps: speed, amp: self.cfg.amount * BASE_CLICK * p.max(0.3) });
            }
            n += 1.0;
            guard += 1;
        }
    }

    fn stop_squeak(&mut self, ex: &mut NoiseExciter) {
        if self.sliding {
            ex.trigger(&NoiseEvent::Squeak { speed_mps: 0.0, winding_m: self.cfg.winding_m, amp: 0.0 });
            self.sliding = false;
        }
    }

    /// A hand or palm touch of `level` `0..=1` (a muting touch, a hand on the neighbour string).
    pub fn palm(&mut self, ex: &mut NoiseExciter, level: f32) {
        if self.cfg.amount > 0.0 {
            ex.trigger(&NoiseEvent::Clatter { amp: self.cfg.amount * BASE_CLATTER * level.clamp(0.0, 1.0) });
        }
    }

    /// A ghost note: the right-hand strike at `velocity` into a string the caller has muted (the fretting hand's
    /// dead note). Played on purpose, so independent of the amount.
    pub fn ghost(&mut self, ex: &mut NoiseExciter, velocity: f32) {
        ex.trigger(&NoiseEvent::Ghost { amp: BASE_GHOST * velocity.clamp(0.0, 1.0) });
    }
}
