//! The stiff string with frequency-dependent loss (Bilbao, *Numerical Sound Synthesis*, ch. 7):
//!
//! `u_tt = g^2 u_xx - k^2 u_xxxx - 2 s0 u_t + 2 s1 u_xxt`   on `0 < x < L`
//!
//! (`g` the wave speed, `k` the stiffness parameter `sqrt(EI / rho A)`, `s0` the frequency-independent and `s1` the
//! frequency-dependent loss), solved with the explicit scheme at the stability bound
//! `h^2 >= (g^2 dt^2 + 4 s1 dt + sqrt((g^2 dt^2 + 4 s1 dt)^2 + 16 k^2 dt^2)) / 2`.
//!
//! Continuous modes of the simply supported string (the references of the tests):
//! `f_n = n f0 sqrt(1 + B n^2)` with `f0 = g / 2L`, `B = (k pi / (g L))^2`, and the decay rate of mode `n`
//! `s_n = s0 + s1 (n pi / L)^2` (amplitude `exp(-s_n t)`, so `T60 = 3 ln 10 / s_n`).
//!
//! Excitation: pluck (initial raised-cosine shape), strike (initial velocity), or none. Collisions: rigid barriers
//! (a fret point, a fretboard plane) by the *conservative penalty method*: the barrier force derives from the
//! potential `Phi(eta) = K / (a + 1) [eta]_+^(a+1)` with `eta = barrier - u`, discretised as the divided difference
//! `-(Phi(eta^{n+1}) - Phi(eta^{n-1})) / (u^{n+1} - u^{n-1})`, solved per node by a safeguarded scalar root search,
//! so the discrete energy (with the penalty potential) is conserved without loss (Bilbao ch. 7 and 16, 2008 DAFx).

use core::f64::consts::PI;

/// End conditions of the string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boundary {
    /// `u = u_xx = 0` (the model of the analytic inharmonicity formula).
    SimplySupported,
    /// `u = u_x = 0`.
    Clamped,
}

/// Physical parameters of the string (SI-like units; only the ratios matter).
#[derive(Clone, Copy, Debug)]
pub struct StringParams {
    pub length: f64,
    /// Wave speed `sqrt(T / rho A)`.
    pub gamma: f64,
    /// Stiffness parameter `sqrt(E I / rho A)`.
    pub kappa: f64,
    /// Frequency-independent loss (1/s).
    pub sigma0: f64,
    /// Frequency-dependent loss (m^2/s).
    pub sigma1: f64,
    pub boundary: Boundary,
}

impl StringParams {
    /// A string whose partial 1 (the stiff fundamental) is `f1` Hz with inharmonicity coefficient `b`:
    /// `f_n = n f0 sqrt(1 + b n^2)`, so `f0 = f1 / sqrt(1 + b)` and `gamma = 2 L f0`.
    pub fn from_f1_and_b(length: f64, f1: f64, b: f64) -> Self {
        let f0 = f1 / libm::sqrt(1.0 + b);
        let gamma = 2.0 * length * f0;
        let kappa = gamma * length * libm::sqrt(b) / PI;
        Self { length, gamma, kappa, sigma0: 0.0, sigma1: 0.0, boundary: Boundary::SimplySupported }
    }

    /// Sets `sigma0` and `sigma1` so that partial `n_a` has T60 `t60_a` and partial `n_b` has `t60_b` (seconds), using
    /// `sigma_n = sigma0 + sigma1 (n pi / L)^2` and `T60 = 3 ln 10 / sigma`.
    pub fn with_t60s(mut self, n_a: f64, t60_a: f64, n_b: f64, t60_b: f64) -> Self {
        let s = |t60: f64| 3.0 * core::f64::consts::LN_10 / t60;
        let (ba, bb) = (n_a * PI / self.length, n_b * PI / self.length);
        let (sa, sb) = (s(t60_a), s(t60_b));
        self.sigma1 = (sb - sa) / (bb * bb - ba * ba);
        self.sigma0 = sa - self.sigma1 * ba * ba;
        self
    }

    /// Inharmonicity coefficient `B = (kappa pi / (gamma L))^2` of the continuous model.
    pub fn inharmonicity(&self) -> f64 {
        let r = self.kappa * PI / (self.gamma * self.length);
        r * r
    }

