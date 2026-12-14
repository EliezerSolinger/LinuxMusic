//! A tremolo bridge (Strat-style vibrato arm, Bigsby-like): the arm moves one block that all strings are anchored to,
//! the block changes every string's tension, and the tension sets the pitch (docs/lm-modeling-architecture.md 4.17).
//!
//! The physics, per string `i` (lengths in m, tensions in N, pitches in Hz):
//!
//! * Mersenne: `T = mu (2 L f)^2`, so a string's tension is set by its linear density `mu`, its sounding length `L`
//!   and its open pitch `f`. [`TremoloString::from_tension`] inverts it from a tension of the set.
//! * The block moves the string's anchor by `delta` (positive raises the tension). The string is a stiff spring
//!   between the anchor and the nut, of stiffness `k = E A / L`, with `A = mu / rho` (the core's area). So
//!   `dT = k lever delta = (E/rho) mu lever delta / L`, `lever` being how much of the block's travel this string's
//!   anchor sees (1 for a common block; the strings' angles and positions on the block set it, see the report).
//! * The pitch follows the tension at constant length: `f' / f = sqrt(1 + dT/T)`. Its first-order form is the
//!   usual `df/f ~ dT / (2T)`.
//! * A fretted note is the same string at a shorter length `L_eff = L f0 / f` with the same tension, so its
//!   sensitivity is taken at `L_eff`: higher frets move more in cents.
//!
//! Consequence, for one block travel, equal lengths and equal tensions: `df/f = dT / (2T)` with
//! `dT / T = (E/rho) mu delta / (L T)` and `mu / T = 1 / (2 L f)^2`, so `df/f` goes as `1 / f^2`. A low string
//! therefore moves about `(f_high / f_low)^2` times as much in ratio as a high one: E2 against E4 is about 18 times
//! in cents at the default travel, and the low strings detune first. A real bridge's lever differs string by string
//! (the strings sit at different distances from the pivot), which is what the per-string `lever` carries.
//!
//! The arm is a command in `-1 ..= 1` (dive to raise). Two lags sit between it and the strings: the arm's own motion
//! (a one-pole of `arm_s`, the controller's smoothing) and the friction of the knife edges and saddles, a play
//! (hysteresis) band of `friction` in arm units: the block keeps its position while the arm stays within the band,
//! so after a return to zero the block rests within `friction` of zero. Both are plain numbers.
//!
//! [`TremoloBridge`] owns the arm state and the per-string base pitches (from the fretting hand, before the bridge);
//! [`TremoloBridge::drive`] pushes each string's pitch to its resonator when it changed, like
//! [`crate::control::FrettingHand::drive`]. Nothing here allocates after `new`.

use crate::stage::Resonator;

/// Steel: `E / rho`, Young's modulus over density of the core, m^2/s^2 (2.0e11 Pa over 7850 kg/m^3).
pub const STEEL_E_OVER_RHO: f32 = 2.0e11 / 7850.0;

/// The friction and the arm are stepped on a fixed grid of this many samples, counted from the bridge's start (not
/// from each call), so the result does not depend on how the caller splits its frames.
pub const GRID_SAMPLES: usize = 16;

/// Below this tension ratio change a string would be slack; the model stops there (the string is not modelled past
/// it: the pitch stops falling).
const MIN_TENSION_CHANGE: f32 = -0.9;

/// One string as the bridge sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TremoloString {
    /// The open string's pitch, Hz (its tension is set for this).
    pub open_hz: f32,
    /// The open string's sounding length, m.
    pub scale_m: f32,
    /// Linear density, kg/m.
    pub linear_density_kg_m: f32,
    /// How much of the block's travel this string's anchor sees (1 for the block itself).
    pub lever: f32,
}

impl TremoloString {
    /// From the set's data: the tension (N) fixes the linear density by Mersenne, `mu = T / (2 L f)^2`.
    pub fn from_tension(open_hz: f32, scale_m: f32, tension_n: f32, lever: f32) -> Self {
        let c = 2.0 * scale_m * open_hz;
        Self { open_hz, scale_m, linear_density_kg_m: tension_n / (c * c), lever }
    }

    /// The string's tension at rest, N (Mersenne).
    pub fn tension_n(&self) -> f32 {
        let c = 2.0 * self.scale_m * self.open_hz;
        self.linear_density_kg_m * c * c
    }

    /// The pitch ratio of a note at `hz` (its fretted pitch) when the block displaces the anchor by `delta_m` (positive
    /// raises the tension). Exactly 1 at `delta_m == 0`.
    pub fn ratio(&self, cfg: &TremoloConfig, hz: f32, delta_m: f32) -> f32 {
        let hz = hz.max(1.0);
        let t = self.tension_n();
        let l_eff = self.scale_m * self.open_hz / hz;
        let d_t = cfg.e_over_rho * self.linear_density_kg_m * self.lever * delta_m / l_eff;
        let rel = (d_t / t).max(MIN_TENSION_CHANGE);
        libm::sqrtf(1.0 + rel)
    }
}

