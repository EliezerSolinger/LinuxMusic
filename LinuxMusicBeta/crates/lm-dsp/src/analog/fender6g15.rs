//! The Fender 6G15 reverb unit (1961), by equations, its two halves measured from their reference circuits
//! (`spice/fender6g15-driver.cir`, `spice/fender6g15-recovery.cir`).
//!
//! - The driver (V2, the 12AT7's two stages with DWELL between them; V3, the 6K6GT, into the reverb transformer and
//!   the tank's input coil): a gain, the two couplings' first-order high-passes and a second-order low-pass (the
//!   coil's inductance reflected to the plate, resonating with the tube's capacitances near 11 kHz) fitted by least squares to the circuit's small-signal response at each of DWELL's positions, and the
//!   power tube's saturation measured on it (the coil's current against the input at 1 kHz: a tanh of the fitted
//!   ceiling) (`fender6g15_fit.rs`, made by `tests/fender6g15_fit.rs` with `LM_FIT=1`). At four times the rate (the
//!   saturation's harmonics would fold back at the rate itself).
//! - The tank: the Accutronics 4AB3C1B, a "Type 4" (two springs, a medium decay: 1.75 to 3 s; transits and the
//!   chirps' cutoff estimates), as `analog::spring`; driven by the coil's current, heard at its pickup (its EMF scaled
//!   so that 30 mA of drive, Type 4's nominal, gives a 10 mV pickup: an estimate).
//! - The recovery and the mixer: V1A (12AX7) as its measured Thevenin source (60.6 times the pickup's EMF, 34.3 k),
//!   V1B the dry signal's cathode follower (0.986, 435 ohms); the passive TONE (100 k, .01 uF, 250 pF) and MIXER
//!   (250 k) between them exactly (`analog::network`).
//!
//! Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak; the input is the guitar's or the line's.

use super::fender6g15_fit as fit;
use super::network::{Network, NetworkFilter, Part};
use super::spring::{Tank, TankSpec};
use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{pow, tan, tanh};
use crate::oversampling::{Downsampler, Upsampler};

/// The tank: two springs (Type 4)
pub const TANK: TankSpec =
    TankSpec { transits: [0.0295, 0.0375, 0.0], springs: 2, cutoff: 3800.0, decay: 2.4, dispersion: -0.6 };
/// The pickup's EMF per ampere of drive (V/A): 10 mV at 30 mA
const PICKUP: f64 = 0.010 / 0.030;
/// V1A's and V1B's Thevenin equivalents (measured on the recovery circuit)
pub const V1A: (f64, f64) = (60.64, 34_303.0);
pub const V1B: (f64, f64) = (0.986, 435.0);

/// The front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct F6g15Settings {
    /// DWELL, MIXER, TONE: 0 to 1 (the dials' 1 to 10)
    pub dwell: f64,
    pub mixer: f64,
    pub tone: f64,
}

impl Default for F6g15Settings {
    fn default() -> Self {
        Self { dwell: 0.5, mixer: 0.5, tone: 0.5 }
    }
}

/// A first-order section, bilinear, warped at its corner
#[derive(Clone, Copy, Debug, Default)]
struct FirstOrder {
    b: [f64; 2],
    a: f64,
    x: f64,
    y: f64,
}

impl FirstOrder {
    fn set(&mut self, f: f64, rate: f64, high: bool) {
        let w = 2.0 * core::f64::consts::PI * f.clamp(1.0, 0.45 * rate);
        let c = w / tan(w / (2.0 * rate));
        let a0 = c + w;
        self.b = if high { [c / a0, -c / a0] } else { [w / a0, w / a0] };
        self.a = (w - c) / a0;
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x - self.a * self.y;
        self.x = x;
        self.y = y;
        y
    }
}

