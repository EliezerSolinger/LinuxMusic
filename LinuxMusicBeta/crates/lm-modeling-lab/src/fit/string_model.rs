//! The spike problem shared by every fit back-end: a damped inharmonic string with a pluck position, its plain
//! (non-differentiable) renderer, the multi-resolution STFT definition and a tiny Adam. Self-contained (std only) so
//! that the throw-away burn comparison can include this file unchanged.
//!
//! Model (modal sum, the "frequency-sampling" form of a plucked string):
//!
//! ```text
//! f_n  = n f0 sqrt(1 + B n^2)                      stiffness (inharmonicity B)
//! r_n  = r_lo + r_hi (f_n / 1 kHz)^2               two-band loss: a flat band and an f^2 band, 1/s; T60_n = ln(1000)/r_n
//! a_n  = sin(n pi p) / n^2                         pluck at fraction p of the string
//! x(t) = sum_n a_n exp(-r_n t) sin(2 pi f_n t)
//! ```

pub const SR: f64 = 16_000.0;
pub const N_PART: usize = 20;
pub const LEN: usize = 4096;
/// STFT windows of the multi-resolution loss (hop = window / 4).
pub const WINDOWS: [usize; 4] = [128, 256, 512, 1024];
/// Floor added to the power spectrum before the log.
pub const EPS: f64 = 1e-3;

/// Physical parameters. `f0` Hz, `b` dimensionless, `r_lo` 1/s, `r_hi` 1/s per kHz^2, `pluck` in (0, 0.5].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StringParams {
    pub f0: f64,
    pub b: f64,
    pub r_lo: f64,
    pub r_hi: f64,
    pub pluck: f64,
}

pub const N_PARAMS: usize = 5;

impl StringParams {
    /// The unconstrained vector the optimisers move: logs of the positive ones, the pluck position as is.
    pub fn to_theta(&self) -> [f64; N_PARAMS] {
        [self.f0.ln(), self.b.ln(), self.r_lo.ln(), self.r_hi.ln(), self.pluck]
    }
    pub fn from_theta(t: &[f64]) -> Self {
        Self { f0: t[0].exp(), b: t[1].exp(), r_lo: t[2].exp(), r_hi: t[3].exp(), pluck: t[4] }
    }
    /// T60 of partial `n` (1-based), seconds.
    pub fn t60(&self, n: usize) -> f64 {
        let f = self.partial_hz(n);
        1000f64.ln() / (self.r_lo + self.r_hi * (f * 1e-3) * (f * 1e-3))
    }
    pub fn partial_hz(&self, n: usize) -> f64 {
        let nf = n as f64;
        nf * self.f0 * (1.0 + self.b * nf * nf).sqrt()
    }
    /// Worst relative error over the parameters (f0 in cents is reported separately by tests).
    pub fn max_rel_error(&self, truth: &StringParams) -> f64 {
        let r = |a: f64, b: f64| ((a - b) / b).abs();
        r(self.f0, truth.f0)
            .max(r(self.b, truth.b))
            .max(r(self.r_lo, truth.r_lo))
            .max(r(self.r_hi, truth.r_hi))
            .max(r(self.pluck, truth.pluck))
    }
    /// Worst relative T60 error over the first `n` partials.
    pub fn max_t60_error(&self, truth: &StringParams, n: usize) -> f64 {
        (1..=n).map(|k| ((self.t60(k) - truth.t60(k)) / truth.t60(k)).abs()).fold(0.0, f64::max)
    }
}

/// The known parameters of the target.
pub fn truth() -> StringParams {
    StringParams { f0: 220.0, b: 3.0e-4, r_lo: 2.0, r_hi: 1.0, pluck: 0.18 }
}

/// A rough start, as the classical stage (6.3 stage 1) would give: f0 within ~1.5 %, the rest off by a factor.
pub fn rough_start() -> StringParams {
    StringParams { f0: 220.0 * 1.012, b: 1.5e-4, r_lo: 3.5, r_hi: 0.5, pluck: 0.21 }
}

