//! Exciter: a psychoacoustic enhancer. It makes a high band's harmonics and mixes them back (what is added is only
//! what the band did not have), and adds weight to the low end the same way. Rack face: "VESPRIM, Brilliance Exciter
//! Model X-8", a studio box of the early eighties, in the family of the units that sold "presence" by adding
//! harmonics, not by turning the treble up (docs/rack-sound.md).
//!
//! The path, stage by stage (figures measured in tests/exciter.rs):
//! - an op-amp input stage, clipping 20 dB over 0 VU (clean at 0 VU; it works at twice the rate);
//! - the high section. The signal is split at TUNE (1 to 10 kHz) by a 24 dB/octave high-pass (Butterworth, two
//!   state-variable sections: stable and click free while TUNE moves). The band goes to the harmonic generator:
//!   * a follower of the band's mean square (25 ms, slow enough that the ripple at twice the tone does not modulate it) gives its amplitude `e`, with a floor of -60 dBFS under which the
//!     band is treated as if it were that loud (so the generator never blows up a silent band). The band is divided by
//!     `e` (an AGC: what the generator sees is the same loud at any level, so the harmonics keep their proportion to
//!     the band, not to the track's level) and pushed by DRIVE (x0.8 at 0 % to x12 at 100 %, exponential) into a
//!     lopsided saturating curve, `tanh(v + 0.4)` taken to unity gain and no offset (even and odd harmonics: the
//!     brightness of a tube and a transistor together);
//!   * the curve runs at **four times** the sample rate (two half-band stages up, the same down, flat to 15.5 kHz),
//!     and by the first-order antiderivative method (the curve's mean between two samples: a hard push's edges
//!     alias far less than a plain curve's), so its harmonics do not fold back: aliases are measured below;
//!   * what comes back is `generated - band`: the same chain without the curve is subtracted, sample by sample at
//!     the oversampled rate, so the fundamental of the band is cancelled to within a fraction of a dB (the curve is
//!     scaled so that its fundamental is the band's: `e * curve(d u) / G(d)`, G found for every DRIVE) and what remains
//!     is the harmonics the curve made. A second 24 dB/octave high-pass at TUNE keeps the DC and anything low the
//!     curve's asymmetry made out of it: **nothing added lies below the corner**;
//! - the low section. A 12 dB/octave low-pass at LOW TUNE (30 to 200 Hz) takes the bottom; the same AGC (80 ms) and an
//!   even-order generator (`tanh(v + 0.45)`, fixed push x3, the fundamental taken out as above) make its 2nd, 3rd...
//!   harmonics, which a small speaker or a bad room can play when it cannot play the fundamental (the extra weight is
//!   *heard* where the pitch is, not added as level at the fundamental), then a 12 dB/octave low-pass at four times
//!   LOW TUNE keeps it bass. This generator is not oversampled: its input is under 200 Hz and its harmonics die
//!   far below half the rate (measured);
//! - the sum: `dry + MIX * (high added + LOW * low added)`. MIX is the master of both sections: at 0 nothing is added
//!   and the unit is the wire between its two op-amp stages. LINK (stereo) makes both sides use the larger of the two
//!   amplitudes (the same push on both, so the image does not lean); off, each side follows its own. SOLO takes the
//!   dry away (5 ms): only what is added is heard, to tune the corner by ear;
//! - an op-amp output stage (clipping 22 dB over 0 VU), the box's band (5 Hz to 22 kHz), and the floor: hiss at
//!   -91 dBFS.
//!
//! Every control glides (TUNE, LOW TUNE, DRIVE in 15 to 20 ms, the gains and the switches in 5 ms); the filters'
//! coefficients are renewed every 8 samples. The same for any block size and any sample rate (the corners are in Hz).
//!
//! Measured (tests/exciter.rs, 48 kHz): MIX at 0 is the wire: flat within 0.15 dB from 30 Hz to 16 kHz with every
//! other knob at its extreme, the same samples whatever those knobs say, the residue of a 0 VU tone -91.0 dBFS (the
//! hiss; the op-amp stages' color is under it), floor -91.0 dBFS. SOLO, TUNE 2 kHz, MIX 100 %, DRIVE 45 %, LOW 0: a
//! 500 Hz tone gives nothing over -78.7 dB re 0 VU at any multiple of 100 Hz, and a
//! 3 kHz tone gives its fundamental at -57 dB (cancelled), the 2nd harmonic at -18.2, the 3rd at -14.2, the 5th at
//! -25.8, nothing between the lines over -75 dB and nothing under the corner; at TUNE 6 kHz the same tone's skirt
//! (24 dB down in the band) still excites the generator and what it makes (-41 dB re 0 VU in all) is over 6 kHz.
//! DRIVE 0 to 100 % takes the 3rd harmonic from -30.5 to -10.0 dB and the 5th from -64.3 to -14.9; MIX is linear
//! (-6.0 dB at 50 %, -12.0 at 25 %). Aliases, DRIVE 100 %, MIX 100 %: a 7 kHz tone's aliases are -50 dB under its
//! strongest harmonic (-52 dB counting only what is under 18 kHz); a 5.1 kHz tone's are -32 dB (the 5th harmonic at
//! 25.5 kHz folds to 22.5 kHz, in the transition of the oversampling filters; only -66 dB of it is under 18 kHz).
//! At the defaults the level of a tone at 0 VU and at -20 dB re 0 VU from 100 Hz to 12 kHz is within 0.08 dB of the
//! input's. LOW at 100 %, MIX 100 %, a 50 Hz tone: fundamental -42 dB re 0 VU, 2nd -12.3, 3rd -8.3 (LOW is linear,
//! -6 dB at 50 %); LOW TUNE 200 takes a 150 Hz tone's 2nd harmonic 42 dB higher than LOW TUNE 30 does; a 1 kHz tone
//! gives it nothing (-67 dB re 0 VU); what it adds at 190 Hz has 55 dB less over 2 kHz than in all. LINK: a side 20
//! dB under the other makes its 3rd harmonic 29 dB lower linked than alone (-63.6 against -34.2 dB re 0 VU); the
//! louder side does not change. The same at 44.1, 48 and 96 kHz (2nd and 3rd harmonics within 0.05 dB). Delay 7.93
//! samples (reported 8). No step on a move of any knob larger than the steady sound's.
//!
//! State, version 1: `tune` (1000-10000 Hz, 3500), `drive` (0-100 %, 45), `mix` (0-100 %, 50), `lowtune` (30-200 Hz,
//! 80), `low` (0-100 %, 40), `solo` (off), `link` (on). The window's live frame: three little-endian `f32`, linear,
//! the peak since the last frame: the high band going into the generator, what the high section adds, what the low
//! section adds (each the larger of the two sides).

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, Stage, db};
use lm_dsp::math::TanhTable;
use lm_dsp::oversampling::{Downsampler, Upsampler};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "exciter";
const KEYS: [&str; 7] = ["tune", "drive", "mix", "lowtune", "low", "solo", "link"];
const TUNE: usize = 0;
const DRIVE: usize = 1;
const MIX: usize = 2;
const LOW_TUNE: usize = 3;
const LOW: usize = 4;
const SOLO: usize = 5;
const LINK: usize = 6;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.exciter.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 12 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:exciter", 1)
            .param(ParamSpec::new("tune", 1000.0, 10_000.0, 3500.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("drive", 0.0, 100.0, 45.0).unit("%"))
            .param(ParamSpec::new("mix", 0.0, 100.0, 50.0).unit("%"))
            .param(ParamSpec::new("lowtune", 30.0, 200.0, 80.0).scale(Scale::Log).unit("Hz"))
            .param(ParamSpec::new("low", 0.0, 100.0, 40.0).unit("%"))
            .param(ParamSpec::new("solo", 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new("link", 0.0, 1.0, 1.0).scale(Scale::Stepped)),
    ]
}