/// A second-order low-pass (the cookbook's, warped at its corner), transposed direct form II
#[derive(Clone, Copy, Debug, Default)]
struct LowPass2 {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl LowPass2 {
    fn set(&mut self, f: f64, q: f64, rate: f64) {
        let w = 2.0 * core::f64::consts::PI * f.min(0.45 * rate) / rate;
        let alpha = crate::math::sin(w) / (2.0 * q);
        let c = crate::math::cos(w);
        let a0 = 1.0 + alpha;
        self.b = [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0];
        self.a = [-2.0 * c / a0, (1.0 - alpha) / a0];
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The driver's fit at DWELL @p x: (gain in A/V, high-pass, high-pass, the low-pass's corner and Q)
pub fn driver(x: f64) -> (f64, f64, f64, f64, f64) {
    let p = x.clamp(0.0, 1.0) * 10.0;
    let i = (p as usize).min(9);
    let f = p - i as f64;
    let (a, b) = (fit::DRIVER[i], fit::DRIVER[i + 1]);
    let lin = |u: f64, v: f64| u + f * (v - u);
    let log = |u: f64, v: f64| u * pow(v / u, f);
    (lin(a.0, b.0), log(a.1, b.1), log(a.2, b.2), log(a.3, b.3), log(a.4, b.4))
}

/// The mixer's networks: the wet path (V1A's source to the wiper, V1B's shorted) and the dry one
pub fn mixer_networks(s: &F6g15Settings, wet: &mut Network, dry: &mut Network) {
    for (n, wet_side) in [(wet, true), (dry, false)] {
        // Nodes: 1 the source, 2 V1A's plate, 3 TONE's top, 4 its wiper, 5 its bottom, 6 MIXER's wet end, 7 the
        // wiper (the output), 8 the dry end, 9 V1B's cathode
        n.clear();
        let (a, b) = if wet_side { (1, 0) } else { (0, 1) };
        // (the idle source is ground: superposition)
        let wet_src = if a == 1 { 1 } else { 10 };
        let dry_src = if b == 1 { 1 } else { 10 };
        n.add(wet_src, 2, Part::R(V1A.1));
        n.add(2, 3, Part::C(0.1e-6));
        n.add(3, 0, Part::R(10e6));
        n.add(3, 4, Part::R((100e3 * (1.0 - s.tone)).max(1.0)));
        n.add(4, 5, Part::R((100e3 * s.tone).max(1.0)));
        n.add(5, 0, Part::C(0.01e-6));
        n.add(4, 6, Part::C(250e-12));
        n.add(6, 7, Part::R((250e3 * (1.0 - s.mixer)).max(1.0)));
        n.add(7, 8, Part::R((250e3 * s.mixer).max(1.0)));
        n.add(7, 0, Part::R(1e6));
        n.add(dry_src, 9, Part::R(V1B.1));
        n.add(9, 8, Part::C(0.1e-6));
        n.add(10, 0, Part::R(1e-3));
    }
}

/// A 6G15 (mono, as the unit)
#[derive(Debug)]
pub struct F6g15 {
    rate: f64,
    pre: [FirstOrder; 2],
    coil: LowPass2,
    gain: f64,
    tank: Tank,
    wet: NetworkFilter,
    dry: NetworkFilter,
    nets: (Network, Network),
    settings: Option<F6g15Settings>,
    /// The coil's current's peak since the last read (A)
    drive: f64,
    up: Upsampler<2>,
    down: Downsampler<2>,
    /// The low-latency mode's pair, one stage (2x)
    up_low: Upsampler<1>,
    down_low: Downsampler<1>,
    low_latency: bool,
}

impl F6g15 {
    /// Allocates: never on the audio thread
    pub fn new(sample_rate: f64) -> Self {
        Self::with_low_latency(sample_rate, false)
    }

