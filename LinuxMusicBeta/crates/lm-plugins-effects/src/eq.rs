//! Eq (F-FX-015: legacy `plugins/Eq`): input and output gain, a high-pass and a low-pass of 12, 24 or 48 dB/oct,
//! two shelves and four peaks, each band switched on or off.
//!
//! The unit (its rack face: an eight-band parametric of the early nineties, 2U) is the whole signal path of such a
//! box (docs/rack-sound.md), clean on purpose: a digital parametric of the 90s is made of its converters and its
//! filters, and its work is in how the filters are drawn.
//! - the input trim, then the box's front-end hiss (-106 dBFS, shaped by the bands after it, as an analog front end's
//!   would be), then a 20-bit converter at the engine's clock (triangular dither, hard clip at full scale: a signal
//!   over 0 dBFS at the trim's output clips there, as it does in a real converter);
//! - the eight bands in double precision, in the order of the face: high-pass, low shelf, four peaks, high shelf,
//!   low-pass. The legacy ran them in single precision
//!   and drew them with the cookbook's bilinear transform, which squeezes everything near Nyquist. Here each section
//!   is the analog prototype (the cookbook's own: the same shelves, peaks and Q) with its poles mapped by `exp(sT)`
//!   and its zeros chosen to match the prototype's magnitude at DC, at Nyquist and at the centre (Vicanek's matched
//!   second-order filters), so a peak at 15 kHz or a shelf at 12 kHz keeps the shape it has at 1 kHz, and the
//!   bandwidth of a peak is the cookbook's (octaves of the digital axis, so it does not narrow toward Nyquist).
//!   `analog_db` is the response that is aimed at, `digital_db` the one that is made. Each section is also designed
//!   by the prewarped bilinear transform, and the design nearer the prototype over the band (160 points) is kept;
//! - the passes are Butterworth at their default resonance (0.707): 12 dB/oct one section, 24 two (Q 0.541, 1.307),
//!   48 four (Q 0.510, 0.601, 0.900, 2.563), -3 dB at the corner. The legacy cascaded identical 0.707 sections, which
//!   is -6 dB at the corner at 24 and -12 at 48 and a soft knee. The resonance knob scales the highest-Q section by
//!   `res / 0.707` and leaves the others, so the peak of a steep pass is the knob's own (a resonance of 10 is +20 dB
//!   at every slope; it was +80 dB at 48 dB/oct in the legacy);
//! - the controls glide: the frequency, the resonance and the gain of a band move toward the knob in steps every 32
//!   frames (about 7 ms), and a band switched on or off is mixed in or out over 3 ms, so nothing clicks. The legacy
//!   crossfaded two filters over each call, which made the result depend on the block size;
//! - the output trim and a second 20-bit converter (dither and the clip at full scale).
//!
//! Measured (tests/eq.rs): flat to 0.001 dB with every band off; the floor with silence at the input -105.7 dBFS (the
//! hiss and the converters' quantisation), -93.9 with four bands boosted 18 dB; no harmonic at 0 VU (the second and
//! third are under 1e-6 of the tone: the residue is the floor); a tone 20 dB over 0 VU clips at full scale. Near
//! Nyquist the worst error against the prototype up to 0.95 of Nyquist: a peak at 15 kHz 0.94 dB (the bilinear
//! transform: 8.4), a shelf at 12 kHz 0.82 (1.9), a low-pass at 18 kHz 0.62 (22). A narrow peak at 20 kHz, half of
//! it beyond Nyquist, is 8.2 dB off in both designs; a high shelf of resonance 1.5 and +18 dB at 12 kHz is 3.9 dB.
//!
//! State, version 1: parameters `inputGain` and `outputGain` (−60–20 dB, 0); `hpActive`, `hpFreq` (20–20 000 Hz, 31),
//! `hpRes` (0.003–10, 0.707); `lowShelfActive`, `lowShelfFreq` (80), `lowShelfRes` (0.55–10, 0.707),
//! `lowShelfGain` (−18–18 dB, 0); for each peak `n` (1–4) `peak<n>Active`, `peak<n>Freq` (120, 250, 2000, 4000),
//! `peak<n>Bw` (0.1–4 octaves, 0.3), `peak<n>Gain` (−18–18 dB, 0); `highShelfActive`, `highShelfFreq` (12 000),
//! `highShelfRes`, `highShelfGain`; `lpActive`, `lpFreq` (18 000), `lpRes`. Every `…Active` is a switch, off.
//! Fields `hpSlope` and `lpSlope` (`12db`, `24db`, `48db`; `12db`), and `analyseIn` and `analyseOut` (the window's
//! spectrum of the input and of the output, on; they change nothing in the sound).
//!
//! The window's live frame: the peaks of the input and of the output of each side since the last frame, four
//! little-endian `f32` (the legacy faders' meters). The spectrum the window draws is the host's analysis of the
//! channel's audio, not part of the plugin's frame.