    /// The continuous frequency of mode `n` (simply supported): `f_n = n f0 sqrt(1 + B n^2)` (for the undamped string;
    /// with loss the damped frequency is lower by a second-order amount, see [`Self::damped_frequency`]).
    pub fn mode_frequency(&self, n: usize) -> f64 {
        let n = n as f64;
        let f0 = self.gamma / (2.0 * self.length);
        n * f0 * libm::sqrt(1.0 + self.inharmonicity() * n * n)
    }

    /// Damped frequency of mode `n`: `sqrt(w_n^2 - s_n^2) / 2 pi`.
    pub fn damped_frequency(&self, n: usize) -> f64 {
        let w = 2.0 * PI * self.mode_frequency(n);
        let s = self.mode_sigma(n);
        libm::sqrt((w * w - s * s).max(0.0)) / (2.0 * PI)
    }

    /// Decay rate `s_n = sigma0 + sigma1 (n pi / L)^2` of mode `n` (1/s, amplitude).
    pub fn mode_sigma(&self, n: usize) -> f64 {
        let beta = n as f64 * PI / self.length;
        self.sigma0 + self.sigma1 * beta * beta
    }

    /// T60 of mode `n` in seconds.
    pub fn mode_t60(&self, n: usize) -> f64 {
        3.0 * core::f64::consts::LN_10 / self.mode_sigma(n)
    }

    /// The smallest stable grid spacing for the time step `k` (Bilbao 7.x).
    pub fn min_spacing(&self, k: f64) -> f64 {
        let a = self.gamma * self.gamma * k * k + 4.0 * self.sigma1 * k;
        libm::sqrt((a + libm::sqrt(a * a + 16.0 * self.kappa * self.kappa * k * k)) / 2.0)
    }
}

/// How the string is set vibrating.
#[derive(Clone, Copy, Debug)]
pub enum Excitation {
    /// Initial displacement: a raised cosine of `width` (a fraction of the length) centred at `pos` (a fraction),
    /// peak `amp`, zero velocity.
    Pluck { pos: f64, width: f64, amp: f64 },
    /// Initial velocity: a raised cosine of `width` centred at `pos`, peak `velocity`, zero displacement.
    Strike { pos: f64, width: f64, velocity: f64 },
}

/// A rigid barrier the string cannot go below (`u >= barrier`).
#[derive(Clone, Copy, Debug)]
pub enum Barrier {
    /// A fret / finger: a point at `pos` (a fraction of the length) at height `height`.
    Point { pos: f64, height: f64 },
    /// A fretboard: a plane at `height` over the whole string.
    Flat { height: f64 },
}

/// The penalty law `Phi(eta) = k / (alpha + 1) [eta]_+^(alpha + 1)` (acceleration `k [eta]_+^alpha`).
#[derive(Clone, Copy, Debug)]
pub struct Penalty {
    pub k: f64,
    pub alpha: f64,
}

/// A quantity read out each step.
#[derive(Clone, Copy, Debug)]
pub enum Readout {
    /// Displacement at `pos` (a fraction), linearly interpolated (a point pickup or a piezo proxy).
    Displacement { pos: f64 },
    /// Mean displacement over `[pos - width/2, pos + width/2]` (a magnetic-pickup aperture).
    Aperture { pos: f64, width: f64 },
    /// Velocity at `pos` (backward difference).
    Velocity { pos: f64 },
    /// The transverse force on the bridge (the `x = L` end) divided by `rho A`:
    /// `-g^2 u_x(L) + k^2 u_xxx(L)`; positive when it pulls the bridge toward `+u`.
    BridgeForce,
}

/// The configuration of one render.
#[derive(Clone, Debug)]
pub struct StringConfig {
    pub params: StringParams,
    /// The solver's sample rate (Hz), e.g. 192000.
    pub rate: f64,
    pub duration: f64,
    pub excitation: Excitation,
    pub barriers: Vec<Barrier>,
    pub penalty: Penalty,
    pub readouts: Vec<Readout>,
    /// Grid spacing as a multiple of the stability bound (`>= 1`; `1.0` is the finest stable grid).
    pub spacing_factor: f64,
}

impl StringConfig {
    pub fn new(params: StringParams, rate: f64, duration: f64, excitation: Excitation) -> Self {
        Self {
            params,
            rate,
            duration,
            excitation,
            barriers: Vec::new(),
            penalty: Penalty { k: 1.0e9, alpha: 2.0 },
            readouts: vec![Readout::Displacement { pos: 0.8 }],
            spacing_factor: 1.0,
        }
    }
}

