//! A spring reverberation tank, after the parametric model of Välimäki, Parker and Abel ("Parametric spring
//! reverberation effect", JAES 58(7/8), 2010): each spring a feedback loop around its transit delay, its dispersion a
//! long cascade of "stretched" first-order allpass filters (z^-K in place of z^-1: they delay the low frequencies more
//! than the high, below fs / 2K, the springs' chirps), a low-pass at that cutoff, the loop's gain for the decay; and a
//! weaker high-frequency path of plain allpasses beside it. The springs of a tank differ a little in their transits, so
//! that their echoes smear.

use crate::math::{cos, pow, sin};

/// A tank's springs
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankSpec {
    /// Each spring's transit time (s), one way (the loop: there and back)
    pub transits: [f64; 3],
    /// How many springs (1 to 3)
    pub springs: usize,
    /// The chirps' cutoff (Hz)
    pub cutoff: f64,
    /// The decay (s, to -60 dB)
    pub decay: f64,
    /// The stretched allpasses' coefficient (the dispersion)
    pub dispersion: f64,
}

/// The allpasses in a spring's low-frequency cascade
const LOW_STAGES: usize = 60;
/// The allpasses of the high-frequency path, and its share of the output
const HIGH_STAGES: usize = 12;
const HIGH_SHARE: f64 = 0.25;

/// A cascade of first-order allpasses whose delay element is K samples long, K not a whole number (read between two
/// samples): the allpass then has the same structure at any rate (its cutoff fs / 2K the spec's, not rounded to a
/// whole K). Every stage has the same K and coefficient, and a stage's input is the previous stage's output, so one
/// history serves them all: row r of `rows` holds, for the sample r (a ring), the cascade's input and each stage's
/// output. y[n] = a x[n] + x[n-K] - a y[n-K], n-K between n-whole and n-whole-1: the delayed terms of all the stages
/// come from two old rows, so they are formed together (vectorized); only the chain a x[n] + ... is serial.
#[derive(Clone, Debug)]
struct Cascade {
    whole: usize,
    frac: f64,
    a: f64,
    stages: usize,
    /// (stages + 1) values per row; the rows a power of two (the mask)
    rows: Vec<f64>,
    mask: usize,
    at: usize,
    /// The delayed terms of the current sample (stages + 1)
    delayed: Vec<f64>,
}

impl Cascade {
    fn new(stages: usize, k: f64, a: f64) -> Self {
        let k = k.max(1.0);
        let whole = k.floor() as usize;
        let rows = (whole + 2).next_power_of_two();
        Self {
            whole,
            frac: k - whole as f64,
            a,
            stages,
            rows: vec![0.0; rows * (stages + 1)],
            mask: rows - 1,
            at: 0,
            delayed: vec![0.0; stages + 1],
        }
    }

    /// Forms the delayed terms of the sample whose input is @p input
    #[inline]
    fn begin(&mut self, input: f64) {
        let w = self.stages + 1;
        let (r0, r1) = (
            (self.at.wrapping_sub(self.whole) & self.mask) * w,
            (self.at.wrapping_sub(self.whole + 1) & self.mask) * w,
        );
        let (f, g) = (1.0 - self.frac, self.frac);
        let (old0, old1) = (&self.rows[r0..r0 + w], &self.rows[r1..r1 + w]);
        for ((d, &u), &v) in self.delayed.iter_mut().zip(old0).zip(old1) {
            *d = f * u + g * v;
        }
        self.rows[self.at * w] = input;
    }

    /// Stage @p i's output for its input @p v (after `begin`), stored
    #[inline(always)]
    fn stage(&mut self, i: usize, v: f64) -> f64 {
        let out = self.a * v + self.delayed[i] - self.a * self.delayed[i + 1];
        let w = self.stages + 1;
        self.rows[self.at * w + i + 1] = out;
        out
    }

    /// Moves to the next sample
    #[inline]
    fn end(&mut self) {
        self.at = (self.at + 1) & self.mask;
    }

    /// Several cascades of the same length run together (their chains are independent: interleaved, the processor
    /// overlaps their latencies), each one's input in @p v, replaced by its output
    #[inline]
    fn run_together(cs: &mut [Cascade], v: &mut [f64]) {
        for (c, &x) in cs.iter_mut().zip(v.iter()) {
            c.begin(x);
        }
        for i in 0..cs[0].stages {
            for (c, x) in cs.iter_mut().zip(v.iter_mut()) {
                *x = c.stage(i, *x);
            }
        }
        cs.iter_mut().for_each(|c| c.end());
    }

    fn clear(&mut self) {
        self.rows.iter_mut().for_each(|v| *v = 0.0);
    }
}

