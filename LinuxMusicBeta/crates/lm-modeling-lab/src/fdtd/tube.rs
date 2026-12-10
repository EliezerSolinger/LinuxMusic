//! A 1-D acoustic tube of variable cross-section (Webster's horn equation, Bilbao ch. 9) on a staggered grid:
//!
//! `S p_t = -rho c^2 (S v)_x`,   `rho v_t = -p_x`,   (loss: a damping `s` on the pressure, `p_t = ... - 2 s p`... see below)
//!
//! Pressure at cell centres, particle velocity at cell faces, leapfrog in time at Courant number `<= 1`
//! (exactly 1 gives the exact travelling-wave solution of the uniform tube). Ends: closed (`v = 0`) or open
//! (`p = 0` at the face, so the effective length is exactly `L`: no end correction). A volume-velocity impulse
//! can be injected at the input face, or an initial pressure shape set.
//!
//! Resonances (uniform tube): open-open and closed-closed `f_n = n c / 2L`; closed-open `f_n = (2n - 1) c / 4L`.
//! Conserved energy (closed-closed, lossless): `sum S h p_n^2 / (2 rho c^2) + sum rho S_f h v_{n-1/2} v_{n+1/2} / 2`.
//! The reed/lip boundary of 4.10 will drive the input face through [`TubeSim::inject`].

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Closed,
    Open,
}

#[derive(Clone, Debug)]
pub struct TubeConfig {
    pub length: f64,
    /// Cross-section area as a function of `x / L` in `0..=1`.
    pub area: fn(f64) -> f64,
    pub c: f64,
    pub rho: f64,
    pub input: End,
    pub output: End,
    pub rate: f64,
    pub duration: f64,
    /// Number of cells (`0` = the largest count stable at `rate`, i.e. Courant number just below 1).
    pub cells: usize,
    /// Pressure damping rate `s` (1/s): `p` decays like `exp(-s t / 2)` per step factor `(1 - s k)/(1 + s k)`.
    pub loss: f64,
    /// A volume-velocity impulse (m^3/s) injected at the input face on the first step.
    pub impulse: f64,
    /// Initial pressure as a function of `x / L` (zero if `None`).
    pub initial_pressure: Option<fn(f64) -> f64>,
    /// Read-out position as a fraction of the length.
    pub read_pos: f64,
}

impl TubeConfig {
    /// A uniform tube of unit area, `c = 343 m/s`, `rho = 1.2 kg/m^3`.
    pub fn uniform(length: f64, input: End, output: End, rate: f64, duration: f64) -> Self {
        Self {
            length,
            area: |_| 1.0,
            c: 343.0,
            rho: 1.2,
            input,
            output,
            rate,
            duration,
            cells: 0,
            loss: 0.0,
            impulse: 1.0,
            initial_pressure: None,
            read_pos: 0.37,
        }
    }
}

#[derive(Debug)]
pub struct TubeSim {
    pub n: usize,
    pub h: f64,
    pub k: f64,
    c: f64,
    rho: f64,
    s_cell: Vec<f64>,
    s_face: Vec<f64>,
    p: Vec<f64>,
    v: Vec<f64>,
    input: End,
    output: End,
    loss: f64,
    first: bool,
    impulse: f64,
}

impl TubeSim {
    pub fn new(cfg: &TubeConfig) -> Self {
        let k = 1.0 / cfg.rate;
        let n = if cfg.cells > 0 { cfg.cells } else { ((cfg.length * cfg.rate / cfg.c) as usize).max(4) };
        let h = cfg.length / n as f64;
        assert!(cfg.c * k / h <= 1.0 + 1e-12, "Courant number above 1");
        let s_cell: Vec<f64> = (0..n).map(|i| (cfg.area)((i as f64 + 0.5) / n as f64)).collect();
        let s_face: Vec<f64> = (0..=n).map(|i| (cfg.area)(i as f64 / n as f64)).collect();
        let p = match cfg.initial_pressure {
            Some(f) => (0..n).map(|i| f((i as f64 + 0.5) / n as f64)).collect(),
            None => vec![0.0; n],
        };
        Self {
            n,
            h,
            k,
            c: cfg.c,
            rho: cfg.rho,
            s_cell,
            s_face,
            p,
            v: vec![0.0; n + 1],
            input: cfg.input,
            output: cfg.output,
            loss: cfg.loss,
            first: true,
            impulse: cfg.impulse,
        }
    }

    /// Adds `q` (m^3/s) of volume velocity at the input face for the next step (a source, e.g. a reed flow).
    pub fn inject(&mut self, q: f64) {
        self.v[0] += q / self.s_face[0];
    }

