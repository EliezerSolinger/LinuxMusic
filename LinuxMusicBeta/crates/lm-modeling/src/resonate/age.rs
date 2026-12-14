//! String age: ONE control `a` in `[0, 1]` (0 new, 1 very old) and what it does to a string
//! (docs/baixo-lm-study-ends-aging.md section 2).
//!
//! * **Loss** grows with frequency: the T60 of a partial at `f` is divided by `m(a, f)`, a log-log interpolation
//!   between the multiplier at a low and at a high anchor, raised to `a` (`m = exp(a ln M(f))`), so the decay time of
//!   the highs falls faster than that of the lows and every T60 falls monotonically with `a`.
//!   Anchor: Segura Alcaraz et al. 2024 (Heliyon 10(10) e30811) report the loss factor of a steel guitar string at
//!   147 Hz rising about nine-fold after 96 h in artificial sweat; **[unverified: the numbers come from a search
//!   snippet and the article could not be fetched (reCAPTCHA); that is an accelerated, corroded string, the upper
//!   bound of "very old"]**. [`AgeLaw::SEGURA_EXTREME`] is that anchor; the default [`AgeLaw::USED_BASS`] is a milder
//!   **[guess]** a bass reaches in years of playing.
//! * **Pitch drift** (tension creep): `-pitch_cents * a` **[guess]**.
//! * **Inharmonicity** `B * (1 + inharm_gain * a)` **[guess; direction unverified]**.
//! * **False beats** only near the very old end: a gate `s(a) = smoothstep((a - onset) / (1 - onset))`. Two ways to
//!   make them: with two polarisations ON the second plane is detuned by `beat_cents * s(a)` (so the beat rate of
//!   partial `k` is `k` times that of the fundamental, as in US 5892166) and the planes are coupled at the bridge
//!   by `coupling_max * s(a)`; with them OFF a [`BeatBank`] of gated parallel resonators (Bank's method) detuned
//!   the same way, on a few partials. Magnitudes are **[guess]**: there is no measured data set for false beats.

use super::loss::T60Curve;
use super::waveguide::StringParams;

const TWO_PI: f64 = core::f64::consts::TAU;

/// The numbers behind the age control. Plain `Copy` data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgeLaw {
    /// Low anchor of the loss law, Hz.
    pub low_hz: f32,
    /// Factor the T60 at `low_hz` is divided by at `a = 1`.
    pub loss_low: f32,
    /// High anchor of the loss law, Hz.
    pub high_hz: f32,
    /// Factor the T60 at `high_hz` is divided by at `a = 1`.
    pub loss_high: f32,
    /// Detuning at `a = 1`, cents (downwards).
    pub pitch_cents: f32,
    /// Inharmonicity growth at `a = 1` (`B * (1 + inharm_gain)`).
    pub inharm_gain: f32,
    /// Age below which there are no false beats.
    pub onset: f32,
    /// Detune of the second polarisation (or of the beat resonators) at the very old end, cents.
    pub beat_cents: f32,
    /// Bridge coupling of the two polarisations at the very old end (rotation per bounce).
    pub coupling_max: f32,
    /// Depth of the parallel resonators' beat at the very old end (polarisations off), `0 ..= 1`.
    pub beat_depth: f32,
}

impl AgeLaw {
    /// No ageing at all.
    pub const NEW: AgeLaw = AgeLaw {
        low_hz: 100.0,
        loss_low: 1.0,
        high_hz: 5000.0,
        loss_high: 1.0,
        pitch_cents: 0.0,
        inharm_gain: 0.0,
        onset: 0.8,
        beat_cents: 0.0,
        coupling_max: 0.0,
        beat_depth: 0.0,
    };

    /// A bass string after years of playing: the highs lose most of their decay, the lows a little **[guess]**.
    pub const USED_BASS: AgeLaw = AgeLaw {
        low_hz: 100.0,
        loss_low: 1.4,
        high_hz: 5000.0,
        loss_high: 5.0,
        pitch_cents: 3.0,
        inharm_gain: 0.5,
        onset: 0.8,
        beat_cents: 3.0,
        coupling_max: 0.03,
        beat_depth: 0.3,
    };

    /// The accelerated-corrosion anchor: loss x9 at 147 Hz (Segura Alcaraz 2024, **[unverified number]**), growing
    /// with `f^0.5` (p = 0.5, the study's guess) up to a cap of x40 at 5 kHz.
    pub const SEGURA_EXTREME: AgeLaw = AgeLaw {
        low_hz: 147.0,
        loss_low: 9.0,
        high_hz: 5000.0,
        loss_high: 40.0,
        ..AgeLaw::USED_BASS
    };