/// The unit's delay in samples, measured (its two oversampled op-amp stages and its band)
pub const LATENCY: u32 = 8;
/// How many samples the filters' coefficients and the generator's gains are kept between renewals
const CONTROL: usize = 8;
/// The op-amp stages' clipping levels over 0 VU, dB
const INPUT_HEADROOM: f32 = 20.0;
const OUTPUT_HEADROOM: f32 = 22.0;
/// DRIVE's range as a gain into the generator (0 % and 100 %)
const DRIVE_MIN: f32 = 0.8;
const DRIVE_MAX: f32 = 12.0;
/// The high curve's bias, the low one's, and the low generator's push
const HIGH_BIAS: f32 = 0.4;
const LOW_BIAS: f32 = 0.45;
const LOW_PUSH: f32 = 3.0;
/// What LOW adds at 100 % over what the curve gives
const LOW_SCALE: f32 = 2.0;
/// The amplitude followers: the high band's, the low band's (ms), and the floor under which the band is taken as
/// that loud (dBFS)
const HIGH_MS: f32 = 25.0;
const LOW_MS: f32 = 80.0;
const FLOOR: f32 = -60.0;
/// How fast the knobs glide, ms: the corners and DRIVE, the gains and the switches
const SLOW_GLIDE: f32 = 18.0;
const FAST_GLIDE: f32 = 5.0;
const HISS: f32 = -91.0;
const BAND_LOW: f32 = 5.0;
/// The generator's oversampling filters keep the band flat to here (Hz): what the curve makes over twice the rate less
/// this, folded, is held down by their stop band
const GEN_PASSBAND: f32 = 15_500.0;
const BAND_HIGH: f32 = 22_000.0;
/// The points of the table of the curve's fundamental over DRIVE
const TABLE: usize = 65;