    /// One step: velocities move from `n - 1/2` to `n + 1/2`, pressures from `n` to `n + 1`.
    pub fn step(&mut self) {
        let (n, h, k, rho, c) = (self.n, self.h, self.k, self.rho, self.c);
        let a = k / (rho * h);
        for i in 1..n {
            self.v[i] -= a * (self.p[i] - self.p[i - 1]);
        }
        match self.output {
            End::Closed => self.v[n] = 0.0,
            End::Open => self.v[n] += 2.0 * a * self.p[n - 1],
        }
        match self.input {
            End::Closed => self.v[0] = 0.0,
            End::Open => self.v[0] -= 2.0 * a * self.p[0],
        }
        if self.first {
            self.first = false;
            self.v[0] += self.impulse / self.s_face[0];
        }
        let (g, d) = (1.0 - self.loss * k, 1.0 + self.loss * k);
        for i in 0..n {
            let flux = self.s_face[i + 1] * self.v[i + 1] - self.s_face[i] * self.v[i];
            self.p[i] = (g * self.p[i] - rho * c * c * k / (self.s_cell[i] * h) * flux) / d;
        }
    }

    /// One step that also returns the conserved energy of the leapfrog scheme at that step (closed-closed, lossless:
    /// constant; with loss: non-increasing): the potential term of the pressure *before* the step plus the mixed
    /// kinetic term of the velocities before and after.
    pub fn step_with_energy(&mut self) -> f64 {
        let pot = self.potential_energy();
        let old = self.v.clone();
        self.step();
        pot + self.kinetic_mixed(&old)
    }

    /// Pressure at the fractional position `pos` (linear interpolation between cell centres).
    pub fn pressure_at(&self, pos: f64) -> f64 {
        let x = (pos * self.n as f64 - 0.5).clamp(0.0, (self.n - 1) as f64);
        let i = (x as usize).min(self.n - 2);
        let f = x - i as f64;
        (1.0 - f) * self.p[i] + f * self.p[i + 1]
    }

    pub fn pressure(&self) -> &[f64] {
        &self.p
    }

    pub fn velocity(&self) -> &[f64] {
        &self.v
    }

    /// `sum S h p^2 / (2 rho c^2)`.
    pub fn potential_energy(&self) -> f64 {
        (0..self.n).map(|i| self.s_cell[i] * self.h * self.p[i] * self.p[i] / (2.0 * self.rho * self.c * self.c)).sum()
    }

    /// `sum rho S_f h v_old v_new / 2` with `v_old` the velocities before the last step.
    pub fn kinetic_mixed(&self, v_old: &[f64]) -> f64 {
        (0..=self.n).map(|i| 0.5 * self.rho * self.s_face[i] * self.h * v_old[i] * self.v[i]).sum()
    }
}

