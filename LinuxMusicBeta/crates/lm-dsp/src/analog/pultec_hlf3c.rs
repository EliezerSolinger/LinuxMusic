//! The Pultec HLF-3C program filter, by equations: a passive unit, its two filters LC sections between 600 ohm lines.
//! Its schematic (J. Erland's reverse-engineering, on gyraf.dk) could not be read here; what is known of it: both
//! filters Butterworth "T" sections designed for 500 ohms (GroupDIY), terminated in 600 ohms, the low cut's inductor
//! tapped from about 20 to 800 mH and the high cut's two series inductors from about 6.5 to 80 mH, LOW CUT at OFF, 50,
//! 80, 100, 150, 250, 500, 750, 1000, 1500, 2000 cps and HIGH CUT at 15, 12, 10, 8, 6, 5, 4, 3, 2, 1.5 kcs and OFF.
//!
//! So each position's parts from the third-order Butterworth prototype at 500 ohms (the low cut: two series
//! capacitors 1 / (R w), the shunt inductor R / (2 w), which gives the 800 and 20 mH quoted at 50 and 2000 cps; the
//! high cut: two series inductors R / w, the shunt capacitor 2 / (R w)), their inductors' resistances 50 ohms per
//! root henry (a deduction); between a 600 ohm source and a 600 ohm load, as the unit was used (the 6 dB of the
//! divider are its insertion loss). Some sources give these filters 12 dB/octave; the "T" sections the schematic's
//! readers describe, and the inductances quoted, are third order: 18. The network's transfer function exactly
//! (`analog::network`), at twice the rate.
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak; the input is the source's voltage.

use super::network::{MAX_BIQUADS, Network, Part};
use super::sections::Cascade;
use crate::filters::Biquad;
use crate::oversampling::{Downsampler, Upsampler};

/// LOW CUT (cps) and HIGH CUT (cps): 0 is OFF
pub const LOW_CUT: [f64; 11] = [0.0, 50.0, 80.0, 100.0, 150.0, 250.0, 500.0, 750.0, 1000.0, 1500.0, 2000.0];
pub const HIGH_CUT: [f64; 11] = [15e3, 12e3, 10e3, 8e3, 6e3, 5e3, 4e3, 3e3, 2e3, 1.5e3, 0.0];
/// The sections' design impedance and the lines'
pub const DESIGN: f64 = 500.0;
pub const LINE: f64 = 600.0;

/// The front panel: the two selectors' positions
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hlf3cSettings {
    pub low_cut: usize,
    pub high_cut: usize,
}

impl Default for Hlf3cSettings {
    fn default() -> Self {
        Self { low_cut: 0, high_cut: 10 }
    }
}

/// An inductor's own resistance (ohms)
fn dcr(henries: f64) -> f64 {
    50.0 * henries.sqrt()
}

/// The network at @p s, its parts a little off by @p parts (the unit's capacitors and inductors: factors)
pub fn network(s: &Hlf3cSettings, parts: [f64; 2], n: &mut Network) {
    const IN: usize = 1;
    const A: usize = 2;
    const H: usize = 3;
    const B: usize = 4;
    const L1: usize = 5;
    const L2: usize = 6;
    const OUT: usize = 7;
    n.clear();
    n.add(IN, A, Part::R(LINE));
    let low = LOW_CUT[s.low_cut.min(10)];
    if low > 0.0 {
        let w = 2.0 * core::f64::consts::PI * low;
        let (c, l) = (parts[0] / (DESIGN * w), parts[1] * DESIGN / (2.0 * w));
        n.add(A, H, Part::C(c));
        n.add(H, 8, Part::L(l));
        n.add(8, 0, Part::R(dcr(l)));
        n.add(H, B, Part::C(c));
    } else {
        n.add(A, B, Part::R(0.01));
    }
    let high = HIGH_CUT[s.high_cut.min(10)];
    if high > 0.0 {
        let w = 2.0 * core::f64::consts::PI * high;
        let (l, c) = (parts[1] * DESIGN / w, parts[0] * 2.0 / (DESIGN * w));
        n.add(B, 9, Part::L(l));
        n.add(9, L1, Part::R(dcr(l)));
        n.add(L1, 0, Part::C(c));
        n.add(L1, L2, Part::L(l));
        n.add(L2, OUT, Part::R(dcr(l)));
    } else {
        n.add(B, OUT, Part::R(0.01));
    }
    n.add(OUT, 0, Part::R(LINE));
}

/// The network's nodes, input and output
pub const NETWORK_SHAPE: (usize, usize, usize) = (10, 1, 7);

/// A Pultec HLF-3C (one channel, or a pair alike)
#[derive(Debug)]
pub struct Hlf3c {
    rate: f64,
    network: Network,
    cascades: Vec<Cascade>,
    up: Vec<Upsampler<1>>,
    down: Vec<Downsampler<1>>,
    parts: [f64; 2],
    settings: Option<Hlf3cSettings>,
}

impl Hlf3c {
    /// @p channels (1 or 2) whose seed is @p unit (`None`: the reference unit). Allocates: never on the audio thread
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let n = channels.clamp(1, 2);
        let parts = match unit {
            Some(seed) => {
                let draw = |k: u64| {
                    let mut z = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
                    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
                };
                // (the capacitors' and the inductors' 5 %)
                [1.0 + 0.05 * draw(1), 1.0 + 0.05 * draw(2)]
            }
            None => [1.0; 2],
        };
        let (nodes, input, output) = NETWORK_SHAPE;
        let rate = sample_rate as f32;
        let mut u = Self {
            rate: 2.0 * sample_rate,
            network: Network::new(nodes, input, output),
            cascades: (0..n).map(|_| Cascade::new(MAX_BIQUADS)).collect(),
            up: (0..n).map(|_| Upsampler::new(rate)).collect(),
            down: (0..n).map(|_| Downsampler::new(rate)).collect(),
            parts,
            settings: None,
        };
        u.set(&Hlf3cSettings::default());
        u
    }

    pub fn channels(&self) -> usize {
        self.cascades.len()
    }

    /// The network's response (dB) at @p f with @p s, exactly (the continuous network)
    pub fn response_db(&self, s: &Hlf3cSettings, f: f64) -> f64 {
        let mut n = self.network.clone();
        network(s, self.parts, &mut n);
        let (re, im) = n.response(f);
        10.0 * crate::math::log10(re * re + im * im)
    }

    pub fn set(&mut self, s: &Hlf3cSettings) {
        if self.settings.as_ref() == Some(s) {
            return;
        }
        network(s, self.parts, &mut self.network);
        let (b, count) = self.network.biquads(self.rate);
        for cascade in &mut self.cascades {
            // A new position is a new network (the rotary switches break it and make another): the old sections'
            // state means nothing to the new ones
            cascade.reset();
            for i in 0..MAX_BIQUADS {
                cascade.set(i, if i < count { b[i] } else { Biquad::IDENTITY });
            }
        }
        self.settings = Some(*s);
    }

    pub fn reset(&mut self) {
        self.cascades.iter_mut().for_each(Cascade::reset);
    }

    /// One sample of each channel, in place
    #[inline]
    pub fn process(&mut self, frame: &mut [f32]) {
        for (c, x) in frame.iter_mut().enumerate().take(self.cascades.len()) {
            let mut buffer = [0.0f32; 8];
            self.up[c].process(&mut buffer, *x);
            for v in buffer.iter_mut().take(2) {
                *v = self.cascades[c].process(f64::from(*v)) as f32;
            }
            *x = self.down[c].process(&mut buffer);
        }
    }
}
