//! What gives an effect the sound of the unit its rack face shows (docs/rack-sound.md): the parts a real box has
//! around its algorithm. An amplifying stage that saturates as its kind does ([`Stage`]), the box's own noise
//! ([`Hiss`], [`Hum`]), its bandwidth ([`Band`]), a digital unit's converters ([`Converter`]) and an analog delay's
//! compander ([`Compander`]).
//!
//! Levels follow the desk's one calibration: 0 VU is +4 dBu at -18 dBFS ([`NOMINAL`] is that sine's peak). A part
//! says how far above it it clips, as a real box's headroom is given. Every part works in place on stereo frames,
//! allocates nothing after `new`, and is the same for any block size.

use crate::math::{SinTable, TanhTable};
use crate::noise::White;
use crate::oversampling::{Downsampler, Upsampler};

/// The peak of a sine at 0 VU (-18 dBFS)
pub const NOMINAL: f32 = 0.125_892_54;

/// Decibels to a linear factor
pub fn db(v: f32) -> f32 {
    10f32.powf(v / 20.0)
}

/// How a stage saturates
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Colour {
    /// A triode stage: soft and lopsided, so mostly second harmonic, rising gently long before it clips
    Tube,
    /// An iron-core transformer: symmetric, third harmonic, a soft shoulder
    Transformer,
    /// An op-amp with feedback: clean up to near its rails, then a hard knee
    OpAmp,
    /// Magnetic tape: a wide soft shoulder, third harmonic early, never a hard edge
    Tape,
    /// Diodes to ground (a fuzz, a hard limiter): an abrupt, symmetric clip
    Diode,
}

impl Colour {
    /// The curve on a signal where 1 is the stage's clipping level: unity gain for small signals
    pub fn shape(self, u: f32) -> f32 {
        match self {
            Colour::Tube => {
                // a biased tanh: the bias makes the two halves differ; brought back to unity gain and no offset
                const BIAS: f32 = 0.12;
                let t0 = BIAS.tanh();
                let slope = 1.0 - t0 * t0;
                ((u * 0.9 + BIAS).tanh() - t0) / (0.9 * slope)
            }
            Colour::Transformer => {
                let v = u.clamp(-1.5, 1.5);
                v - 0.148 * v * v * v
            }
            Colour::OpAmp => {
                let a = u.abs();
                if a <= 0.7 { u } else { (0.7 + 0.3 * ((a - 0.7) / 0.3).tanh()).copysign(u) }
            }
            Colour::Tape => (u * 0.8).tanh() / 0.8,
            Colour::Diode => {
                let a = u.abs();
                if a <= 0.9 { u } else { (0.9 + 0.1 * ((a - 0.9) / 0.1).tanh()).copysign(u) }
            }
        }
    }
}

impl Colour {
    /// [`Colour::shape`] with the tanh from the shared table (within 1e-8 of the plain one) and the tube's constants
    /// precomputed: for a loop that calls it per sample, with `tab` held outside the loop
    #[inline]
    pub fn shape_fast(self, tab: &TanhTable, u: f32) -> f32 {
        match self {
            Colour::Tube => {
                const BIAS: f32 = 0.12;
                const T0: f32 = 0.11942729853438588;
                const INV: f32 = (1.0 / (0.8871634083283009f64)) as f32;
                (tab.tanh(u * 0.9 + BIAS) - T0) * INV
            }
            Colour::Transformer => self.shape(u),
            Colour::OpAmp => {
                let a = u.abs();
                if a <= 0.7 { u } else { (0.7 + 0.3 * tab.tanh((a - 0.7) / 0.3)).copysign(u) }
            }
            Colour::Tape => tab.tanh(u * 0.8) / 0.8,
            Colour::Diode => {
                let a = u.abs();
                if a <= 0.9 { u } else { (0.9 + 0.1 * tab.tanh((a - 0.9) / 0.1)).copysign(u) }
            }
        }
    }
}

/// An amplifying stage of unity gain that saturates as its [`Colour`] does, at twice the sample rate (its harmonics
/// do not fold back below half the rate)
#[derive(Clone, Debug)]
pub struct Stage {
    colour: Colour,
    clip: f32,
    up: [Upsampler<1>; 2],
    down: [Downsampler<1>; 2],
}