    /// A law from a string set's own curve ([`crate::components::AgeCurve`]): its T60 multipliers are the loss at
    /// the two anchors (as divisors), its inharmonicity multiplier the growth; the rest is the used-bass default.
    pub fn from_curve(c: &crate::components::AgeCurve) -> AgeLaw {
        AgeLaw {
            loss_low: 1.0 / c.t60_low_mult.max(1e-3),
            loss_high: 1.0 / c.t60_high_mult.max(1e-3),
            inharm_gain: c.inharm_mult - 1.0,
            ..AgeLaw::USED_BASS
        }
    }

    /// The loss multiplier `m(a, f)`: the T60 at `f` is divided by it. 1 at `a = 0`, monotone in `a`, and larger
    /// at high frequencies when `loss_high > loss_low`.
    pub fn loss_mult(&self, a: f32, f: f32) -> f32 {
        let a = a.clamp(0.0, 1.0);
        let (lo, hi) = (self.low_hz.max(1.0), self.high_hz.max(self.low_hz * 1.01));
        let u = (libm::logf(f.max(1.0) / lo) / libm::logf(hi / lo)).clamp(0.0, 1.0);
        let ln_m = libm::logf(self.loss_low) * (1.0 - u) + libm::logf(self.loss_high) * u;
        libm::expf(a * ln_m)
    }

    /// The T60 curve aged by `a`.
    pub fn aged_curve(&self, c: &T60Curve, a: f32) -> T60Curve {
        if a <= 0.0 {
            return *c;
        }
        let mid = libm::sqrtf(self.low_hz * self.high_hz);
        c.mapped(&[self.low_hz, mid, self.high_hz], |hz, t| t / self.loss_mult(a, hz))
    }

    /// Detune of the pitch at age `a`, as a frequency ratio (1 at `a = 0`, bit for bit).
    pub fn pitch_ratio(&self, a: f32) -> f64 {
        if a <= 0.0 || self.pitch_cents == 0.0 {
            1.0
        } else {
            libm::pow(2.0, -f64::from(self.pitch_cents) * f64::from(a.clamp(0.0, 1.0)) / 1200.0)
        }
    }

    /// The false-beat gate: 0 up to `onset`, smoothly to 1 at `a = 1`.
    pub fn beat_gate(&self, a: f32) -> f32 {
        let o = self.onset.clamp(0.0, 0.999);
        let x = ((a - o) / (1.0 - o)).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }
}

impl StringParams {
    /// These parameters aged by `a` along `law`: the T60 curve and inharmonicity move now (the loop design table
    /// is built from them), the pitch drift and the false beats are applied by the waveguide from `age` and `law`.
    /// Apply it to the *new* string's parameters, once.
    pub fn aged(mut self, a: f32, law: &AgeLaw) -> StringParams {
        let a = if a.is_finite() { a.clamp(0.0, 1.0) } else { 0.0 };
        self.t60 = law.aged_curve(&self.t60, a);
        self.inharmonicity *= 1.0 + law.inharm_gain * a;
        self.age = a;
        self.age_law = *law;
        self
    }
}

/// Most partials the beat bank covers.
pub const BEAT_PARTIALS: usize = 8;

/// Gated parallel resonators (Bank's method) on the first partials: each one a second-order bandpass of unit
/// peak gain at `f_k` detuned by `k` times the fundamental's detune, fed by the string's own velocity at the
/// pickup and added back at `depth`. The string's partial and the resonator's ring then beat at the detune and
/// decay at their own rates (two-stage decay). Costs nothing while `depth` is 0 (the bank is skipped).
#[derive(Clone, Copy, Debug)]
pub struct BeatBank {
    n: usize,
    g: [f64; BEAT_PARTIALS],
    a1: [f64; BEAT_PARTIALS],
    a2: [f64; BEAT_PARTIALS],
    x1: [f64; BEAT_PARTIALS],
    x2: [f64; BEAT_PARTIALS],
    y1: [f64; BEAT_PARTIALS],
    y2: [f64; BEAT_PARTIALS],
    /// Each resonator's last output (with its gain), velocity units.
    pub out: [f32; BEAT_PARTIALS],
    /// Mode number of each resonator.
    pub order: [u8; BEAT_PARTIALS],
}