use std::sync::LazyLock;

use lm_base::Result;
use lm_dsp::character::{Converter, Hiss};
use lm_dsp::math::dbfs_to_amp;
use lm_dsp::spectrum::{BANDS, Spectrum};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s, raise_peaks};
use std::f64::consts::{LN_2, PI};

pub const ID: &str = "eq";

/// The live frame, in `f32` words: `[0..4)` the input's then the output's peaks (left, right; linear), `[4]` and `[5]`
/// the lowest and the highest frequency of the spectrum's bands (Hz, logarithmically spaced from one to the other),
/// `[6]` the bands per spectrum, `[7]` unused (0), `[8..8+BANDS)` the input's spectrum and `[8+BANDS..8+2*BANDS)` the
/// output's, in dBFS (NaN while its analyser is off, the `analyseIn` and `analyseOut` fields)
pub const FRAME_FLOATS: usize = 8 + 2 * BANDS;
/// Where the input's and the output's spectra start in the frame
pub const SPECTRUM_IN: usize = 8;
pub const SPECTRUM_OUT: usize = 8 + BANDS;
const COUNT: usize = 32;
const KEYS: [&str; COUNT] = [
    "inputGain",
    "outputGain",
    "hpActive",
    "hpFreq",
    "hpRes",
    "lowShelfActive",
    "lowShelfFreq",
    "lowShelfRes",
    "lowShelfGain",
    "peak1Active",
    "peak1Freq",
    "peak1Bw",
    "peak1Gain",
    "peak2Active",
    "peak2Freq",
    "peak2Bw",
    "peak2Gain",
    "peak3Active",
    "peak3Freq",
    "peak3Bw",
    "peak3Gain",
    "peak4Active",
    "peak4Freq",
    "peak4Bw",
    "peak4Gain",
    "highShelfActive",
    "highShelfFreq",
    "highShelfRes",
    "highShelfGain",
    "lpActive",
    "lpFreq",
    "lpRes",
];
const PEAK_FREQS: [f64; 4] = [120.0, 250.0, 2000.0, 4000.0];
pub const SLOPE_KEYS: &[&str] = &["12db", "24db", "48db"];

static SLOPES: LazyLock<Box<[&'static str]>> = LazyLock::new(|| SLOPE_KEYS.into());

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.eq.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 4 * FRAME_FLOATS }),
    build,
    tests: TestHints::new(),
};

/// How many sections a pass of this slope has
fn slope(key: &str) -> Option<usize> {
    match key {
        "12db" => Some(1),
        "24db" => Some(2),
        "48db" => Some(4),
        _ => None,
    }
}