/// Plain reference renderer (f64).
pub fn render(p: &StringParams) -> Vec<f64> {
    let mut x = vec![0.0; LEN];
    for n in 1..=N_PART {
        let f = p.partial_hz(n);
        let r = p.r_lo + p.r_hi * (f * 1e-3) * (f * 1e-3);
        let a = (n as f64 * std::f64::consts::PI * p.pluck).sin() / (n * n) as f64;
        for (i, v) in x.iter_mut().enumerate() {
            let t = i as f64 / SR;
            *v += a * (-r * t).exp() * (2.0 * std::f64::consts::PI * f * t).sin();
        }
    }
    x
}

/// Periodic Hann window.
pub fn hann_window(w: usize) -> Vec<f64> {
    (0..w).map(|k| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * k as f64 / w as f64).cos()).collect()
}

/// DFT matrices (w x K, K = w/2+1), row-major: cos(2 pi k j / w) and -sin(2 pi k j / w).
pub fn dft_matrices(w: usize) -> (Vec<f64>, Vec<f64>) {
    let k = w / 2 + 1;
    let mut c = vec![0.0; w * k];
    let mut s = vec![0.0; w * k];
    for j in 0..w {
        for b in 0..k {
            let ang = 2.0 * std::f64::consts::PI * ((j * b) % w) as f64 / w as f64;
            c[j * k + b] = ang.cos();
            s[j * k + b] = -ang.sin();
        }
    }
    (c, s)
}

/// Plain f64 multi-resolution log-power STFT loss between two signals (reference for tests and the
/// derivative-free stage): mean over resolutions of mean (ln(|X|^2+eps) - ln(|Y|^2+eps))^2.
pub fn plain_loss(x: &[f64], y: &[f64]) -> f64 {
    let mut total = 0.0;
    for &w in &WINDOWS {
        let hop = w / 4;
        let win = hann_window(w);
        let k = w / 2 + 1;
        let (c, s) = dft_matrices(w);
        let nf = (x.len() - w) / hop + 1;
        let mut acc = 0.0;
        for f in 0..nf {
            for b in 0..k {
                let (mut xr, mut xi, mut yr, mut yi) = (0.0, 0.0, 0.0, 0.0);
                for j in 0..w {
                    let (cc, ss) = (c[j * k + b], s[j * k + b]);
                    let xv = x[f * hop + j] * win[j];
                    let yv = y[f * hop + j] * win[j];
                    xr += xv * cc;
                    xi += xv * ss;
                    yr += yv * cc;
                    yi += yv * ss;
                }
                let d = (xr * xr + xi * xi + EPS).ln() - (yr * yr + yi * yi + EPS).ln();
                acc += d * d;
            }
        }
        total += acc / (nf * k) as f64;
    }
    total / WINDOWS.len() as f64
}

/// Adam on a plain vector, with a per-parameter learning rate.
pub struct Adam {
    lr: Vec<f64>,
    m: Vec<f64>,
    v: Vec<f64>,
    t: i32,
}

impl Adam {
    pub fn new(lr: &[f64]) -> Self {
        Self { lr: lr.to_vec(), m: vec![0.0; lr.len()], v: vec![0.0; lr.len()], t: 0 }
    }
    pub fn step(&mut self, theta: &mut [f64], grad: &[f64]) {
        let (b1, b2, e) = (0.9f64, 0.999f64, 1e-8);
        self.t += 1;
        for i in 0..theta.len() {
            self.m[i] = b1 * self.m[i] + (1.0 - b1) * grad[i];
            self.v[i] = b2 * self.v[i] + (1.0 - b2) * grad[i] * grad[i];
            let mh = self.m[i] / (1.0 - b1.powi(self.t));
            let vh = self.v[i] / (1.0 - b2.powi(self.t));
            theta[i] -= self.lr[i] * mh / (vh.sqrt() + e);
        }
    }
}

/// Learning rates used by both back-ends: logs move ~1 %/step at most, the pluck position a little less.
pub const ADAM_LR: [f64; N_PARAMS] = [2e-4, 2e-2, 2e-2, 2e-2, 2e-3];