impl BeatBank {
    /// An empty (off) bank.
    pub const fn off() -> Self {
        Self {
            n: 0,
            g: [0.0; BEAT_PARTIALS],
            a1: [0.0; BEAT_PARTIALS],
            a2: [0.0; BEAT_PARTIALS],
            x1: [0.0; BEAT_PARTIALS],
            x2: [0.0; BEAT_PARTIALS],
            y1: [0.0; BEAT_PARTIALS],
            y2: [0.0; BEAT_PARTIALS],
            out: [0.0; BEAT_PARTIALS],
            order: [0; BEAT_PARTIALS],
        }
    }

    /// True while there is something to run.
    pub fn is_on(&self) -> bool {
        self.n > 0
    }

    /// Number of resonators.
    pub fn len(&self) -> usize {
        self.n
    }

    /// No resonators.
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Silence the state.
    pub fn reset(&mut self) {
        self.x1 = [0.0; BEAT_PARTIALS];
        self.x2 = [0.0; BEAT_PARTIALS];
        self.y1 = [0.0; BEAT_PARTIALS];
        self.y2 = [0.0; BEAT_PARTIALS];
        self.out = [0.0; BEAT_PARTIALS];
    }

    /// Design for a string sounding `f1` Hz with inharmonicity `b`: `beat_cents` is the fundamental's detune (the
    /// detune of partial `k` in Hz is `k` times its own ratio), `depth` the beat depth (`0` turns the bank off and
    /// frees its state), `t60` the string's decay curve (the resonators never outlast the string). Keeps the
    /// state when it stays on.
    pub fn design(&mut self, fs: f64, f1: f64, b: f64, beat_cents: f32, depth: f32, t60: &T60Curve) {
        if depth < 1e-3 || beat_cents <= 0.0 {
            if self.n > 0 {
                self.reset();
            }
            self.n = 0;
            return;
        }
        let mut n = 0;
        for k in 1..=BEAT_PARTIALS {
            let kf = k as f64;
            let fk = kf * f1 * libm::sqrt((1.0 + b * kf * kf) / (1.0 + b));
            if fk > 0.4 * fs {
                break;
            }
            // a constant detune ratio: the detune in Hz of partial k grows with k
            let fr = fk * libm::pow(2.0, f64::from(beat_cents) / 1200.0);
            let w0 = TWO_PI * fr / fs;
            // pole radius from the string's T60 at the partial (80 %: never outlast the string)
            let t = (0.8 * t60.at(fk)).max(0.02);
            let r = libm::exp(-6.907755 / (t * fs));
            let (a1, a2) = (2.0 * r * libm::cos(w0), -r * r);
            // y = g (x - x2) + a1 y1 + a2 y2: unit gain at the resonator's own frequency, then divided by the
            // response at the string's partial so the forced part of the output has exactly the depth
            let resp = |w: f64| {
                let z1 = (libm::cos(w), -libm::sin(w));
                let z2 = (libm::cos(2.0 * w), -libm::sin(2.0 * w));
                let num = (1.0 - z2.0, -z2.1);
                let den = (1.0 - a1 * z1.0 - a2 * z2.0, a1 * z1.1 + a2 * z2.1);
                libm::hypot(num.0, num.1) / libm::hypot(den.0, den.1)
            };
            let wk = TWO_PI * fk / fs;
            let h_k = resp(wk).max(1e-6);
            // unit at the string's partial: the forced part is the string's own partial scaled by `depth`, the free
            // ring (equal in size) the beat partner
            self.g[n] = f64::from(depth) / h_k;
            self.a1[n] = a1;
            self.a2[n] = a2;
            self.order[n] = k as u8;
            n += 1;
        }
        self.n = n;
    }

    /// One sample in, the summed output; fills [`BeatBank::out`].
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let x = f64::from(x);
        let mut sum = 0.0;
        for i in 0..self.n {
            let y = self.g[i] * (x - self.x2[i]) + self.a1[i] * self.y1[i] + self.a2[i] * self.y2[i];
            let y = crate::numeric::flush64(y);
            self.x2[i] = self.x1[i];
            self.x1[i] = x;
            self.y2[i] = self.y1[i];
            self.y1[i] = y;
            self.out[i] = y as f32;
            sum += y;
        }
        sum as f32
    }

    /// True when every resonator holds less than `level`.
    pub fn is_quiet(&self, level: f32) -> bool {
        (0..self.n).all(|i| self.y1[i].abs() < f64::from(level) && self.y2[i].abs() < f64::from(level))
    }
}