impl Stage {
    /// A stage that clips `headroom_db` above 0 VU (a tube line stage: 14 to 18; an op-amp: 18 to 22; tape: 9 to 12
    /// over its own reference; a pedal's diodes: 0 to 6)
    pub fn new(colour: Colour, headroom_db: f32, sample_rate: f32) -> Self {
        TanhTable::get();
        Self {
            colour,
            clip: NOMINAL * db(headroom_db),
            up: [Upsampler::new(sample_rate), Upsampler::new(sample_rate)],
            down: [Downsampler::new(sample_rate), Downsampler::new(sample_rate)],
        }
    }

    pub fn reset(&mut self) {
        self.up.iter_mut().for_each(Upsampler::reset);
        self.down.iter_mut().for_each(Downsampler::reset);
    }

    /// In place. `drive` (linear, 1 for none) pushes the signal into the curve and is taken out after it, so the
    /// level stays and only the color grows
    pub fn process(&mut self, frames: &mut [[f32; 2]], drive: f32) {
        let k = drive.max(1e-6) / self.clip;
        let back = 1.0 / k;
        let mut buf = [0.0f32; 8];
        let tab = TanhTable::get();
        for frame in frames.iter_mut() {
            for ch in 0..2 {
                self.up[ch].process(&mut buf, frame[ch]);
                for s in &mut buf[..2] {
                    *s = self.colour.shape_fast(tab, *s * k) * back;
                }
                frame[ch] = self.down[ch].process(&mut buf);
            }
        }
    }
}

/// The box's hiss: white noise, each side its own
#[derive(Clone, Debug)]
pub struct Hiss {
    noise: White,
}

impl Hiss {
    pub fn new(seed: u64) -> Self {
        Self { noise: White::new(seed) }
    }

    /// Adds noise of `level_dbfs` RMS (a quiet studio box: -96 to -90; tube gear: -84 to -76; tape or a bucket
    /// brigade: -70 to -60)
    pub fn add(&mut self, frames: &mut [[f32; 2]], level_dbfs: f32) {
        self.noise.add(frames, db(level_dbfs));
    }
}

/// Mains hum: the fundamental with its second and third harmonics, the same on both sides
#[derive(Clone, Copy, Debug)]
pub struct Hum {
    phase: f32,
    step: f32,
}

impl Hum {
    /// `mains` is 50 or 60 Hz
    pub fn new(mains: f32, sample_rate: f32) -> Self {
        SinTable::get();
        Self { phase: 0.0, step: std::f32::consts::TAU * mains / sample_rate.max(1.0) }
    }

    /// Adds hum of `level_dbfs` peak (old tube gear: -80 to -66)
    pub fn add(&mut self, frames: &mut [[f32; 2]], level_dbfs: f32) {
        let a = db(level_dbfs);
        let sines = SinTable::get();
        for frame in frames.iter_mut() {
            let p = self.phase;
            // (by the sine table, in turns: its error is far under f32's rounding of the phase)
            let t = p * (1.0 / std::f32::consts::TAU);
            let v = a * (sines.sin_turns(t) * 0.7 + sines.sin_turns(2.0 * t) * 0.25 + sines.sin_turns(3.0 * t) * 0.12);
            frame[0] += v;
            frame[1] += v;
            self.phase += self.step;
            if self.phase > std::f32::consts::TAU {
                self.phase -= std::f32::consts::TAU;
            }
        }
    }
}

/// A two-pole low-pass (RBJ), per side
#[derive(Clone, Copy, Debug)]
struct LowPass {
    b: [f32; 3],
    a: [f32; 2],
    z: [[f32; 2]; 2],
}

