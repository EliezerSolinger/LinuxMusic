//! Calf Vocoder: a band vocoder. The modulator (the routed key, the unit's sidechain input) is split into up to 32
//! band-pass filters, each one follows the modulator's level in its band, and the carrier (the channel's own signal)
//! is filtered by the same bands and shaped by those envelopes; each band's carrier can carry noise, and the dry
//! carrier and the dry modulator are mixed in. Ported from Calf's `vocoder_audio_module` (`modules_filter.cpp`, by
//! Markus Schmidt and Christian Holschuh; parameters from `metadata.cpp`, `VOCODER_BAND_PARAMS`; the filters are
//! `biquad_d2` of `biquad.h`, the meters `dsp::vumeter`, the noise the C `rand()` of the reference platform).
//! Calf's copyright (the source file, `modules_filter.cpp`): Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. LGPL-2.1-or-later, ported to Rust; distributed under the program's
//! GPL-2.0-or-later.
//!
//! Signal path, per frame, as the original has it: the carrier and the modulator are multiplied by Carrier In and
//! Modulator In. For each of the Bands (8, 12, 16, 24 or 32, from Bands 0 to 4), the modulator goes through the band's
//! band-pass filters (Isolation sets how many stages, 2 to 8, with the fraction of Isolation setting the Q of the
//! stages; High-Q adds 1 to the Q; Link makes both sides one filter fed with the larger of the two; Lower, Upper and
//! Tilt set the band frequencies). The band's envelope follows the filtered modulator (Attack, Release in ms), and
//! the carrier, filtered by the same stages with its band's noise (a random number from the C generator, two draws
//! a frame, a Noise amount each) added, is multiplied by that envelope (times Isolation and 4), by the band's Vol,
//! then gets the band's Dry (the filtered modulator), then Pan. Solo: when a band is soloed only the soloed bands
//! sound. The bands are summed and multiplied by Processed; the dry carrier (Carrier) and the dry modulator
//! (Modulator) are added, and Out is applied.
//!
//! The sidechain input: the effect has a stereo key input (`sidechain`, [`crate::effect::sidechain_ports`]), the
//! modulator. Calf's LADSPA build exposes its modulator as two audio inputs (In L, In R, Sidechain, Sidechain 2: the
//! four inputs of `ins`); with nothing routed to the key, the modulator is silence (the value Calf's envelopes take
//! from a silent input, a silent key: the bands then decay to nothing, and so does the output).
//!
//! The settings: Calf's `params_changed` runs once per run of its host (256 frames in the renderer of `tools/ladspa-ab`
//! and in the rack's bench), so the port refreshes them on a 256-frame grid counted from the build: the envelopes'
//! times, the band count and the Isolation, and the filters when one of their settings moved; the Solo state of the
//! block too. Carrier In, Modulator In, Out, Carrier, Modulator, Processed, Link, Detectors, the bands' Vol, Pan, Noise,
//! Dry, Solo and Q are read at each frame, as the original reads them. Calf's Analyzer (a choice of what the unit's
//! spectrum display shows) is a choice field kept for the face: the spectrum is a drawing and is not ported, so the
//! field has no sound. The Bypass is not ported (the rack bypasses).
//!
//! Latency: none. Meters (the live frame, in Calf's order of the outputs): Carrier In L and R, their clip lights, Modulator
//! In L and R and theirs, Out L and R and theirs (peaks falling 20 dB a second, clip lights for three frames over 0 dBFS),
//! then the level of each band, 1 to 32 (the detectors' LEDs: the envelope of the band, in Calf's scale, computed at
//! the end of each block as Calf writes them). Forty-four little-endian `f32`s.

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{Biquad, CRand, Vumeter, sanitize_d};
use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s, sidechain_ports};

pub const ID: &str = "calf-vocoder";

