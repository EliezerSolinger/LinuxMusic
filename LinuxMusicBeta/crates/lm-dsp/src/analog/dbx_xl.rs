//! The dbx 166XL and 266XL compressor/gates, by their manuals and specifications (dbx published no schematic of
//! either; the original 166's, in its owner's manual, is too blurred to read its parts): what they share with the
//! 160X is modelled as on it, the rest by the specifications.
//!
//! - The compressor's detector, a 2252-style true RMS one: the mean square of the signal, averaged exponentially over
//!   ATTACK's time constant, and its level (dB) let fall no faster than RELEASE's rate. At 12:00 both are the classic
//!   dbx detector's (the manuals: "the same response as the 160 line"), 34.7 ms, which falls at 125 dB/s (the original
//!   166's specification); AUTO is that detector at every setting. The ends: ATTACK 3 to 340 ms for 15 dB of gain
//!   reduction (to 1 dB of its end), RELEASE 200 to 3 dB/s (the 166XL's specifications, the 266XL's AutoDynamic the
//!   same); the level cannot fall faster than the mean square does (4.34 dB per time constant), so a slow ATTACK
//!   slows a fast RELEASE.
//! - The OverEasy curve: the 160X control circuit's, as measured from it (`dbx160x::over_easy_db`), which at infinity:1 gives 6 dB of
//!   compression at the threshold, as the original 166's manual says of its own; or the hard knee.
//! - The VCA (the dbx V2, a 2150 descendant): exponential gain, its slight second harmonic (<0.04 % THD+N).
//! - The 166XL's gate: a fast RMS detector (as the 166's block diagram, "RMS FAST"), 10:1 below the threshold to 60 dB
//!   of depth, opening in under 500 us, closing at an accelerating rate that reaches 30 dB in RELEASE's 30 ms to 3 s.
//!   CONTOUR: a low shelf in the detectors' path (a deduction: about 12 dB less below 100 Hz).
//! - The 266XL's expander/gate: its RATIO 1:1 to 4:1, program-dependent (its own fast RMS detector), opening in under
//!   100 us.
//! - PeakStop (166XL): a soft clipper after the output gain, its level the rms of a sine just clipped (0 to +20 dBu).
//! - STEREO COUPLE: channel 1's controls for both, the detectors fed with the two channels' summed power.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{exp, log, log10, pow};

/// The classic dbx detector's time constant: 125 dB/s falling
pub const CLASSIC_TIME: f64 = 10.0 * core::f64::consts::LOG10_E / 125.0;
/// The time from a step to within 1 dB of a 15 dB rise, in time constants of the mean square (31.6 - 30.6 e^-t/tau
/// = 25.1)
const ATTACK_PER_TAU: f64 = 1.548;
/// 0 dBu (V rms) squared
const DBU_SQUARED: f64 = 0.7746 * 0.7746;
/// The output stage's swing (V peak: +21 dBu)
const OUTPUT_SWING: f64 = 12.3;
/// The VCA's second harmonic at unity
const VCA_SECOND: f64 = 2e-4;
/// The most the gate attenuates (dB)
const GATE_DEPTH: f64 = 60.0;
/// The 160X's curve's reach (dB over the threshold): beyond, its asymptote, one dB for each
const CURVE_REACH: f64 = 98.0;

/// Which unit
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Xl166,
    Xl266,
}

/// One channel's front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelSettings {
    /// The gate's THRESHOLD (dBu); `None`: OFF
    pub gate_threshold_dbu: Option<f64>,
    /// 166XL: the gate's RELEASE, 0 (fast, 30 ms) to 1 (slow, 3 s)
    pub gate_release: f64,
    /// 266XL: the expander/gate's RATIO, 1 to 4
    pub gate_ratio: f64,
    /// 166XL: CONTOUR
    pub contour: bool,
    /// The compressor's THRESHOLD (dBu), -40 to +20
    pub threshold_dbu: f64,
    /// RATIO's travel: 1 - 1/ratio, 0 (1:1) to 1 (infinity:1)
    pub ratio: f64,
    /// ATTACK and RELEASE, 0 (fast) to 1 (slow)
    pub attack: f64,
    pub release: f64,
    pub auto: bool,
    pub over_easy: bool,
    /// OUTPUT GAIN (dB), -20 to +20
    pub output_db: f64,
    /// 166XL: the PEAKSTOP level (dBu, 0 to +20)
    pub peakstop_dbu: f64,
    pub bypass: bool,
}