/// Result of a render: one channel per requested readout.
#[derive(Clone, Debug)]
pub struct StringRender {
    pub rate: f64,
    pub channels: Vec<Vec<f64>>,
    /// Number of grid intervals and the grid spacing used.
    pub n: usize,
    pub h: f64,
}

/// The running simulation (so tests can inspect the state and the energy).
#[derive(Debug)]
pub struct StringSim {
    pub p: StringParams,
    pub k: f64,
    pub h: f64,
    pub n: usize,
    penalty: Penalty,
    floor: Vec<f64>, // barrier height per node, -inf where none
    /// `u^n` and `u^{n-1}` with one ghost cell each side (index `i + 1`).
    u: Vec<f64>,
    up: Vec<f64>,
    d2: Vec<f64>,
    d2p: Vec<f64>,
    next: Vec<f64>,
}

fn fill_ghost(v: &mut [f64], b: Boundary) {
    let n = v.len() - 3; // nodes 0..=n at indices 1..=n+1
    v[1] = 0.0;
    v[n + 1] = 0.0;
    match b {
        Boundary::SimplySupported => {
            v[0] = -v[2];
            v[n + 2] = -v[n];
        }
        Boundary::Clamped => {
            v[0] = v[2];
            v[n + 2] = v[n];
        }
    }
}

impl StringSim {
    /// Builds the grid, the barriers and the initial state; `k = 1 / rate`.
    pub fn new(cfg: &StringConfig) -> Self {
        let p = cfg.params;
        let k = 1.0 / cfg.rate;
        let hmin = p.min_spacing(k) * cfg.spacing_factor.max(1.0);
        let n = ((p.length / hmin) as usize).max(8);
        let h = p.length / n as f64;
        let mut floor = vec![f64::NEG_INFINITY; n + 1];
        for b in &cfg.barriers {
            match *b {
                Barrier::Flat { height } => floor.iter_mut().for_each(|f| *f = f.max(height)),
                Barrier::Point { pos, height } => {
                    let i = ((pos * n as f64).round() as usize).clamp(1, n - 1);
                    floor[i] = floor[i].max(height);
                }
            }
        }
        let mut sim = Self {
            p,
            k,
            h,
            n,
            penalty: cfg.penalty,
            floor,
            u: vec![0.0; n + 3],
            up: vec![0.0; n + 3],
            d2: vec![0.0; n + 3],
            d2p: vec![0.0; n + 3],
            next: vec![0.0; n + 3],
        };
        sim.excite(cfg.excitation);
        sim
    }

    fn excite(&mut self, e: Excitation) {
        let n = self.n;
        let shape = |pos: f64, width: f64, i: usize| {
            let x = i as f64 / n as f64;
            let d = (x - pos).abs();
            if d < width / 2.0 { 0.5 * (1.0 + libm::cos(2.0 * PI * d / width)) } else { 0.0 }
        };
        let mut u0 = vec![0.0; n + 3];
        let mut v0 = vec![0.0; n + 3];
        match e {
            Excitation::Pluck { pos, width, amp } => (1..n).for_each(|i| u0[i + 1] = amp * shape(pos, width, i)),
            Excitation::Strike { pos, width, velocity } => {
                (1..n).for_each(|i| v0[i + 1] = velocity * shape(pos, width, i))
            }
        }
        fill_ghost(&mut u0, self.p.boundary);
        fill_ghost(&mut v0, self.p.boundary);
        // second-order start: u^{-1} = u^0 - k v0 + k^2/2 a0 (a0 includes the loss terms)
        let (g2, k2, s0, s1, h) = (self.p.gamma.powi(2), self.p.kappa.powi(2), self.p.sigma0, self.p.sigma1, self.h);
        let d2 = |v: &[f64], i: usize| (v[i + 1] - 2.0 * v[i] + v[i - 1]) / (h * h);
        let mut um = vec![0.0; n + 3];
        for i in 1..n {
            let ix = i + 1;
            let uxx = d2(&u0, ix);
            let uxxxx = (d2(&u0, ix + 1) - 2.0 * d2(&u0, ix) + d2(&u0, ix - 1)) / (h * h);
            let vxx = d2(&v0, ix);
            let a0 = g2 * uxx - k2 * uxxxx - 2.0 * s0 * v0[ix] + 2.0 * s1 * vxx;
            um[ix] = u0[ix] - self.k * v0[ix] + 0.5 * self.k * self.k * a0;
        }
        fill_ghost(&mut um, self.p.boundary);
        self.u = u0;
        self.up = um;
    }

