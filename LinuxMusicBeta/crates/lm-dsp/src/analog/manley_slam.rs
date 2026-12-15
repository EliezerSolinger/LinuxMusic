//! The Manley SLAM! (Stereo Limiter And Micpre, owner's manual rev. 4/21/11): its two limiters and their side-chains,
//! the line path around them, the output stage and the stereo link, as one stereo unit (the plugin is the pair).
//!
//! # Engine API (as the SSL bus's and the RCA BA-6A's)
//!
//! ```ignore
//! let mut u = ManleySlam::new(sample_rate, unit, channels); // channels 1 or 2 (the link works within a pair)
//! u.set(&[left, right], link);                              // one control section per side, as the front panel has
//! u.process(&mut frame);                                    // one sample per channel, in place (1 unit = VOLTS_PER_UNIT
//!                                                           // volts peak: -18 dBFS is +4 dBu)
//! u.reduction_elop(c), u.reduction_fet(c)                   // the two gain reductions (dB, positive): the LED ladder's
//! u.out_peak_dbu(c)                                         // the output's peak, as a sine's dBu (the LED's PEAK)
//! ```
//!
//! # What is in, what is not
//!
//! The SLAM! is a stereo unit with a mic and instrument preamp in front (`SOURCE`: LINE, DI, MIC) and the limiters
//! behind it. This model is the LINE path and the limiters: INPUT, the OPTO (ELOP) limiter with its SC HZ filter, the
//! FET limiter with ATTACK and RELEASE (and the CLIP position), the OUTPUT, the output stage, LIMIT, and STEREO LINK.
//! The front panel has two complete control sections, LEFT and RIGHT (the manual's figure); the mic preamp (60 dB,
//! 2400 ohm transformer, phantom, phase, the 100 Hz filter) and the DI are NOT modelled, nor the VU meters' select and
//! attenuation (the face draws the VUs from the output), nor the mastering version's ratios and modes.
//!
//! # What is read, what is deduced (`docs/analogicos.md`, "Manley SLAM!")
//!
//! READ from the owner's manual (the text of rev. 4/21/11 and its front-panel figure; no schematic is printed in it, so
//! there is NO circuit netlist for this unit): the signal order (INPUT, OPTO, FET limiter sensing after OUTPUT, OUTPUT,
//! the 6414W line driver: the FET side-chain "senses right at the output jack"), the controls and their steps (SC HZ
//! FLAT/100/200, ATTACK VF 0.1 ms, F 1 ms, M 10 ms, RELEASE 11 positions from 10 ms to 2 s plus CLIP, STEREO LINK /
//! DUAL MONO / BOTH & EXT, LIMIT LEFT and RIGHT engage the two limiters and OUTPUT, the threshold knobs' "out" at fully
//! clockwise (+26)), the stereo rule (with the factory jumper, STEREO LINK uses only the LEFT controls on the sum of the
//! two sides), the specs (FET attack approx 100 us, ELOP attack approx 10 ms for 6 dB of reduction, ELOP release 2.5 s,
//! ELOP ratio 10:1, FET ratio better than 20:1, frequency response 5 Hz to 60 kHz, maximum output +32 dBm (+30 dBm into
//! 1 kohm), THD+N below 0.05 % at 1 kHz, dynamic range 115 dB typical, output impedance 200 ohm, 20 dB of maximum
//! limiter gain), and the CLIP's soft clip at about +18 dBv. DEDUCED (ours, marked where it sits): the knee widths and the
//! FET's ratio 40:1 (between the spec's 20:1 and the manual's brickwall in the text), the time constants of the two
//! detectors, the release as the time to return 90 % (the spec's 2.5 s and the switch's 2 s), the release marks between
//! 10 ms and 2 s (the manual fixes only the ends and the 10 and 25 ms of the fast end), the threshold scale between +26
//! and -14 dBu (the manual gives the top and the +18 dBv of the converter setting), the noise (-85 dBu in 20 kHz: the
//! 115 dB dynamic range below the +30 dBu maximum), the output stage's knee (the maximum's +30 dBu), the 5 Hz high-pass
//! (the transformers' end), the sum of the two channels in STEREO LINK, and the larger of the two in BOTH & EXT. The
//! manual's dBm are taken as dBu (0 dBm is +2.2 dBu: a 2 dB difference we do not model).

