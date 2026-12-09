//! The Pultec EQH-2 program equalizer, by equations. Pulse Techniques published no schematic of it; what is known
//! (its maker's specifications, 1956): the EQP-1's low section exactly ("low-frequency curves identical to the
//! EQP-1A's": 20, 30, 60, 100 cps, boost 0 to 13.5 dB, attenuate 0 to 17.5), a peak boost at 3, 5, 8, 10, 12 kcs of
//! fixed bandwidth (0 to 18 dB), a shelf attenuation fixed at 10 kcs (0 to 16 dB), and the MEQ-5's single-ended class A
//! line amplifier (12AX7, 6AQ5: distortion at most 0.15 % at +10 dBm into 600 ohms).
//!
//! So: the EQP-1A's passive network (`pultec_eqp1a`'s equations, its parts' values) with those switch positions, the
//! high boost's BANDWIDTH fixed at 8.5 (the setting that gives the specified 18 dB, a deduction), ATTEN SEL at 10 kcs;
//! then the amplifier by its specification: unity, its second harmonic 0.15 % at +10 dBm (the single-ended stage's),
//! its swing to +24 dBm.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak (-18 dBFS is +4 dBu).

use super::pultec_eqp1a::{EqP1a, EqP1aSettings};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{exp, log};

/// HIGH FREQUENCY (KCS) and the EQP-1A's switch positions for them
pub const HIGH_FREQUENCIES: [f64; 5] = [3.0, 5.0, 8.0, 10.0, 12.0];
const HIGH_POSITIONS: [usize; 5] = [0, 2, 3, 4, 5];
/// The fixed bandwidth (the EQP-1A's BANDWIDTH dial)
pub const BANDWIDTH: f64 = 8.5;
/// The amplifier's second-order term (1/V): 0.15 % of second harmonic at +10 dBm (3.47 V peak): a2 A / 2
const SECOND: f64 = 2.0 * 0.0015 / 3.47;
/// The output's swing (V peak: +24 dBm into 600 ohms)
const SWING: f64 = 17.4;

/// The front panel (the knobs 0 to 10)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eqh2Settings {
    /// LOW FREQUENCY: an index of the EQP-1A's 20, 30, 60, 100 cps
    pub low_frequency: usize,
    pub low_boost: f64,
    pub low_atten: f64,
    /// HIGH FREQUENCY: an index of [`HIGH_FREQUENCIES`]
    pub high_frequency: usize,
    pub high_boost: f64,
    pub high_atten: f64,
    pub in_circuit: bool,
}

impl Default for Eqh2Settings {
    fn default() -> Self {
        Self {
            low_frequency: 2,
            low_boost: 0.0,
            low_atten: 0.0,
            high_frequency: 3,
            high_boost: 0.0,
            high_atten: 0.0,
            in_circuit: true,
        }
    }
}

/// The EQP-1A's settings the EQH-2's are
pub fn as_eqp1a(s: &Eqh2Settings) -> EqP1aSettings {
    EqP1aSettings {
        low_frequency: s.low_frequency.min(3),
        low_boost: s.low_boost,
        low_atten: s.low_atten,
        high_frequency: HIGH_POSITIONS[s.high_frequency.min(4)],
        high_boost: s.high_boost,
        bandwidth: BANDWIDTH,
        atten_select: 1,
        high_atten: s.high_atten,
        in_circuit: s.in_circuit,
    }
}

/// A Pultec EQH-2 (one channel, or a pair alike)
#[derive(Debug)]
pub struct Eqh2 {
    network: EqP1a,
}

impl Eqh2 {
    /// Allocates: never on the audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let mut u = Self { network: EqP1a::new(sample_rate, unit, channels) };
        u.set(&Eqh2Settings::default());
        u
    }

    pub fn channels(&self) -> usize {
        self.network.channels()
    }

    pub fn set(&mut self, s: &Eqh2Settings) {
        self.network.set(&as_eqp1a(s));
    }

    pub fn reset(&mut self) {
        self.network.reset();
    }

    /// The response (dB) at @p f, as it plays at small levels
    pub fn response_db(&self, s: &Eqh2Settings, f: f64) -> f64 {
        self.network.response_db(&as_eqp1a(s), f)
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        self.network.process(frame);
        let volts = f64::from(VOLTS_PER_UNIT);
        for x in frame.iter_mut().take(self.channels()) {
            let v = f64::from(*x) * volts;
            // The single-ended stage: its second harmonic, then its swing
            let y = v + SECOND * v * v;
            let r = y / SWING;
            let r2 = r * r;
            let y = y / exp(log(1.0 + r2 * r2 * r2 * r2) / 8.0);
            *x = (y / volts) as f32;
        }
    }
}