/// Runs the tube and returns the pressure at `read_pos`, one sample per step.
pub fn render(cfg: &TubeConfig) -> Vec<f64> {
    let mut sim = TubeSim::new(cfg);
    let steps = (cfg.duration * cfg.rate) as usize;
    (0..steps)
        .map(|_| {
            sim.step();
            sim.pressure_at(cfg.read_pos)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::partials::peak_frequency;

    const RATE: f64 = 96_000.0;

    #[test]
    fn closed_open_tube_has_odd_quarter_wave_resonances() {
        let l = 0.6;
        let out = render(&TubeConfig::uniform(l, End::Closed, End::Open, RATE, 2.0));
        for n in 1..=5 {
            let exact = (2 * n - 1) as f64 * 343.0 / (4.0 * l);
            let f = peak_frequency(&out, RATE, exact, 5.0).unwrap();
            assert!((f - exact).abs() / exact < 1.5e-3, "n={n} {f} vs {exact}");
        }
    }

    #[test]
    fn open_open_and_closed_closed_have_all_half_wave_resonances() {
        let l = 0.6;
        // a different read position avoids the pressure nodes
        for (a, b) in [(End::Open, End::Open), (End::Closed, End::Closed)] {
            let mut cfg = TubeConfig::uniform(l, a, b, RATE, 2.0);
            cfg.read_pos = 0.29;
            if a == End::Open {
                cfg.impulse = 0.0;
                cfg.initial_pressure = Some(|x| libm::exp(-((x - 0.3) / 0.05).powi(2)));
            } else {
                cfg.impulse = 0.0;
                cfg.initial_pressure = Some(|x| libm::exp(-((x - 0.3) / 0.05).powi(2)));
            }
            let out = render(&cfg);
            for n in 1..=4 {
                let exact = n as f64 * 343.0 / (2.0 * l);
                let f = peak_frequency(&out, RATE, exact, 5.0).unwrap();
                assert!((f - exact).abs() / exact < 1.5e-3, "{a:?}/{b:?} n={n} {f} vs {exact}");
            }
        }
    }

    #[test]
    fn convergence_with_cell_count() {
        let l = 0.6;
        let exact = 343.0 / (4.0 * l);
        let mut errs = vec![];
        for cells in [60, 120, 240] {
            // Courant < 1 only through a higher rate for fewer cells: keep the rate, vary the cells
            let mut cfg = TubeConfig::uniform(l, End::Closed, End::Open, 192_000.0, 2.0);
            cfg.cells = cells;
            let f = peak_frequency(&render(&cfg), 192_000.0, exact, 8.0).unwrap();
            errs.push((f - exact).abs() / exact);
        }
        assert!(errs[0] > errs[1] && errs[1] > errs[2], "{errs:?}");
    }

    #[test]
    fn energy_is_conserved_in_a_closed_flared_tube() {
        let mut cfg = TubeConfig::uniform(0.5, End::Closed, End::Closed, RATE, 0.0);
        cfg.area = |x| 1.0 + 3.0 * x * x;
        cfg.impulse = 0.0;
        cfg.initial_pressure = Some(|x| libm::exp(-((x - 0.4) / 0.08).powi(2)));
        let mut sim = TubeSim::new(&cfg);
        let e0 = sim.step_with_energy();
        for _ in 0..20_000 {
            let e = sim.step_with_energy();
            assert!((e - e0).abs() / e0 < 1e-10, "{e} vs {e0}");
        }
    }

    #[test]
    fn loss_makes_the_total_energy_decay_monotonically() {
        let mut cfg = TubeConfig::uniform(0.5, End::Closed, End::Closed, RATE, 0.0);
        cfg.impulse = 0.0;
        cfg.loss = 20.0;
        cfg.initial_pressure = Some(|x| libm::exp(-((x - 0.4) / 0.08).powi(2)));
        let mut sim = TubeSim::new(&cfg);
        let e0 = sim.step_with_energy();
        let mut prev = e0;
        for _ in 0..40_000 {
            let e = sim.step_with_energy();
            assert!(e <= prev * (1.0 + 1e-9), "energy rose");
            prev = e;
        }
        assert!(prev < 0.6 * e0, "{prev} vs {e0}");
    }

    /// A cone truncated at `x0` from its apex, closed at the small end, open at the large end: the roots of the
    /// analytic determinant (Webster / spherical waves) against the simulation.
    #[test]
    fn conical_horn_matches_the_analytic_resonances() {
        const X0: f64 = 0.1;
        const L: f64 = 0.5;
        let mut cfg = TubeConfig::uniform(L, End::Closed, End::Open, 192_000.0, 2.0);
        cfg.area = |x| (X0 + x * L) * (X0 + x * L);
        cfg.read_pos = 0.43;
        let out = render(&cfg);
        // p(x) = (A sin kx + B cos kx) / x ; p_x(x0) = 0 and p(x1) = 0, x1 = x0 + L
        let det = |k: f64| {
            let (x0, x1) = (X0, X0 + L);
            let (s0, c0) = (libm::sin(k * x0), libm::cos(k * x0));
            // p_x(x0) * x0^2 = x0 k (A c0 - B s0) - (A s0 + B c0) = A (x0 k c0 - s0) + B (-x0 k s0 - c0)
            let (a_x, b_x) = (x0 * k * c0 - s0, -x0 * k * s0 - c0);
            // p(x1) x1 = A sin(k x1) + B cos(k x1)
            let (a_p, b_p) = (libm::sin(k * x1), libm::cos(k * x1));
            a_x * b_p - b_x * a_p
        };
        let mut roots = vec![];
        let mut k = 0.5;
        let dk = 0.01;
        while roots.len() < 4 {
            if det(k) * det(k + dk) < 0.0 {
                let (mut a, mut b) = (k, k + dk);
                for _ in 0..80 {
                    let m = 0.5 * (a + b);
                    if det(a) * det(m) <= 0.0 { b = m } else { a = m }
                }
                roots.push(0.5 * (a + b));
            }
            k += dk;
        }
        for (i, r) in roots.iter().enumerate() {
            let exact = r * 343.0 / (2.0 * core::f64::consts::PI);
            let f = peak_frequency(&out, 192_000.0, exact, 8.0).unwrap();
            assert!((f - exact).abs() / exact < 3e-3, "root {i}: {f} vs {exact}");
        }
    }
}