use crate::gain_stage::VOLTS_PER_UNIT;
use crate::math::{cos, exp, log10, sin};

use super::dyn_fast::{clip4, clip8};
use super::noise;

/// dBu to volts RMS: 0.7746 V at 0 dBu
const DBU_RMS: f64 = 0.7746;
const SQRT2: f64 = std::f64::consts::SQRT_2;
const LN10_20: f64 = std::f64::consts::LN_10 / 20.0;
const LN10: f64 = std::f64::consts::LN_10;
const TAU: f64 = 2.0 * std::f64::consts::PI;

/// The output stage's swing (volts peak): the maximum output's +30 dBu into 1 kohm is about 34.6 V peak; the knee
/// (clip8) rounds the signal from there (ours)
const OUTPUT_SWING: f64 = 36.0;
/// The CLIP position's soft clip: "just below +18 dBv" (+20.2 dBu, about 11 V peak), a round clip (clip4)
const CLIP_SWING: f64 = 11.2;
/// The output's low end (the transformers): 5 Hz
const OUTPUT_HP_HZ: f64 = 5.0;
/// The unit's noise (ours, from the 115 dB dynamic range below the +30 dBu maximum) in the 20 kHz band
pub const NOISE_DBU: f64 = -85.0;
const NOISE_BAND: f64 = 20000.0;

/// The ELOP's ratio (10:1) and knee (ours), the FET's ratio (40:1: the spec's "better than 20:1", the manual's brickwall
/// in the text) and knee (ours)
const ELOP_SLOPE: f64 = 0.9;
const ELOP_KNEE_DB: f64 = 6.0;
const FET_SLOPE: f64 = 0.975;
const FET_KNEE_DB: f64 = 2.0;

/// The ELOP's attack (ours: 6 dB of its 18 dB target in about 10 ms, the spec), its RMS detector (ours: the manual says
/// it responds like an RMS circuit), its release (the spec's 2.5 s, as the time to return 90 %)
const ELOP_ATTACK_S: f64 = 0.020;
const ELOP_RMS_S: f64 = 0.005;
const ELOP_RELEASE_T90_S: f64 = 2.5;
/// The FET's peak detector (ours: the quadrature rectifier's speed) before its ATTACK and RELEASE
const FET_DETECT_ATTACK_S: f64 = 0.00005;
const FET_DETECT_RELEASE_S: f64 = 0.0005;
/// The meter's fall (ours)
const METER_FALL_S: f64 = 0.3;

/// The ATTACK switch: VF, F, M (the spec's 100 us for VF: the manual's 0.1, 1 and 10 ms)
pub const ATTACK_MARKS: [f64; 3] = [0.0001, 0.001, 0.010];
/// The RELEASE dial's time positions, fastest first: the figure's legends (10, 25, 50, 75 ms, .1, .2, .5, 1, 1.5, 2 s;
/// the text says "11 positions", the figure prints 10 numbers and the CLIP's DIST)
pub const RELEASE_MARKS: [f64; 10] = [0.010, 0.025, 0.050, 0.075, 0.100, 0.200, 0.500, 1.000, 1.500, 2.000];
/// The dial's last position: CLIP (the DIST of the figure: the soft clip, the FET limiter off)
pub const CLIP_RELEASE: usize = 10;
/// The SC HZ switch: FLAT, 100, 200 (the 200 adds the +4 dB at 6 kHz)
pub const SC_MARKS: [f64; 3] = [0.0, 100.0, 200.0];

/// The STEREO LINK switch
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// DUAL MONO: each side on its own controls
    DualMono,
    /// STEREO LINK (up): the LEFT controls alone, on the sum of the two sides (the factory jumper)
    Stereo,
    /// BOTH & EXT (down): each side on its own controls, the larger reduction on both
    BothExt,
}

