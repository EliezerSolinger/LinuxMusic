//! Black Box Analog Design HG-2 MS (`lm_dsp::analog::bad_hg2ms`): the mid/side version of the HG-2, a PLUGIN (Brainworx
//! and Black Box Analog Design, distributed by Plugin Alliance; there is no hardware). Two [`Hg2`] engines (one per
//! channel: Mid and Side, or Left and Right) with the per-channel controls of the manual, and the global section.
//!
//! # Engine API (for the plugin)
//!
//! - [`Hg2Ms::new`]`(rate)`: stereo only. Allocates (tables of the two engines); never on the audio thread.
//! - [`Hg2Ms::set`]`(&`[`Hg2MsSettings`]`)`: cheap when nothing changed.
//! - [`Hg2Ms::process`]`(&mut [f32; 2])`: one frame, in place. No allocation, no libm on the audio path.
//! - [`Hg2Ms::meters`]: input and output, left and right, in dBFS (VU 300 ms or PPM), for the meters.
//!
//! # What the manual says (HG-2 MS Plugin Manual, Plugin Alliance) and what we read from it
//!
//! Read: per channel IN/OUT (saturation circuit in or out), SATURATION (how much of the parallel path is fed into the main
//! path), SOLO (only the saturated part is heard; PENTODE, TRIODE, AIR, OUTPUT, MONO MAKER and STEREO WIDTH have no effect
//! then), the SAT. FREQ filter types FLAT / HIGH PASS / LOW PASS / BANDPASS / BANDSTOP (FLAT: the knob shows OFF), the SAT.
//! FREQ knob as cutoff or band centre, the second knob as the SLOPE (6/12/18/24/30 dB/octave) of the high-pass and
//! low-pass and the Q (0.1 widest to 1 tightest) of the band types, PENTODE and TRIODE (series, the pentode pushes the
//! triode), ALT TUBE (the parallel path's second tube set, more aggressive), AIR IN and AIR AMOUNT, passive OUTPUT per
//! channel, BYPASS per channel. Global: M/S (on: the left channel processes the Mid (sum), the right the Side (difference)),
//! DENSITY ("adjusts input gain and compensates output gain to achieve a more dense signal while preserving loudness";
//! the product page: "boost gain equally for the pentode and triode"), CALIBRATION Dark / Normal / Bright (three steps of
//! the hardware's internal HF trim, "very subtle"), MONO MAKER (20 Hz to 2 kHz, folds the processed sound to mono at and
//! below the frequency), STEREO WIDTH (wider "without losing the centre"), PARALLEL MIX (0 % only the unprocessed, 100 %
//! only the processed), OUTPUT (-12 to +12 dB), the toolbar's SOLO M / SOLO S monitoring, the VU/PPM input and output
//! meters (-36 to 0 dBFS). TMT: 20 channels (numbers), a new instance starts on channel 1 "in a flat setting"; STEREO
//! MODE analog uses two adjacent channel numbers, digital the same for both; RANDOM CHANNEL picks an unused number
//! (a session-level act: the host's, not the engine's; the plugin keeps only the number). PARAMETER LINK is the
//! interface's linking of the two channels' values (not DSP: the plugin stores the flag).
//!
//! # What the manual leaves open, so ours
//!
//! - The SAT. FREQ range is 20 Hz to 20 kHz (the face's legend); the filters are Butterworth (RBJ biquads, a first-order
//!   section for odd slopes); the band types are RBJ band-pass (0 dB peak) and notch, Q as the knob (0.1 to 1.0: very wide).
//!   The manual says nothing of the shapes' formulas.
//! - DENSITY: +-12 dB of gain ahead of the pentode, undone after the triode (the output level is preserved at small
//!   levels, the tubes saturate harder or softer). The size is ours.
//! - AIR AMOUNT: the HG-2's high shelf at 10 kHz, 0 to +8 dB (the plain HG-2's +4 dB at the middle).
//! - CALIBRATION: a high shelf at 6 kHz, -1 / 0 / +1 dB (ours; "very subtle").
//! - MONO MAKER: the Side's low band removed by a 4th-order Linkwitz-Riley high-pass; at 20 Hz it is off. STEREO WIDTH
//!   scales the Side (0 to 400 %), before the mono maker.
//! - Order of the global stage: channels, decode, WIDTH, MONO MAKER, PARALLEL MIX (against the unprocessed input: no
//!   latency exists, so no delay is needed), OUTPUT.
//! - TMT: the numbers are our own seeded tolerances (below); Brainworx's real channel data is unpublished (the patent is
//!   about the method). Channel 1 is nominal ("flat"); each other number draws, by integer hashing (the same on every
//!   platform and version, as `tolerance.rs`'s desk channels), within: PENTODE and TRIODE gains +-0.3 dB, the parallel
//!   path's gain +-0.5 dB, the input trim +-0.1 dB, DENSITY's drive +-3 %, the SAT. FREQ corner +-2 %.
//!   Sizes borrowed from the desk's (`tolerance.rs`: +-0.1 dB, +-1 %, +-3 %) with the tubes' larger ones ours.
//! - PPM: 5 ms rise, 1.7 s per 20 dB fall (an IEC type II-like ballistic, ours); VU: 300 ms.
//! - A bypassed channel passes its (M or S) signal untouched; a 10 ms ramp avoids clicks.