fn schemas() -> Vec<NodeSchema> {
    let switch = |key| ParamSpec::new(key, 0.0, 1.0, 0.0).scale(Scale::Stepped);
    let freq = |key, def| ParamSpec::new(key, 20.0, 20_000.0, def).scale(Scale::Log).unit("Hz");
    let gain = |key| ParamSpec::new(key, -18.0, 18.0, 0.0).unit("dB");
    let mut s = NodeSchema::new("plugin:eq", 1)
        .param(ParamSpec::new(KEYS[0], -60.0, 20.0, 0.0).unit("dB"))
        .param(ParamSpec::new(KEYS[1], -60.0, 20.0, 0.0).unit("dB"))
        .param(switch(KEYS[2]))
        .param(freq(KEYS[3], 31.0))
        .param(ParamSpec::new(KEYS[4], 0.003, 10.0, 0.707))
        .param(switch(KEYS[5]))
        .param(freq(KEYS[6], 80.0))
        .param(ParamSpec::new(KEYS[7], 0.55, 10.0, 0.707))
        .param(gain(KEYS[8]));
    for (p, def) in PEAK_FREQS.iter().enumerate() {
        let k = 9 + 4 * p;
        s = s
            .param(switch(KEYS[k]))
            .param(freq(KEYS[k + 1], *def))
            .param(ParamSpec::new(KEYS[k + 2], 0.1, 4.0, 0.3).unit("oct"))
            .param(gain(KEYS[k + 3]));
    }
    s = s
        .param(switch(KEYS[25]))
        .param(freq(KEYS[26], 12_000.0))
        .param(ParamSpec::new(KEYS[27], 0.55, 10.0, 0.707))
        .param(gain(KEYS[28]))
        .param(switch(KEYS[29]))
        .param(freq(KEYS[30], 18_000.0))
        .param(ParamSpec::new(KEYS[31], 0.003, 10.0, 0.707));
    vec![
        s.field(FieldSpec::choice("hpSlope", &SLOPES, "12db"))
            .field(FieldSpec::choice("lpSlope", &SLOPES, "12db"))
            .field(FieldSpec::bool("analyseIn", true))
            .field(FieldSpec::bool("analyseOut", true)),
    ]
}

/// The filters of the eight bands
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    HighPass,
    LowPass,
    LowShelf,
    HighShelf,
    /// A peak: its third control is the bandwidth in octaves
    Peak,
}

/// A polynomial in the normalised Laplace variable (`s / w0`): `[s², s, 1]`
type Poly = [f64; 3];

/// The prototype of one section: numerator and denominator (the cookbook's analog shelves, peaks and passes). `q` is
/// the resonance of a pass or a shelf and the bandwidth in octaves of a peak; `gain` is in dB; `w0` the centre in rad
/// per sample
fn prototype(kind: Kind, q: f64, gain: f64, w0: f64) -> (Poly, Poly) {
    let a = 10f64.powf(gain / 40.0);
    match kind {
        Kind::LowPass => ([0.0, 0.0, 1.0], [1.0, 1.0 / q, 1.0]),
        Kind::HighPass => ([1.0, 0.0, 0.0], [1.0, 1.0 / q, 1.0]),
        Kind::Peak => {
            // the bandwidth of the cookbook: in octaves of the digital axis, so that it does not narrow toward Nyquist
            let qp = 1.0 / (2.0 * (LN_2 / 2.0 * q * w0 / w0.sin()).sinh());
            ([1.0, a / qp, 1.0], [1.0, 1.0 / (a * qp), 1.0])
        }
        Kind::LowShelf => {
            let r = a.sqrt() / q;
            ([a, a * r, a * a], [a, r, 1.0])
        }
        Kind::HighShelf => {
            let r = a.sqrt() / q;
            ([a * a, a * r, a], [1.0, r, a])
        }
    }
}

/// The Butterworth Q of the sections of a pass of 1, 2 or 4 sections (12, 24 and 48 dB/oct), the highest last
const BUTTERWORTH: [&[f64]; 3] = [&[0.707_106_8], &[0.541_196_1, 1.306_563], &[0.509_795_6, 0.601_344_9, 0.899_976_2, 2.562_915_4]];

/// The Q of each section of a pass of `sections` sections at the resonance `res`: the highest-Q section is scaled by
/// `res / 0.707`, the others stay Butterworth
fn section_qs(res: f64, sections: usize) -> ([f64; 4], usize) {
    let table = BUTTERWORTH[match sections {
        1 => 0,
        2 => 1,
        _ => 2,
    }];
    let mut qs = [0.0; 4];
    qs[..table.len()].copy_from_slice(table);
    qs[table.len() - 1] *= res / 0.707_106_8;
    (qs, table.len())
}

