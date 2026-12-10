//! The optional active preamp of a bass or guitar (StingRay-style 2/3-band EQ with limited headroom,
//! docs/pickup-simulation.md 1.10): after the wiring network, so the battery buffer sees the coil's loaded signal.

use super::biquad::Biquad;

/// The preamp's constants (band edges and ranges are per model; the values in `presets` are unverified).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActivePreamp {
    /// Linear gain of the buffer.
    pub gain: f32,
    /// Bass shelf corner, Hz.
    pub bass_hz: f32,
    /// Bass boost and cut at the ends of the control, dB.
    pub bass_range_db: f32,
    /// Mid peak centre, Hz.
    pub mid_hz: f32,
    /// Mid peak Q.
    pub mid_q: f32,
    /// Mid range, dB (0: a 2-band preamp).
    pub mid_range_db: f32,
    /// Treble shelf corner, Hz.
    pub treble_hz: f32,
    /// Treble range, dB.
    pub treble_range_db: f32,
    /// Output swing before the supply clips it, volts (a soft limit: 18 V battery gives roughly 8 V).
    pub headroom_v: f32,
}

/// The preamp's knobs, `0..=1`, 0.5 flat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreampControls {
    /// Bass.
    pub bass: f32,
    /// Mid.
    pub mid: f32,
    /// Treble.
    pub treble: f32,
}

impl Default for PreampControls {
    fn default() -> Self {
        Self { bass: 0.5, mid: 0.5, treble: 0.5 }
    }
}

/// The running preamp.
#[derive(Clone, Debug)]
pub struct Preamp {
    gain: f64,
    headroom: f64,
    bass: Biquad,
    mid: Biquad,
    treble: Biquad,
}

impl Preamp {
    /// Flat, at `rate`.
    pub fn new(p: &ActivePreamp, c: &PreampControls, rate: f64) -> Self {
        let mut s = Self {
            gain: 1.0,
            headroom: 1.0,
            bass: Biquad::identity(),
            mid: Biquad::identity(),
            treble: Biquad::identity(),
        };
        s.set(p, c, rate);
        s
    }

    /// New constants or controls (keeps the state).
    pub fn set(&mut self, p: &ActivePreamp, c: &PreampControls, rate: f64) {
        let db = |v: f32, range: f32| f64::from((v.clamp(0.0, 1.0) - 0.5) * 2.0 * range);
        self.gain = f64::from(p.gain);
        self.headroom = f64::from(p.headroom_v).max(0.01);
        self.bass.set_low_shelf(f64::from(p.bass_hz), db(c.bass, p.bass_range_db), rate);
        if p.mid_range_db != 0.0 {
            self.mid.set_peak(f64::from(p.mid_hz), f64::from(p.mid_q), db(c.mid, p.mid_range_db), rate);
        } else {
            self.mid = Biquad::identity();
        }
        self.treble.set_high_shelf(f64::from(p.treble_hz), db(c.treble, p.treble_range_db), rate);
    }

    /// Silence.
    pub fn reset(&mut self) {
        self.bass.reset();
        self.mid.reset();
        self.treble.reset();
    }

    /// One sample, volts in and out.
    #[inline]
    pub fn process(&mut self, x: f64) -> f64 {
        let y = self.treble.process(self.mid.process(self.bass.process(x * self.gain)));
        self.headroom * libm::tanh(y / self.headroom)
    }

    /// Magnitude of the EQ at `f` (tests).
    pub fn eq_magnitude(&self, f: f64, rate: f64) -> f64 {
        self.bass.magnitude(f, rate) * self.mid.magnitude(f, rate) * self.treble.magnitude(f, rate)
    }
}
