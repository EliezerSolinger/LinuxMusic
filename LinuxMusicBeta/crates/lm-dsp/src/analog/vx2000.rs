//! The Behringer ULTRAVOICE VX2000 voice processor, by equations. Behringer published neither its schematic nor (in
//! a form reachable here) its specifications: its controls' ranges are its panel's markings; how each section works
//! inside (ratios, times, the equalizer's shapes, the tube emulation's curve) are estimates, written down where used.
//!
//! In the panel's order: the DISCRETE VINTAGE INPUT (GAIN 10 to 60 dB for a microphone, -12 to +12 for a line; the LO
//! CUT, a second-order high-pass from 15 to 380 Hz; the phase inverter; its 4580 op-amps' swing, +21 dBu); the
//! true-RMS EXPANDER (THRESHOLD -40 to +10 dB, DEPTH to 1:4, GATE 1:20); the TUBE EMULATION (DRIVE: an asymmetric
//! saturation, even harmonics first, on the band over TUNING, 800 Hz to 8.2 kHz, or on all of it with FULL BW); the
//! OPTO COMPRESSOR (THRESHOLD -25 to +10 dB, 3:1 with a soft knee or HARD RATIO 10:1, an optical cell's attack, 10 ms
//! or FAST 1 ms, and two-stage release, RELEASE 60 ms to 1.5 s; OUTPUT 0 to +20 dB; the ENHANCER, a high shelf raised
//! with the gain reduction, NORM to BRIGHT); the VOICE-OPTIMIZED EQ (WARMTH -12 to +8 dB at TUNING, 130 to 720 Hz;
//! PRESENCE -12 to +8 dB at 3.5 kHz, ABSENCE turning it into a narrow cut; BREATH -8 to +8 dB, a shelf at 10 kHz); the
//! OPTO DE-ESSER (THRESHOLD -20 to +5 dB, CUT FREQ 2.7 to 12 kHz: a high shelf there pulled down while that band is
//! loud); the
//! MASTER FADER (-inf to +10 dB).
//!
//! The levels in dB of the panel are dBu. Levels are the desk's: a sample of 1 is [`VOLTS_PER_UNIT`] volts peak.

use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{cos, exp, log10, pow, sin, tanh};

/// The op-amps' swing (V peak: +21 dBu)
const SWING: f64 = 12.3;
/// The average of a rectified 0 dBu sine (V): the averaging detectors' 0 dB
const AVERAGE_0DBU: f64 = 0.7746 * core::f64::consts::SQRT_2 * 2.0 / core::f64::consts::PI;

/// The front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vx2000Settings {
    /// GAIN (dB): 10–60 with a microphone, -12–+12 with LINE
    pub gain_db: f64,
    pub line: bool,
    pub lo_cut: bool,
    pub lo_cut_hz: f64,
    pub invert: bool,
    pub expander: bool,
    pub exp_threshold: f64,
    /// DEPTH 0–1
    pub exp_depth: f64,
    pub gate: bool,
    pub tube: bool,
    /// DRIVE 0 (cold) – 1 (hot)
    pub drive: f64,
    pub tube_hz: f64,
    pub full_bw: bool,
    pub compressor: bool,
    pub threshold: f64,
    pub fast: bool,
    pub hard: bool,
    /// RELEASE 0 (fast) – 1 (slow)
    pub release: f64,
    pub output_db: f64,
    /// ENHANCER 0 (norm) – 1 (bright)
    pub enhancer: f64,
    pub eq: bool,
    pub eq_hz: f64,
    pub warmth: f64,
    pub presence: f64,
    pub breath: f64,
    pub absence: bool,
    pub deesser: bool,
    pub de_threshold: f64,
    pub de_hz: f64,
    /// MASTER FADER (dB; at -60 and under, off)
    pub master_db: f64,
}