    fn laplacian(&self, v: &[f64], out: &mut [f64]) {
        for i in 1..=self.n + 1 {
            out[i] = v[i + 1] - 2.0 * v[i] + v[i - 1];
        }
    }

    /// Advances one time step.
    pub fn step(&mut self) {
        let n = self.n;
        let (k, h) = (self.k, self.h);
        let (g, kap, s0, s1) = (self.p.gamma, self.p.kappa, self.p.sigma0, self.p.sigma1);
        let lam2 = g * g * k * k / (h * h);
        let mu2 = kap * kap * k * k / (h * h * h * h);
        let theta = 2.0 * s1 * k / (h * h);
        let mut d2 = core::mem::take(&mut self.d2);
        let mut d2p = core::mem::take(&mut self.d2p);
        self.laplacian(&self.u, &mut d2);
        self.laplacian(&self.up, &mut d2p);
        let den = 1.0 + s0 * k;
        for i in 2..=n {
            // node l = i - 1
            let d4 = d2[i + 1] - 2.0 * d2[i] + d2[i - 1];
            let free =
                2.0 * self.u[i] - (1.0 - s0 * k) * self.up[i] + lam2 * d2[i] - mu2 * d4 + theta * (d2[i] - d2p[i]);
            let fl = self.floor[i - 1];
            self.next[i] = if fl.is_finite() { self.collide(free, self.up[i], fl, den) } else { free / den };
        }
        self.d2 = d2;
        self.d2p = d2p;
        fill_ghost(&mut self.next, self.p.boundary);
        core::mem::swap(&mut self.up, &mut self.u);
        core::mem::swap(&mut self.u, &mut self.next);
    }

    fn phi(&self, eta: f64) -> f64 {
        if eta > 0.0 {
            self.penalty.k / (self.penalty.alpha + 1.0) * libm::pow(eta, self.penalty.alpha + 1.0)
        } else {
            0.0
        }
    }

    fn dphi(&self, eta: f64) -> f64 {
        if eta > 0.0 { self.penalty.k * libm::pow(eta, self.penalty.alpha) } else { 0.0 }
    }

    /// Solves `den*x - free + k^2 (Phi(b-x) - Phi(b-up)) / (x - up) = 0` for the new displacement `x`
    /// (monotone increasing in `x`, so bracketing is safe).
    fn collide(&self, free: f64, up: f64, floor: f64, den: f64) -> f64 {
        let k2 = self.k * self.k;
        let lo0 = free / den;
        let phi_old = self.phi(floor - up);
        let g = |x: f64| {
            let dx = x - up;
            let pen = if dx.abs() < 1e-13 { -self.dphi(floor - x) } else { (self.phi(floor - x) - phi_old) / dx };
            den * x - free + k2 * pen
        };
        if g(lo0) >= 0.0 {
            return lo0; // no force (both old and new above the barrier)
        }
        let mut lo = lo0;
        let mut step = 1e-9 + 1e-6 * (floor - lo0).abs();
        let mut hi = lo0 + step;
        while g(hi) < 0.0 {
            lo = hi;
            step *= 2.0;
            hi = lo + step;
            if step > 1e6 {
                break;
            }
        }
        for _ in 0..200 {
            let mid = 0.5 * (lo + hi);
            if g(mid) < 0.0 {
                lo = mid
            } else {
                hi = mid
            }
            if hi - lo <= 1e-16 * (1.0 + mid.abs()) {
                break;
            }
        }
        0.5 * (lo + hi)
    }

    /// Displacement of node `i` (0..=n).
    pub fn node(&self, i: usize) -> f64 {
        self.u[i + 1]
    }

    /// The displacement state `u^n` without ghosts (nodes `0..=n`).
    pub fn state(&self) -> &[f64] {
        &self.u[1..=self.n + 1]
    }

    /// Linearly interpolated displacement at the fractional position `pos` (0..1).
    pub fn displacement_at(&self, pos: f64) -> f64 {
        let x = pos.clamp(0.0, 1.0) * self.n as f64;
        let i = (x as usize).min(self.n - 1);
        let f = x - i as f64;
        (1.0 - f) * self.u[i + 1] + f * self.u[i + 2]
    }