/// Calf's `params_changed` runs once per run of 256 frames (the renderer's and the bench's blocks)
const RUN: u64 = 256;
/// The most bands and the most stages of a band
const BANDS_MAX: usize = 32;
const ORDER_MAX: usize = 8;
/// The live frame: 6 meters and their 6 clip lights (Calf's order: each meter's pair, then its clip pair), then the 32
/// band levels
pub const FRAME_LEN: usize = 12 + BANDS_MAX;
pub const FRAME_BYTES: usize = FRAME_LEN * 4;

/// The knobs, in the order of the schema's params (Calf's order of the parameters, the outputs, the bypass and the
/// analyzer's choice left out): the unit's own, then each band's six (Vol, Pan, Noise, Dry, Solo, Q), then Lower,
/// Upper and Tilt
const LINK: usize = 0;
const DETECTORS: usize = 1;
const CARRIER_IN: usize = 2;
const MOD_IN: usize = 3;
const OUT: usize = 4;
const CARRIER: usize = 5;
const MODULATOR: usize = 6;
const PROCESSED: usize = 7;
const ORDER: usize = 8;
const BANDS: usize = 9;
const HIQ: usize = 10;
const ATTACK: usize = 11;
const RELEASE: usize = 12;
const BAND: usize = 13;
const PER_BAND: usize = 6;
const LOWER: usize = BAND + PER_BAND * BANDS_MAX;
const UPPER: usize = LOWER + 1;
const TILT: usize = LOWER + 2;
const KNOBS: usize = TILT + 1;

/// A band's knobs, from its own offsets
const VOLUME: usize = 0;
const PAN: usize = 1;
const NOISE: usize = 2;
const DRY: usize = 3;
const SOLO: usize = 4;
const Q: usize = 5;

const fn band(b: usize, k: usize) -> usize {
    BAND + PER_BAND * b + k
}

const KEYS: [&str; KNOBS] = [
    "link",
    "detectors",
    "carrier_in",
    "mod_in",
    "out",
    "carrier",
    "modulator",
    "processed",
    "order",
    "bands",
    "hiq",
    "attack",
    "release",
    "volume1",
    "pan1",
    "noise1",
    "mod1",
    "solo1",
    "q1",
    "volume2",
    "pan2",
    "noise2",
    "mod2",
    "solo2",
    "q2",
    "volume3",
    "pan3",
    "noise3",
    "mod3",
    "solo3",
    "q3",
    "volume4",
    "pan4",
    "noise4",
    "mod4",
    "solo4",
    "q4",
    "volume5",
    "pan5",
    "noise5",
    "mod5",
    "solo5",
    "q5",
    "volume6",
    "pan6",
    "noise6",
    "mod6",
    "solo6",
    "q6",
    "volume7",
    "pan7",
    "noise7",
    "mod7",
    "solo7",
    "q7",
    "volume8",
    "pan8",
    "noise8",
    "mod8",
    "solo8",
    "q8",
    "volume9",
    "pan9",
    "noise9",
    "mod9",
    "solo9",
    "q9",
    "volume10",
    "pan10",
    "noise10",
    "mod10",
    "solo10",
    "q10",
    "volume11",
    "pan11",
    "noise11",
    "mod11",
    "solo11",
    "q11",
    "volume12",
    "pan12",
    "noise12",
    "mod12",
    "solo12",
    "q12",
    "volume13",
    "pan13",
    "noise13",
    "mod13",
    "solo13",
    "q13",
    "volume14",
    "pan14",
    "noise14",
    "mod14",
    "solo14",
    "q14",
    "volume15",
    "pan15",
    "noise15",
    "mod15",
    "solo15",
    "q15",
    "volume16",
    "pan16",
    "noise16",
    "mod16",
    "solo16",
    "q16",
    "volume17",
    "pan17",
    "noise17",
    "mod17",
    "solo17",
    "q17",
    "volume18",
    "pan18",
    "noise18",
    "mod18",
    "solo18",
    "q18",
    "volume19",
    "pan19",
    "noise19",
    "mod19",
    "solo19",
    "q19",
    "volume20",
    "pan20",
    "noise20",
    "mod20",
    "solo20",
    "q20",
    "volume21",
    "pan21",
    "noise21",
    "mod21",
    "solo21",
    "q21",
    "volume22",
    "pan22",
    "noise22",
    "mod22",
    "solo22",
    "q22",
    "volume23",
    "pan23",
    "noise23",
    "mod23",
    "solo23",
    "q23",
    "volume24",
    "pan24",
    "noise24",
    "mod24",
    "solo24",
    "q24",
    "volume25",
    "pan25",
    "noise25",
    "mod25",
    "solo25",
    "q25",
    "volume26",
    "pan26",
    "noise26",
    "mod26",
    "solo26",
    "q26",
    "volume27",
    "pan27",
    "noise27",
    "mod27",
    "solo27",
    "q27",
    "volume28",
    "pan28",
    "noise28",
    "mod28",
    "solo28",
    "q28",
    "volume29",
    "pan29",
    "noise29",
    "mod29",
    "solo29",
    "q29",
    "volume30",
    "pan30",
    "noise30",
    "mod30",
    "solo30",
    "q30",
    "volume31",
    "pan31",
    "noise31",
    "mod31",
    "solo31",
    "q31",
    "volume32",
    "pan32",
    "noise32",
    "mod32",
    "solo32",
    "q32",
    "lower",
    "upper",
    "tilt",
];

