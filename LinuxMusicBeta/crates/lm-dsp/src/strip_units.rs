//! The channel strip's compressors that are the real units, by their equations: the dbx 160X, the UREI 1176, the
//! Teletronix LA-2A and the Fairchild 670 (`analog`), played in place of the strip's behavioural engines. The strip's
//! controls (COMP, RATIO, speed, release) are mapped onto each unit's own; the make-up gain is what a sine at the
//! desk's nominal level (+4 dBu) comes out short of its input at, settled (the tables `strip_units_fit.rs`, made by
//! `tests/strip_units_fit.rs`).
//!
//! Levels are the desk's: a sample of 1 is the units' [`VOLTS_PER_UNIT`] volts peak.

use crate::analog::dbx160x::{Dbx160x, Dbx160xSettings};
use crate::analog::fairchild670::{Fairchild670, Fairchild670Settings, Mode};
use crate::analog::la2a::{La2a, La2aSettings};
use crate::analog::t4::T4Params;
use crate::analog::urei1176::{self, Ratio, Urei1176, Urei1176Settings};
use crate::dynamics::{CompressorModel, CompressorSettings, CompressorSpeed, fairchild_position, step};
use crate::strip_units_fit as fit;

/// The strip's models that are played by their units
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Real {
    Dbx160,
    Urei1176,
    La2a,
    Fairchild670,
}

/// The unit that plays @p model, if it is one of the four
pub fn real_of(model: CompressorModel) -> Option<Real> {
    match model {
        CompressorModel::Dbx160 => Some(Real::Dbx160),
        CompressorModel::Urei1176 => Some(Real::Urei1176),
        CompressorModel::La2a => Some(Real::La2a),
        CompressorModel::Fairchild670 => Some(Real::Fairchild670),
        _ => None,
    }
}

/// The amounts (COMP) at which the make-up tables are measured: every tenth
pub const AMOUNTS: usize = 11;
/// The 1176's ratio buttons, the LA-2A's COMPRESS and LIMIT, the 670's curve shapes (RATIO at every quarter) in the
/// tables
pub const UREI_RATIOS: usize = 5;
pub const LA2A_MODES: usize = 2;
pub const FAIRCHILD_SHAPES: usize = 5;
/// The 160X's RATIO at 0 (1:1: none), then every eighth, in its table
pub const DBX_RATIOS: usize = 9;

/// The level of the sine the make-up is for: +4 dBu RMS, which the strip holds at -18 dBFS RMS (peak -15), where the
/// units hold it at -18 dBFS peak: a unit is fed 3 dB under the strip's samples and its output brought back up
pub const NOMINAL_DBU: f64 = 4.0;
pub const TRIM_DB: f64 = -3.010_299_956_639_812;

/// The 160X as the strip sets it: THRESHOLD from COMP (+12 to -38 dBu), RATIO from 1:1 to its infinity
pub fn dbx_settings(s: &CompressorSettings) -> Dbx160xSettings {
    let ratio = f64::from(s.ratio.clamp(0.0, 1.0));
    let r = crate::math::pow(20.0, ratio);
    let k = if r >= 19.99 { 1.0 - 1.0 / 120.0 } else { 1.0 - 1.0 / r };
    Dbx160xSettings {
        threshold_dbu: f64::from(CompressorModel::Dbx160.threshold_for(s.amount)).clamp(-40.0, 20.0),
        ratio: k,
        output_db: 0.0,
        over_easy: true,
        bypass: false,
        link: true,
    }
}

/// The 1176 as the strip sets it: the button from RATIO, INPUT from COMP (the attenuation that puts the 4:1's onset at
/// the strip's threshold, the unit's own onset -27.5 dBu with INPUT full), OUTPUT for unity gain, ATTACK from the speed,
/// RELEASE from its position
pub fn urei_settings(s: &CompressorSettings) -> Urei1176Settings {
    let index = step(s.ratio, UREI_RATIOS);
    let ratio = [Ratio::Four, Ratio::Eight, Ratio::Twelve, Ratio::Twenty, Ratio::All][index];
    let onset = f64::from(CompressorModel::Urei1176.threshold_for(s.amount));
    let attenuation = (onset + 27.5).clamp(0.0, 48.0);
    Urei1176Settings {
        input: urei1176::input_for_attenuation(attenuation),
        output: urei1176::output_for_unity(attenuation),
        attack: match s.speed {
            CompressorSpeed::Fast => 7.0,
            CompressorSpeed::Norm => 4.0,
            CompressorSpeed::Slow => 1.0,
        },
        release: 7.0 - 6.0 * f64::from(s.release.clamp(0.0, 1.0)),
        ratio,
        off: false,
        link: true,
    }
}

