//! The SSL 4000 G series compressor: the stereo bus compressor (the "G bus compressor") and, by the same engine, the
//! 4000 G channel compressor of the desk.
//!
//! # Engine API (for the plugin and for the desk)
//!
//! - [`SslBus::new`]`(rate, unit, channels)`: `channels` 1 is a mono engine (the desk's strip: one detector, one VCA), 2
//!   is the stereo pair whose detectors are linked (the plugin). `unit` is the instance's seed (`None`: the reference unit).
//!   Allocates: never on the audio thread.
//! - [`SslBus::set`]`(&`[`SslBusSettings`]`)`: cheap when nothing changed (derived values are recomputed only on change).
//!   The settings are continuous (seconds, dB, ratio as a number): the bus compressor's switches are *marks* of them
//!   ([`ATTACK_MARKS`], [`RELEASE_MARKS`], [`RATIO_MARKS`], [`snap`]), the channel compressor's knobs are the
//!   continuous values.
//! - [`SslBus::process`]`(&mut [f32])`: one frame (1 or 2 samples), in place. A sample of 1 is [`VOLTS_PER_UNIT`] volts
//!   peak (-18 dBFS is +4 dBu). No allocation, one logarithm and one exponential per sample for the pair.
//! - [`SslBus::reduction`], [`SslBus::levels`], [`SslBus::over`], [`SslBus::makeup_db`]: the meters (gain reduction dB,
//!   positive; in/out rms dBu; the detector over the threshold; the make-up in use).
//! - [`steady_reduction_db`]: the reduction a settled 1 kHz sine of a level gets (the auto make-up's source, tests).
//! - **The desk**: [`desk_settings`]`(&CompressorSettings)` maps the strip's COMP / RATIO / speed / release / FAST ATT
//!   (`CompressorModel::Ssl`) onto the settings (threshold +10 to -20 dBu, ratio 1 to infinity, release 0.1 to 4 s, the
//!   attack's three speeds and 0.1 ms) with `auto_makeup` on, so the strip needs no make-up table: build a
//!   `SslBus::new(rate, None, 1)` per channel (or `2` for a linked pair), call `set(&desk_settings(s))` when the strip's
//!   settings change and `process` per frame, as `strip_units.rs` drives the other units. The channel compressor does not
//!   get a mode of its own: its sidechain and VCA are this circuit's (same THAT 2181 / dbx 202C-class VCA, the
//!   rectifier, the log, the same attack/release and auto release) with continuous attack / release / ratio instead of
//!   the bus's switches, which the continuous settings already are.
//!
//! # What is published, and what is ours (`docs/analogicos.md`, "SSL 4000 G Bus Compressor")
//!
//! No schematic of the 4000 G bus compressor is published (SSL's service documents are not public; the DIY clones
//! circulate unverified drawings). Published: the controls and their steps (the UAD plugin manual, made with SSL, and
//! SSL's Bus Compressor Classic manual and press: THRESHOLD +10 to -15 dB (the Classic's +-5 dB more), RATIO 2:1, 4:1,
//! 10:1, ATTACK 0.1, 0.3, 1, 3, 10, 30 ms, RELEASE 0.1, 0.3, 0.6, 1.2 s and AUTO, MAKE-UP -5 to +15 dB on the original
//! G, STEREO LINK, a "dominant" sidechain), and the parts that matter: THAT 2181 VCAs in the audio path (originally
//! dbx 202C), "a VCA in the sidechain's feedback loop" (SSL's Classic page), a full-wave rectifier and a log
//! stage (the sidechain's detector, the textbook G arrangement). Everything between is a reconstruction, and each piece
//! says where it is:
//!
//! - **The sidechain**: the two channels summed (linked), a fixed coupling high-pass (20 Hz, ours) and the Bus+'s
//!   optional 12 dB/oct HP (0 to 300 Hz: [`SslBusSettings::sidechain_hp_hz`], 0 off), the full-wave rectifier, a short
//!   ripple filter (0.25 ms, ours: the rectifier's smoothing capacitor), the log stage (dB of the level, calibrated so
//!   that a settled 1 kHz sine reads its RMS at the middle settings: [`DETECTOR_CALIBRATION_DB`]).
//! - **THRESHOLD / RATIO**: the reduction is `(1 - 1/ratio)` times the level over the threshold with a 4 dB quadratic
//!   knee (the G's "soft but not an Over-Easy" knee: ours). The "VCA in the loop" makes the real unit's slope depend on
//!   its own gain (a feedback detector); here the detector reads the input and RATIO means the settled output slope,
//!   which the loop also gives at its settled point (not matched: the real one's transient is a little slower to
//!   catch a hard onset).
//! - **ATTACK / RELEASE**: a diode and a resistor charging, a resistor discharging, a capacitor, on the control (dB of
//!   reduction; the 2181's gain is exponential in its control, 6.1 mV/dB): a one-pole each way, the times the time
//!   constants.
//! - **AUTO release**: two stages (ours, from the plugin manual's "program-dependent, multi-stage" and the circuit's
//!   usual RC pair): a fast one (0.1 s) and a slow one (1.2 s) that charges toward the fast one's reduction over 0.5 s
//!   and discharges over 1.2 s; the reduction is the larger. A short peak recovers in 0.1 s, a sustained one in
//!   seconds.
//! - **The VCA** (THAT 2181 datasheet): exponential gain; second harmonic 0.0035 % per volt at unity growing with the
//!   reduction, up to [`MAX_REDUCTION`] dB. **The output**: a soft clip at +27 dBu (the spec sheet's maximum output);
//!   noise -86 dBu in 20 kHz (a figure of ours, near the units' published signal-to-noise, not read from SSL's sheet).
//!
//! The reference circuit of the control chain is `spice/ssl-bus-control.cir` (rectifier, ripple, log, attack/release
//! network; a reconstruction), A/B-tested against ngspice (`tests/spice_ab.rs`).