impl LowPass {
    fn new(hz: f32, q: f32, sample_rate: f32) -> Self {
        let w = std::f32::consts::TAU * (hz / sample_rate).clamp(1e-5, 0.49);
        let alpha = w.sin() / (2.0 * q);
        let c = w.cos();
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [[0.0; 2]; 2],
        }
    }

    #[inline]
    fn run(&mut self, x: f32, ch: usize) -> f32 {
        let z = &mut self.z[ch];
        let y = self.b[0] * x + z[0];
        z[0] = self.b[1] * x - self.a[0] * y + z[1];
        z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The box's bandwidth: a gentle high-pass (its coupling capacitors, its transformers) and a two-pole low-pass (its
/// output stage, its tape head, its reconstruction filter)
#[derive(Clone, Copy, Debug)]
pub struct Band {
    hp: f32,
    hp_state: [f32; 2],
    lp: Option<LowPass>,
}

impl Band {
    /// From `low` Hz (0 for none) to `high` Hz (at or above half the rate for none)
    pub fn new(low: f32, high: f32, sample_rate: f32) -> Self {
        let hp = if low > 0.0 { 1.0 - (-std::f32::consts::TAU * low / sample_rate).exp() } else { 0.0 };
        let lp = (high < sample_rate * 0.49).then(|| LowPass::new(high, std::f32::consts::FRAC_1_SQRT_2, sample_rate));
        Self { hp, hp_state: [0.0; 2], lp }
    }

    pub fn reset(&mut self) {
        self.hp_state = [0.0; 2];
        if let Some(lp) = &mut self.lp {
            lp.z = [[0.0; 2]; 2];
        }
    }

    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames.iter_mut() {
            for ch in 0..2 {
                let mut x = frame[ch];
                if self.hp > 0.0 {
                    self.hp_state[ch] += (x - self.hp_state[ch]) * self.hp;
                    x -= self.hp_state[ch];
                }
                if let Some(lp) = &mut self.lp {
                    x = lp.run(x, ch);
                }
                frame[ch] = x;
            }
        }
    }
}

/// A digital unit's converters: the band its clock allows (the anti-alias and the reconstruction filters, four poles
/// under half the clock), the word length with its dither, and the hard clip at full scale. A unit with good
/// filters sounds of its band and of its word's noise, which is what this gives; [`Converter::with_hold`] adds the
/// sample-and-hold at the clock itself, for the early machines whose filters let the images through (a grainy,
/// ringing top: an early sampler, a toy)
#[derive(Clone, Debug)]
pub struct Converter {
    levels: f32,
    /// The unit's clock against the engine's: how far the sampling phase goes each engine sample
    step: f32,
    phase: f32,
    held: [f32; 2],
    anti: LowPass,
    rebuild: LowPass,
    dither: White,
    /// The clock is under the engine's rate: the band is limited
    limited: bool,
    /// The sample-and-hold at the clock is heard
    hold: bool,
}

impl Converter {
    /// `bits` of word length (8 to 24) at a sampling clock of `clock_hz` (an early digital delay: 12 bits at 20 to
    /// 32 kHz; the late eighties: 16 bits at 44.1 or 48 kHz)
    pub fn new(bits: u32, clock_hz: f32, sample_rate: f32, seed: u64) -> Self {
        let limited = clock_hz < sample_rate * 0.999;
        let edge = clock_hz.min(sample_rate) * 0.45;
        Self {
            levels: 2f32.powi(bits.clamp(2, 24) as i32 - 1),
            step: (clock_hz / sample_rate).min(1.0),
            phase: 1.0,
            held: [0.0; 2],
            anti: LowPass::new(edge, 0.8, sample_rate),
            rebuild: LowPass::new(edge, 0.8, sample_rate),
            dither: White::new(seed),
            limited,
            hold: false,
        }
    }

    /// With the sample-and-hold at the clock heard (its images and its aliases)
    #[must_use]
    pub fn with_hold(mut self) -> Self {
        self.hold = self.limited;
        self
    }

    pub fn reset(&mut self) {
        self.phase = 1.0;
        self.held = [0.0; 2];
        self.anti.z = [[0.0; 2]; 2];
        self.rebuild.z = [[0.0; 2]; 2];
    }

    /// The step of the word length (1 LSB), linear
    pub fn lsb(&self) -> f32 {
        1.0 / self.levels
    }

    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        let lsb = self.lsb();
        for frame in frames.iter_mut() {
            let take = if self.hold {
                self.phase += self.step;
                if self.phase >= 1.0 {
                    self.phase -= 1.0;
                    true
                } else {
                    false
                }
            } else {
                true
            };
            for ch in 0..2 {
                let x = if self.limited { self.anti.run(frame[ch], ch) } else { frame[ch] };
                if take {
                    // triangular dither of one step, then the word, then full scale
                    let d = (self.dither.next() + self.dither.next()) * 0.5 * lsb * 0.5;
                    self.held[ch] = (((x + d) * self.levels).round() / self.levels).clamp(-1.0, 1.0);
                }
                frame[ch] = if self.limited { self.rebuild.run(self.held[ch], ch) } else { self.held[ch] };
            }
        }
    }
}