impl Default for ChannelSettings {
    fn default() -> Self {
        Self {
            gate_threshold_dbu: None,
            gate_release: 0.5,
            gate_ratio: 2.0,
            contour: false,
            threshold_dbu: 0.0,
            ratio: 0.5,
            attack: 0.5,
            release: 0.5,
            auto: false,
            over_easy: true,
            output_db: 0.0,
            peakstop_dbu: 20.0,
            bypass: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub channels: [ChannelSettings; 2],
    pub couple: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { channels: [ChannelSettings::default(); 2], couple: true }
    }
}

/// Between two ends through a middle, logarithmically on each half of a knob's travel
fn through(x: f64, ends: (f64, f64), middle: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.5 { ends.0 * pow(middle / ends.0, x / 0.5) } else { middle * pow(ends.1 / middle, (x - 0.5) / 0.5) }
}

/// The attack time (to within 1 dB of 15 dB of gain reduction) at ATTACK's @p x
pub fn attack_time(x: f64) -> f64 {
    through(x, (0.003, 0.340), ATTACK_PER_TAU * CLASSIC_TIME)
}

/// The release rate (dB/s) at RELEASE's @p x
pub fn release_rate(x: f64) -> f64 {
    through(x, (200.0, 3.0), 125.0)
}

/// The 166XL gate's release time (to 30 dB) at its knob's @p x
pub fn gate_release_time(x: f64) -> f64 {
    0.03 * pow(100.0, x.clamp(0.0, 1.0))
}

/// The coefficient of a one-pole average over @p seconds
fn coefficient(seconds: f64, rate: f64) -> f64 {
    1.0 - exp(-1.0 / (seconds.max(1e-6) * rate))
}

/// A unit's own parts: its controls' offsets from their marks
#[derive(Clone, Copy, Debug)]
struct Parts {
    threshold_db: f64,
    gate_db: f64,
    times: f64,
}

impl Parts {
    const REFERENCE: Parts = Parts { threshold_db: 0.0, gate_db: 0.0, times: 1.0 };

    fn drawn(seed: u64) -> Self {
        let mut s = seed;
        let mut next = || {
            s = s.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        Self { threshold_db: 0.5 * next(), gate_db: 0.75 * next(), times: 1.0 + 0.05 * next() }
    }
}

#[derive(Clone, Copy, Debug)]
struct Channel {
    /// The compressor's and the gate's mean squares (V^2), and the compressor's level (dBu) after RELEASE
    slow: f64,
    level: f64,
    /// PeakStop's LED, held on (samples left)
    peakstop_hold: u32,
    fast: f64,
    /// CONTOUR's low-pass state
    shelf: f64,
    /// The gate's attenuation (dB)
    gate: f64,
    /// What the meters read: the gain reduction (dB), the compressor's region (-1, 0, 1), the gate's (0 below, 1
    /// above), PeakStop working
    reduction: f64,
    region: i32,
    gate_open: bool,
    peakstop: bool,
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            slow: 0.0,
            level: -140.0,
            peakstop_hold: 0,
            fast: 0.0,
            shelf: 0.0,
            gate: 0.0,
            reduction: 0.0,
            region: -1,
            gate_open: true,
            peakstop: false,
        }
    }
}

/// What a channel's settings, its parts and the rate fix (computed when they change, not at each sample)
#[derive(Clone, Copy, Debug, Default)]
struct Derived {
    /// The compressor's detector step, and RELEASE's fall per sample (dB)
    slow: f64,
    fall: f64,
    /// The gate opening's step, and what its closing takes: the 166XL's rate constant, the 266XL's step
    open: f64,
    close: f64,
    /// The 166XL's PeakStop ceiling (V)
    ceiling: f64,
}

/// A 166XL or a 266XL (both channels)
#[derive(Debug)]
pub struct DbxXl {
    model: Model,
    rate: f64,
    parts: [Parts; 2],
    channels: [Channel; 2],
    settings: Settings,
    derived: [Derived; 2],
    shelf_coefficient: f64,
    gate_detector: f64,
    /// Each channel's own noise, and its sigma (volts)
    noise: [super::noise::Noise; 2],
    noise_sigma: f64,
}