impl Default for Vx2000Settings {
    fn default() -> Self {
        Self {
            gain_db: 0.0,
            line: true,
            lo_cut: false,
            lo_cut_hz: 65.0,
            invert: false,
            expander: false,
            exp_threshold: -30.0,
            exp_depth: 0.5,
            gate: false,
            tube: false,
            drive: 0.5,
            tube_hz: 2200.0,
            full_bw: false,
            compressor: false,
            threshold: -5.0,
            fast: false,
            hard: false,
            release: 0.5,
            output_db: 0.0,
            enhancer: 0.0,
            eq: false,
            eq_hz: 330.0,
            warmth: 0.0,
            presence: 0.0,
            breath: 0.0,
            absence: false,
            deesser: false,
            de_threshold: -10.0,
            de_hz: 6200.0,
            master_db: 0.0,
        }
    }
}

/// A biquad (the cookbook's), transposed direct form II
#[derive(Clone, Copy, Debug)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Default for Biquad {
    fn default() -> Self {
        Self { b: [1.0, 0.0, 0.0], a: [0.0, 0.0], z: [0.0; 2] }
    }
}

#[derive(Clone, Copy)]
enum Shape {
    HighPass,
    Peak(f64),
    HighShelf(f64),
}

impl Biquad {
    fn set(&mut self, shape: Shape, f: f64, q: f64, rate: f64) {
        let w = 2.0 * core::f64::consts::PI * f.clamp(5.0, 0.45 * rate) / rate;
        let (sn, c) = (sin(w), cos(w));
        let alpha = sn / (2.0 * q);
        let (b, a) = match shape {
            Shape::HighPass => ([(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0], [1.0 + alpha, -2.0 * c, 1.0 - alpha]),
            Shape::Peak(g) => {
                let a = pow(10.0, g / 40.0);
                ([1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a])
            }
            Shape::HighShelf(g) => {
                let a = pow(10.0, g / 40.0);
                let k = 2.0 * a.sqrt() * alpha;
                (
                    [
                        a * ((a + 1.0) + (a - 1.0) * c + k),
                        -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                        a * ((a + 1.0) + (a - 1.0) * c - k),
                    ],
                    [(a + 1.0) - (a - 1.0) * c + k, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - k],
                )
            }
        };
        self.b = [b[0] / a[0], b[1] / a[0], b[2] / a[0]];
        self.a = [a[1] / a[0], a[2] / a[0]];
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// What the LEDs read (since the last call)
#[derive(Clone, Copy, Debug, Default)]
pub struct Vx2000Meters {
    /// The input's and the tube's SIG and CLIP
    pub input_sig: bool,
    pub input_clip: bool,
    pub tube_sig: bool,
    pub tube_clip: bool,
    /// The expander's and the compressor's gain reduction (dB, most)
    pub expander_gr: f64,
    pub compressor_gr: f64,
    pub deesser_active: bool,
    /// The output's level (dBu, peak as a sine's rms)
    pub output_dbu: f64,
}

/// A VX2000 (one channel: the unit is mono)
#[derive(Debug)]
pub struct Vx2000 {
    rate: f64,
    settings: Vx2000Settings,
    lo_cut: [Biquad; 2],
    exp_rms: f64,
    /// The expander's gain reduction (dB)
    exp_gain: f64,
    tube_split: Biquad,
    comp_env: f64,
    /// The optical cell's two stages (dB of reduction): the quick and the slow memory
    opto: [f64; 2],
    enhance: Biquad,
    /// The ENHANCER's lift the shelf was last set for (dB)
    lift: f64,
    warmth: Biquad,
    presence: Biquad,
    breath: Biquad,
    de_split: Biquad,
    de_env: f64,
    /// The de-esser's reduction (dB), the shelf's set for, the shelf
    de_gain: f64,
    de_set: f64,
    de_shelf: Biquad,
    meters: Vx2000Meters,
    peak: f64,
}

/// An op-amp's swing: linear to near its rails, then flat
#[inline]
fn rails(v: f64) -> f64 {
    let r = v / SWING;
    let r2 = r * r;
    v / exp(crate::math::log(1.0 + r2 * r2 * r2 * r2) / 8.0)
}

fn db(x: f64) -> f64 {
    20.0 * log10(x.max(1e-12))
}

fn from_db(x: f64) -> f64 {
    pow(10.0, x / 20.0)
}

impl Vx2000 {
    pub fn new(sample_rate: f64) -> Self {
        let mut u = Self {
            rate: sample_rate,
            settings: Vx2000Settings { gain_db: f64::NAN, ..Default::default() },
            lo_cut: [Biquad::default(); 2],
            exp_rms: 0.0,
            exp_gain: 0.0,
            tube_split: Biquad::default(),
            comp_env: 0.0,
            opto: [0.0; 2],
            enhance: Biquad::default(),
            lift: 0.0,
            warmth: Biquad::default(),
            presence: Biquad::default(),
            breath: Biquad::default(),
            de_split: Biquad::default(),
            de_env: 0.0,
            de_gain: 0.0,
            de_set: 0.0,
            de_shelf: Biquad::default(),
            meters: Vx2000Meters { output_dbu: -100.0, ..Default::default() },
            peak: 0.0,
        };
        u.set(&Vx2000Settings::default());
        u
    }

    pub fn set(&mut self, s: &Vx2000Settings) {
        if *s == self.settings {
            return;
        }
        let r = self.rate;
        // The LO CUT: second order, Butterworth
        self.lo_cut[0].set(Shape::HighPass, s.lo_cut_hz, core::f64::consts::FRAC_1_SQRT_2, r);
        self.tube_split.set(Shape::HighPass, s.tube_hz, core::f64::consts::FRAC_1_SQRT_2, r);
        self.warmth.set(Shape::Peak(s.warmth), s.eq_hz, 0.7, r);
        // ABSENCE: PRESENCE's amount as a narrow cut
        let presence = if s.absence { Shape::Peak(-s.presence.abs()) } else { Shape::Peak(s.presence) };
        self.presence.set(presence, 3500.0, if s.absence { 3.0 } else { 0.9 }, r);
        self.breath.set(Shape::HighShelf(s.breath), 10_000.0, 0.7, r);
        self.de_split.set(Shape::HighPass, s.de_hz, core::f64::consts::FRAC_1_SQRT_2, r);
        self.settings = *s;
    }

    pub fn reset(&mut self) {
        let s = self.settings;
        *self = Self::new(self.rate);
        self.set(&s);
    }

    pub fn take_meters(&mut self) -> Vx2000Meters {
        self.meters.output_dbu = db(self.peak / core::f64::consts::SQRT_2 / 0.7746);
        self.peak = 0.0;
        std::mem::replace(&mut self.meters, Vx2000Meters { output_dbu: -100.0, ..Default::default() })
    }

    /// One sample, in place
    #[inline]
    pub fn process(&mut self, x: &mut f32) {
        let s = self.settings;
        let r = self.rate;
        let k = |t: f64| 1.0 - exp(-1.0 / (t * r));
        let volts = f64::from(VOLTS_PER_UNIT);
        let mut v = f64::from(*x) * volts;
        // The input: its gain, the swing, the LO CUT, the phase
        v *= from_db(s.gain_db);
        self.meters.input_sig |= v.abs() > 0.05;
        self.meters.input_clip |= v.abs() > 0.9 * SWING;
        v = rails(v);
        if s.lo_cut {
            v = self.lo_cut[0].run(v);
        }
        if s.invert {
            v = -v;
        }
        // The expander: true RMS (5 ms), the gain toward its law (opening in 1 ms, closing in 100 ms)
        if s.expander {
            self.exp_rms += k(0.005) * (v * v - self.exp_rms);
            let level = 10.0 * log10((self.exp_rms / (0.7746 * 0.7746)).max(1e-14));
            let ratio = if s.gate { 20.0 } else { 1.0 + 3.0 * s.exp_depth.clamp(0.0, 1.0) };
            let under = (s.exp_threshold - level).max(0.0);
            // (the gain reduction in dB: it opens in 1 ms and closes over 100 ms)
            let target = (under * (ratio - 1.0)).min(60.0);
            let t = if target < self.exp_gain { 0.001 } else { 0.1 };
            self.exp_gain += k(t) * (target - self.exp_gain);
            self.meters.expander_gr = self.meters.expander_gr.max(self.exp_gain);
            v *= from_db(-self.exp_gain);
        }
        // The tube: the band over TUNING (or all of it) saturated, asymmetric
        if s.tube {
            let band = if s.full_bw { v } else { self.tube_split.run(v) };
            let d = 0.2 + 4.0 * s.drive.clamp(0.0, 1.0);
            let shaped = (tanh(d * (band / SWING + 0.15)) - tanh(d * 0.15)) / d * SWING;
            v += shaped - band;
            self.meters.tube_sig |= v.abs() > 0.05;
            self.meters.tube_clip |= band.abs() * d > 0.9 * SWING;
        }
        // The compressor: an optical cell (its gain reduction in two stages), the law over THRESHOLD
        if s.compressor {
            let attack = if s.fast { 0.001 } else { 0.010 };
            self.comp_env += k(0.003) * (v.abs() - self.comp_env);
            let level = db(self.comp_env / AVERAGE_0DBU);
            let over = level - s.threshold;
            let gr = if s.hard {
                over.max(0.0) * (1.0 - 1.0 / 10.0)
            } else {
                // (3:1, a 10 dB soft knee)
                let knee = 10.0;
                let slope = 1.0 - 1.0 / 3.0;
                if over <= -knee / 2.0 {
                    0.0
                } else if over >= knee / 2.0 {
                    slope * over
                } else {
                    slope * (over + knee / 2.0) * (over + knee / 2.0) / (2.0 * knee)
                }
            };
            let release = 0.06 * pow(25.0, s.release.clamp(0.0, 1.0));
            for (stage, slow) in self.opto.iter_mut().zip([1.0, 4.0]) {
                let t = if gr > *stage { attack } else { release * slow };
                *stage += k(t) * (gr - *stage);
            }
            let reduction = 0.7 * self.opto[0] + 0.3 * self.opto[1];
            self.meters.compressor_gr = self.meters.compressor_gr.max(reduction);
            v *= from_db(s.output_db - reduction);
            // The ENHANCER: a high shelf at 5 kHz raised with the reduction (to 9 dB at its brightest)
            let lift = (reduction * 0.5).min(12.0) * (0.25 + 0.75 * s.enhancer.clamp(0.0, 1.0));
            if (lift - self.lift).abs() > 0.25 {
                self.enhance.set(Shape::HighShelf(lift), 5000.0, 0.7, r);
                self.lift = lift;
            }
            v = self.enhance.run(v);
        }
        // The equalizer
        if s.eq {
            v = self.breath.run(self.presence.run(self.warmth.run(v)));
        }
        // The de-esser: its detector on the band over CUT FREQ; while that is over THRESHOLD a high shelf at CUT FREQ
        // takes the highs down (three quarters of the excess, to 20 dB)
        if s.deesser {
            let band = self.de_split.run(v);
            self.de_env += k(0.002) * (band.abs() - self.de_env);
            let over = db(self.de_env / AVERAGE_0DBU) - s.de_threshold;
            let target = (over.max(0.0) * 0.75).min(20.0);
            let t = if target > self.de_gain { 0.0005 } else { 0.05 };
            self.de_gain += k(t) * (target - self.de_gain);
            self.meters.deesser_active |= self.de_gain > 1.0;
            if (self.de_gain - self.de_set).abs() > 0.25 {
                self.de_shelf.set(Shape::HighShelf(-self.de_gain), s.de_hz, 0.7, r);
                self.de_set = self.de_gain;
            }
            v = self.de_shelf.run(v);
        }
        // The master
        let master = if s.master_db <= -60.0 { 0.0 } else { from_db(s.master_db) };
        v = rails(v * master);
        self.peak = self.peak.max(v.abs());
        *x = (v / volts) as f32;
    }
}
