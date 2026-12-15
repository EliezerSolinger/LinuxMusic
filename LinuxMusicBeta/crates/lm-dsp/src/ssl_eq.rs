//! The channel EQ of a 4000 G desk (and, as a second circuit, a 4000 E's "black knob"): four bands, each a biquad
//! of the RBJ cookbook family, ramped over each call so that turning or switching never clicks.
//!
//! - HF and LF are shelves, or bells with their BELL switch down;
//! - HMF and LMF are bells with a frequency and a Q; the HMF has a x3 switch on its frequency, the LMF a /3 one;
//! - the G circuit has a constant Q whatever the gain and symmetrical boost and cut; the E circuit's Q is
//!   proportional: the bells narrow as their gain grows, and its gain stops at 15 dB.
//!
//! The panel's ranges (HF 1.5 to 16 kHz, HMF 0.6 to 7 kHz, LMF 0.2 to 2.5 kHz, LF 30 to 450 Hz, gain up to 18 dB on
//! the G) are the document's; the shelf and bell slopes below are our estimates of the circuits (not measured).

use crate::filters::{Biquad, RampedBiquad};
use crate::math::{cos, f64c::PI, pow, sin};

/// The EQ's circuits
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Series {
    #[default]
    G,
    E,
}

impl Series {
    pub fn key(self) -> &'static str {
        match self {
            Series::G => "g",
            Series::E => "e",
        }
    }

    pub fn from_key(key: &str) -> Option<Series> {
        match key {
            "g" => Some(Series::G),
            "e" => Some(Series::E),
            _ => None,
        }
    }

    /// dB, the most a knob gives
    pub fn max_gain(self) -> f64 {
        match self {
            Series::G => 18.0,
            Series::E => 15.0,
        }
    }

    fn shelf_q(self) -> f64 {
        match self {
            Series::G => 0.9,
            Series::E => 0.6,
        }
    }
}

/// The Q of a shelf set to BELL
const BELL_Q: f64 = 0.7;

/// The EQ's controls (the document's `rack.eq`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqSettings {
    /// EQ IN
    pub on: bool,
    pub series: Series,
    /// dB, Hz, BELL
    pub hf: (f32, f32, bool),
    /// dB, Hz, Q, x3
    pub hmf: (f32, f32, f32, bool),
    /// dB, Hz, Q, /3
    pub lmf: (f32, f32, f32, bool),
    /// dB, Hz, BELL
    pub lf: (f32, f32, bool),
}

impl Default for EqSettings {
    /// Flat
    fn default() -> Self {
        Self {
            on: true,
            series: Series::G,
            hf: (0.0, 8000.0, false),
            hmf: (0.0, 3000.0, 1.0, false),
            lmf: (0.0, 1000.0, 1.0, false),
            lf: (0.0, 100.0, false),
        }
    }
}