use crate::dynamics::CompressorSettings;
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{exp, log10};

pub const CONTROL_NETLIST: &str = include_str!("../../spice/ssl-bus-control.cir");

/// The 2181's control constant (V per dB, the datasheet)
pub const MV_PER_DB: f64 = 0.0061;
/// The most gain reduction (dB)
pub const MAX_REDUCTION: f64 = 40.0;
/// The ratio of "infinity" (the channel compressor's top)
pub const INFINITY_RATIO: f64 = 100.0;
/// The knee's width (dB)
pub const KNEE_WIDTH: f64 = 4.0;
/// The rectifier's ripple filter (s)
pub const RIPPLE_TIME: f64 = 0.25e-3;
/// The detector's calibration (dB): the control follows the peaks of the rectified, log-converted ripple, so that
/// it reads a settled 1 kHz sine this far above its rms (measured at ATTACK 3 ms, RELEASE 0.3 s: a rectified sine's
/// average is 0.9 dB under its rms, the ripple's peaks ride 2.1 dB over that). A bass tone reads hotter (its ripple
/// is deeper: 100 Hz reads up to its peak, +3 dB), as a log after a rectifier does; the slower the attack against the
/// release, the lower it reads
pub const DETECTOR_CALIBRATION_DB: f64 = 1.2;
/// The coupling high-pass in front of the sidechain (Hz)
const COUPLING_HZ: f64 = 20.0;
/// AUTO's stages (s)
pub const AUTO_FAST: f64 = 0.1;
pub const AUTO_SLOW: f64 = 1.2;
pub const AUTO_CHARGE: f64 = 0.5;
/// The meters' detector (VU, 300 ms to 99 %)
const METER_TIME: f64 = 0.065;
const DBU_SQUARED: f64 = 0.7746 * 0.7746;
/// The output swing (volts peak: +27 dBu is 21.9 V)
const OUTPUT_SWING: f64 = 21.9;
/// The unit's noise (dBu, 20 kHz) and the VCA's second harmonic (per volt, and its growth per dB of reduction)
pub const NOISE_DBU: f64 = -86.0;
const NOISE_BAND: f64 = 20000.0;
const VCA_SECOND: f64 = 3.5e-5;
const VCA_SECOND_PER_DB: f64 = 0.23;