    /// The low-latency mode runs the driver at 2x instead of 4x (one half-band stage: half the saturation's solves and
    /// the filters, a shorter delay on the wet path, more aliasing of the power tube's tanh) and its spring tank is the
    /// light one (half of the dispersion stages, [`Tank::light`]); the dry path is straight in both modes
    pub fn with_low_latency(sample_rate: f64, low_latency: bool) -> Self {
        let mut u = Self {
            rate: sample_rate,
            pre: [FirstOrder::default(); 2],
            coil: LowPass2::default(),
            gain: 0.0,
            tank: if low_latency { Tank::light(&TANK, sample_rate) } else { Tank::new(&TANK, sample_rate) },
            wet: NetworkFilter::new(sample_rate),
            dry: NetworkFilter::new(sample_rate),
            nets: (Network::new(11, 1, 7), Network::new(11, 1, 7)),
            settings: None,
            drive: 0.0,
            up: Upsampler::new(sample_rate as f32),
            down: Downsampler::new(sample_rate as f32),
            up_low: Upsampler::new(sample_rate as f32),
            down_low: Downsampler::new(sample_rate as f32),
            low_latency,
        };
        u.set(&F6g15Settings::default());
        u
    }

    pub fn set(&mut self, s: &F6g15Settings) {
        if self.settings.as_ref() == Some(s) {
            return;
        }
        let (g, h1, h2, l1, l2) = driver(s.dwell);
        let fast = if self.low_latency { 2.0 } else { 4.0 } * self.rate;
        self.gain = g;
        self.pre[0].set(h1, fast, true);
        self.pre[1].set(h2, fast, true);
        self.coil.set(l1, l2, fast);
        let (wet, dry) = (&mut self.nets.0, &mut self.nets.1);
        mixer_networks(s, wet, dry);
        self.wet.set(wet);
        self.dry.set(dry);
        self.settings = Some(*s);
    }

    pub fn reset(&mut self) {
        self.pre.iter_mut().for_each(|f| {
            f.x = 0.0;
            f.y = 0.0;
        });
        self.coil.z = [0.0; 2];
        self.tank.clear();
        self.up.reset();
        self.down.reset();
        self.up_low.reset();
        self.down_low.reset();
        self.wet.reset();
        self.dry.reset();
    }

    /// The tank's drive since the last call (the coil's peak current, A)
    pub fn take_drive(&mut self) -> f64 {
        std::mem::take(&mut self.drive)
    }

    /// The coil's current for an input of @p volts (the driver's equations), before the coil's own low-pass
    #[inline]
    fn drive_current(&mut self, volts: f64) -> f64 {
        let v = self.pre[0].run(volts);
        let v = self.pre[1].run(v);
        fit::SATURATION * tanh(self.gain * v / fit::SATURATION)
    }

    /// One sample, in place
    #[inline]
    pub fn process(&mut self, x: &mut f32) {
        let volts = f64::from(VOLTS_PER_UNIT);
        let input = f64::from(*x) * volts;
        // The driver at four times the rate (in amperes per volt: the oversamplers carry it as a sample)
        let mut buffer = [0.0f32; 8];
        let os = if self.low_latency { 2 } else { 4 };
        if self.low_latency {
            self.up_low.process(&mut buffer, *x);
        } else {
            self.up.process(&mut buffer, *x);
        }
        for v in buffer.iter_mut().take(os) {
            let i = self.drive_current(f64::from(*v) * volts);
            *v = self.coil.run(i) as f32;
        }
        let current = f64::from(if self.low_latency { self.down_low.process(&mut buffer) } else { self.down.process(&mut buffer) });
        self.drive = self.drive.max(current.abs());
        let pickup = PICKUP * self.tank.run(current);
        let y = self.wet.process(V1A.0 * pickup) + self.dry.process(V1B.0 * input);
        *x = (y / volts) as f32;
    }

    /// The driver's response (the coil's current per input volt) at @p f, small signal
    pub fn driver_magnitude(&self, f: f64) -> f64 {
        let s = self.settings.unwrap_or_default();
        let (g, h1, h2, l1, l2) = driver(s.dwell);
        let hp = |c: f64| f / (f * f + c * c).sqrt();
        let x = f / l1;
        let lp = 1.0 / ((1.0 - x * x) * (1.0 - x * x) + (x / l2) * (x / l2)).sqrt();
        g * hp(h1) * hp(h2) * lp
    }
}