fn shelf(high: bool, frequency: f64, q: f64, gain_db: f64, rate: f64) -> Biquad {
    if gain_db == 0.0 {
        return Biquad::IDENTITY;
    }
    let a = pow(10.0, gain_db / 40.0);
    let w = 2.0 * PI * frequency.min(0.45 * rate) / rate;
    let (s, c) = (sin(w), cos(w));
    let alpha = s / (2.0 * q);
    let beta = 2.0 * a.sqrt() * alpha;
    let (b0, b1, b2, a0, a1, a2) = if high {
        (
            a * ((a + 1.0) + (a - 1.0) * c + beta),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
            a * ((a + 1.0) + (a - 1.0) * c - beta),
            (a + 1.0) - (a - 1.0) * c + beta,
            2.0 * ((a - 1.0) - (a + 1.0) * c),
            (a + 1.0) - (a - 1.0) * c - beta,
        )
    } else {
        (
            a * ((a + 1.0) - (a - 1.0) * c + beta),
            2.0 * a * ((a - 1.0) - (a + 1.0) * c),
            a * ((a + 1.0) - (a - 1.0) * c - beta),
            (a + 1.0) + (a - 1.0) * c + beta,
            -2.0 * ((a - 1.0) + (a + 1.0) * c),
            (a + 1.0) + (a - 1.0) * c - beta,
        )
    };
    Biquad { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
}

fn bell(frequency: f64, q: f64, gain_db: f64, rate: f64) -> Biquad {
    if gain_db == 0.0 {
        return Biquad::IDENTITY;
    }
    let a = pow(10.0, gain_db / 40.0);
    let w = 2.0 * PI * frequency.min(0.45 * rate) / rate;
    let (s, c) = (sin(w), cos(w));
    let alpha = s / (2.0 * q);
    let a0 = 1.0 + alpha / a;
    Biquad {
        b0: (1.0 + alpha * a) / a0,
        b1: -2.0 * c / a0,
        b2: (1.0 - alpha * a) / a0,
        a1: -2.0 * c / a0,
        a2: (1.0 - alpha / a) / a0,
    }
}

/// The four bands as biquads (LF, LMF, HMF, HF), for a set of controls
pub fn design(settings: &EqSettings, rate: f64) -> [Biquad; 4] {
    design_with(settings, rate, [1.0; 4], [1.0; 4])
}

/// [`design`] with the channel's tolerances on each band's frequency and gain (LF, LMF, HMF, HF)
pub fn design_with(settings: &EqSettings, rate: f64, frequency: [f64; 4], gain: [f64; 4]) -> [Biquad; 4] {
    if !settings.on {
        return [Biquad::IDENTITY; 4];
    }
    let series = settings.series;
    let limit = series.max_gain();
    let clamp = |g: f32, band: usize| (f64::from(g) * gain[band]).clamp(-limit, limit);
    // The E's bells narrow with the gain: Q grows from 0.7 to 1.5 times the knob's
    let proportional = |q: f32, gain: f64| match series {
        Series::G => f64::from(q),
        Series::E => f64::from(q) * (0.7 + 0.8 * gain.abs() / limit),
    };
    let (hf_gain, hf_frequency) = (clamp(settings.hf.0, 3), f64::from(settings.hf.1) * frequency[3]);
    let (lf_gain, lf_frequency) = (clamp(settings.lf.0, 0), f64::from(settings.lf.1) * frequency[0]);
    let hmf_gain = clamp(settings.hmf.0, 2);
    let lmf_gain = clamp(settings.lmf.0, 1);
    let hmf_frequency = f64::from(settings.hmf.1) * frequency[2] * if settings.hmf.3 { 3.0 } else { 1.0 };
    let lmf_frequency = f64::from(settings.lmf.1) * frequency[1] / if settings.lmf.3 { 3.0 } else { 1.0 };
    [
        if settings.lf.2 {
            bell(lf_frequency, BELL_Q, lf_gain, rate)
        } else {
            shelf(false, lf_frequency, series.shelf_q(), lf_gain, rate)
        },
        bell(lmf_frequency, proportional(settings.lmf.2, lmf_gain), lmf_gain, rate),
        bell(hmf_frequency, proportional(settings.hmf.2, hmf_gain), hmf_gain, rate),
        if settings.hf.2 {
            bell(hf_frequency, BELL_Q, hf_gain, rate)
        } else {
            shelf(true, hf_frequency, series.shelf_q(), hf_gain, rate)
        },
    ]
}

/// The EQ's processor: four ramped biquads in series
#[derive(Clone, Debug, Default)]
pub struct SslEq {
    bands: [RampedBiquad; 4],
}

impl SslEq {
    /// Sets this stretch's controls
    pub fn begin(&mut self, settings: &EqSettings, rate: f64, frequency: [f64; 4], gain: [f64; 4]) {
        for (band, target) in self.bands.iter_mut().zip(design_with(settings, rate, frequency, gain)) {
            band.set_target(target);
        }
    }

    pub fn is_active(&self) -> bool {
        self.bands.iter().any(|b| !b.is_identity())
    }

    #[inline]
    pub fn process(&mut self, x: f64, channel: usize, progress: f64) -> f64 {
        let mut y = x;
        for band in &mut self.bands {
            if !band.is_identity() {
                y = band.process(y, channel, progress);
            }
        }
        y
    }

    /// Whether no active band is moving this stretch (a block of settings that did not change: the usual one)
    pub fn is_steady(&self) -> bool {
        self.bands.iter().all(|b| b.is_identity() || b.is_steady())
    }

    /// The stretch's frames through the bands, in place, for a steady EQ ([`is_steady`](Self::is_steady)): bit for
    /// bit what `process` does at any progress, with the bands that are flat and the coefficients' ramp worked out
    /// once and not at each sample
    pub fn process_steady(&mut self, frames: &mut [[f32; 2]]) {
        let mut active = [0usize; 4];
        let mut count = 0;
        for (i, band) in self.bands.iter().enumerate() {
            if !band.is_identity() {
                active[count] = i;
                count += 1;
            }
        }
        for frame in frames.iter_mut() {
            for (ch, sample) in frame.iter_mut().enumerate() {
                let mut y = f64::from(*sample);
                for &i in &active[..count] {
                    y = self.bands[i].process_steady(y, ch);
                }
                *sample = y as f32;
            }
        }
    }

    /// Ends the stretch; a flat band starts afresh when used again
    pub fn finish(&mut self) {
        for band in &mut self.bands {
            band.finish();
            if band.is_identity() {
                band.reset();
            }
        }
    }

    pub fn reset(&mut self) {
        for band in &mut self.bands {
            band.reset();
        }
    }

    /// The EQ's magnitude at @p frequency with its current targets
    pub fn magnitude(&self, frequency: f64, rate: f64) -> f64 {
        self.bands.iter().map(|b| b.target().magnitude(frequency, rate)).product()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48000.0;

    fn db(settings: &EqSettings, frequency: f64) -> f64 {
        let eq = design(settings, RATE);
        20.0 * crate::math::log(eq.iter().map(|b| b.magnitude(frequency, RATE)).product::<f64>())
            / core::f64::consts::LN_10
    }

    #[test]
    fn flat_is_flat() {
        assert!(design(&EqSettings::default(), RATE).iter().all(Biquad::is_identity));
    }

    #[test]
    fn the_shelves_reach_their_gain_at_the_extremes() {
        let s = EqSettings { hf: (12.0, 8000.0, false), lf: (-9.0, 100.0, false), ..EqSettings::default() };
        assert!((db(&s, 20000.0) - 12.0).abs() < 1.2, "{}", db(&s, 20000.0));
        assert!((db(&s, 20.0) + 9.0).abs() < 0.3, "{}", db(&s, 20.0));
        assert!((db(&s, 8000.0) - 6.0).abs() < 1.5);
        assert!(db(&s, 1000.0).abs() < 0.5);
    }

    #[test]
    fn the_bells_hit_their_gain_at_their_frequency_and_the_x3_div3_move_it() {
        let mut s =
            EqSettings { hmf: (10.0, 3000.0, 1.5, false), lmf: (-8.0, 600.0, 1.0, false), ..EqSettings::default() };
        assert!((db(&s, 3000.0) - 10.0).abs() < 0.4);
        assert!((db(&s, 600.0) + 8.0).abs() < 0.4);
        s.hmf.3 = true;
        s.lmf.3 = true;
        assert!((db(&s, 9000.0) - 10.0).abs() < 0.4);
        assert!((db(&s, 200.0) + 8.0).abs() < 0.4);
    }

    #[test]
    fn a_higher_q_is_narrower() {
        let narrow = EqSettings { hmf: (10.0, 3000.0, 2.5, false), ..EqSettings::default() };
        let wide = EqSettings { hmf: (10.0, 3000.0, 0.5, false), ..EqSettings::default() };
        assert!(db(&narrow, 4500.0) < db(&wide, 4500.0) - 2.0);
    }

    #[test]
    fn bell_switch_makes_the_shelf_a_peak() {
        let s = EqSettings { hf: (10.0, 8000.0, true), ..EqSettings::default() };
        assert!((db(&s, 8000.0) - 10.0).abs() < 0.05);
        assert!(db(&s, 20000.0) < 4.0);
    }

    #[test]
    fn the_e_circuit_stops_at_15_db_and_narrows_with_gain() {
        let e = |g: f32| EqSettings { series: Series::E, hmf: (g, 3000.0, 1.0, false), ..EqSettings::default() };
        assert!((db(&e(18.0), 3000.0) - 15.0).abs() < 0.05);
        let wide = db(&e(5.0), 4500.0) / db(&e(5.0), 3000.0);
        let narrow = db(&e(15.0), 4500.0) / db(&e(15.0), 3000.0);
        assert!(narrow < wide);
        let g = |gain: f32| EqSettings { hmf: (gain, 3000.0, 1.0, false), ..EqSettings::default() };
        assert!((db(&g(18.0), 3000.0) - 18.0).abs() < 0.05);
        let r = db(&g(6.0), 4500.0) / db(&g(18.0), 4500.0);
        assert!((r - 6.0 / 18.0).abs() < 0.12, "{r}");
    }

    #[test]
    fn eq_in_off_is_flat() {
        let s = EqSettings { on: false, hf: (12.0, 8000.0, false), ..EqSettings::default() };
        assert!(design(&s, RATE).iter().all(Biquad::is_identity));
    }
}