use super::bad_hg2::{Hg2, Hg2Ext, Hg2Settings, SatFreq, SatShape};
use crate::math::{cos, exp, log10, pow, sin};

/// The TMT channel numbers
pub const TMT_CHANNELS: i32 = 20;
/// Density's drive at +-100 % (dB), AIR AMOUNT's lift at the knob's top (dB), CALIBRATION's step (dB)
const DENSITY_DB: f64 = 12.0;
const AIR_MAX_DB: f64 = 8.0;
const CALIBRATION_DB: f64 = 1.0;
/// MONO MAKER's off position (Hz), and its top
pub const MONO_OFF_HZ: f64 = 20.0;
pub const MONO_MAX_HZ: f64 = 2000.0;

/// One channel's front panel
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelSettings {
    /// IN/OUT: the saturation circuit engaged
    pub sat_on: bool,
    /// SATURATION (0 to 1)
    pub saturation: f64,
    pub shape: SatShape,
    /// SAT. FREQ (Hz, 20 to 20000)
    pub sat_hz: f64,
    /// The second knob (0 to 1): the slope's step for the high/low-pass (1 + 4 k: 6 to 30 dB/oct), the Q for the band
    /// types (0.1 + 0.9 k: 0.1 to 1.0)
    pub q_slope: f64,
    pub solo: bool,
    /// PENTODE, TRIODE (0 to 1), ALT TUBE, AIR in, AIR AMOUNT (0 to 1), OUTPUT (0 to 1, 1 is unity)
    pub pentode: f64,
    pub triode: f64,
    pub alt: bool,
    pub air: bool,
    pub air_amount: f64,
    pub output: f64,
    pub bypass: bool,
}

impl Default for ChannelSettings {
    fn default() -> Self {
        Self {
            sat_on: false,
            saturation: 0.0,
            shape: SatShape::Flat,
            sat_hz: 1000.0,
            q_slope: 0.5,
            solo: false,
            pentode: 0.5,
            triode: 0.4,
            alt: false,
            air: false,
            air_amount: 0.5,
            output: 0.6,
            bypass: false,
        }
    }
}

/// CALIBRATION
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Calibration {
    Dark,
    Normal,
    Bright,
}

/// The toolbar's monitoring
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Monitor {
    Off,
    Mid,
    Side,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hg2MsSettings {
    /// The channels: Mid and Side (M/S on) or Left and Right
    pub ch: [ChannelSettings; 2],
    /// M/S
    pub ms: bool,
    /// STEREO MODE: analog (two adjacent TMT channels) or digital (the same)
    pub analog: bool,
    /// TMT channel number (1 to 20) of the first channel
    pub tmt: i32,
    /// DENSITY (-1 to 1)
    pub density: f64,
    pub calibration: Calibration,
    /// MONO MAKER (Hz, 20 is off)
    pub mono_hz: f64,
    /// STEREO WIDTH (0 to 4)
    pub width: f64,
    /// PARALLEL MIX (0 to 1)
    pub mix: f64,
    /// OUTPUT (dB, -12 to 12)
    pub output_db: f64,
    pub monitor: Monitor,
    /// The meters' ballistic: PPM instead of VU
    pub ppm: bool,
}

impl Default for Hg2MsSettings {
    fn default() -> Self {
        Self {
            ch: [ChannelSettings::default(); 2],
            ms: true,
            analog: false,
            tmt: 1,
            density: 0.0,
            calibration: Calibration::Normal,
            mono_hz: MONO_OFF_HZ,
            width: 1.0,
            mix: 1.0,
            output_db: 0.0,
            monitor: Monitor::Off,
            ppm: false,
        }
    }
}

/// The tolerances of TMT channel @p n: drawn by integer hashing from the number, fixed forever (channel 1 is nominal)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tmt {
    pub pentode_db: f64,
    pub triode_db: f64,
    pub sat_db: f64,
    pub trim_db: f64,
    pub drive: f64,
    pub freq: f64,
}

const SEED: u64 = 0x4847_324d_5354_4d54; // "HG2MSTMT"

const fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Uniform in [-1, 1], for channel @p n and tolerance number @p part
fn draw(n: i32, part: u64) -> f64 {
    let z = mix64(mix64(SEED ^ (i64::from(n) as u64)) ^ part);
    (z >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}

impl Tmt {
    pub const NONE: Tmt = Tmt { pentode_db: 0.0, triode_db: 0.0, sat_db: 0.0, trim_db: 0.0, drive: 1.0, freq: 1.0 };

    pub fn for_channel(n: i32) -> Tmt {
        if n <= 1 {
            return Self::NONE;
        }
        Tmt {
            pentode_db: 0.3 * draw(n, 1),
            triode_db: 0.3 * draw(n, 2),
            sat_db: 0.5 * draw(n, 3),
            trim_db: 0.1 * draw(n, 4),
            drive: 1.0 + 0.03 * draw(n, 5),
            freq: 1.0 + 0.02 * draw(n, 6),
        }
    }
}

/// A smoothed value (one pole, about 10 ms)
#[derive(Clone, Copy, Debug)]
struct Smooth {
    y: f64,
    a: f64,
}

impl Smooth {
    fn new(rate: f64, y: f64) -> Self {
        Self { y, a: 1.0 - exp(-1.0 / (0.01 * rate)) }
    }

    #[inline]
    fn to(&mut self, target: f64) -> f64 {
        self.y += self.a * (target - self.y);
        self.y
    }
}

/// A second-order section for the mono maker (Butterworth high-pass, Q = 1/sqrt 2; two in series are a Linkwitz-Riley 4)
#[derive(Clone, Copy, Debug, Default)]
struct Hp {
    b0: f64,
    b1: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Hp {
    fn set(&mut self, rate: f64, hz: f64) {
        let w = 2.0 * std::f64::consts::PI * hz.min(0.45 * rate) / rate;
        let (s, c) = (sin(w), cos(w));
        let al = s * std::f64::consts::FRAC_1_SQRT_2;
        let a0 = 1.0 + al;
        self.b0 = (1.0 + c) / 2.0 / a0;
        self.b1 = -(1.0 + c) / a0;
        self.a1 = -2.0 * c / a0;
        self.a2 = (1.0 - al) / a0;
    }

    /// Transposed direct form II
    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b0 * x - self.a2 * y;
        y
    }
}

/// A meter's state: VU (300 ms rectified square) or PPM (5 ms rise, 1.7 s per 20 dB)
#[derive(Clone, Copy, Debug, Default)]
struct Meter {
    v: f64,
}

#[derive(Debug)]
pub struct Hg2Ms {
    rate: f64,
    engines: [Hg2; 2],
    settings: Hg2MsSettings,
    applied: bool,
    bypass: [Smooth; 2],
    width: Smooth,
    mix: Smooth,
    out: Smooth,
    mono: [Hp; 2],
    mono_on: bool,
    meters: [Meter; 4],
    vu_a: f64,
    ppm_rise: f64,
    ppm_fall: f64,
}

impl Hg2Ms {
    pub fn new(sample_rate: f64) -> Self {
        let mut unit = Self {
            rate: sample_rate,
            engines: [Hg2::new(sample_rate, 1), Hg2::new(sample_rate, 1)],
            settings: Hg2MsSettings::default(),
            applied: false,
            bypass: [Smooth::new(sample_rate, 0.0); 2],
            width: Smooth::new(sample_rate, 1.0),
            mix: Smooth::new(sample_rate, 1.0),
            out: Smooth::new(sample_rate, 1.0),
            mono: [Hp::default(); 2],
            mono_on: false,
            meters: [Meter::default(); 4],
            vu_a: 1.0 - exp(-1.0 / (0.3 * sample_rate)),
            ppm_rise: 1.0 - exp(-1.0 / (0.005 * sample_rate)),
            // 20 dB in 1.7 s on the level: a factor of 0.1 in 1.7 s
            ppm_fall: exp(-2.302_585_092_994_046 / (1.7 * sample_rate)),
        };
        unit.set(&Hg2MsSettings::default());
        unit
    }

    pub fn latency(&self) -> u32 {
        0
    }

    pub fn reset(&mut self) {
        for e in &mut self.engines {
            e.reset();
        }
        self.mono = [Hp::default(); 2];
        self.meters = [Meter::default(); 4];
    }

    pub fn set(&mut self, s: &Hg2MsSettings) {
        if self.applied && *s == self.settings {
            return;
        }
        self.applied = true;
        self.settings = *s;
        let n0 = s.tmt.clamp(1, TMT_CHANNELS);
        let n1 = if s.analog { n0 % TMT_CHANNELS + 1 } else { n0 };
        for (c, n) in [n0, n1].into_iter().enumerate() {
            let t = Tmt::for_channel(n);
            let ch = &s.ch[c];
            let hg = Hg2Settings {
                trim_db: [t.trim_db; 2],
                sat_on: ch.sat_on,
                saturation: ch.saturation,
                sat_freq: SatFreq::Flat,
                alt: ch.alt,
                pentode: ch.pentode,
                triode: ch.triode,
                air: ch.air,
                air_amount: AIR_MAX_DB * ch.air_amount,
                output: ch.output,
            };
            let ext = Hg2Ext {
                shape: ch.shape,
                hz: ch.sat_hz * t.freq,
                q: 0.1 + 0.9 * ch.q_slope,
                order: 1 + (4.0 * ch.q_slope).round() as usize,
                drive_db: DENSITY_DB * s.density + 20.0 * log10(t.drive),
                calibration_db: match s.calibration {
                    Calibration::Dark => -CALIBRATION_DB,
                    Calibration::Normal => 0.0,
                    Calibration::Bright => CALIBRATION_DB,
                },
                pentode_tol_db: t.pentode_db,
                triode_tol_db: t.triode_db,
                sat_tol_db: t.sat_db,
                solo_sat: ch.solo,
            };
            self.engines[c].set_ext(Some(&ext));
            self.engines[c].set(&hg);
        }
        self.mono_on = s.mono_hz > MONO_OFF_HZ * 1.001;
        if self.mono_on {
            for h in &mut self.mono {
                h.set(self.rate, s.mono_hz);
            }
        }
    }

    /// The meters: input L, R, output L, R (dBFS)
    pub fn meters(&self) -> [f64; 4] {
        let mut out = [0.0; 4];
        for (o, m) in out.iter_mut().zip(&self.meters) {
            let level = if self.settings.ppm { m.v } else { m.v.sqrt() };
            *o = 20.0 * log10(level.max(1e-6));
        }
        out
    }

    #[inline]
    fn meter(&mut self, i: usize, x: f64) {
        let m = &mut self.meters[i];
        if self.settings.ppm {
            let a = x.abs();
            m.v = if a > m.v { m.v + self.ppm_rise * (a - m.v) } else { m.v * self.ppm_fall };
        } else {
            m.v += self.vu_a * (x * x - m.v);
        }
    }

    /// One frame, in place (left, right)
    pub fn process(&mut self, frame: &mut [f32; 2]) {
        let (l, r) = (f64::from(frame[0]), f64::from(frame[1]));
        self.meter(0, l);
        self.meter(1, r);
        let s = self.settings;
        // The channels: Mid and Side, or Left and Right
        let (a, b) = if s.ms { (0.5 * (l + r), 0.5 * (l - r)) } else { (l, r) };
        let mut ys = [a, b];
        for c in 0..2 {
            let mut f = [ys[c] as f32];
            self.engines[c].process(&mut f);
            let w = self.bypass[c].to(if s.ch[c].bypass { 1.0 } else { 0.0 });
            ys[c] = w * ys[c] + (1.0 - w) * f64::from(f[0]);
        }
        let (mut ol, mut or) = if s.ms { (ys[0] + ys[1], ys[0] - ys[1]) } else { (ys[0], ys[1]) };

        // WIDTH and MONO MAKER on the Side of what the channels made
        let width = self.width.to(s.width);
        let soloed = s.ch[0].solo || s.ch[1].solo;
        if !soloed && (self.mono_on || (width - 1.0).abs() > 1e-6) {
            let m = 0.5 * (ol + or);
            let mut d = 0.5 * (ol - or) * width;
            if self.mono_on {
                let d1 = self.mono[0].process(d);
                d = self.mono[1].process(d1);
            }
            ol = m + d;
            or = m - d;
        }
        // PARALLEL MIX against the unprocessed input, then OUTPUT
        let mix = self.mix.to(s.mix);
        let g = self.out.to(pow(10.0, s.output_db / 20.0));
        let mut ol = g * (mix * ol + (1.0 - mix) * l);
        let mut or = g * (mix * or + (1.0 - mix) * r);
        match s.monitor {
            Monitor::Off => {}
            Monitor::Mid => {
                let m = 0.5 * (ol + or);
                ol = m;
                or = m;
            }
            Monitor::Side => {
                let d = 0.5 * (ol - or);
                ol = d;
                or = d;
            }
        }
        self.meter(2, ol);
        self.meter(3, or);
        frame[0] = ol as f32;
        frame[1] = or as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tmt_channel_one_is_flat_and_others_are_frozen() {
        assert_eq!(Tmt::for_channel(1), Tmt::NONE);
        let a = Tmt::for_channel(7);
        assert_eq!(a, Tmt::for_channel(7));
        assert!(a != Tmt::for_channel(8));
        assert!(a.pentode_db.abs() <= 0.3 && (a.drive - 1.0).abs() <= 0.03);
    }
}