/// The unity-gain curve, with `bias` for the lopsidedness
#[inline]
fn curve(v: f32, bias: f32) -> f32 {
    let t0 = bias.tanh();
    ((v + bias).tanh() - t0) / (1.0 - t0 * t0)
}

/// [`curve`] with the tanh by the shared table
#[inline]
fn curve_fast(tab: &TanhTable, v: f32, bias: f32) -> f32 {
    let t0 = bias.tanh();
    (tab.tanh(v + bias) - t0) / (1.0 - t0 * t0)
}

/// The curve's antiderivative (before the normalisation by `1 - tanh(bias)^2`), the way `ln cosh` stays finite
#[inline]
fn area(tab: &TanhTable, v: f32, bias: f32) -> f32 {
    let x = v + bias;
    let a = x.abs();
    a + tab.softplus2(a) - std::f32::consts::LN_2 - bias.tanh() * v
}

/// The fundamental of `curve(d sin)`: the sine's own part of it, for a sine of unit amplitude into the curve
fn fundamental(d: f32, bias: f32) -> f32 {
    const N: usize = 512;
    let mut sum = 0.0f64;
    for i in 0..N {
        let a = std::f64::consts::TAU * (i as f64 + 0.5) / N as f64;
        sum += f64::from(curve(d * a.sin() as f32, bias)) * a.sin();
    }
    (2.0 * sum / N as f64) as f32
}

/// The coefficients of one state-variable section (Zavalishin's, trapezoidal), for the corner and `k` = 1 / Q
#[derive(Clone, Copy, Default)]
struct Coef {
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
}

impl Coef {
    fn new(hz: f32, k: f32, rate: f32) -> Self {
        let g = (std::f32::consts::PI * (hz / rate).clamp(1e-4, 0.45)).tan();
        let a1 = 1.0 / (1.0 + g * (g + k));
        Self { a1, a2: g * a1, a3: g * g * a1, k }
    }
}

/// The Butterworth fourth order's two sections' 1 / Q (Q = 0.5412 and 1.3066) and the second order's
const K4: [f32; 2] = [1.847_759, 0.765_367];
const K2: f32 = std::f32::consts::SQRT_2;