/// The bus compressor's switches
pub const ATTACK_MARKS: [f64; 6] = [0.0001, 0.0003, 0.001, 0.003, 0.01, 0.03];
pub const RELEASE_MARKS: [f64; 4] = [0.1, 0.3, 0.6, 1.2];
pub const RATIO_MARKS: [f64; 3] = [2.0, 4.0, 10.0];

/// The index of the mark nearest @p x (in the log domain), for a continuous value to a switch
pub fn snap(marks: &[f64], x: f64) -> usize {
    let lx = crate::math::log(x.max(1e-9));
    let mut best = 0;
    let mut d = f64::MAX;
    for (i, m) in marks.iter().enumerate() {
        let e = (crate::math::log(*m) - lx).abs();
        if e < d {
            d = e;
            best = i;
        }
    }
    best
}

/// RELEASE: a time, or AUTO
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Release {
    Seconds(f64),
    Auto,
}

/// The front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SslBusSettings {
    /// THRESHOLD (dBu): the bus compressor's +10 to -15, the desk's +10 to -20
    pub threshold_dbu: f64,
    /// RATIO (input dB per output dB over the threshold): 2, 4, 10 on the bus; 1 to [`INFINITY_RATIO`] on the desk
    pub ratio: f64,
    /// ATTACK (s)
    pub attack: f64,
    pub release: Release,
    /// MAKE-UP (dB), -5 to +15, when not automatic
    pub makeup_db: f64,
    /// The make-up that keeps +4 dBu at +4 dBu (the desk's)
    pub auto_makeup: bool,
    /// The sidechain's high-pass (Hz, 0 off, to 300)
    pub sidechain_hp_hz: f64,
    /// STEREO LINK (two channels): the detectors summed, one control for both
    pub link: bool,
    /// IN off: the unit out of circuit (a crossfade, no click)
    pub bypass: bool,
}

impl Default for SslBusSettings {
    fn default() -> Self {
        Self {
            threshold_dbu: 0.0,
            ratio: 4.0,
            attack: 0.003,
            release: Release::Seconds(0.3),
            makeup_db: 0.0,
            auto_makeup: false,
            sidechain_hp_hz: 0.0,
            link: true,
            bypass: false,
        }
    }
}

/// The desk's strip as settings (the `CompressorModel::Ssl` mapping: threshold +10 to -20 dBu from COMP, ratio 1 to
/// infinity, release 0.1 to 4 s, attack time constants 1 / 10 / 30 ms for FAST / NORM / SLOW and 0.1 ms with FAST ATT),
/// make-up automatic
pub fn desk_settings(s: &CompressorSettings) -> SslBusSettings {
    use crate::dynamics::{CompressorModel, CompressorSpeed};
    let r = crate::math::pow(20.0, f64::from(s.ratio.clamp(0.0, 1.0)));
    SslBusSettings {
        threshold_dbu: f64::from(CompressorModel::Ssl.threshold_for(s.amount)),
        ratio: if r >= 19.99 { INFINITY_RATIO } else { r },
        attack: if s.fast {
            0.0001
        } else {
            match s.speed {
                CompressorSpeed::Fast => 0.001,
                CompressorSpeed::Norm => 0.01,
                CompressorSpeed::Slow => 0.03,
            }
        },
        release: Release::Seconds(f64::from(CompressorModel::Ssl.release_for(s.release))),
        makeup_db: 0.0,
        auto_makeup: true,
        sidechain_hp_hz: 0.0,
        link: true,
        bypass: false,
    }
}