/// A compander around a noisy path (a bucket brigade, a tape): [`Compander::compress`] before it halves the
/// signal's range in decibels around 0 VU, [`Compander::expand`] after it gives the range back, and pushes the
/// path's noise down when the signal is low (it breathes with the signal, as the real ones do)
#[derive(Clone, Copy, Debug)]
pub struct Compander {
    attack: f32,
    release: f32,
    env_in: [f32; 2],
    env_out: [f32; 2],
}

impl Compander {
    pub fn new(sample_rate: f32) -> Self {
        let coefficient = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * sample_rate)).exp();
        Self { attack: coefficient(3.0), release: coefficient(60.0), env_in: [NOMINAL; 2], env_out: [NOMINAL; 2] }
    }

    pub fn reset(&mut self) {
        self.env_in = [NOMINAL; 2];
        self.env_out = [NOMINAL; 2];
    }

    fn follow(env: &mut f32, x: f32, attack: f32, release: f32) -> f32 {
        let a = x.abs();
        *env += (a - *env) * if a > *env { attack } else { release };
        env.max(1e-5)
    }

    /// 2:1 around 0 VU: gain = sqrt(NOMINAL / envelope)
    pub fn compress(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames.iter_mut() {
            for ch in 0..2 {
                let env = Self::follow(&mut self.env_in[ch], frame[ch], self.attack, self.release);
                frame[ch] *= (NOMINAL / env).sqrt().min(30.0);
            }
        }
    }

    /// 1:2 around 0 VU: gain = envelope / NOMINAL (the envelope of the compressed signal)
    pub fn expand(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames.iter_mut() {
            for ch in 0..2 {
                let env = Self::follow(&mut self.env_out[ch], frame[ch], self.attack, self.release);
                frame[ch] *= (env / NOMINAL).min(30.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn sine(hz: f32, peak: f32, n: usize) -> Vec<[f32; 2]> {
        (0..n)
            .map(|i| {
                let v = peak * (i as f32 * hz * std::f32::consts::TAU / RATE).sin();
                [v, v]
            })
            .collect()
    }

    /// The level of the component at `hz` (peak), by correlation over the frames from `from`
    fn tone(x: &[[f32; 2]], hz: f32, from: usize) -> f32 {
        let (mut s, mut c) = (0.0f64, 0.0f64);
        let n = x.len() - from;
        for (i, f) in x[from..].iter().enumerate() {
            let p = f64::from(hz) * std::f64::consts::TAU * (i + from) as f64 / f64::from(RATE);
            s += f64::from(f[0]) * p.sin();
            c += f64::from(f[0]) * p.cos();
        }
        (2.0 * (s * s + c * c).sqrt() / n as f64) as f32
    }

    fn rms(x: &[[f32; 2]], from: usize) -> f32 {
        (x[from..].iter().map(|f| f64::from(f[0]) * f64::from(f[0])).sum::<f64>() / (x.len() - from) as f64).sqrt() as f32
    }

    /// Every stage is unity for small signals; each has its harmonic (a tube the second, the others the third), and
    /// more of it the harder it is driven
    #[test]
    fn the_stages_color_as_their_kind() {
        for colour in [Colour::Tube, Colour::Transformer, Colour::OpAmp, Colour::Tape, Colour::Diode] {
            let mut stage = Stage::new(colour, 16.0, RATE);
            let mut quiet = sine(1000.0, NOMINAL * 0.01, 9600);
            stage.process(&mut quiet, 1.0);
            let gain = tone(&quiet, 1000.0, 4800) / (NOMINAL * 0.01);
            assert!((gain - 1.0).abs() < 0.02, "{colour:?}: small-signal gain {gain}");
            let harmonics = |drive: f32| {
                let mut stage = Stage::new(colour, 16.0, RATE);
                let mut x = sine(1000.0, NOMINAL, 9600);
                stage.process(&mut x, drive);
                let f = tone(&x, 1000.0, 4800);
                (tone(&x, 2000.0, 4800) / f, tone(&x, 3000.0, 4800) / f)
            };
            let (h2, h3) = harmonics(1.0);
            let (h2_hot, h3_hot) = harmonics(10.0);
            match colour {
                Colour::Tube => assert!(h2 > 3.0 * h3 && h2 > 1e-3 && h2_hot > h2, "{colour:?}: {h2} {h3} {h2_hot}"),
                Colour::OpAmp | Colour::Diode => assert!(h3 < 1e-4 && h3_hot > 1e-3, "{colour:?}: {h3} {h3_hot}"),
                _ => assert!(h3 > h2 && h3_hot > 3.0 * h3, "{colour:?}: {h2} {h3} {h3_hot}"),
            }
        }
    }

    #[test]
    fn hiss_hum_and_band() {
        let mut silence = vec![[0.0f32; 2]; 48_000];
        Hiss::new(1).add(&mut silence, -70.0);
        let level = 20.0 * rms(&silence, 0).log10();
        assert!((level + 70.0).abs() < 0.5, "hiss at {level} dBFS");
        assert!(silence.iter().any(|f| f[0] != f[1]), "each side its own");
        let mut silence = vec![[0.0f32; 2]; 48_000];
        Hum::new(60.0, RATE).add(&mut silence, -70.0);
        assert!(tone(&silence, 60.0, 0) > 2.0 * tone(&silence, 120.0, 0) && tone(&silence, 120.0, 0) > 0.0);
        // a band of 40 Hz to 8 kHz: the middle through, the ends down
        let through = |hz: f32| {
            let mut band = Band::new(40.0, 8000.0, RATE);
            let mut x = sine(hz, 0.1, 48_000);
            band.process(&mut x);
            20.0 * (tone(&x, hz, 24_000) / 0.1).log10()
        };
        assert!(through(1000.0).abs() < 0.3, "{}", through(1000.0));
        assert!((through(40.0) + 3.0).abs() < 0.6 && (through(8000.0) + 3.0).abs() < 0.6);
        assert!(through(16_000.0) < -11.0 && through(10.0) < -11.0);
    }

    /// A converter's noise is its word length's (6 dB a bit), it clips at full scale, and a slow clock takes the top
    /// of the band away
    #[test]
    fn a_converter_is_its_word_and_its_clock() {
        let snr = |bits: u32| {
            let mut c = Converter::new(bits, RATE, RATE, 3);
            let clean = sine(997.0, 0.5, 48_000);
            let mut x = clean.clone();
            c.process(&mut x);
            let error: Vec<[f32; 2]> = x.iter().zip(&clean).map(|(a, b)| [a[0] - b[0], 0.0]).collect();
            20.0 * (rms(&clean, 0) / rms(&error, 0)).log10()
        };
        let (s8, s12, s16) = (snr(8), snr(12), snr(16));
        assert!((s12 - s8 - 24.0).abs() < 2.0 && (s16 - s12 - 24.0).abs() < 2.0, "{s8} {s12} {s16}");
        assert!(s16 > 80.0 && s16 < 96.0, "{s16}");
        let mut loud = sine(997.0, 2.0, 4800);
        Converter::new(16, RATE, RATE, 3).process(&mut loud);
        assert!(loud.iter().all(|f| f[0].abs() <= 1.0));
        let through = |hz: f32| {
            let mut c = Converter::new(16, 24_000.0, RATE, 3);
            let mut x = sine(hz, 0.25, 48_000);
            c.process(&mut x);
            20.0 * (tone(&x, hz, 24_000) / 0.25).log10()
        };
        assert!(through(1000.0).abs() < 1.0 && through(16_000.0) < -15.0, "{} {}", through(1000.0), through(16_000.0));
    }

    /// A compander gives the signal back as it was, and a noise added between its halves comes out lower under a
    /// quiet signal than under a loud one
    #[test]
    fn a_compander_is_transparent_and_hides_the_noise() {
        let run = |peak: f32, noise: f32| {
            let mut c = Compander::new(RATE);
            let mut x = sine(440.0, peak, 48_000);
            c.compress(&mut x);
            Hiss::new(5).add(&mut x, noise);
            c.expand(&mut x);
            x
        };
        let x = run(NOMINAL, -200.0);
        assert!((tone(&x, 440.0, 24_000) / NOMINAL - 1.0).abs() < 0.05);
        let x = run(NOMINAL * 0.1, -200.0);
        assert!((tone(&x, 440.0, 24_000) / (NOMINAL * 0.1) - 1.0).abs() < 0.08);
        let floor = |peak: f32| {
            let x = run(peak, -60.0);
            let signal = tone(&x, 440.0, 24_000);
            let total = rms(&x, 24_000);
            (total * total - signal * signal / 2.0).max(0.0).sqrt()
        };
        assert!(floor(NOMINAL * 0.03) < 0.25 * floor(NOMINAL), "{} {}", floor(NOMINAL * 0.03), floor(NOMINAL));
    }
}
