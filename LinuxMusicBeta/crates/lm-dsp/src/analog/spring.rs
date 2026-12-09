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

/// A first-order allpass whose delay element is K samples long, K not a whole number (read between two samples):
/// the allpass then has the same structure at any rate (its cutoff fs / 2K the spec's, not rounded to a whole K)
#[derive(Clone, Debug)]
struct Stretched {
    whole: usize,
    frac: f64,
    a: f64,
    x: Vec<f64>,
    y: Vec<f64>,
    at: usize,
}

impl Stretched {
    fn new(k: f64, a: f64) -> Self {
        let k = k.max(1.0);
        let whole = k.floor() as usize;
        let size = whole + 2;
        Self { whole, frac: k - whole as f64, a, x: vec![0.0; size], y: vec![0.0; size], at: 0 }
    }

    #[inline]
    fn run(&mut self, input: f64) -> f64 {
        // y[n] = a x[n] + x[n-K] - a y[n-K], n-K between n-whole and n-whole-1
        let n = self.x.len();
        let (i0, i1) = ((self.at + n - self.whole) % n, (self.at + n - self.whole - 1) % n);
        let (f, g) = (1.0 - self.frac, self.frac);
        let x_k = f * self.x[i0] + g * self.x[i1];
        let y_k = f * self.y[i0] + g * self.y[i1];
        let out = self.a * input + x_k - self.a * y_k;
        self.x[self.at] = input;
        self.y[self.at] = out;
        self.at = if self.at + 1 == n { 0 } else { self.at + 1 };
        out
    }

    fn clear(&mut self) {
        self.x.iter_mut().for_each(|v| *v = 0.0);
        self.y.iter_mut().for_each(|v| *v = 0.0);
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
    low: Vec<Stretched>,
    high: Vec<Stretched>,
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
}

impl Tank {
    /// Allocates: never on the audio thread
    pub fn new(spec: &TankSpec, sample_rate: f64) -> Self {
        let k = sample_rate / (2.0 * spec.cutoff);
        let springs = spec.transits[..spec.springs.clamp(1, 3)]
            .iter()
            .map(|t| {
                let length = ((2.0 * t * sample_rate).round() as usize).max(1);
                Spring {
                    low: (0..LOW_STAGES).map(|_| Stretched::new(k, spec.dispersion)).collect(),
                    high: (0..HIGH_STAGES).map(|_| Stretched::new(1.0, -spec.dispersion)).collect(),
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
        Self { springs }
    }

    pub fn clear(&mut self) {
        for s in &mut self.springs {
            s.low.iter_mut().for_each(Stretched::clear);
            s.high.iter_mut().for_each(Stretched::clear);
            s.cutoff = LowPass { x: [0.0; 2], y: [0.0; 2], ..s.cutoff };
            s.line.iter_mut().for_each(|v| *v = 0.0);
            s.high_line.iter_mut().for_each(|v| *v = 0.0);
        }
    }

    /// One sample in (the driver), the pickup's out
    #[inline]
    pub fn run(&mut self, input: f64) -> f64 {
        let mut out = 0.0;
        let n = self.springs.len() as f64;
        for s in &mut self.springs {
            let back = s.line[s.at];
            let mut v = input + s.gain * back;
            for a in &mut s.low {
                v = a.run(v);
            }
            v = s.cutoff.run(v);
            let mut h = s.high_line[s.high_at];
            s.high_line[s.high_at] = input;
            s.high_at = if s.high_at + 1 == s.high_line.len() { 0 } else { s.high_at + 1 };
            for a in &mut s.high {
                h = a.run(h);
            }
            s.line[s.at] = v;
            // The pickup at the far end: the wave there half a loop after it left the driver
            let n = s.line.len();
            let pickup = s.line[(s.at + n - n / 2) % n];
            s.at = if s.at + 1 == n { 0 } else { s.at + 1 };
            out += pickup + HIGH_SHARE * h * s.gain;
        }
        out / n
    }
}