/// The sections of a band: a pass has up to four, the others one
fn band_sections(kind: Kind, q: f64, gain: f64, sections: usize, w0: f64) -> ([(Poly, Poly); 4], usize) {
    let mut out = [([0.0; 3], [1.0, 0.0, 0.0]); 4];
    if matches!(kind, Kind::HighPass | Kind::LowPass) {
        let (qs, n) = section_qs(q, sections);
        for (o, &s) in out.iter_mut().zip(&qs[..n]) {
            *o = prototype(kind, s, 0.0, w0);
        }
        (out, n)
    } else {
        out[0] = prototype(kind, q, gain, w0);
        (out, 1)
    }
}

fn mag2(p: &Poly, w: f64) -> f64 {
    let re = p[2] - p[0] * w * w;
    let im = p[1] * w;
    re * re + im * im
}

/// The magnitude in dB of a band's analog prototype at `at` Hz: the response the digital filters aim at at the engine's `rate` (`sections` is 1, 2 or 4 for a pass: its slope)
pub fn analog_db(kind: Kind, freq: f64, q: f64, gain: f64, sections: usize, rate: f64, at: f64) -> f64 {
    let w0 = 2.0 * PI * freq.min(0.49 * rate) / rate;
    let (secs, n) = band_sections(kind, q, gain, sections, w0);
    secs[..n].iter().map(|(num, den)| 10.0 * (mag2(num, at / freq) / mag2(den, at / freq)).max(1e-30).log10()).sum()
}

/// One biquad in double precision (transposed direct form II, one memory per side)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Section {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}