    fn aperture(&self, pos: f64, width: f64) -> f64 {
        let (a, b) = ((pos - width / 2.0).max(0.0), (pos + width / 2.0).min(1.0));
        let m = 16;
        (0..m).map(|j| self.displacement_at(a + (b - a) * (j as f64 + 0.5) / m as f64)).sum::<f64>() / m as f64
    }

    /// Transverse force on the bridge divided by `rho A` (see [`Readout::BridgeForce`]).
    pub fn bridge_force(&self) -> f64 {
        let n = self.n;
        let h = self.h;
        let ux = (3.0 * self.u[n + 1] - 4.0 * self.u[n] + self.u[n - 1]) / (2.0 * h);
        let mut d2 = vec![0.0; n + 3];
        self.laplacian(&self.u, &mut d2);
        let uxxx = (d2[n + 1] - d2[n]) / (h * h * h);
        -self.p.gamma.powi(2) * ux + self.p.kappa.powi(2) * uxxx
    }

    /// Value of a readout now (`Velocity` needs the previous state).
    pub fn read(&self, r: Readout) -> f64 {
        match r {
            Readout::Displacement { pos } => self.displacement_at(pos),
            Readout::Aperture { pos, width } => self.aperture(pos, width),
            Readout::Velocity { pos } => {
                let x = pos.clamp(0.0, 1.0) * self.n as f64;
                let i = (x as usize).min(self.n - 1);
                let f = x - i as f64;
                let a = (1.0 - f) * (self.u[i + 1] - self.up[i + 1]) + f * (self.u[i + 2] - self.up[i + 2]);
                a / self.k
            }
            Readout::BridgeForce => self.bridge_force(),
        }
    }

    /// The discrete energy (per unit `rho A`) at half step `n - 1/2`: kinetic + string potential (tension and
    /// stiffness) + the penalty potential. Exactly conserved without loss for the simply supported string
    /// (also with collisions); non-increasing with loss.
    pub fn energy(&self) -> f64 {
        let (n, h, k) = (self.n, self.h, self.k);
        let mut d2u = vec![0.0; n + 3];
        let mut d2p = vec![0.0; n + 3];
        self.laplacian(&self.u, &mut d2u);
        self.laplacian(&self.up, &mut d2p);
        let mut e = 0.0;
        for i in 1..=n + 1 {
            let node = i - 1;
            let v = (self.u[i] - self.up[i]) / k;
            e += 0.5 * v * v;
            if node < n {
                let a = (self.u[i + 1] - self.u[i]) / h;
                let b = (self.up[i + 1] - self.up[i]) / h;
                e += 0.5 * self.p.gamma.powi(2) * a * b;
            }
            e += 0.5 * self.p.kappa.powi(2) * (d2u[i] / (h * h)) * (d2p[i] / (h * h));
            let fl = self.floor[node];
            if fl.is_finite() {
                e += 0.5 * (self.phi(fl - self.u[i]) + self.phi(fl - self.up[i]));
            }
        }
        e * h
    }
}