/// The LA-2A as the strip sets it: PEAK REDUCTION from COMP, LIMIT from the upper half of RATIO, GAIN at the pad's unity
pub fn la2a_settings(s: &CompressorSettings) -> La2aSettings {
    La2aSettings {
        gain: 50.0,
        peak_reduction: f64::from(s.amount.clamp(0.0, 1.0)) * 100.0,
        limit: s.ratio >= 0.5,
        emphasis: 0.0,
        link: true,
    }
}

/// The 670 as the strip sets it: INPUT GAIN from COMP (the step that puts the onset at the strip's threshold, the
/// factory's curve starting at about +2 dBu with the 13 dB step), the DC THRESHOLD from RATIO (the limiter's curve
/// at its top, the compressor's at its bottom), the TIME CONSTANT from the release's position, the sum and the
/// difference limited (a stereo disc's)
pub fn fairchild_settings(s: &CompressorSettings) -> Fairchild670Settings {
    let onset = f64::from(CompressorModel::Fairchild670.threshold_for(s.amount));
    let input_db = (13.0 + onset - 2.0).clamp(0.0, 20.0).round();
    let dc = 0.9 - 0.8 * f64::from(s.ratio.clamp(0.0, 1.0));
    let position = fairchild_position(s.release) as u8 + 1;
    Fairchild670Settings {
        input_db: [input_db; 2],
        ac_threshold: [1.0; 2],
        dc_threshold: [dc; 2],
        time_constant: [position; 2],
        mode: Mode::LatVert,
    }
}

/// The LA-2A's jumper plug pad (dB: the unit's gain at GAIN 50), which its plugin puts in front of it too
pub const LA2A_PAD_DB: f64 = 22.18;

/// The gain (dB) put in front of @p real's unit: the LA-2A's pad (negative), and for the 1176 and the 670, whose INPUT
/// ranges end (the 1176's onset at -27.5 dBu, the 670's at -11 dBu with its INPUT at 0 dB), the drive that COMP asks
/// beyond them (the make-up takes it off; the 670's to 8 dB)
pub fn pre_gain_db(real: Real, s: &CompressorSettings) -> f64 {
    TRIM_DB
        + match real {
            Real::Dbx160 => 0.0,
            Real::Urei1176 => (-27.5 - f64::from(CompressorModel::Urei1176.threshold_for(s.amount))).max(0.0),
            Real::La2a => -LA2A_PAD_DB,
            // (to 8 dB: past it the 670's tubes are out of their curves)
            Real::Fairchild670 => {
                (-11.0 - f64::from(CompressorModel::Fairchild670.threshold_for(s.amount))).clamp(0.0, 8.0)
            }
        }
}

/// The strip's ceiling, put after the make-up: a unit's attack takes some samples to catch a hard onset (a switch of model, a note after silence)
/// and the make-up is already on, so that its output may overshoot; past 0.9 of full scale it is bent softly toward 1
#[inline]
pub fn ceiling(x: f32) -> f32 {
    const KNEE: f32 = 0.9;
    let a = x.abs();
    if a <= KNEE {
        return x;
    }
    // (tanh by its exponential: the same curve, no libm call per sample on the common path)
    let t = (a - KNEE) * 10.0;
    let e = crate::math::expf(-2.0 * t);
    x.signum() * (KNEE + 0.1 * (1.0 - e) / (1.0 + e))
}

/// A table's value at @p x (0 to 1 over `AMOUNTS` points)
fn along(row: &[f32; AMOUNTS], x: f32) -> f32 {
    let p = x.clamp(0.0, 1.0) * (AMOUNTS - 1) as f32;
    let i = (p as usize).min(AMOUNTS - 2);
    let f = p - i as f32;
    row[i] + f * (row[i + 1] - row[i])
}