/// Calf's Analyzer list (the spectrum display's source), by the keys of the port
const ANALYZER_KEYS: [&str; 5] = ["off", "carrier", "modulator", "processed", "output"];

/// The rest of each band's pan: Calf's Pan is 0 (its two sides centred), the mono copy's pans stay there
const PAN_REST: [(usize, f32); BANDS_MAX] = pan_rest();

const fn pan_rest() -> [(usize, f32); BANDS_MAX] {
    let mut out = [(0usize, 0.0f32); BANDS_MAX];
    let mut b = 0;
    while b < BANDS_MAX {
        out[b] = (band(b, PAN), 0.0);
        b += 1;
    }
    out
}

/// `log(2)` of Calf's `log2_`
const LOG2: f64 = std::f64::consts::LN_2;
/// `(float)RAND_MAX` of the reference platform
const RAND_MAX_F: f32 = 2_147_483_647_u32 as f32;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-vocoder.name",
    kind: PluginKind::Effect,
    schemas,
    ports: sidechain_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // The gains of the path: Carrier In and Modulator In (64 each), the envelope's (Isolation / 2 + 4) * 4 (at most 32),
    // a band's Vol and Processed (16 each) and the 32 bands' sum, the filters' peak not counted
    tests: TestHints { max_level: 64.0 * 64.0 * 32.0 * 16.0 * 16.0 * 32.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    let mut node = NodeSchema::new("plugin:calf-vocoder", 1)
        .param(ParamSpec::new(KEYS[LINK], 0.0, 1.0, 1.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[DETECTORS], 0.0, 1.0, 1.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[CARRIER_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[MOD_IN], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[OUT], 0.015_625, 64.0, 1.0).scale(Scale::Log).unit("dB"))
        // (a gain whose minimum is 0 is linear: Calf's gain scale starts at 0)
        .param(ParamSpec::new(KEYS[CARRIER], 0.0, 16.0, 0.0).unit("dB"))
        .param(ParamSpec::new(KEYS[MODULATOR], 0.0, 16.0, 0.0).unit("dB"))
        .param(ParamSpec::new(KEYS[PROCESSED], 0.000_015_849, 16.0, 1.0).scale(Scale::Log).unit("dB"))
        .param(ParamSpec::new(KEYS[ORDER], 2.0, 9.0, 4.0).unit("coef"))
        .param(ParamSpec::new(KEYS[BANDS], 0.0, 4.0, 2.0).scale(Scale::Stepped).unit("coef"))
        .param(ParamSpec::new(KEYS[HIQ], 0.0, 1.0, 0.0).scale(Scale::Stepped))
        .param(ParamSpec::new(KEYS[ATTACK], 0.1, 500.0, 5.0).scale(Scale::Log).unit("ms"))
        .param(ParamSpec::new(KEYS[RELEASE], 0.1, 5000.0, 50.0).scale(Scale::Log).unit("ms"));
    for b in 0..BANDS_MAX {
        node = node
            .param(ParamSpec::new(KEYS[band(b, VOLUME)], 0.000_015_849, 16.0, 1.0).scale(Scale::Log).unit("coef"))
            .param(ParamSpec::new(KEYS[band(b, PAN)], -1.0, 1.0, 0.0).unit("coef"))
            .param(
                ParamSpec::new(KEYS[band(b, NOISE)], 0.000_015_849, 16.0, 0.000_015_849).scale(Scale::Log).unit("coef"),
            )
            .param(
                ParamSpec::new(KEYS[band(b, DRY)], 0.000_015_849, 16.0, 0.000_015_849).scale(Scale::Log).unit("coef"),
            )
            .param(ParamSpec::new(KEYS[band(b, SOLO)], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[band(b, Q)], 0.25, 4.0, 1.0).scale(Scale::Log).unit("coef"));
    }
    node = node
        .param(ParamSpec::new(KEYS[LOWER], 20.0, 20_000.0, 20.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[UPPER], 20.0, 20_000.0, 20_000.0).scale(Scale::Log).unit("Hz"))
        .param(ParamSpec::new(KEYS[TILT], -1.0, 1.0, 0.0).unit("coef"));
    vec![node.field(FieldSpec::choice("analyzer", &ANALYZER_KEYS, "off"))]
}

/// One band-pass stage's filter bank: `[side][stage][band]`, the side being the modulator's left and right (detector)
/// or the carrier's (modulator)
type Stages = [[[Biquad; BANDS_MAX]; ORDER_MAX]; 2];

struct Vocoder {
    knobs: Knobs<KNOBS>,
    rate: u32,
    /// Calf's `attack` and `release`: the envelope coefficients (in double), from the times at the last refresh
    attack: f64,
    release: f64,
    /// Calf's `bands` (the count of bands in use) and `order` (the stages of each band)
    bands: usize,
    order: usize,
    /// Whether a band is soloed (Calf's `get_solo`, at the block's start)
    solo: bool,
    /// The settings the filters were last computed from (Calf's `bands_old` and the rest; -1 and NaN: none yet)
    bands_old: i32,
    order_old: f32,
    hiq_old: f32,
    lower_old: f32,
    upper_old: f32,
    tilt_old: f32,
    q_old: [f32; BANDS_MAX],
    detector: Box<Stages>,
    modulator: Box<Stages>,
    /// Each band's envelope of the modulator, per side (double, as Calf keeps them)
    env: [[f64; BANDS_MAX]; 2],
    /// The highest envelope sum of each band since the last refresh (Calf's `led`), and the levels the block ended at
    led: [f32; BANDS_MAX],
    levels: [f32; BANDS_MAX],
    /// The meters: carrier L and R, modulator L and R, out L and R
    meters: [Vumeter; 6],
    /// The C `rand()` of the noise
    rand: CRand,
    /// The frames since the build: the settings are refreshed at each run's start
    pos: u64,
    /// The per-frame settings of each band as doubles, read from the knobs once per call
    mix: [BandMix; BANDS_MAX],
}

/// A band's Noise, Vol, Dry, Solo, and its balance as the factors on the two sides (1 on the side it leaves alone)
#[derive(Clone, Copy, Default)]
struct BandMix {
    noise: f64,
    volume: f64,
    dry: f64,
    solo: bool,
    pan_l: f64,
    pan_r: f64,
}

impl Vocoder {
    fn new(knobs: Knobs<KNOBS>, rate: u32) -> Self {
        let meter = Vumeter::new(1.0, f64::from(rate));
        let mut unit = Vocoder {
            knobs,
            rate,
            attack: 0.0,
            release: 0.0,
            bands: 0,
            order: 0,
            solo: false,
            bands_old: -1,
            order_old: -1.0,
            hiq_old: f32::NAN,
            lower_old: 0.0,
            upper_old: 0.0,
            tilt_old: 0.0,
            q_old: [f32::NAN; BANDS_MAX],
            detector: Box::new([[[Biquad::default(); BANDS_MAX]; ORDER_MAX]; 2]),
            modulator: Box::new([[[Biquad::default(); BANDS_MAX]; ORDER_MAX]; 2]),
            env: [[0.0; BANDS_MAX]; 2],
            led: [0.0; BANDS_MAX],
            levels: [0.0; BANDS_MAX],
            meters: [meter; 6],
            rand: CRand::default(),
            pos: 0,
            mix: [BandMix::default(); BANDS_MAX],
        };
        // Calf's activation: the settings, then the filters
        unit.params_changed();
        unit
    }

    /// The band levels Calf writes at a block's end (its `led` through the detectors' scale), from the block just run
    fn led_levels(&self) -> [f32; BANDS_MAX] {
        let mut out = [0.0f32; BANDS_MAX];
        if self.knobs.get(DETECTORS) > 0.5 {
            for (o, led) in out.iter_mut().zip(&self.led) {
                let x = (led / 2.0) * self.order as f32;
                *o = (1.0 + f64::from(x).ln() / LOG2 / 10.0).max(0.0) as f32;
            }
        }
        out
    }

    /// Calf's `params_changed`: the envelopes' times, the band count and the stages, the filters when their settings
    /// moved, then the solo state (Calf's `get_solo` at the block's start)
    fn params_changed(&mut self) {
        let k = &self.knobs;
        // `*params * srate * 0.001` is a float product, then double
        let srate = self.rate as f32;
        self.attack = (0.01f64.ln() / (f64::from(k.get(ATTACK) * srate) * 0.001)).exp();
        self.release = (0.01f64.ln() / (f64::from(k.get(RELEASE) * srate) * 0.001)).exp();
        let b = k.get(BANDS) as i32;
        self.bands = ((b + 2) * 4 + if b > 1 { (b - 2) * 4 } else { 0 }) as usize;
        let order_p = k.get(ORDER);
        self.order = order_p.min(8.0) as usize;
        let mut draw = false;
        for (i, old) in self.q_old.iter_mut().enumerate() {
            let q = k.get(band(i, Q));
            if *old != q {
                draw = true;
                *old = q;
            }
        }
        let (hiq, lower, upper, tilt) = (k.get(HIQ), k.get(LOWER), k.get(UPPER), k.get(TILT));
        let bands = self.bands as i32;
        if draw
            || bands != self.bands_old
            || order_p != self.order_old
            || hiq != self.hiq_old
            || lower != self.lower_old
            || upper != self.upper_old
            || tilt != self.tilt_old
        {
            // the Q of the stages: the fraction of Isolation sets it, in dB, over the stage count
            let frac = order_p.min(8.999) % 1.0;
            let q_base = 10f64.powf((f64::from(frac) * (7.0 / 1.3f64.powf(self.order as f64))) / 20.0) as f32;
            let q = q_base + hiq;
            self.bands_old = bands;
            self.order_old = order_p;
            self.hiq_old = hiq;
            self.lower_old = lower;
            self.upper_old = upper;
            self.tilt_old = tilt;
            let tilt_down = tilt < 0.0;
            let (to, from) = if tilt_down { (lower, upper) } else { (upper, lower) };
            let tilt_abs = tilt.abs();
            let mut freq = from;
            for i in 0..self.bands {
                let at = if tilt_down { self.bands - i - 1 } else { i };
                let log_freq = freq.log10();
                let q_band = q * k.get(band(at, Q));
                let step = (to.log10() - log_freq) / (self.bands - i) as f32 * (1.0 + tilt_abs);
                let f = 10f64.powf(f64::from(log_freq) + 0.5 * f64::from(step)) as f32;
                self.detector[0][0][at].set_bp_rbj(f64::from(f), f64::from(q_band), f64::from(self.rate), 1.0);
                let src = self.detector[0][0][at];
                for j in 0..self.order {
                    if j > 0 {
                        self.detector[0][j][at].copy_coeffs(&src);
                    }
                    self.detector[1][j][at].copy_coeffs(&src);
                    self.modulator[0][j][at].copy_coeffs(&src);
                    self.modulator[1][j][at].copy_coeffs(&src);
                }
                freq = 10f64.powf(f64::from(log_freq + step)) as f32;
            }
        }
        self.solo = (0..self.bands).any(|i| k.get(band(i, SOLO)) != 0.0);
    }

    /// The bands' settings the frames read (the knobs only move between calls)
    fn read_mix(&mut self) {
        let k = &self.knobs;
        for (i, m) in self.mix.iter_mut().enumerate() {
            let pan = k.get(band(i, PAN));
            *m = BandMix {
                noise: f64::from(k.get(band(i, NOISE))),
                volume: f64::from(k.get(band(i, VOLUME))),
                dry: f64::from(k.get(band(i, DRY))),
                solo: k.get(band(i, SOLO)) != 0.0,
                pan_l: if pan > 0.0 { f64::from(-pan + 1.0) } else { 1.0 },
                pan_r: if pan < 0.0 { f64::from(pan + 1.0) } else { 1.0 },
            };
        }
    }

    /// One frame: the carrier (the channel's own signal) and the modulator (the key, silence when none)
    fn sample(&mut self, in_l: f32, in_r: f32, key: [f32; 2]) -> [f32; 2] {
        let k = &self.knobs;
        let link = k.get(LINK) > 0.5;
        let detect = k.get(DETECTORS) > 0.5;
        let carrier_in = k.get(CARRIER_IN);
        let mod_in = k.get(MOD_IN);
        let c_l = f64::from(in_l * carrier_in);
        let c_r = f64::from(in_r * carrier_in);
        let m_l = f64::from(key[0] * mod_in);
        let m_r = f64::from(key[1] * mod_in);
        let n_l = f64::from(self.rand.next() as f32 / RAND_MAX_F);
        let n_r = f64::from(self.rand.next() as f32 / RAND_MAX_F);

        let (mut p_l, mut p_r) = (0.0f64, 0.0f64);
        let processed = f64::from(k.get(PROCESSED));
        let level = (self.order as f32 / 2.0 + 4.0) as f64;
        for i in 0..self.bands {
            let mut ml = m_l;
            let mut mr = m_r;
            let mix = self.mix[i];
            let mut cl = c_l + n_l * mix.noise;
            let mut cr = c_r + n_r * mix.noise;
            if (self.solo && mix.solo) || !self.solo {
                for j in 0..self.order {
                    if link {
                        ml = self.detector[0][j][i].process(ml.max(mr));
                        mr = ml;
                    } else {
                        ml = self.detector[0][j][i].process(ml);
                        mr = self.detector[1][j][i].process(mr);
                    }
                    cl = self.modulator[0][j][i].process(cl);
                    cr = self.modulator[1][j][i].process(cr);
                }
                // the level by the envelope, with the levelling of the stage count
                cl *= self.env[0][i] * level * 4.0;
                cr *= self.env[1][i] * level * 4.0;
                cl *= mix.volume;
                cr *= mix.volume;
                cl += ml * mix.dry;
                cr += mr * mix.dry;
                // the balance (a factor of 1 leaves a side as it is)
                cl *= mix.pan_l;
                cr *= mix.pan_r;
                p_l += cl * processed;
                p_r += cr * processed;
            }
            // the level the block ends at (Calf's LED), then the envelopes follow the filtered modulator
            if detect {
                let sum = self.env[0][i] + self.env[1][i];
                if sum > f64::from(self.led[i]) {
                    self.led[i] = sum as f32;
                }
            }
            let (al, ar) = (ml.abs(), mr.abs());
            self.env[0][i] =
                sanitize_d(if al > self.env[0][i] { self.attack } else { self.release } * (self.env[0][i] - al) + al);
            self.env[1][i] =
                sanitize_d(if ar > self.env[1][i] { self.attack } else { self.release } * (self.env[1][i] - ar) + ar);
        }

        let mut out_l = p_l;
        let mut out_r = p_r;
        // the dry carrier and the dry modulator
        out_l += c_l * f64::from(k.get(CARRIER));
        out_r += c_r * f64::from(k.get(CARRIER));
        out_l += m_l * f64::from(k.get(MODULATOR));
        out_r += m_r * f64::from(k.get(MODULATOR));
        let out = f64::from(k.get(OUT));
        out_l *= out;
        out_r *= out;

        self.meters[0].process(c_l as f32);
        self.meters[1].process(c_r as f32);
        self.meters[2].process(m_l as f32);
        self.meters[3].process(m_r as f32);
        self.meters[4].process(out_l as f32);
        self.meters[5].process(out_r as f32);
        [out_l as f32, out_r as f32]
    }
}

impl Effect for Vocoder {
    const SIDECHAIN: bool = true;

    /// Pan only sets the two sides apart: a mono channel keeps it at rest
    const MONO_REST: &'static [(usize, f32)] = &PAN_REST;

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_keyed(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        self.read_mix();
        for (i, frame) in frames.iter_mut().enumerate() {
            if self.pos % RUN == 0 {
                self.params_changed();
            }
            self.pos += 1;
            let k = key.map_or([0.0; 2], |k| k[i]);
            *frame = self.sample(frame[0], frame[1], k);
            // the block's end: the band levels Calf writes there
            if self.pos % RUN == 0 {
                self.levels = self.led_levels();
                self.led = [0.0; BANDS_MAX];
            }
        }
        let len = frames.len();
        for m in &mut self.meters {
            m.fall(len);
        }
    }

    fn reset(&mut self) {
        for side in 0..2 {
            for j in 0..ORDER_MAX {
                for b in 0..BANDS_MAX {
                    self.detector[side][j][b].clear_state();
                    self.modulator[side][j][b].clear_state();
                }
            }
        }
        self.env = [[0.0; BANDS_MAX]; 2];
        self.led = [0.0; BANDS_MAX];
        self.levels = [0.0; BANDS_MAX];
        self.meters = [Vumeter::new(1.0, f64::from(self.rate)); 6];
    }

    /// The sound goes on: the filters' states, the envelopes, the meters and the noise's sequence. The coefficients
    /// stay those of this unit's own settings
    fn adopt(&mut self, old: &mut Self) -> bool {
        for side in 0..2 {
            for j in 0..ORDER_MAX {
                for b in 0..BANDS_MAX {
                    let (d_new, d_old) = (&mut self.detector[side][j][b], &old.detector[side][j][b]);
                    (d_new.w1, d_new.w2) = (d_old.w1, d_old.w2);
                    let (m_new, m_old) = (&mut self.modulator[side][j][b], &old.modulator[side][j][b]);
                    (m_new.w1, m_new.w2) = (m_old.w1, m_old.w2);
                }
            }
        }
        self.env = old.env;
        self.led = old.led;
        self.levels = old.levels;
        self.meters = old.meters;
        self.rand = old.rand;
        self.pos = old.pos;
        true
    }

    /// The live frame: the meters and their clip lights in Calf's order, then the band levels
    fn display(&mut self, frame: &mut [u8]) {
        let lit = |m: &Vumeter| if m.clip > 0.0 { 1.0 } else { 0.0 };
        let m = &self.meters;
        let mut v = [0.0f32; FRAME_LEN];
        v[0] = m[0].level;
        v[1] = m[1].level;
        v[2] = lit(&m[0]);
        v[3] = lit(&m[1]);
        v[4] = m[2].level;
        v[5] = m[3].level;
        v[6] = lit(&m[2]);
        v[7] = lit(&m[3]);
        v[8] = m[4].level;
        v[9] = m[5].level;
        v[10] = lit(&m[4]);
        v[11] = lit(&m[5]);
        v[12..].copy_from_slice(&self.levels);
        put_f32s(frame, &v);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Vocoder::new(knobs, rate)))
}