/// The manual's output noise: -93 dBu, 22 kHz unweighted, at unity gain
pub const NOISE_DBU: f64 = -93.0;
const NOISE_BAND: f64 = 22000.0;

impl DbxXl {
    /// The unit whose seed is @p unit (`None`: the reference one). Allocates: never on the audio thread
    pub fn new(model: Model, sample_rate: f64, unit: Option<u64>) -> Self {
        let parts = match unit {
            Some(seed) => [Parts::drawn(seed), Parts::drawn(seed ^ 0x0266_0166)],
            None => [Parts::REFERENCE; 2],
        };
        let gate_time = match model {
            Model::Xl166 => 0.0015,
            Model::Xl266 => 0.004,
        };
        let mut unit = Self {
            model,
            rate: sample_rate,
            parts,
            channels: [Channel::default(); 2],
            settings: Settings::default(),
            derived: [Derived::default(); 2],
            shelf_coefficient: coefficient(1.0 / (2.0 * core::f64::consts::PI * 100.0), sample_rate),
            gate_detector: coefficient(gate_time, sample_rate),
            noise: [
                super::noise::Noise::new(unit.unwrap_or(0x266) ^ super::noise::SALT),
                super::noise::Noise::new(unit.unwrap_or(0x266) ^ super::noise::SALT ^ 0x9e37_79b9),
            ],
            noise_sigma: super::noise::white_sigma(NOISE_DBU, NOISE_BAND, sample_rate),
        };
        unit.derive();
        unit
    }

    pub fn model(&self) -> Model {
        self.model
    }

    pub fn set(&mut self, s: &Settings) {
        if *s != self.settings {
            self.settings = *s;
            self.derive();
        }
    }

    fn derive(&mut self) {
        for i in 0..2 {
            let s = &self.settings.channels[i];
            let parts = self.parts[i];
            let (time, fall) = if s.auto {
                (CLASSIC_TIME, f64::INFINITY)
            } else {
                (attack_time(s.attack) / ATTACK_PER_TAU, release_rate(s.release))
            };
            self.derived[i] = Derived {
                slow: coefficient(time * parts.times, self.rate),
                fall: fall / (parts.times * self.rate),
                open: coefficient(
                    match self.model {
                        Model::Xl166 => 0.0001,
                        Model::Xl266 => 0.00002,
                    },
                    self.rate,
                ),
                close: match self.model {
                    Model::Xl166 => log(11.0) / (gate_release_time(s.gate_release) * parts.times),
                    Model::Xl266 => coefficient(0.03 * parts.times, self.rate),
                },
                ceiling: 0.7746 * core::f64::consts::SQRT_2 * pow(10.0, s.peakstop_dbu.clamp(0.0, 20.0) / 20.0),
            };
        }
    }

    pub fn reset(&mut self) {
        self.noise.iter_mut().for_each(super::noise::Noise::reset);
        self.channels = [Channel::default(); 2];
    }

    /// Channel @p c's gain reduction (dB, positive)
    pub fn reduction(&self, c: usize) -> f64 {
        self.channels[c.min(1)].reduction
    }

    /// Channel @p c's compressor threshold LEDs: -1 BELOW, 0 OverEasy, 1 ABOVE
    pub fn region(&self, c: usize) -> i32 {
        self.channels[c.min(1)].region
    }

    /// Channel @p c's gate LEDs: open (ABOVE) or not
    pub fn gate_open(&self, c: usize) -> bool {
        self.channels[c.min(1)].gate_open
    }

    /// Channel @p c's PeakStop LED
    pub fn peakstop(&self, c: usize) -> bool {
        self.channels[c.min(1)].peakstop
    }

