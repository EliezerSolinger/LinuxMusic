//! The radiation hand-off to the acoustic stage (docs 4.11, 4.13): what leaves the body is the pressure each zone
//! radiates, not its surface velocity. A zone radiates with an efficiency that falls toward low frequency (a
//! small source is a poor radiator below its size in wavelengths; a plate is a dipole below its coincidence
//! frequency), here a first-order high-pass at `hp_hz` per zone, and a level. The zone array (`MAX_ZONES`) then goes
//! to the acoustic stage, which places the zones in front of the microphones (`lm-microfones`).

use crate::rate::{MAX_ZONES, SampleRate};
use crate::stage::{Body, Stage};
use libm::exp;

/// Parameters of [`Radiated`]: the inner body's block plus per-zone radiation.
#[derive(Clone, Copy, Debug)]
pub struct RadiatedParams<BP: Copy> {
    /// The wrapped body's parameters.
    pub inner: BP,
    /// Level of each zone (linear).
    pub gain: [f32; MAX_ZONES],
    /// Radiation corner of each zone, Hz (0 = radiates at all frequencies).
    pub hp_hz: [f32; MAX_ZONES],
}

impl<BP: Copy> RadiatedParams<BP> {
    /// Unit gain, no radiation roll-off.
    pub fn flat(inner: BP) -> Self {
        Self { inner, gain: [1.0; MAX_ZONES], hp_hz: [0.0; MAX_ZONES] }
    }
}

/// A body followed by the radiation of its zones.
#[derive(Debug)]
pub struct Radiated<B: Body> {
    inner: B,
    fs: f64,
    gain: [f32; MAX_ZONES],
    pole: [f32; MAX_ZONES],
    hp_on: [bool; MAX_ZONES],
    lp: [f32; MAX_ZONES],
}

impl<B: Body> Radiated<B> {
    fn design(&mut self, gain: &[f32; MAX_ZONES], hp: &[f32; MAX_ZONES]) {
        self.gain = *gain;
        for z in 0..MAX_ZONES {
            let fc = f64::from(hp[z]);
            self.hp_on[z] = fc > 0.0 && fc < 0.5 * self.fs;
            self.pole[z] = if self.hp_on[z] { exp(-core::f64::consts::TAU * fc / self.fs) as f32 } else { 0.0 };
        }
    }

    /// The wrapped body.
    pub fn inner_mut(&mut self) -> &mut B {
        &mut self.inner
    }
}

impl<B: Body> Stage for Radiated<B> {
    type Params = RadiatedParams<B::Params>;

    fn new(p: &Self::Params, rate: SampleRate) -> Self {
        let mut r = Self {
            inner: B::new(&p.inner, rate),
            fs: rate.hz_f64(),
            gain: [1.0; MAX_ZONES],
            pole: [0.0; MAX_ZONES],
            hp_on: [false; MAX_ZONES],
            lp: [0.0; MAX_ZONES],
        };
        r.design(&p.gain, &p.hp_hz);
        r
    }

    fn retune(&mut self, p: &Self::Params, rate: SampleRate) {
        self.fs = rate.hz_f64();
        self.inner.retune(&p.inner, rate);
        self.design(&p.gain, &p.hp_hz);
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.lp = [0.0; MAX_ZONES];
    }
}

impl<B: Body> Body for Radiated<B> {
    const ZONES: usize = B::ZONES;

    fn tick(&mut self, bridge: f32, out: &mut [f32; MAX_ZONES]) {
        self.inner.tick(bridge, out);
        for z in 0..B::ZONES.min(MAX_ZONES) {
            let x = out[z];
            // one-pole low-pass tracked, subtracted: a first-order high-pass of gain at most 1
            let lp = (1.0 - self.pole[z]) * x + self.pole[z] * self.lp[z];
            self.lp[z] = crate::numeric::flush(lp);
            out[z] = if self.hp_on[z] { (x - lp) * self.gain[z] } else { x * self.gain[z] };
        }
    }

    fn process_block(&mut self, bridge: &[f32], out: &mut [[f32; MAX_ZONES]]) {
        for (b, o) in bridge.iter().zip(out.iter_mut()) {
            self.tick(*b, o);
        }
    }
}