/// The bridge's parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TremoloConfig {
    /// The block's displacement at the strings for a full arm (|arm| = 1), m. [calibration] The default gives about
    /// 2 semitones down for a low E at a full dive, the usual range of a Strat-style bridge.
    pub full_travel_m: f32,
    /// `E / rho` of the strings' core, m^2/s^2.
    pub e_over_rho: f32,
    /// The friction band (play) in arm units, `0 ..= 1`: the block holds within this of the arm.
    pub friction: f32,
    /// The time constant of the arm's own motion, seconds.
    pub arm_s: f32,
}

impl Default for TremoloConfig {
    fn default() -> Self {
        Self { full_travel_m: 60.0e-6, e_over_rho: STEEL_E_OVER_RHO, friction: 0.02, arm_s: 0.02 }
    }
}

/// The play (hysteresis) operator: the block stays put while the arm moves within `band`, and is pulled to the arm
/// when it leaves the band.
#[inline]
fn play(block: f32, arm: f32, band: f32) -> f32 {
    let b = band.max(0.0);
    block.clamp(arm - b, arm + b)
}

/// A tremolo bridge over a set of strings.
#[derive(Clone, Debug)]
pub struct TremoloBridge {
    cfg: TremoloConfig,
    strings: Vec<TremoloString>,
    base_hz: Vec<f32>,
    last_hz: Vec<f32>,
    fs: f32,
    arm_target: f32,
    arm: f32,
    block: f32,
    /// Samples received but not yet a whole grid step.
    carry: usize,
}

impl TremoloBridge {
    /// A bridge over `strings` (allocates). Every string starts at its open pitch, the arm at rest.
    pub fn new(strings: Vec<TremoloString>, cfg: TremoloConfig, sample_rate: f32) -> Self {
        let base_hz: Vec<f32> = strings.iter().map(|s| s.open_hz).collect();
        let last_hz = vec![0.0; strings.len()];
        Self { cfg, strings, base_hz, last_hz, fs: sample_rate.max(1.0),
            arm_target: 0.0,
            arm: 0.0,
            block: 0.0,
            carry: 0,
        }
    }

    /// The parameters.
    pub fn config(&self) -> &TremoloConfig {
        &self.cfg
    }

    /// Number of strings.
    pub fn len(&self) -> usize {
        self.strings.len()
    }

    /// True with no string.
    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }

    /// The arm's command, `-1` (full dive) to `1` (full raise). Out of range values are clamped; non-finite values
    /// are ignored.
    pub fn set_arm(&mut self, position: f32) {
        if position.is_finite() {
            self.arm_target = position.clamp(-1.0, 1.0);
        }
    }

    /// The arm's command.
    pub fn arm_target(&self) -> f32 {
        self.arm_target
    }

    /// The block's position after the friction, in arm units. This is what the strings feel.
    pub fn block(&self) -> f32 {
        self.block
    }

    /// The fretted pitch of a string before the bridge (from the fretting hand), Hz.
    pub fn set_base(&mut self, string: usize, hz: f32) {
        if let Some(b) = self.base_hz.get_mut(string) {
            *b = hz.max(0.0);
        }
    }

    /// Advance `frames` samples: the arm moves toward its command and the block follows through the friction.
    /// The state moves in whole steps of [`GRID_SAMPLES`] on the absolute sample grid: the same command gives the
    /// same block at every grid point whatever the chunk sizes, and the play sees the whole arm path, not only
    /// the arm at the end of each chunk. Frames past the last grid point wait for the next call.
    pub fn advance(&mut self, frames: usize) {
        let total = self.carry + frames;
        let steps = total / GRID_SAMPLES;
        self.carry = total % GRID_SAMPLES;
        if steps == 0 {
            return;
        }
        let dt = GRID_SAMPLES as f32 / self.fs;
        let k = 1.0 - libm::expf(-dt / self.cfg.arm_s.max(1e-4));
        for _ in 0..steps {
            self.arm += (self.arm_target - self.arm) * k;
            self.block = play(self.block, self.arm, self.cfg.friction);
        }
    }

    /// The pitch of a string now, Hz: its base pitch times the bridge's ratio at the current block.
    pub fn pitch_hz(&self, string: usize) -> f32 {
        let Some(s) = self.strings.get(string) else { return 0.0 };
        let hz = self.base_hz[string];
        if hz <= 0.0 {
            return 0.0;
        }
        hz * s.ratio(&self.cfg, hz, self.block * self.cfg.full_travel_m)
    }

    /// The bridge's pitch change of a string now, cents (negative when it is pulled down).
    pub fn cents(&self, string: usize) -> f32 {
        let Some(s) = self.strings.get(string) else { return 0.0 };
        let hz = self.base_hz[string];
        if hz <= 0.0 {
            return 0.0;
        }
        1200.0 * libm::log2f(s.ratio(&self.cfg, hz, self.block * self.cfg.full_travel_m))
    }

    /// Push a string's pitch to its resonator when it changed. Returns the pitch that is set.
    pub fn drive<R: Resonator>(&mut self, string: usize, r: &mut R) -> f32 {
        let hz = self.pitch_hz(string);
        // an out-of-range string has no pitch and nothing to drive (no indexing on the audio thread)
        let Some(last) = self.last_hz.get_mut(string) else { return 0.0 };
        if hz > 0.0 && (*last <= 0.0 || (hz / *last - 1.0).abs() > 1.0e-5) {
            r.set_pitch(hz);
            *last = hz;
        }
        hz
    }
}