/// The knee's curve: dB of reduction before the ratio at @p over dB of the detector over the threshold
#[inline]
pub fn knee_db(over: f64) -> f64 {
    let h = 0.5 * KNEE_WIDTH;
    if over <= -h {
        0.0
    } else if over >= h {
        over
    } else {
        (over + h) * (over + h) / (2.0 * KNEE_WIDTH)
    }
}

/// What RATIO is for the control
#[inline]
pub fn slope(ratio: f64) -> f64 {
    1.0 - 1.0 / ratio.max(1.0)
}

/// The reduction (dB) a settled sine of @p level_dbu (rms) gets (the reference unit)
pub fn steady_reduction_db(s: &SslBusSettings, level_dbu: f64) -> f64 {
    (slope(s.ratio) * knee_db(level_dbu - s.threshold_dbu)).min(MAX_REDUCTION)
}

/// The make-up (dB) in use for @p s
pub fn makeup_for(s: &SslBusSettings) -> f64 {
    if s.auto_makeup { steady_reduction_db(s, 4.0).clamp(0.0, 24.0) } else { s.makeup_db.clamp(-5.0, 20.0) }
}

/// A one-pole high-pass and a 2nd-order Butterworth high-pass (the sidechain's filters), direct form II transposed
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn highpass2(fc: f64, rate: f64) -> Self {
        let w = 2.0 * core::f64::consts::PI * fc / rate;
        let (s, c) = (crate::math::sin(w), crate::math::cos(w));
        let alpha = s / (2.0 * core::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    fn passthrough() -> Self {
        Self { b: [1.0, 0.0, 0.0], a: [0.0, 0.0], z: [0.0; 2] }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The mean square, exponentially averaged: a meter's detector
#[derive(Clone, Copy, Debug)]
struct Rms {
    mean_square: f64,
    coefficient: f64,
}

impl Rms {
    fn new(seconds: f64, rate: f64) -> Self {
        Self { mean_square: 0.0, coefficient: 1.0 - exp(-1.0 / (seconds * rate)) }
    }

    #[inline]
    fn step(&mut self, v: f64) {
        self.mean_square += self.coefficient * (v * v - self.mean_square);
    }

    fn level(&self) -> f64 {
        10.0 * log10((self.mean_square / DBU_SQUARED).max(1e-14))
    }
}

/// A unit's own parts: each channel's threshold offset (dB) and its time constants' factor
#[derive(Clone, Copy, Debug)]
struct Parts {
    threshold_db: f64,
    times: f64,
}

impl Parts {
    fn drawn(seed: u64, i: u64) -> Self {
        let draw = |k: u64| {
            let mut z = seed ^ i.wrapping_mul(0x4000_2181_202c) ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        // (the threshold divider's 1 % resistors: half a dB; the capacitors' 5 %)
        Self { threshold_db: 0.5 * draw(1), times: 1.0 + 0.05 * draw(2) }
    }
}

#[derive(Clone, Copy, Debug)]
struct Derived {
    attack: f64,
    release: f64,
    auto: bool,
    auto_fast: f64,
    auto_slow: f64,
    auto_charge: f64,
    slope: f64,
    makeup: f64,
    makeup_db: f64,
}

#[derive(Clone, Copy, Debug)]
struct Channel {
    coupling: Biquad,
    hp: Biquad,
    ripple: f64,
    /// The control (dB of reduction): the fast stage (the only one but in AUTO), the slow one
    fast: f64,
    slow: f64,
    used: f64,
    over: f64,
    /// 1 in circuit, 0 bypassed (smoothed)
    active: f64,
    meters: [Rms; 2],
}

/// An SSL G compressor: one channel, or the linked pair
#[derive(Debug)]
pub struct SslBus {
    rate: f64,
    channels: Vec<Channel>,
    parts: Vec<Parts>,
    noise: Vec<super::noise::Noise>,
    noise_sigma: f64,
    settings: SslBusSettings,
    derived: Derived,
    ripple_coefficient: f64,
    active_coefficient: f64,
}

impl SslBus {
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let n = channels.clamp(1, 2);
        let coupling = {
            // a first-order high-pass as a biquad
            let k = exp(-2.0 * core::f64::consts::PI * COUPLING_HZ / sample_rate);
            let g = 0.5 * (1.0 + k);
            Biquad { b: [g, -g, 0.0], a: [-k, 0.0], z: [0.0; 2] }
        };
        let channel = Channel {
            coupling,
            hp: Biquad::passthrough(),
            ripple: 0.0,
            fast: 0.0,
            slow: 0.0,
            used: 0.0,
            over: -100.0,
            active: 1.0,
            meters: [Rms::new(METER_TIME, sample_rate); 2],
        };
        let parts = (0..n as u64)
            .map(|i| match unit {
                Some(seed) => Parts::drawn(seed, i),
                None => Parts { threshold_db: 0.0, times: 1.0 },
            })
            .collect();
        let noise = (0..n as u64)
            .map(|i| super::noise::Noise::new(unit.unwrap_or(0x4000) ^ super::noise::SALT ^ i.wrapping_mul(0x9e37_79b9)))
            .collect();
        let mut u = Self {
            rate: sample_rate,
            channels: vec![channel; n],
            parts,
            noise,
            noise_sigma: super::noise::white_sigma(NOISE_DBU, NOISE_BAND, sample_rate),
            settings: SslBusSettings { ratio: 0.0, ..SslBusSettings::default() },
            derived: Derived {
                attack: 0.0,
                release: 0.0,
                auto: false,
                auto_fast: 0.0,
                auto_slow: 0.0,
                auto_charge: 0.0,
                slope: 0.0,
                makeup: 1.0,
                makeup_db: 0.0,
            },
            ripple_coefficient: 1.0 - exp(-1.0 / (RIPPLE_TIME * sample_rate)),
            active_coefficient: 1.0 - exp(-1.0 / (0.005 * sample_rate)),
        };
        u.set(&SslBusSettings::default());
        u
    }

    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    pub fn set(&mut self, s: &SslBusSettings) {
        if *s == self.settings {
            return;
        }
        let hp_changed = s.sidechain_hp_hz != self.settings.sidechain_hp_hz;
        self.settings = *s;
        let rate = self.rate;
        let coefficient = |seconds: f64| 1.0 - exp(-1.0 / (seconds.max(1e-6) * rate));
        let d = &mut self.derived;
        d.attack = coefficient(s.attack);
        d.slope = slope(s.ratio);
        match s.release {
            Release::Seconds(t) => {
                d.auto = false;
                d.release = coefficient(t);
            }
            Release::Auto => {
                d.auto = true;
                d.auto_fast = coefficient(AUTO_FAST);
                d.auto_slow = coefficient(AUTO_SLOW);
                d.auto_charge = coefficient(AUTO_CHARGE);
            }
        }
        d.makeup_db = makeup_for(s);
        d.makeup = exp(d.makeup_db * core::f64::consts::LN_10 / 20.0);
        if hp_changed {
            let hp = if s.sidechain_hp_hz >= 10.0 {
                Biquad::highpass2(s.sidechain_hp_hz.min(300.0).min(0.4 * rate), rate)
            } else {
                Biquad::passthrough()
            };
            for c in &mut self.channels {
                c.hp = Biquad { z: c.hp.z, ..hp };
            }
        }
    }

    pub fn reset(&mut self) {
        self.noise.iter_mut().for_each(super::noise::Noise::reset);
        for c in &mut self.channels {
            c.coupling.z = [0.0; 2];
            c.hp.z = [0.0; 2];
            c.ripple = 0.0;
            c.fast = 0.0;
            c.slow = 0.0;
            c.used = 0.0;
            c.over = -100.0;
            c.active = 1.0;
            c.meters.iter_mut().for_each(|m| m.mean_square = 0.0);
        }
    }

    /// The make-up in use (dB)
    pub fn makeup_db(&self) -> f64 {
        self.derived.makeup_db
    }

    /// The gain reduction channel @p c's meter reads (dB, positive)
    pub fn reduction(&self, c: usize) -> f64 {
        let ch = &self.channels[c.min(self.channels.len() - 1)];
        (ch.used * ch.active).max(0.0)
    }

    /// Channel @p c's levels (dBu, rms): input and output
    pub fn levels(&self, c: usize) -> [f64; 2] {
        self.channels[c.min(self.channels.len() - 1)].meters.map(|m| m.level())
    }

    /// Whether channel @p c's detector is over the threshold
    pub fn over(&self, c: usize) -> bool {
        self.channels[c.min(self.channels.len() - 1)].over > 0.0
    }

    /// One frame (1 or 2 samples), in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels.len().min(frame.len());
        let s = self.settings;
        let d = self.derived;
        let volts: [f64; 2] = [0, 1].map(|c| f64::from(frame[c.min(n - 1)]) * f64::from(VOLTS_PER_UNIT));
        let target_active = if s.bypass { 0.0 } else { 1.0 };
        // The sidechain: each channel's filtered signal, summed when linked
        let mut side = [0.0f64; 2];
        for c in 0..n {
            let ch = &mut self.channels[c];
            ch.active += self.active_coefficient * (target_active - ch.active);
            side[c] = ch.hp.run(ch.coupling.run(volts[c]));
        }
        let linked = n == 2 && s.link;
        let controls = if linked { 1 } else { n };
        for c in 0..controls {
            let detector = if linked { 0.5 * (side[0] + side[1]) } else { side[c] };
            let parts = self.parts[c];
            let ch = &mut self.channels[c];
            // The rectifier, its ripple filter, the log (calibrated to read a sine's rms)
            ch.ripple += self.ripple_coefficient * (detector.abs() - ch.ripple);
            let level = 20.0 * log10(ch.ripple.max(1e-6) / 0.7746) - DETECTOR_CALIBRATION_DB;
            let over = level - s.threshold_dbu - parts.threshold_db;
            ch.over = over;
            let target = (d.slope * knee_db(over)).min(MAX_REDUCTION);
            if d.auto {
                ch.fast += if target > ch.fast { d.attack } else { d.auto_fast } / parts.times * (target - ch.fast);
                ch.slow +=
                    if ch.fast > ch.slow { d.auto_charge } else { d.auto_slow } / parts.times * (ch.fast - ch.slow);
                ch.used = ch.fast.max(ch.slow);
            } else {
                ch.fast += if target > ch.fast { d.attack } else { d.release } / parts.times * (target - ch.fast);
                ch.used = ch.fast;
            }
        }
        if linked {
            let used = self.channels[0];
            let other = &mut self.channels[1];
            other.fast = used.fast;
            other.slow = used.slow;
            other.used = used.used;
            other.over = used.over;
        }
        for (c, x) in frame.iter_mut().enumerate().take(n) {
            let ch = &mut self.channels[c];
            let v = volts[c];
            let gr = (ch.used * ch.active).clamp(0.0, MAX_REDUCTION);
            let g = exp(-gr * (core::f64::consts::LN_10 / 20.0));
            let h2 = VCA_SECOND * (1.0 + VCA_SECOND_PER_DB * gr);
            let makeup = 1.0 + ch.active * (d.makeup - 1.0);
            let driven = super::dyn_fast::clip8(g * (v + h2 * v * v) * makeup, OUTPUT_SWING);
            ch.meters[0].step(v);
            ch.meters[1].step(driven);
            let y = driven + self.noise[c].sample() * self.noise_sigma * ch.active;
            *x = (y / f64::from(VOLTS_PER_UNIT)) as f32;
        }
    }
}