    /// One sample of @p frame's channels (1 or 2), in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = frame.len().clamp(1, 2);
        let volts: [f64; 2] = [0, 1].map(|c| f64::from(frame[c.min(n - 1)]) * f64::from(VOLTS_PER_UNIT));
        let couple = n == 2 && self.settings.couple;
        // The detectors' inputs (CONTOUR in each channel's own path)
        let mut squares = [0.0; 2];
        for (c, square) in squares.iter_mut().enumerate().take(n) {
            let s = &self.settings.channels[if couple { 0 } else { c }];
            let ch = &mut self.channels[c];
            let mut v = volts[c];
            ch.shelf += self.shelf_coefficient * (v - ch.shelf);
            if s.contour && self.model == Model::Xl166 {
                v -= 0.75 * ch.shelf;
            }
            *square = v * v;
        }
        if couple {
            let power = 0.5 * (squares[0] + squares[1]);
            squares = [power; 2];
        }
        for c in 0..n {
            let s = self.settings.channels[if couple { 0 } else { c }];
            let parts = self.parts[if couple { 0 } else { c }];
            let bypass = if couple && self.model == Model::Xl266 {
                self.settings.channels[0].bypass
            } else {
                self.settings.channels[c].bypass
            };
            let ch = &mut self.channels[c];
            // The compressor: the mean square, rising by ATTACK's time constant and falling by RELEASE's
            let d = self.derived[if couple { 0 } else { c }];
            ch.slow += d.slow * (squares[c] - ch.slow);
            let rms = 10.0 * log10((ch.slow / DBU_SQUARED).max(1e-14));
            ch.level = rms.max(ch.level - d.fall);
            let level = ch.level;
            let over = level - s.threshold_dbu - parts.threshold_db;
            let compression = if s.over_easy {
                super::dbx160x::over_easy_db(over) + (over - CURVE_REACH).max(0.0)
            } else {
                over.max(0.0)
            };
            let compressor = s.ratio.clamp(0.0, 1.0) * compression.max(0.0);
            ch.region = if over > if s.over_easy { 5.0 } else { 0.0 } {
                1
            } else if over < if s.over_easy { -5.0 } else { 0.0 } {
                -1
            } else {
                0
            };
            // The gate: its fast detector, its own law
            ch.fast += self.gate_detector * (squares[c] - ch.fast);
            let gate_level = 10.0 * log10((ch.fast / DBU_SQUARED).max(1e-14));
            let target = match s.gate_threshold_dbu {
                Some(t) => {
                    let under = t + parts.gate_db - gate_level;
                    let ratio = match self.model {
                        Model::Xl166 => 10.0,
                        Model::Xl266 => s.gate_ratio.clamp(1.0, 4.0),
                    };
                    ch.gate_open = under <= 0.0;
                    (under * (ratio - 1.0)).clamp(0.0, GATE_DEPTH)
                }
                None => {
                    ch.gate_open = true;
                    0.0
                }
            };
            if target < ch.gate {
                // Opening: under 500 us (166XL), 100 us (266XL) from its full depth
                ch.gate += d.open * (target - ch.gate);
            } else {
                ch.gate = match self.model {
                    // Closing at an accelerating rate: d/dt = a (g + 3 dB), 30 dB in the release time
                    Model::Xl166 => (ch.gate + d.close * (ch.gate + 3.0) / self.rate).min(target),
                    // Program-dependent: as its detector, a little slower
                    Model::Xl266 => ch.gate + d.close * (target - ch.gate),
                };
            }
            let reduction = match self.model {
                Model::Xl166 => compressor + ch.gate,
                Model::Xl266 => compressor.max(ch.gate),
            };
            ch.reduction = reduction;
            let v = volts[c];
            if bypass {
                ch.peakstop = false;
                frame[c] = (v / f64::from(VOLTS_PER_UNIT)) as f32;
                continue;
            }
            let gain_db = s.output_db - reduction;
            let g = exp(gain_db / 20.0 * core::f64::consts::LN_10);
            let mut y = g * (v + VCA_SECOND * (1.0 + gain_db.abs() / 20.0) * v * v / OUTPUT_SWING);
            if self.model == Model::Xl166 {
                // PeakStop: soft at first, then hard
                let r = y / d.ceiling;
                if r.abs() > 0.9 {
                    ch.peakstop_hold = (0.05 * self.rate) as u32;
                }
                ch.peakstop_hold = ch.peakstop_hold.saturating_sub(1);
                ch.peakstop = ch.peakstop_hold > 0;
                y = super::dyn_fast::clip6(y, d.ceiling);
            }
            y = super::dyn_fast::clip8(y, OUTPUT_SWING);
            y += self.noise[c].sample() * self.noise_sigma;
            frame[c] = (y / f64::from(VOLTS_PER_UNIT)) as f32;
        }
    }
}