/// The make-up gain (dB) of @p model at @p s: the gain that brings a sine at the nominal level out where it went in
pub fn makeup_db(real: Real, s: &CompressorSettings) -> f32 {
    match real {
        Real::Dbx160 => {
            let p = s.ratio.clamp(0.0, 1.0) * (DBX_RATIOS - 1) as f32;
            let i = (p as usize).min(DBX_RATIOS - 2);
            let f = p - i as f32;
            let (a, b) = (along(&fit::DBX[i], s.amount), along(&fit::DBX[i + 1], s.amount));
            a + f * (b - a)
        }
        Real::Urei1176 => along(&fit::UREI[step(s.ratio, UREI_RATIOS)], s.amount),
        Real::La2a => along(&fit::LA2A[usize::from(s.ratio >= 0.5)], s.amount),
        Real::Fairchild670 => {
            // between the three shapes' rows
            let p = s.ratio.clamp(0.0, 1.0) * (FAIRCHILD_SHAPES - 1) as f32;
            let i = (p as usize).min(FAIRCHILD_SHAPES - 2);
            let f = p - i as f32;
            let (a, b) = (along(&fit::FAIRCHILD[i], s.amount), along(&fit::FAIRCHILD[i + 1], s.amount));
            a + f * (b - a)
        }
    }
}

/// The four units, ready to play (made when preparing: choosing a model allocates nothing)
#[derive(Debug)]
pub struct StripUnits {
    sample_rate: f32,
    dbx: Dbx160x,
    urei: Urei1176,
    la2a: La2a,
    fairchild: Fairchild670,
    /// The gain in front of the unit playing, and behind it (linear)
    pre: f32,
    post: f32,
}

impl Clone for StripUnits {
    /// A clone is a fresh set at the same rate
    fn clone(&self) -> Self {
        Self::new(self.sample_rate)
    }
}

impl StripUnits {
    pub fn new(sample_rate: f32) -> Self {
        let rate = f64::from(sample_rate);
        Self {
            sample_rate,
            dbx: Dbx160x::new(rate, None, 2),
            urei: Urei1176::new(rate, None, 2),
            la2a: La2a::new(rate, T4Params::REFERENCE, None, 2),
            fairchild: Fairchild670::new(rate, None, 2),
            pre: 1.0,
            post: crate::math::pow(10.0, -TRIM_DB / 20.0) as f32,
        }
    }

    /// The controls of @p real's unit, from the strip's
    pub fn set(&mut self, real: Real, s: &CompressorSettings) {
        self.pre = crate::math::pow(10.0, pre_gain_db(real, s) / 20.0) as f32;
        match real {
            Real::Dbx160 => self.dbx.set(&dbx_settings(s)),
            Real::Urei1176 => self.urei.set(&urei_settings(s)),
            Real::La2a => self.la2a.set(&la2a_settings(s)),
            Real::Fairchild670 => self.fairchild.set(&fairchild_settings(s)),
        }
    }

    pub fn reset(&mut self) {
        self.dbx.reset();
        self.urei.reset();
        self.la2a.reset();
        self.fairchild.reset();
    }

    /// One stereo frame through @p real's unit, in place
    #[inline]
    pub fn process(&mut self, real: Real, frame: &mut [f32; 2]) {
        frame[0] *= self.pre;
        frame[1] *= self.pre;
        match real {
            Real::Dbx160 => self.dbx.process(frame),
            Real::Urei1176 => self.urei.process(frame),
            Real::La2a => self.la2a.process(frame),
            Real::Fairchild670 => self.fairchild.process(frame),
        }
        frame[0] *= self.post;
        frame[1] *= self.post;
    }

    /// The gain reduction (dB, positive) @p real's unit shows
    pub fn reduction(&self, real: Real) -> f32 {
        (match real {
            Real::Dbx160 => self.dbx.reduction(0),
            Real::Urei1176 => self.urei.reduction(0),
            Real::La2a => self.la2a.reduction(0),
            Real::Fairchild670 => self.fairchild.reduction(0),
        }) as f32
    }
}