/// Runs the whole simulation and records the readouts (one sample per solver step).
pub fn render(cfg: &StringConfig) -> StringRender {
    let mut sim = StringSim::new(cfg);
    let steps = (cfg.duration * cfg.rate) as usize;
    let mut channels: Vec<Vec<f64>> = cfg.readouts.iter().map(|_| Vec::with_capacity(steps)).collect();
    for _ in 0..steps {
        sim.step();
        for (c, r) in channels.iter_mut().zip(&cfg.readouts) {
            c.push(sim.read(*r));
        }
    }
    StringRender { rate: cfg.rate, channels, n: sim.n, h: sim.h }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::partials::peak_frequency;

    fn base(b: f64, rate: f64, dur: f64) -> StringConfig {
        let p = StringParams::from_f1_and_b(0.65, 110.0, b);
        let mut c = StringConfig::new(p, rate, dur, Excitation::Pluck { pos: 0.23, width: 0.1, amp: 1e-3 });
        c.readouts = vec![Readout::Displacement { pos: 0.31 }, Readout::BridgeForce];
        c
    }

    #[test]
    fn ideal_string_has_exact_harmonics() {
        let c = base(0.0, 96_000.0, 3.0);
        assert!((c.params.mode_frequency(1) - 110.0).abs() < 1e-9);
        let r = render(&c);
        for n in 1..=8usize {
            let f = peak_frequency(&r.channels[0], r.rate, 110.0 * n as f64, 2.0).unwrap();
            assert!((f - 110.0 * n as f64).abs() / (110.0 * n as f64) < 2e-4, "n={n} f={f}");
        }
    }

    #[test]
    fn stiff_string_matches_the_inharmonic_law() {
        let c = base(4e-4, 192_000.0, 3.0);
        let r = render(&c);
        for n in 1..=12usize {
            let exact = c.params.mode_frequency(n);
            let f = peak_frequency(&r.channels[0], r.rate, exact, 3.0).unwrap();
            assert!((f - exact).abs() / exact < 1e-3, "n={n} f={f} exact={exact}");
        }
    }

    #[test]
    fn converges_with_grid_refinement() {
        // at the stability bound of a stiff string h^2 ~ 2 kappa dt, so doubling the rate divides h^2 by two:
        // the scheme is second order in h, hence first order in the time step along the bound: the error of a high
        // partial falls by about two each time (and tends to zero)
        let mut errs = vec![];
        for rate in [48_000.0, 96_000.0, 192_000.0] {
            let r = render(&base(4e-4, rate, 1.5));
            let exact = StringParams::from_f1_and_b(0.65, 110.0, 4e-4).mode_frequency(10);
            let f = peak_frequency(&r.channels[0], r.rate, exact, 6.0).unwrap();
            errs.push((f - exact).abs() / exact);
        }
        assert!(errs[0] / errs[1] > 1.7 && errs[1] / errs[2] > 1.7 && errs[2] < 1e-3, "{errs:?}");
        // and a coarser grid than the bound (spacing_factor > 1) is worse than the bound at the same rate
        let mut c = base(4e-4, 192_000.0, 1.5);
        c.spacing_factor = 3.0;
        let r = render(&c);
        let exact = c.params.mode_frequency(10);
        let f = peak_frequency(&r.channels[0], r.rate, exact, 8.0).unwrap();
        assert!((f - exact).abs() / exact > 2.0 * errs[2], "coarse {} vs {}", (f - exact).abs() / exact, errs[2]);
    }

    #[test]
    fn loss_decays_each_partial_at_the_analytic_rate() {
        let p = StringParams::from_f1_and_b(0.65, 110.0, 2e-4).with_t60s(1.0, 6.0, 10.0, 1.5);
        assert!((p.mode_t60(1) - 6.0).abs() < 1e-9 && (p.mode_t60(10) - 1.5).abs() < 1e-9);
        let mut c = StringConfig::new(p, 96_000.0, 4.0, Excitation::Pluck { pos: 0.13, width: 0.08, amp: 1e-3 });
        c.readouts = vec![Readout::Displacement { pos: 0.31 }];
        let r = render(&c);
        for n in [1usize, 3, 6, 10] {
            let t60 = crate::analysis::t60::partial_t60(&r.channels[0], r.rate, p.damped_frequency(n), 10.0).unwrap();
            let want = p.mode_t60(n);
            assert!((t60.t60 - want).abs() / want < 0.04, "n={n} got {} want {want}", t60.t60);
        }
    }

    #[test]
    fn energy_is_conserved_without_loss_and_decays_with_loss() {
        let c = base(4e-4, 96_000.0, 0.0);
        let mut sim = StringSim::new(&c);
        sim.step();
        let e0 = sim.energy();
        let mut worst: f64 = 0.0;
        for _ in 0..20_000 {
            sim.step();
            worst = worst.max((sim.energy() - e0).abs() / e0);
        }
        assert!(worst < 1e-10, "energy drift {worst}");

        let mut lossy = c.clone();
        lossy.params = lossy.params.with_t60s(1.0, 3.0, 10.0, 1.0);
        let mut sim = StringSim::new(&lossy);
        sim.step();
        let mut prev = sim.energy();
        for i in 0..20_000 {
            sim.step();
            let e = sim.energy();
            assert!(e <= prev * (1.0 + 1e-12), "energy rose at step {i}");
            prev = e;
        }
        assert!(prev < 0.5 * e0);
    }

    #[test]
    fn the_scheme_is_stable_at_the_bound_with_loss() {
        let p = StringParams::from_f1_and_b(0.65, 55.0, 1e-3).with_t60s(1.0, 2.0, 20.0, 0.2);
        let mut c = StringConfig::new(p, 192_000.0, 0.0, Excitation::Strike { pos: 0.12, width: 0.01, velocity: 1.0 });
        c.readouts = vec![];
        let mut sim = StringSim::new(&c);
        for _ in 0..50_000 {
            sim.step();
        }
        assert!(sim.state().iter().all(|v| v.is_finite() && v.abs() < 1.0));
    }

    #[test]
    fn clamped_ends_raise_the_frequencies_of_a_stiff_string() {
        let mut c = base(2e-3, 192_000.0, 2.0);
        let ss = render(&c);
        c.params.boundary = Boundary::Clamped;
        let cl = render(&c);
        let f_ss = peak_frequency(&ss.channels[0], ss.rate, 110.0, 3.0).unwrap();
        let f_cl = peak_frequency(&cl.channels[0], cl.rate, 110.0, 4.0).unwrap();
        assert!(f_cl > f_ss, "{f_cl} vs {f_ss}");
        // Fletcher: f_clamped ~ f_ss (1 + 2 sqrt(B)/pi ...) to first order in sqrt(B)
        let predicted = f_ss * (1.0 + 2.0 * libm::sqrt(2e-3) / PI);
        assert!((f_cl - predicted).abs() / predicted < 0.01, "{f_cl} vs {predicted}");
    }

    #[test]
    fn a_fretboard_collision_conserves_energy_and_limits_penetration() {
        let p = StringParams::from_f1_and_b(0.65, 82.0, 3e-4);
        // pluck downward into a fretboard just under the rest line
        let mut c = StringConfig::new(p, 192_000.0, 0.0, Excitation::Pluck { pos: 0.3, width: 0.1, amp: -2e-3 });
        c.barriers = vec![Barrier::Flat { height: -0.5e-3 }];
        c.penalty = Penalty { k: 1e12, alpha: 2.0 };
        let mut sim = StringSim::new(&c);
        // the initial shape already penetrates a bit: the penalty potential is part of the energy
        sim.step();
        let e0 = sim.energy();
        let mut worst: f64 = 0.0;
        let mut min_u: f64 = 0.0;
        for _ in 0..30_000 {
            sim.step();
            worst = worst.max((sim.energy() - e0).abs() / e0);
            min_u = sim.state().iter().cloned().fold(min_u, f64::min);
        }
        assert!(worst < 1e-8, "energy drift {worst}");
        assert!(min_u < -0.5e-3 && min_u > -2.1e-3, "min {min_u}");
    }

    #[test]
    fn a_point_fret_changes_the_spectrum_and_stays_bounded() {
        let p = StringParams::from_f1_and_b(0.65, 82.0, 3e-4).with_t60s(1.0, 4.0, 10.0, 1.0);
        let mk = |barrier: bool| {
            let mut c = StringConfig::new(p, 192_000.0, 1.0, Excitation::Pluck { pos: 0.5, width: 0.2, amp: 1e-3 });
            if barrier {
                c.barriers = vec![Barrier::Point { pos: 0.25, height: -1e-5 }];
                c.penalty = Penalty { k: 1e12, alpha: 2.0 };
            }
            c.readouts = vec![Readout::Displacement { pos: 0.8 }];
            render(&c)
        };
        let (free, fret) = (mk(false), mk(true));
        assert!(fret.channels[0].iter().all(|v| v.is_finite() && v.abs() < 5e-3));
        // the stopped string cannot keep the open-string fundamental (the point at 1/4 length is held down)
        let a = crate::analysis::partials::peak_magnitude(&free.channels[0], free.rate, 82.0, 2.0);
        let b = crate::analysis::partials::peak_magnitude(&fret.channels[0], fret.rate, 82.0, 2.0);
        assert!(b < a, "{b} vs {a}");
    }

    #[test]
    fn readouts_are_consistent() {
        let mut c = base(4e-4, 96_000.0, 0.05);
        c.readouts = vec![
            Readout::Displacement { pos: 0.31 },
            Readout::Aperture { pos: 0.31, width: 0.001 },
            Readout::Velocity { pos: 0.31 },
        ];
        let r = render(&c);
        for (a, b) in r.channels[0].iter().zip(&r.channels[1]) {
            assert!((a - b).abs() < 1e-6 * a.abs().max(1e-9) + 1e-12);
        }
        // velocity is the derivative of displacement
        let d = &r.channels[0];
        let v = &r.channels[2];
        let i = 2000;
        assert!(((d[i] - d[i - 1]) * r.rate - v[i]).abs() < 0.2 * v[i].abs() + 1e-9);
    }
}