/// One section's memory
#[derive(Clone, Copy, Default)]
struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    /// (low-pass, high-pass) of `x`
    #[inline]
    fn run(&mut self, c: &Coef, x: f32) -> (f32, f32) {
        let v3 = x - self.ic2;
        let v1 = c.a1 * self.ic1 + c.a2 * v3;
        let v2 = self.ic2 + c.a2 * self.ic1 + c.a3 * v3;
        self.ic1 = flush(2.0 * v1 - self.ic1);
        self.ic2 = flush(2.0 * v2 - self.ic2);
        (v2, x - c.k * v1 - v2)
    }
}

#[inline]
fn flush(x: f32) -> f32 {
    if x.abs() < 1e-18 { 0.0 } else { x }
}

/// A fourth-order Butterworth high-pass: two sections
#[derive(Clone, Copy, Default)]
struct High4([Svf; 2]);

impl High4 {
    #[inline]
    fn run(&mut self, c: &[Coef; 2], x: f32) -> f32 {
        let h = self.0[0].run(&c[0], x).1;
        self.0[1].run(&c[1], h).1
    }
}

/// The knobs worked out for a piece
struct Set {
    tune: f32,
    drive: f32,
    mix: f32,
    low_tune: f32,
    low: f32,
    solo: f32,
    link: f32,
}

/// What a side keeps
#[derive(Clone)]
struct Side {
    pre: High4,
    post: High4,
    low: Svf,
    low_post: Svf,
    /// The mean squares of the high band and the low band
    ms_high: f32,
    ms_low: f32,
    dc: f32,
    /// The curve's last input at the oversampled rate and its area (for the antiderivative's difference)
    last: f32,
    last_area: f32,
}

impl Side {
    fn new() -> Self {
        Self {
            pre: High4::default(),
            post: High4::default(),
            low: Svf::default(),
            low_post: Svf::default(),
            ms_high: 0.0,
            ms_low: 0.0,
            dc: 0.0,
            last: 0.0,
            last_area: area(TanhTable::get(), 0.0, HIGH_BIAS),
        }
    }
}

/// All the sound of the unit: what a rebuilt effect takes over from the old one
struct Path {
    rate: f32,
    input: Stage,
    output: Stage,
    up: [Upsampler<2>; 2],
    down: [Downsampler<2>; 2],
    side: [Side; 2],
    band: Band,
    hiss: Hiss,
    /// The knobs as they glide
    tune: f32,
    drive: f32,
    mix: f32,
    low_tune: f32,
    low: f32,
    dry: f32,
    link: f32,
    /// The coefficients and gains at the last renewal
    high_coef: [Coef; 2],
    low_coef: Coef,
    low_post_coef: Coef,
    gain: f32,
    inv_g: f32,
    /// The table of the curve's fundamental for DRIVE from 0 to 100 %
    table: [f32; TABLE],
    low_inv_g: f32,
    tick: usize,
    slow: f32,
    fast: f32,
    ms_high: f32,
    ms_low: f32,
    floor2: f32,
    peaks: [f32; 3],
}