impl Section {
    #[inline]
    fn run(&mut self, x: f64, ch: usize) -> f64 {
        let z = &mut self.z[ch];
        let y = self.b[0] * x + z[0];
        z[0] = self.b[1] * x - self.a[0] * y + z[1];
        z[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    fn clear(&mut self) {
        self.z = [[0.0; 2]; 2];
    }

    /// The magnitude in dB at the frequency `w` (rad per sample)
    fn db(&self, w: f64) -> f64 {
        let at = |c: [f64; 3]| {
            let (re, im) = (c[0] + c[1] * w.cos() + c[2] * (2.0 * w).cos(), -c[1] * w.sin() - c[2] * (2.0 * w).sin());
            re * re + im * im
        };
        10.0 * (at(self.b) / at([1.0, self.a[0], self.a[1]])).max(1e-30).log10()
    }
}

/// The section for a prototype at the centre `w0` (rad per sample): the one of two designs that stays nearer to the
/// prototype's magnitude over the audio band (160 points, 20 Hz to 0.9 of Nyquist). One matches the prototype at DC,
/// at Nyquist and at the centre, with the poles by `exp(sT)` (Vicanek, "Matched second-order digital filters"): it
/// follows the prototype near Nyquist. The other is the bilinear transform prewarped at the centre: it is nearer
/// for a narrow peak high in the band, and is what the matched one falls back to if its three points cannot be
/// met. (Run when a control moves, a few thousand operations: nothing is allocated)
fn design(num: &Poly, den: &Poly, w0: f64) -> Section {
    let plain = bilinear(num, den, w0);
    let Some(matched) = matched(num, den, w0) else { return plain };
    let (mut off_matched, mut off_plain) = (0.0f64, 0.0f64);
    for i in 0..160 {
        let w = 0.0026 * (0.9 * PI / 0.0026).powf(f64::from(i) / 159.0);
        let want = 10.0 * (mag2(num, w / w0) / mag2(den, w / w0)).max(1e-30).log10();
        off_matched = off_matched.max((matched.db(w) - want).abs());
        off_plain = off_plain.max((plain.db(w) - want).abs());
    }
    if off_matched <= off_plain { matched } else { plain }
}

fn matched(num: &Poly, den: &Poly, w0: f64) -> Option<Section> {
    // the poles of den[0] s² + den[1] s + den[2], mapped to the z plane
    let disc = den[1] * den[1] - 4.0 * den[0] * den[2];
    let (a1, a2) = if disc >= 0.0 {
        let r = disc.sqrt();
        let (p1, p2) = ((-den[1] + r) / (2.0 * den[0]), (-den[1] - r) / (2.0 * den[0]));
        (-((w0 * p1).exp() + (w0 * p2).exp()), (w0 * (p1 + p2)).exp())
    } else {
        let (re, im) = (-den[1] / (2.0 * den[0]), (-disc).sqrt() / (2.0 * den[0]));
        let rad = (w0 * re).exp();
        (-2.0 * rad * (w0 * im).cos(), rad * rad)
    };
    let (big0, big1, big2) = ((1.0 + a1 + a2).powi(2), (1.0 - a1 + a2).powi(2), -4.0 * a2);
    let target = |w: f64| mag2(num, w / w0) / mag2(den, w / w0);
    let phi = |w: f64| {
        let s2 = (w / 2.0).sin().powi(2);
        (1.0 - s2, s2, 4.0 * (1.0 - s2) * s2)
    };
    let (p0, p1, p2) = phi(w0);
    let a_at_w0 = big0 * p0 + big1 * p1 + big2 * p2;
    let (m0, m1) = (big0 * target(0.0), big1 * target(PI));
    let m2 = (target(w0) * a_at_w0 - m0 * p0 - m1 * p1) / p2;
    let (r0, r1) = (m0.sqrt(), m1.sqrt());
    let w = 0.5 * (r0 + r1);
    let disc = w * w + m2;
    if !(disc >= 0.0) || !w.is_finite() {
        return None;
    }
    let b0 = 0.5 * (w + disc.sqrt());
    let b1 = 0.5 * (r0 - r1);
    let b2 = -m2 / (4.0 * b0);
    (b0.is_finite() && b0 != 0.0 && b2.is_finite()).then_some(Section { b: [b0, b1, b2], a: [a1, a2], z: [[0.0; 2]; 2] })
}

fn bilinear(num: &Poly, den: &Poly, w0: f64) -> Section {
    let k = 1.0 / (w0 / 2.0).tan();
    let z = |p: &Poly| [p[0] * k * k + p[1] * k + p[2], 2.0 * (p[2] - p[0] * k * k), p[0] * k * k - p[1] * k + p[2]];
    let (n, d) = (z(num), z(den));
    Section { b: [n[0] / d[0], n[1] / d[0], n[2] / d[0]], a: [d[1] / d[0], d[2] / d[0]], z: [[0.0; 2]; 2] }
}

/// The magnitude in dB of the digital band as the plugin makes it, at `at` Hz, at the engine's `rate`
pub fn digital_db(kind: Kind, freq: f64, q: f64, gain: f64, sections: usize, rate: f64, at: f64) -> f64 {
    let w0 = 2.0 * PI * freq.min(0.49 * rate) / rate;
    let (secs, n) = band_sections(kind, q, gain, sections, w0);
    secs[..n].iter().map(|(num, den)| design(num, den, w0).db(2.0 * PI * at / rate)).sum()
}

/// The frames between two steps of the controls toward their knobs
const STEP: u32 = 32;
/// How much of the way to the knob a control takes each step (about 7 ms)
const GLIDE: f64 = 0.1;

/// One band: its sections, the controls gliding to their knobs and its switch mixed in and out
#[derive(Clone, Debug)]
struct Band {
    kind: Kind,
    sections: [Section; 4],
    count: usize,
    /// How many sections a pass has now (its slope)
    steps: usize,
    /// The knobs: `ln` of the frequency, `ln` of the third control, the gain in dB, the switch
    target: [f64; 3],
    now: [f64; 3],
    mix: f64,
    on: bool,
    /// The coefficients are out of date
    stale: bool,
}

impl Band {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            sections: [Section::default(); 4],
            count: 1,
            steps: 1,
            target: [0.0; 3],
            now: [0.0; 3],
            mix: 0.0,
            on: false,
            stale: true,
        }
    }

