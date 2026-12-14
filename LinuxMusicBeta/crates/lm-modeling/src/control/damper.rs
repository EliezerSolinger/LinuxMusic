//! Piano dampers (docs 2.4, 4.17): a felt pad on the string that stops it when the key is released and the sustain
//! pedal is up, and the top keys that have none.
//!
//! * The felt is a lossy, frequency-dependent termination of the string, the same kind of contact as the fretting
//!   finger ([`crate::control::fretting`]): [`FretContact`] with a gain (the share of the wave that returns) and a
//!   low-pass corner (the felt absorbs the highs first). The gain is set so that, fully damped, the string's T60 is
//!   the key's release time; the corner falls from bypass (lifted) to `3 f0` (fully pressed), so the partials above
//!   the fundamental die before it does.
//! * The pad falls over the release time (bass slower, treble quicker: [`release_s`]) and lifts quickly when the key
//!   is pressed again. The pressure is a first-order approach to the target (`0` lifted, `1` fully on the string).
//!   A half pedal is a target between the two.
//! * The damper's landing makes a soft thump: a short low-passed noise burst as a force into the string
//!   ([`Damper::thump_sample`]).
//! * The top keys ([`has_damper`] false, from key 90 up) have no dampers: they ring on after release.
//!
//! The termination sits at the waveguide's nut/fret end (see [`crate::resonate::Waveguide::set_fret_contact`]);
//! a piano model whose damper touches the string on the hammer side must place the termination there (hook noted in
//! `piano_pedals`). Passive: the gain is at most 1, the low-pass has unity DC gain.

use crate::rate::SampleRate;
use crate::stage::FretContact;

/// Keys from this one up have no damper (the top ~1.5 octaves: keys 90..=108).
pub const UNDAMPED_FROM_KEY: u8 = 90;
/// The lowest key with a damper (A0 is MIDI 21).
pub const LOWEST_KEY: u8 = 21;

/// True when the key has a damper.
pub fn has_damper(key: u8) -> bool {
    key < UNDAMPED_FROM_KEY
}

/// Constants of the damper felt. Times in seconds, forces in the string's force units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamperParams {
    /// Release time at the lowest key: the string's T60 when fully damped (the decay after release).
    pub bass_release_s: f32,
    /// Release time at the top damped key.
    pub treble_release_s: f32,
    /// Peak force of the thump on landing, string force units. [guess] calibrate against the hammer's force.
    pub thump_force: f32,
    /// Decay time of the thump, seconds.
    pub thump_s: f32,
    /// Corner of the thump's noise, Hz.
    pub thump_hz: f32,
}

impl Default for DamperParams {
    fn default() -> Self {
        Self { bass_release_s: 0.30, treble_release_s: 0.05, thump_force: 0.02, thump_s: 0.02, thump_hz: 250.0 }
    }
}

/// The release time of a key: linear in key number between the bass and treble values (keys past the range are
/// clamped, undamped keys return the top value).
pub fn release_s(key: u8, p: &DamperParams) -> f32 {
    let t = (f32::from(key.clamp(LOWEST_KEY, UNDAMPED_FROM_KEY - 1)) - f32::from(LOWEST_KEY))
        / f32::from(UNDAMPED_FROM_KEY - 1 - LOWEST_KEY);
    p.bass_release_s + (p.treble_release_s - p.bass_release_s) * t
}

/// Magnitude of the one-pole low-pass `(1-a)/(1-a z^-1)` at `w` radians per sample.
fn one_pole_mag(a: f64, w: f64) -> f64 {
    (1.0 - a) / (1.0 - 2.0 * a * libm::cos(w) + a * a).sqrt()
}

/// The felt of one key's damper.
#[derive(Clone, Debug)]
pub struct Damper {
    key: u8,
    p: DamperParams,
    fs: f64,
    f0: f32,
    release: f32,
    target: f32,
    pressure: f32,
    contact: FretContact,
    thump_env: f32,
    thump_lp: f32,
    thump_a: f32,
    thump_norm: f32,
    thump_decay: f32,
    rng: u32,
    /// Landings so far: each one reseeds the thump's noise, so successive thumps of the key differ.
    strikes: u32,
}

