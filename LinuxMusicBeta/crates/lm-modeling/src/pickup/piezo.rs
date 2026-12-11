//! The piezo pickup (docs/pickup-simulation.md 3): charge proportional to force, so it reads the strings' bridge
//! force; a mounting resonance (the saddle and bridge slot), the element's capacitance into the preamp's input
//! impedance (a high-pass at `1/(2 pi R C)`, solved as a network), and the onboard EQ (bass shelf, the "quack"
//! notch, treble roll-off).
//!
//! The piezo reads each string's bridge force ([`PickupInput::bridge_force`]) and nothing else: it does not look at
//! the taps, the velocity or the horizontal motion, which a magnetic pickup needs (a bridge force has no position).

use super::biquad::Biquad;
use super::magnetic::MAX_STRINGS;
use crate::rate::SampleRate;
use crate::stage::{Pickup, PickupInput, Stage};
use lm_dsp::analog::network::{Network, NetworkFilter, Part};

/// One mounting resonance: a peak at `hz` of quality `q` and `gain_db`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PiezoMount {
    /// Centre, Hz.
    pub hz: f32,
    /// Quality.
    pub q: f32,
    /// Peak height, dB (0: none).
    pub gain_db: f32,
}

/// The onboard EQ: a bass shelf, a notch and a treble roll-off (0 dB / 0 Hz disables each).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PiezoEq {
    /// Bass shelf corner, Hz.
    pub bass_hz: f32,
    /// Bass shelf gain, dB.
    pub bass_db: f32,
    /// Quack notch centre, Hz.
    pub notch_hz: f32,
    /// Notch Q.
    pub notch_q: f32,
    /// Notch depth, dB (negative).
    pub notch_db: f32,
    /// Treble roll-off (second-order low-pass) corner, Hz (0: none).
    pub lowpass_hz: f32,
}

impl PiezoEq {
    /// Flat.
    pub const FLAT: Self =
        Self { bass_hz: 100.0, bass_db: 0.0, notch_hz: 1000.0, notch_q: 2.0, notch_db: 0.0, lowpass_hz: 0.0 };
}

/// The constants of a piezo pickup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PiezoParams {
    /// Strings read.
    pub n_strings: u8,
    /// Weight of each string's bridge force (per-saddle element sensitivity).
    pub weights: [f32; MAX_STRINGS],
    /// Volts per newton at the element's open-circuit terminals.
    pub sens_v_per_n: f32,
    /// Element capacitance, farads (hundreds of pF to a few nF).
    pub c_p_f: f32,
    /// Two mounting resonances.
    pub mount: [PiezoMount; 2],
    /// Input resistance of the preamp, ohms.
    pub preamp_in_ohm: f32,
    /// Cable and input capacitance across the preamp input, farads.
    pub c_load_f: f32,
    /// Onboard EQ.
    pub eq: PiezoEq,
}

/// The piezo stage.
#[derive(Clone, Debug)]
pub struct PiezoPickup {
    rate: f64,
    p: PiezoParams,
    mount: [Biquad; 2],
    bass: Biquad,
    notch: Biquad,
    lp: Biquad,
    net: NetworkFilter,
}

impl PiezoPickup {
    fn network(p: &PiezoParams) -> Network {
        let mut n = Network::new(3, 1, 2);
        n.add(1, 2, Part::C(f64::from(p.c_p_f).max(1e-13)));
        n.add(2, 0, Part::R(f64::from(p.preamp_in_ohm).max(1.0)));
        if p.c_load_f > 0.0 {
            n.add(2, 0, Part::C(f64::from(p.c_load_f)));
        }
        n
    }

    fn design(&mut self) {
        let r = self.rate;
        let p = &self.p;
        for (b, m) in self.mount.iter_mut().zip(p.mount) {
            if m.gain_db != 0.0 {
                b.set_peak(f64::from(m.hz), f64::from(m.q), f64::from(m.gain_db), r);
            } else {
                *b = Biquad::identity();
            }
        }
        self.bass.set_low_shelf(f64::from(p.eq.bass_hz), f64::from(p.eq.bass_db), r);
        self.notch.set_peak(f64::from(p.eq.notch_hz), f64::from(p.eq.notch_q), f64::from(p.eq.notch_db), r);
        if p.eq.lowpass_hz > 0.0 {
            self.lp.set_low_pass(f64::from(p.eq.lowpass_hz), 0.707, r);
        } else {
            self.lp = Biquad::identity();
        }
        self.net.set(&Self::network(p));
    }

    /// The electrical high-pass's magnitude at `f` (the network alone, the closed form).
    pub fn electrical_response(&self, f: f64) -> f64 {
        let (re, im) = Self::network(&self.p).response(f);
        libm::sqrt(re * re + im * im)
    }
}

impl Stage for PiezoPickup {
    type Params = PiezoParams;

    fn new(p: &PiezoParams, rate: SampleRate) -> Self {
        let mut s = Self {
            rate: rate.hz_f64(),
            p: *p,
            mount: [Biquad::identity(); 2],
            bass: Biquad::identity(),
            notch: Biquad::identity(),
            lp: Biquad::identity(),
            net: NetworkFilter::new(rate.hz_f64()),
        };
        s.design();
        s
    }

    fn retune(&mut self, p: &PiezoParams, rate: SampleRate) {
        self.rate = rate.hz_f64();
        self.p = *p;
        self.design();
    }

    fn reset(&mut self) {
        for b in &mut self.mount {
            b.reset();
        }
        self.bass.reset();
        self.notch.reset();
        self.lp.reset();
        self.net.reset();
    }
}

impl Pickup for PiezoPickup {
    fn tick(&mut self, string_motion: &[PickupInput]) -> f32 {
        let mut f = 0.0;
        for (s, inp) in string_motion.iter().enumerate().take((self.p.n_strings as usize).min(MAX_STRINGS)) {
            f += f64::from(self.p.weights[s]) * f64::from(inp.bridge_force);
        }
        f *= f64::from(self.p.sens_v_per_n);
        for b in &mut self.mount {
            f = b.process(f);
        }
        let mut y = self.net.process(f);
        y = self.lp.process(self.notch.process(self.bass.process(y)));
        if y.is_finite() {
            crate::numeric::silence_floor(y as f32)
        } else {
            self.reset();
            0.0
        }
    }
}