/// One control section's settings (the manual's names), LEFT or RIGHT
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ManleySlamSettings {
    /// INPUT (LINE): -20 to +20 dB, unity at 0
    pub input_db: f64,
    /// OUTPUT: -20 to +20 dB, unity at 0 (in the path while LIMIT is engaged)
    pub output_db: f64,
    /// The ELOP threshold, dBu (see [`threshold_dbu`])
    pub elop_dbu: f64,
    /// The FET threshold, dBu
    pub fet_dbu: f64,
    /// SC HZ: 0 (FLAT), 100 or 200
    pub sc_hz: f64,
    /// ATTACK: one of [`ATTACK_MARKS`]
    pub fet_attack_s: f64,
    /// RELEASE: an index of [`RELEASE_MARKS`], or [`CLIP_RELEASE`]
    pub release: usize,
    /// LIMIT (LEFT or RIGHT): engages both limiters and the OUTPUT (off: the section's path is the input straight through)
    pub limit: bool,
}

impl Default for ManleySlamSettings {
    fn default() -> Self {
        Self {
            input_db: 0.0,
            output_db: 0.0,
            elop_dbu: threshold_dbu(10.0),
            fet_dbu: threshold_dbu(10.0),
            sc_hz: 0.0,
            fet_attack_s: ATTACK_MARKS[1],
            release: 4,
            limit: true,
        }
    }
}

/// The threshold knob (0 fully counter-clockwise, 10 fully clockwise, which is "out") in dBu. The front panel's
/// legends (the manual's figure): 6 at the counter-clockwise end, 12 at the left, 20 at the right, 26 at the clockwise
/// end; between them a piecewise-linear taper (ours).
pub fn threshold_dbu(knob: f64) -> f64 {
    const TABLE: [(f64, f64); 4] = [(0.0, 6.0), (5.0 / 3.0, 12.0), (25.0 / 3.0, 20.0), (10.0, 26.0)];
    let k = knob.clamp(0.0, 10.0);
    for w in TABLE.windows(2) {
        let ((k0, d0), (k1, d1)) = (w[0], w[1]);
        if k <= k1 {
            return d0 + (d1 - d0) * (k - k0) / (k1 - k0);
        }
    }
    26.0
}

/// The knee: the reduction (dB, positive) of an @p over (dB above the threshold) with a quadratic knee of @p width
fn knee(over: f64, slope: f64, width: f64) -> f64 {
    let half = 0.5 * width;
    if over <= -half {
        0.0
    } else if over >= half {
        slope * over
    } else {
        let t = over + half;
        slope * t * t / (2.0 * width)
    }
}

/// One-pole coefficient for a time constant (seconds) at the rate
fn alpha(seconds: f64, rate: f64) -> f64 {
    if seconds <= 0.0 { 1.0 } else { 1.0 - exp(-1.0 / (seconds * rate)) }
}

/// A biquad's coefficients (RBJ cookbook)
#[derive(Clone, Copy, Debug)]
struct Coef {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Coef {
    fn pass() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 }
    }

    fn highpass(fc: f64, q: f64, rate: f64) -> Self {
        let w = TAU * fc / rate;
        let (c, s) = (cos(w), sin(w));
        let alpha = s / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b0 = (1.0 + c) / 2.0 / a0;
        Self { b0, b1: -(1.0 + c) / a0, b2: b0, a1: -2.0 * c / a0, a2: (1.0 - alpha) / a0 }
    }

    fn peaking(fc: f64, db: f64, q: f64, rate: f64) -> Self {
        let a = exp(db / 40.0 * LN10);
        let w = TAU * fc / rate;
        let (c, s) = (cos(w), sin(w));
        let alpha = s / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: -2.0 * c / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: -2.0 * c / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }
}