impl Path {
    fn new(rate: f32, seed: u64) -> Self {
        let follow = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * rate)).exp();
        let mut table = [0.0; TABLE];
        for (i, g) in table.iter_mut().enumerate() {
            *g = fundamental(Self::push(i as f32 / (TABLE - 1) as f32 * 100.0), HIGH_BIAS);
        }
        let floor = db(FLOOR);
        let mut p = Self {
            rate,
            input: Stage::new(Colour::OpAmp, INPUT_HEADROOM, rate),
            output: Stage::new(Colour::OpAmp, OUTPUT_HEADROOM, rate),
            up: [Upsampler::with_passband(rate, GEN_PASSBAND), Upsampler::with_passband(rate, GEN_PASSBAND)],
            down: [Downsampler::with_passband(rate, GEN_PASSBAND), Downsampler::with_passband(rate, GEN_PASSBAND)],
            side: [Side::new(), Side::new()],
            band: Band::new(BAND_LOW, BAND_HIGH, rate),
            hiss: Hiss::new(seed),
            tune: 3500.0,
            drive: 45.0,
            mix: 0.0,
            low_tune: 80.0,
            low: 0.0,
            dry: 1.0,
            link: 1.0,
            high_coef: [Coef::default(); 2],
            low_coef: Coef::default(),
            low_post_coef: Coef::default(),
            gain: 1.0,
            inv_g: 1.0,
            table,
            low_inv_g: 1.0 / fundamental(LOW_PUSH, LOW_BIAS),
            tick: 0,
            slow: follow(SLOW_GLIDE),
            fast: follow(FAST_GLIDE),
            ms_high: follow(HIGH_MS),
            ms_low: follow(LOW_MS),
            floor2: floor * floor,
            peaks: [0.0; 3],
        };
        p.renew();
        p
    }

    /// DRIVE in percent to the gain into the generator
    fn push(drive: f32) -> f32 {
        DRIVE_MIN * (DRIVE_MAX / DRIVE_MIN).powf((drive / 100.0).clamp(0.0, 1.0))
    }

    /// New coefficients and gains from the knobs as they glide
    fn renew(&mut self) {
        let rate = self.rate;
        self.high_coef = [Coef::new(self.tune, K4[0], rate), Coef::new(self.tune, K4[1], rate)];
        self.low_coef = Coef::new(self.low_tune, K2, rate);
        self.low_post_coef = Coef::new(self.low_tune * 4.0, K2, rate);
        self.gain = Self::push(self.drive);
        let at = (self.drive / 100.0).clamp(0.0, 1.0) * (TABLE - 1) as f32;
        let i = (at as usize).min(TABLE - 2);
        let g = self.table[i] + (self.table[i + 1] - self.table[i]) * (at - i as f32);
        self.inv_g = 1.0 / g;
    }

    fn reset(&mut self) {
        self.input.reset();
        self.output.reset();
        self.up.iter_mut().for_each(Upsampler::reset);
        self.down.iter_mut().for_each(Downsampler::reset);
        self.side = [Side::new(), Side::new()];
        self.band.reset();
        self.peaks = [0.0; 3];
    }

    fn run(&mut self, frames: &mut [[f32; 2]], s: &Set) {
        for f in frames.iter_mut() {
            for v in f.iter_mut() {
                if !v.is_finite() {
                    *v = 0.0;
                }
            }
        }
        self.input.process(frames, 1.0);
        let (slow, fast) = (self.slow, self.fast);
        let tab = TanhTable::get();
        for frame in frames.iter_mut() {
            self.tune += (s.tune - self.tune) * slow;
            self.drive += (s.drive - self.drive) * slow;
            self.low_tune += (s.low_tune - self.low_tune) * slow;
            self.mix += (s.mix - self.mix) * fast;
            self.low += (s.low - self.low) * fast;
            self.dry += (s.solo - self.dry) * fast;
            self.link += (s.link - self.link) * fast;
            if self.tick == 0 {
                self.renew();
            }
            self.tick = (self.tick + 1) % CONTROL;
            // the two sides' high bands, for the amplitude (what LINK shares)
            let mut band = [0.0f32; 2];
            for ch in 0..2 {
                band[ch] = self.side[ch].pre.run(&self.high_coef, frame[ch]);
                let side = &mut self.side[ch];
                side.ms_high += (band[ch] * band[ch] - side.ms_high) * self.ms_high;
                if side.ms_high < 1e-18 {
                    side.ms_high = 0.0;
                }
            }
            let shared = self.side[0].ms_high.max(self.side[1].ms_high);
            let mut added = [0.0f32; 2];
            for ch in 0..2 {
                let x = frame[ch];
                let side = &mut self.side[ch];
                // the high section: the band over its amplitude, pushed, through the curve at four times the rate
                let own = side.ms_high;
                let e = (2.0 * (own + (shared - own) * self.link) + self.floor2).sqrt();
                let u = band[ch] / e;
                let mut buf = [0.0f32; 8];
                self.up[ch].process(&mut buf, u * self.gain);
                let norm = 1.0 - HIGH_BIAS.tanh().powi(2);
                for v in &mut buf[..4] {
                    // the curve by the first-order antiderivative method (the mean of the curve between the last
                    // sample and this one: the edges of a hard push do not alias as a plain curve's do), less
                    // what the band was, at the same place (the mean of the two): the fundamental cancels
                    let a = area(tab, *v, HIGH_BIAS);
                    let step = *v - side.last;
                    let mean = 0.5 * (*v + side.last);
                    let made =
                        if step.abs() < 1e-3 { curve_fast(tab, mean, HIGH_BIAS) } else { (a - side.last_area) / (step * norm) };
                    (side.last, side.last_area) = (*v, a);
                    *v = e * (made * self.inv_g - mean / self.gain);
                }
                let made = self.down[ch].process(&mut buf);
                let high = side.post.run(&self.high_coef, made);
                // the low section
                let (lp, _) = side.low.run(&self.low_coef, x);
                side.ms_low += (lp * lp - side.ms_low) * self.ms_low;
                if side.ms_low < 1e-18 {
                    side.ms_low = 0.0;
                }
                let e = (2.0 * side.ms_low + self.floor2).sqrt();
                let u = lp / e;
                let made = e * (curve_fast(tab, u * LOW_PUSH, LOW_BIAS) * self.low_inv_g - u);
                let (made, _) = side.low_post.run(&self.low_post_coef, made);
                // (the DC the asymmetric curve makes, taken out: a one-pole high-pass at 10 Hz)
                side.dc += (made - side.dc) * 0.001_3 * (48_000.0 / self.rate);
                let low = made - side.dc;
                self.peaks[0] = self.peaks[0].max(band[ch].abs());
                self.peaks[1] = self.peaks[1].max(high.abs());
                self.peaks[2] = self.peaks[2].max(low.abs());
                added[ch] = self.mix * (high + self.low * LOW_SCALE * low);
            }
            for ch in 0..2 {
                frame[ch] = frame[ch] * self.dry + added[ch];
            }
        }
        self.output.process(frames, 1.0);
        self.band.process(frames);
        self.hiss.add(frames, HISS);
    }
}