/// A second-order low-pass (the cookbook's), direct form I
#[derive(Clone, Copy, Debug, Default)]
struct LowPass {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl LowPass {
    fn new(f: f64, rate: f64) -> Self {
        let w = 2.0 * core::f64::consts::PI * f.min(0.45 * rate) / rate;
        let alpha = sin(w) / (2.0 * core::f64::consts::FRAC_1_SQRT_2);
        let c = cos(w);
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            ..Default::default()
        }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

#[derive(Clone, Debug)]
struct Spring {
    cutoff: LowPass,
    line: Vec<f64>,
    at: usize,
    gain: f64,
    /// The high frequencies' own transit
    high_line: Vec<f64>,
    high_at: usize,
}

/// A tank
#[derive(Clone, Debug)]
pub struct Tank {
    springs: Vec<Spring>,
    /// Each spring's low-frequency cascade, and its high-frequency path's
    lows: Vec<Cascade>,
    highs: Vec<Cascade>,
}

impl Tank {
    /// Allocates: never on the audio thread
    pub fn new(spec: &TankSpec, sample_rate: f64) -> Self {
        Self::with_stages(spec, sample_rate, LOW_STAGES, HIGH_STAGES)
    }

    /// The low-latency mode's tank: half of the dispersion cascades' stages (30 and 6 instead of 60 and 12), their
    /// coefficients stretched so that the low frequencies' total delay (the chirp's length) stays what it was
    pub fn light(spec: &TankSpec, sample_rate: f64) -> Self {
        Self::with_stages(spec, sample_rate, LOW_STAGES / 2, HIGH_STAGES / 2)
    }

    /// A tank with @p low and @p high stages in the dispersion cascades; the allpass coefficient is rescaled so that
    /// each cascade's delay at low frequencies, stages x (1 - a) / (1 + a), is the one of the full number of stages
    fn with_stages(spec: &TankSpec, sample_rate: f64, low: usize, high: usize) -> Self {
        let stretch = |a: f64, stages: usize, full: usize| {
            if stages == full {
                return a;
            }
            let r = (1.0 - a) / (1.0 + a) * full as f64 / stages as f64;
            (1.0 - r) / (1.0 + r)
        };
        let (a_low, a_high) = (stretch(spec.dispersion, low, LOW_STAGES), stretch(-spec.dispersion, high, HIGH_STAGES));
        let k = sample_rate / (2.0 * spec.cutoff);
        let count = spec.springs.clamp(1, 3);
        let springs = spec.transits[..count]
            .iter()
            .map(|t| {
                let length = ((2.0 * t * sample_rate).round() as usize).max(1);
                Spring {
                    cutoff: LowPass::new(spec.cutoff, sample_rate),
                    line: vec![0.0; length],
                    at: 0,
                    // The loop's gain: -60 dB over the decay
                    gain: pow(10.0, -3.0 * 2.0 * t / spec.decay),
                    high_line: vec![0.0; (length / 2).max(1)],
                    high_at: 0,
                }
            })
            .collect();
        Self {
            springs,
            lows: (0..count).map(|_| Cascade::new(low, k, a_low)).collect(),
            highs: (0..count).map(|_| Cascade::new(high, 1.0, a_high)).collect(),
        }
    }

    pub fn clear(&mut self) {
        self.lows.iter_mut().chain(&mut self.highs).for_each(Cascade::clear);
        for s in &mut self.springs {
            s.cutoff = LowPass { x: [0.0; 2], y: [0.0; 2], ..s.cutoff };
            s.line.iter_mut().for_each(|v| *v = 0.0);
            s.high_line.iter_mut().for_each(|v| *v = 0.0);
        }
    }

    /// One sample in (the driver), the pickup's out
    #[inline]
    pub fn run(&mut self, input: f64) -> f64 {
        let n = self.springs.len();
        // Each spring's loop: the input and the return from its far end; the high path's delayed input
        let mut v = [0.0f64; 3];
        let mut h = [0.0f64; 3];
        for ((s, v), h) in self.springs.iter_mut().zip(&mut v).zip(&mut h) {
            *v = input + s.gain * s.line[s.at];
            *h = s.high_line[s.high_at];
            s.high_line[s.high_at] = input;
            s.high_at = if s.high_at + 1 == s.high_line.len() { 0 } else { s.high_at + 1 };
        }
        // The cascades of all the springs together (independent chains)
        Cascade::run_together(&mut self.lows, &mut v[..n]);
        Cascade::run_together(&mut self.highs, &mut h[..n]);
        let mut out = 0.0;
        for ((s, v), h) in self.springs.iter_mut().zip(v).zip(h) {
            let v = s.cutoff.run(v);
            s.line[s.at] = v;
            // The pickup at the far end: the wave there half a loop after it left the driver
            let n = s.line.len();
            let back = s.at + n - n / 2;
            let pickup = s.line[if back >= n { back - n } else { back }];
            s.at = if s.at + 1 == n { 0 } else { s.at + 1 };
            out += pickup + HIGH_SHARE * h * s.gain;
        }
        out / n as f64
    }
}