/// A biquad's state (direct form I)
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Biquad {
    fn run(&mut self, k: &Coef, x: f64) -> f64 {
        let y = k.b0 * x + k.b1 * self.x1 + k.b2 * self.x2 - k.a1 * self.y1 - k.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// One control section, derived from its settings (`set`)
#[derive(Clone, Copy, Debug)]
struct Section {
    g_in: f64,
    g_out: f64,
    limit: bool,
    clip: bool,
    fet_on: bool,
    elop_thr_db: f64,
    elop_lo_ms: f64,
    fet_thr_db: f64,
    fet_lo_peak: f64,
    elop_att: f64,
    elop_rel: f64,
    fet_att: f64,
    fet_rel: f64,
    hp: Coef,
    bell: Coef,
}

/// One channel's state
#[derive(Clone, Debug)]
struct Side {
    /// The ELOP's detector (mean square of the side-chain's volts)
    ms: f64,
    /// The FET's detector (peak of the post-ELOP signal at the output)
    peak: f64,
    /// The smoothed reductions (dB)
    gr_elop: f64,
    gr_fet: f64,
    hp: Biquad,
    bell: Biquad,
    /// The output's high-pass (5 Hz): last input and output
    dc_x: f64,
    dc_y: f64,
    /// The output's meter (volts peak, falling)
    meter: f64,
    noise: noise::Noise,
}

/// The stereo unit (one or two channels)
#[derive(Clone, Debug)]
pub struct ManleySlam {
    rate: f64,
    channels: Vec<Side>,
    sections: [ManleySlamSettings; 2],
    link: Link,
    derived: [Section; 2],
    ready: bool,
    rms_a: f64,
    peak_att: f64,
    peak_rel: f64,
    dc_a: f64,
    meter_fall: f64,
    noise_sigma: f64,
}

impl ManleySlam {
    /// Allocates: never on the audio thread. @p unit is the instance's seed for the noise (`None`: the reference unit)
    pub fn new(sample_rate: f64, unit: Option<u64>, channels: usize) -> Self {
        let n = channels.clamp(1, 2);
        let channels_state = (0..n as u64)
            .map(|i| Side {
                ms: 0.0,
                peak: 0.0,
                gr_elop: 0.0,
                gr_fet: 0.0,
                hp: Biquad::default(),
                bell: Biquad::default(),
                dc_x: 0.0,
                dc_y: 0.0,
                meter: 0.0,
                noise: noise::Noise::new(unit.unwrap_or(0x4000) ^ noise::SALT ^ i.wrapping_mul(0x9e37_79b9)),
            })
            .collect();
        let mut u = Self {
            rate: sample_rate,
            channels: channels_state,
            sections: [ManleySlamSettings::default(); 2],
            link: Link::Stereo,
            derived: [Section::new(sample_rate, &ManleySlamSettings::default()); 2],
            ready: false,
            rms_a: 0.0,
            peak_att: 0.0,
            peak_rel: 0.0,
            dc_a: 0.0,
            meter_fall: 0.0,
            noise_sigma: noise::white_sigma(NOISE_DBU, NOISE_BAND, sample_rate),
        };
        u.set(&[ManleySlamSettings::default(); 2], Link::Stereo);
        u
    }

    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    /// Applies the two control sections (LEFT, RIGHT) and the link. Cheap when nothing changed.
    pub fn set(&mut self, sections: &[ManleySlamSettings; 2], link: Link) {
        if self.ready && *sections == self.sections && link == self.link {
            return;
        }
        self.ready = true;
        self.sections = *sections;
        self.link = link;
        let rate = self.rate;
        for (d, s) in self.derived.iter_mut().zip(sections) {
            *d = Section::new(rate, s);
        }
        self.rms_a = alpha(ELOP_RMS_S, rate);
        self.peak_att = alpha(FET_DETECT_ATTACK_S, rate);
        self.peak_rel = alpha(FET_DETECT_RELEASE_S, rate);
        self.dc_a = exp(-TAU * OUTPUT_HP_HZ / rate);
        self.meter_fall = exp(-1.0 / (METER_FALL_S * rate));
    }

    pub fn reset(&mut self) {
        for side in &mut self.channels {
            side.ms = 0.0;
            side.peak = 0.0;
            side.gr_elop = 0.0;
            side.gr_fet = 0.0;
            side.hp = Biquad::default();
            side.bell = Biquad::default();
            side.dc_x = 0.0;
            side.dc_y = 0.0;
            side.meter = 0.0;
            side.noise.reset();
        }
    }

    /// The ELOP's gain reduction of channel @p c (dB, positive)
    pub fn reduction_elop(&self, c: usize) -> f64 {
        self.channels.get(c).map_or(0.0, |s| s.gr_elop)
    }

    /// The FET's gain reduction of channel @p c (dB, positive)
    pub fn reduction_fet(&self, c: usize) -> f64 {
        self.channels.get(c).map_or(0.0, |s| s.gr_fet)
    }

    /// The output's peak of channel @p c, as the dBu of a sine of that peak
    pub fn out_peak_dbu(&self, c: usize) -> f64 {
        let peak = self.channels.get(c).map_or(0.0, |s| s.meter);
        20.0 * log10((peak / SQRT2 / DBU_RMS).max(1e-9))
    }

    /// The control section that drives channel @p c: under STEREO LINK the LEFT one drives both
    fn section(&self, c: usize) -> usize {
        if self.link == Link::Stereo { 0 } else { c.min(1) }
    }

    /// One frame (one sample per channel), in place
    pub fn process(&mut self, frame: &mut [f32]) {
        let n = self.channels.len().min(frame.len());
        if n == 0 {
            return;
        }
        let volts_per_unit = f64::from(VOLTS_PER_UNIT);
        let link = self.link;
        let mut v = [0.0f64; 2];
        let mut d = [0.0f64; 2];
        for c in 0..n {
            let k = self.derived[self.section(c)];
            v[c] = f64::from(frame[c]) * volts_per_unit * k.g_in;
            let side = &mut self.channels[c];
            let filtered = side.hp.run(&k.hp, v[c]);
            d[c] = side.bell.run(&k.bell, filtered);
        }
        // The ELOP: its RMS detector on the side-chain, the knee, the attack and release of the control
        if n == 2 && link == Link::Stereo {
            let k = self.derived[0];
            let gr = if k.limit {
                let mono = 0.5 * (d[0] + d[1]);
                self.elop_gr(0, &k, mono * mono)
            } else {
                0.0
            };
            self.channels[0].gr_elop = gr;
            self.channels[1].gr_elop = gr;
        } else {
            for c in 0..n {
                let k = self.derived[self.section(c)];
                let gr = if k.limit { self.elop_gr(c, &k, d[c] * d[c]) } else { 0.0 };
                self.channels[c].gr_elop = gr;
            }
            if n == 2 && link == Link::BothExt {
                let m = self.channels[0].gr_elop.max(self.channels[1].gr_elop);
                self.channels[0].gr_elop = m;
                self.channels[1].gr_elop = m;
            }
        }
        // The ELOP's gain; then the FET's detector at the output (after OUTPUT: the manual's "senses right at the
        // output jack"), its knee, attack and release
        let mut post = [0.0f64; 2];
        for c in 0..n {
            let g = exp(-self.channels[c].gr_elop * LN10_20);
            post[c] = v[c] * g;
        }
        if n == 2 && link == Link::Stereo {
            let k = self.derived[0];
            let gr = if k.fet_on {
                let pk = self.fet_peak(0, 0.5 * (post[0] + post[1]).abs() * k.g_out);
                self.fet_gr(0, &k, pk)
            } else {
                0.0
            };
            self.channels[0].gr_fet = gr;
            self.channels[1].gr_fet = gr;
        } else {
            for c in 0..n {
                let k = self.derived[self.section(c)];
                let gr = if k.fet_on {
                    let pk = self.fet_peak(c, post[c].abs() * k.g_out);
                    self.fet_gr(c, &k, pk)
                } else {
                    0.0
                };
                self.channels[c].gr_fet = gr;
            }
            if n == 2 && link == Link::BothExt {
                let m = self.channels[0].gr_fet.max(self.channels[1].gr_fet);
                self.channels[0].gr_fet = m;
                self.channels[1].gr_fet = m;
            }
        }
        for (c, x) in frame.iter_mut().enumerate().take(n) {
            let k = self.derived[self.section(c)];
            let g_fet = exp(-self.channels[c].gr_fet * LN10_20);
            let y = post[c] * g_fet * k.g_out;
            let side = &mut self.channels[c];
            // The output's 5 Hz high-pass, then the output stage's knee (CLIP's own, rounder)
            let hp = self.dc_a * (side.dc_y + y - side.dc_x);
            side.dc_x = y;
            side.dc_y = hp;
            let shaped = if k.clip { clip4(hp, CLIP_SWING) } else { clip8(hp, OUTPUT_SWING) };
            let out = shaped + self.noise_sigma * side.noise.sample();
            side.meter = out.abs().max(side.meter * self.meter_fall);
            *x = (out / volts_per_unit) as f32;
        }
    }

    /// The FET's peak detector of channel @p c, fed with @p a (volts at the output); returns its value
    fn fet_peak(&mut self, c: usize, a: f64) -> f64 {
        let side = &mut self.channels[c];
        side.peak += if a > side.peak { self.peak_att } else { self.peak_rel } * (a - side.peak);
        side.peak
    }

    /// The ELOP's target at the detector's mean square @p ms, smoothed into channel @p c's control
    fn elop_gr(&mut self, c: usize, k: &Section, ms: f64) -> f64 {
        let side = &mut self.channels[c];
        side.ms += self.rms_a * (ms - side.ms);
        let target = if side.ms <= k.elop_lo_ms {
            0.0
        } else {
            knee(10.0 * log10(side.ms) - k.elop_thr_db, ELOP_SLOPE, ELOP_KNEE_DB)
        };
        let rate = if target > side.gr_elop { k.elop_att } else { k.elop_rel };
        side.gr_elop + rate * (target - side.gr_elop)
    }

    /// The FET's target at the output's peak @p pk, smoothed into channel @p c's control
    fn fet_gr(&mut self, c: usize, k: &Section, pk: f64) -> f64 {
        let target =
            if pk <= k.fet_lo_peak { 0.0 } else { knee(20.0 * log10(pk) - k.fet_thr_db, FET_SLOPE, FET_KNEE_DB) };
        let side = &mut self.channels[c];
        let rate = if target > side.gr_fet { k.fet_att } else { k.fet_rel };
        side.gr_fet + rate * (target - side.gr_fet)
    }
}

impl Section {
    fn new(rate: f64, s: &ManleySlamSettings) -> Self {
        let release = RELEASE_MARKS[s.release.min(RELEASE_MARKS.len() - 1)];
        let sc_on = s.sc_hz > 0.0;
        let elop_thr_db = s.elop_dbu + 20.0 * log10(DBU_RMS);
        let fet_thr_db = s.fet_dbu + 20.0 * log10(DBU_RMS * SQRT2);
        let limit = s.limit;
        Self {
            g_in: exp(s.input_db * LN10_20),
            g_out: if limit { exp(s.output_db * LN10_20) } else { 1.0 },
            limit,
            clip: limit && s.release == CLIP_RELEASE,
            fet_on: limit && s.release != CLIP_RELEASE,
            elop_thr_db,
            elop_lo_ms: exp((elop_thr_db - 0.5 * ELOP_KNEE_DB) * LN10 / 10.0),
            fet_thr_db,
            fet_lo_peak: exp((fet_thr_db - 0.5 * FET_KNEE_DB) * LN10 / 20.0),
            elop_att: alpha(ELOP_ATTACK_S, rate),
            elop_rel: alpha(ELOP_RELEASE_T90_S / LN10, rate),
            fet_att: alpha(s.fet_attack_s, rate),
            fet_rel: alpha(release / LN10, rate),
            hp: if sc_on { Coef::highpass(s.sc_hz, 0.5, rate) } else { Coef::pass() },
            bell: if s.sc_hz >= 200.0 { Coef::peaking(6000.0, 4.0, 1.0, rate) } else { Coef::pass() },
        }
    }
}