struct Exciter {
    knobs: Knobs<7>,
    path: Path,
}

impl Exciter {
    fn set(&self) -> Set {
        let k = &self.knobs;
        Set {
            tune: k.get(TUNE).clamp(1000.0, 10_000.0),
            drive: k.get(DRIVE).clamp(0.0, 100.0),
            mix: k.get(MIX).clamp(0.0, 100.0) / 100.0,
            low_tune: k.get(LOW_TUNE).clamp(30.0, 200.0),
            low: k.get(LOW).clamp(0.0, 100.0) / 100.0,
            solo: if k.on(SOLO) { 0.0 } else { 1.0 },
            link: if k.on(LINK) { 1.0 } else { 0.0 },
        }
    }
}

impl Effect for Exciter {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let s = self.set();
        self.path.run(frames, &s);
    }

    fn reset(&mut self) {
        self.path.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.path, &mut old.path);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn latency(&self) -> u32 {
        LATENCY
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.path.peaks);
        self.path.peaks = [0.0; 3];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    // The shared tables are built here, never on the audio thread (the first sample would allocate)
    lm_dsp::math::warm_tables();
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let rate = cx.spec.sample_rate as f32;
    let mut seed = 0x0e8c_17e5u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let mut path = Path::new(rate, seed);
        // (the glides start where the knobs are: no sweep at the start)
        let k = &knobs;
        path.tune = k.get(TUNE).clamp(1000.0, 10_000.0);
        path.drive = k.get(DRIVE).clamp(0.0, 100.0);
        path.mix = k.get(MIX).clamp(0.0, 100.0) / 100.0;
        path.low_tune = k.get(LOW_TUNE).clamp(30.0, 200.0);
        path.low = k.get(LOW).clamp(0.0, 100.0) / 100.0;
        path.dry = if k.on(SOLO) { 0.0 } else { 1.0 };
        path.link = if k.on(LINK) { 1.0 } else { 0.0 };
        path.renew();
        Ok(Exciter { knobs, path })
    })
}