    fn aim(&mut self, on: bool, freq: f32, q: f32, gain: f32, steps: usize) {
        self.target = [f64::from(freq.max(1.0)).ln(), f64::from(q.max(1e-4)).ln(), f64::from(gain)];
        self.on = on;
        if steps != self.steps {
            self.steps = steps;
            self.stale = true;
        }
    }

    /// Straight to the knobs (at the build)
    fn snap(&mut self, rate: f64) {
        self.now = self.target;
        self.mix = if self.on { 1.0 } else { 0.0 };
        self.stale = true;
        self.design(rate);
    }

    /// One step of the controls toward the knobs
    fn step(&mut self, rate: f64) {
        for (n, t) in self.now.iter_mut().zip(&self.target) {
            if *n != *t {
                *n = if (*t - *n).abs() < 1e-4 { *t } else { *n + (*t - *n) * GLIDE };
                self.stale = true;
            }
        }
        self.design(rate);
    }

    fn design(&mut self, rate: f64) {
        if !self.stale {
            return;
        }
        self.stale = false;
        let w0 = 2.0 * PI * self.now[0].exp().min(0.49 * rate) / rate;
        let (secs, n) = band_sections(self.kind, self.now[1].exp(), self.now[2], self.steps, w0);
        self.count = n;
        for (s, (num, den)) in self.sections.iter_mut().zip(&secs[..n]) {
            let z = s.z;
            *s = design(num, den, w0);
            s.z = z;
        }
    }

    fn clear(&mut self) {
        self.sections.iter_mut().for_each(Section::clear);
    }

    /// One frame through the band (the switch mixed in over 3 ms)
    #[inline]
    fn run(&mut self, x: [f64; 2], mix_step: f64) -> [f64; 2] {
        let goal = if self.on { 1.0 } else { 0.0 };
        if self.mix != goal {
            self.mix = if (goal - self.mix).abs() < 1e-4 { goal } else { self.mix + (goal - self.mix) * mix_step };
        }
        if self.mix == 0.0 {
            self.clear();
            return x;
        }
        let mut y = x;
        for s in &mut self.sections[..self.count] {
            y = [s.run(y[0], 0), s.run(y[1], 1)];
        }
        if self.mix == 1.0 {
            y
        } else {
            [x[0] + self.mix * (y[0] - x[0]), x[1] + self.mix * (y[1] - x[1])]
        }
    }
}

/// The eight bands in the order of the face, and the clock that steps their controls
#[derive(Clone, Debug)]
struct Bank {
    rate: f64,
    mix_step: f64,
    bands: [Band; 8],
    clock: u32,
}

impl Bank {
    fn new(rate: f32) -> Self {
        let rate = f64::from(rate);
        Self {
            rate,
            mix_step: 1.0 - (-1.0 / (0.003 * rate)).exp(),
            bands: [
                Band::new(Kind::HighPass),
                Band::new(Kind::LowShelf),
                Band::new(Kind::Peak),
                Band::new(Kind::Peak),
                Band::new(Kind::Peak),
                Band::new(Kind::Peak),
                Band::new(Kind::HighShelf),
                Band::new(Kind::LowPass),
            ],
            clock: 0,
        }
    }

    fn reset(&mut self) {
        self.bands.iter_mut().for_each(Band::clear);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames.iter_mut() {
            if self.clock % STEP == 0 {
                for b in &mut self.bands {
                    b.step(self.rate);
                }
            }
            self.clock = self.clock.wrapping_add(1);
            let mut x = [f64::from(frame[0]), f64::from(frame[1])];
            for b in &mut self.bands {
                x = b.run(x, self.mix_step);
            }
            *frame = [x[0] as f32, x[1] as f32];
        }
    }
}

/// The hiss of the front end, and the converters' word
const FRONT_HISS: f32 = -106.0;
const BITS: u32 = 20;

struct Equalizer {
    knobs: Knobs<COUNT>,
    slopes: [usize; 2],
    bank: Bank,
    hiss: Hiss,
    adc: Converter,
    dac: Converter,
    peaks: [[f32; 2]; 2],
    /// The analysers (input, output), made with the plugin; `None`: that analyser is off
    spectra: [Option<Spectrum>; 2],
}