/// The noise seed of a key's `strikes`-th landing: a hash of the key and its landing count (deterministic, so the
/// same sequence of key releases renders the same thumps, and no two landings of a key share a seed).
fn thump_seed(key: u8, strikes: u32) -> u32 {
    let mut x = 0x9e37_79b9 ^ u32::from(key) ^ strikes.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

impl Damper {
    /// A damper for `key` sounding `f0` Hz, starting on the string (pressure 1: the strings at rest are damped).
    pub fn new(key: u8, p: &DamperParams, rate: SampleRate, f0: f32) -> Self {
        let fs = rate.hz_f64();
        let a = libm::exp(-2.0 * core::f64::consts::PI * f64::from(p.thump_hz.max(20.0)) / fs);
        let mut d = Self {
            key,
            p: *p,
            fs,
            f0: f0.max(20.0),
            release: release_s(key, p),
            target: 1.0,
            pressure: 1.0,
            contact: FretContact::OFF,
            thump_env: 0.0,
            thump_lp: 0.0,
            thump_a: a as f32,
            // one-pole filtered uniform noise has variance (1-a)/(1+a) / 3
            thump_norm: (((1.0 - a) / (1.0 + a)) / 3.0).sqrt() as f32,
            thump_decay: libm::exp(-1.0 / (fs * f64::from(p.thump_s.max(1e-4)))) as f32,
            rng: thump_seed(key, 0),
            strikes: 0,
        };
        d.contact = d.contact_at(1.0);
        d
    }

    /// The key this damper belongs to.
    pub fn key(&self) -> u8 {
        self.key
    }

    /// Re-tune for a new fundamental (control rate).
    pub fn set_pitch(&mut self, f0: f32) {
        self.f0 = f0.max(20.0);
        self.contact = self.contact_at(self.pressure);
    }

    /// The release time of this key, seconds.
    pub fn release_time_s(&self) -> f32 {
        self.release
    }

    /// The pressure now, `0..=1`.
    pub fn pressure(&self) -> f32 {
        self.pressure
    }

    /// The target pressure (0 lifted, 1 on the string). Returns `true` on the moment the felt lands (the target
    /// crosses one half going up): the thump is started then.
    pub fn set_target(&mut self, t: f32) -> bool {
        let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
        let landing = t >= 0.5 && self.target < 0.5;
        self.target = t;
        if landing {
            self.thump_env = 1.0;
            self.strikes = self.strikes.wrapping_add(1);
            self.rng = thump_seed(self.key, self.strikes);
        }
        landing
    }

    /// The target pressure.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// Move the pressure toward its target over `samples` samples and return the contact for it. The fall takes the
    /// release time (to ~95 %, a third of it as the time constant); the lift is quick (5 ms).
    pub fn advance(&mut self, samples: u32) -> FretContact {
        let tau = if self.target > self.pressure { self.release / 3.0 } else { 0.005 };
        let k = libm::exp(-f64::from(samples) / (self.fs * f64::from(tau).max(1e-4))) as f32;
        self.pressure = (self.target + (self.pressure - self.target) * k).clamp(0.0, 1.0);
        self.contact = self.contact_at(self.pressure);
        self.contact
    }

    /// The contact now (after the last [`Damper::advance`]).
    pub fn contact(&self) -> FretContact {
        self.contact
    }

    /// The contact for a pressure: gain and corner interpolate from lifted (bypass) to fully on the string.
    pub fn contact_at(&self, pressure: f32) -> FretContact {
        let p = pressure.clamp(0.0, 1.0);
        if p <= 0.0 {
            return FretContact::OFF;
        }
        let f0 = f64::from(self.f0);
        // loop gain per round trip for a fundamental with T60 = release: -60 dB in release seconds at f0 (one
        // reflection per period), taking out the one-pole's own loss at f0
        let t60 = f64::from(self.release).max(1e-3);
        let g_full = libm::pow(10.0, -3.0 / (f0 * t60));
        let fc_full = (3.0 * f0).max(120.0).min(0.45 * self.fs);
        let a_full = libm::exp(-2.0 * core::f64::consts::PI * fc_full / self.fs);
        let w0 = 2.0 * core::f64::consts::PI * f0 / self.fs;
        let g_eff = (g_full / one_pole_mag(a_full, w0)).min(1.0);
        let gain = 1.0 - f64::from(p) * (1.0 - g_eff);
        let fc = if p < 0.02 {
            f32::INFINITY
        } else {
            let bypass = 0.45 * self.fs;
            (bypass + (fc_full - bypass) * f64::from(p)) as f32
        };
        FretContact { gain: gain as f32, cutoff_hz: fc, buzz: 0.0, clearance: f32::INFINITY }
    }

    /// One sample of the landing thump (a force into the string; zero when idle).
    pub fn thump_sample(&mut self) -> f32 {
        if self.thump_env < 1e-5 {
            self.thump_env = 0.0;
            return 0.0;
        }
        self.rng = self.rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let white = (self.rng >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
        self.thump_lp += (1.0 - self.thump_a) * (white - self.thump_lp);
        let out = self.p.thump_force * self.thump_env * self.thump_lp / self.thump_norm.max(1e-6);
        self.thump_env *= self.thump_decay;
        out
    }

    /// Whether a thump is still sounding.
    pub fn thump_active(&self) -> bool {
        self.thump_env >= 1e-5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_slows_toward_the_bass() {
        let p = DamperParams::default();
        assert!(release_s(21, &p) > release_s(60, &p));
        assert!(release_s(60, &p) > release_s(89, &p));
        assert!(has_damper(89) && !has_damper(90));
    }
}