impl Equalizer {
    fn new(knobs: Knobs<COUNT>, slopes: [usize; 2], rate: f32, seed: u64, spectra: [Option<Spectrum>; 2]) -> Self {
        let mut eq = Self {
            knobs,
            slopes,
            bank: Bank::new(rate),
            hiss: Hiss::new(seed ^ 0x9e37_79b9),
            adc: Converter::new(BITS, rate, rate, seed),
            dac: Converter::new(BITS, rate, rate, seed.rotate_left(17)),
            peaks: [[0.0; 2]; 2],
            spectra,
        };
        eq.aim();
        let rate = f64::from(rate);
        eq.bank.bands.iter_mut().for_each(|b| b.snap(rate));
        eq
    }

    /// The bands' controls to the knobs' values
    fn aim(&mut self) {
        let k = &self.knobs;
        let at = [(2, false), (5, true), (9, true), (13, true), (17, true), (21, true), (25, true), (29, false)];
        for ((band, (from, gain)), steps) in self.bank.bands.iter_mut().zip(at).zip([self.slopes[0], 1, 1, 1, 1, 1, 1, self.slopes[1]]) {
            band.aim(k.on(from), k.get(from + 1), k.get(from + 2), if gain { k.get(from + 3) } else { 0.0 }, steps);
        }
    }
}

impl Effect for Equalizer {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        raise_peaks(&mut self.peaks[0], frames);
        if let Some(a) = &mut self.spectra[0] {
            a.push(frames);
        }
        self.aim();
        let (trim, level) = (dbfs_to_amp(self.knobs.get(0)), dbfs_to_amp(self.knobs.get(1)));
        for f in frames.iter_mut() {
            *f = [f[0] * trim, f[1] * trim];
        }
        self.hiss.add(frames, FRONT_HISS);
        self.adc.process(frames);
        self.bank.process(frames);
        for f in frames.iter_mut() {
            *f = [f[0] * level, f[1] * level];
        }
        self.dac.process(frames);
        if let Some(a) = &mut self.spectra[1] {
            a.push(frames);
        }
        raise_peaks(&mut self.peaks[1], frames);
    }

    fn reset(&mut self) {
        self.bank.reset();
        self.adc.reset();
        self.dac.reset();
        for a in self.spectra.iter_mut().flatten() {
            a.reset();
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.bank, &mut old.bank);
        std::mem::swap(&mut self.hiss, &mut old.hiss);
        std::mem::swap(&mut self.adc, &mut old.adc);
        std::mem::swap(&mut self.dac, &mut old.dac);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let [i, o] = self.peaks;
        put_f32s(frame, &[i[0], i[1], o[0], o[1]]);
        self.peaks = [[0.0; 2]; 2];
        let mut words = |at: usize, values: &[f32]| {
            for (chunk, v) in frame[4 * at..].as_chunks_mut::<4>().0.iter_mut().zip(values) {
                chunk.copy_from_slice(&v.to_le_bytes());
            }
        };
        if let Some(a) = self.spectra.iter().flatten().next() {
            let (lo, hi) = a.range_hz();
            words(4, &[lo, hi, BANDS as f32, 0.0]);
        }
        for (k, at) in [SPECTRUM_IN, SPECTRUM_OUT].into_iter().enumerate() {
            match &mut self.spectra[k] {
                Some(a) => {
                    a.update();
                    words(at, a.db());
                }
                None => words(at, &[f32::NAN; BANDS]),
            }
        }
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let slopes = [view.choice("hpSlope", slope)?, view.choice("lpSlope", slope)?];
    let rate = cx.spec.sample_rate as f32;
    let analyse = [view.boolean("analyseIn")?, view.boolean("analyseOut")?];
    let mut seed = 0xe090_0001u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let spectra = analyse.map(|on| on.then(|| Spectrum::new(rate)));
        Ok(Equalizer::new(knobs, slopes, rate, seed, spectra))
    })
}
