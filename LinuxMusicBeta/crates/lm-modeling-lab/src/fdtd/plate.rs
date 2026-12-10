//! The Kirchhoff plate on a rectangular grid (Bilbao ch. 12):
//!
//! `u_tt = -k^2 (Lap Lap u) - 2 s0 u_t + 2 s1 Lap u_t`, `k = sqrt(D / rho H)` the stiffness parameter.
//!
//! Scheme: `(1 + s0 dt) u^{n+1} = 2 u^n - (1 - s0 dt) u^{n-1} - mu^2 D2 u^n + (2 s1 dt / h^2) Lap (u^n - u^{n-1})`
//! with `mu = k dt / h^2`; stable for `h^2 >= 2 (a + sqrt(a^2 + 16 k^2 dt^2)) / 2`, `a = 4 s1 dt`
//! (lossless: `mu <= 1/4`). Edges: simply supported (`u = Lap u = 0`, odd ghost) or clamped (`u = u_n = 0`, even ghost).
//! Simply supported modes: `w_mn = k pi^2 ((m/Lx)^2 + (n/Ly)^2)`, decay `s0 + s1 (w_mn / k)`. Point drive and
//! point read-out (the bridge and a radiation proxy). Free edges and ribs (variable thickness) are not done.

use core::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    SimplySupported,
    Clamped,
}

#[derive(Clone, Copy, Debug)]
pub struct PlateParams {
    /// Stiffness parameter `sqrt(D / rho H)`.
    pub kappa: f64,
    pub sigma0: f64,
    pub sigma1: f64,
    pub edge: Edge,
}

impl PlateParams {
    pub fn min_spacing(&self, dt: f64) -> f64 {
        let a = 4.0 * self.sigma1 * dt;
        libm::sqrt(a + libm::sqrt(a * a + 16.0 * self.kappa * self.kappa * dt * dt))
    }
    /// Simply supported mode `(m, n)` frequency in Hz on `lx x ly`.
    pub fn mode_frequency(&self, lx: f64, ly: f64, m: f64, n: f64) -> f64 {
        self.kappa * PI * ((m / lx).powi(2) + (n / ly).powi(2)) / 2.0
    }
    /// Decay rate of a simply supported mode of angular frequency `w`: `s0 + s1 w / kappa`.
    pub fn sigma_at(&self, w: f64) -> f64 {
        self.sigma0 + self.sigma1 * w / self.kappa
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PlateExcite {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub displacement: f64,
    pub velocity: f64,
}

#[derive(Clone, Debug)]
pub struct PlateConfig {
    pub params: PlateParams,
    pub lx: f64,
    pub ly: f64,
    pub rate: f64,
    pub duration: f64,
    pub excite: PlateExcite,
    pub points: Vec<(f64, f64)>,
    pub spacing_factor: f64,
}

#[derive(Clone, Debug)]
pub struct PlateRender {
    pub rate: f64,
    pub channels: Vec<Vec<f64>>,
    pub h: f64,
    pub lx: f64,
    pub ly: f64,
}

#[derive(Debug)]
pub struct PlateSim {
    pub params: PlateParams,
    pub k: f64,
    pub h: f64,
    pub nx: usize,
    pub ny: usize,
    stride: usize,
    /// arrays have a one-cell ghost frame: node `(i, j)` is at `(j + 1) * stride + i + 1`
    u: Vec<f64>,
    up: Vec<f64>,
    d: Vec<f64>,
    dp: Vec<f64>,
    next: Vec<f64>,
}

impl PlateSim {
    pub fn new(cfg: &PlateConfig) -> Self {
        let k = 1.0 / cfg.rate;
        let hmin = cfg.params.min_spacing(k) * cfg.spacing_factor.max(1.0);
        let nx = ((cfg.lx / hmin) as usize).max(6);
        let h = cfg.lx / nx as f64;
        let ny = ((cfg.ly / h).round() as usize).max(6);
        let stride = nx + 3;
        let size = stride * (ny + 3);
        let mut sim = Self {
            params: cfg.params,
            k,
            h,
            nx,
            ny,
            stride,
            u: vec![0.0; size],
            up: vec![0.0; size],
            d: vec![0.0; size],
            dp: vec![0.0; size],
            next: vec![0.0; size],
        };
        sim.excite(cfg.excite);
        sim
    }

    fn ix(&self, i: usize, j: usize) -> usize {
        (j + 1) * self.stride + i + 1
    }

    fn ghosts(&self, v: &mut [f64]) {
        let (nx, ny, s) = (self.nx, self.ny, self.stride);
        let sign = if self.params.edge == Edge::SimplySupported { -1.0 } else { 1.0 };
        for j in 0..=ny {
            let (a, b) = (self.ix(0, j), self.ix(nx, j));
            v[a] = 0.0;
            v[b] = 0.0;
            v[a - 1] = sign * v[a + 1];
            v[b + 1] = sign * v[b - 1];
        }
        for i in 0..=nx {
            let (a, b) = (self.ix(i, 0), self.ix(i, ny));
            v[a] = 0.0;
            v[b] = 0.0;
            v[a - s] = sign * v[a + s];
            v[b + s] = sign * v[b - s];
        }
    }

    fn excite(&mut self, e: PlateExcite) {
        let h = self.h;
        for j in 1..self.ny {
            for i in 1..self.nx {
                let r = libm::hypot(i as f64 * h - e.x, j as f64 * h - e.y);
                if r < e.radius {
                    let w = 0.5 * (1.0 + libm::cos(PI * r / e.radius));
                    let idx = self.ix(i, j);
                    self.u[idx] = e.displacement * w;
                    self.up[idx] = e.displacement * w - self.k * e.velocity * w;
                }
            }
        }
        let mut u = core::mem::take(&mut self.u);
        self.ghosts(&mut u);
        let mut up = core::mem::take(&mut self.up);
        self.ghosts(&mut up);
        self.u = u;
        self.up = up;
        // second-order start: u^{-1} += k^2/2 a, a = -kappa^2 Lap Lap u
        let mut d = vec![0.0; self.u.len()];
        self.laplacian(&self.u, &mut d, true);
        let kap2 = self.params.kappa.powi(2);
        let mut bi = vec![0.0; self.u.len()];
        let s = self.stride;
        for j in 1..self.ny {
            for i in 1..self.nx {
                let idx = self.ix(i, j);
                bi[idx] = d[idx + 1] + d[idx - 1] + d[idx + s] + d[idx - s] - 4.0 * d[idx];
            }
        }
        for j in 1..self.ny {
            for i in 1..self.nx {
                let idx = self.ix(i, j);
                self.up[idx] -= 0.5 * self.k * self.k * kap2 * bi[idx] / h.powi(4);
            }
        }
        let mut up = core::mem::take(&mut self.up);
        self.ghosts(&mut up);
        self.up = up;
    }

    /// Five-point Laplacian times `h^2` at every node (boundary nodes included, from the ghosts).
    fn laplacian(&self, v: &[f64], out: &mut [f64], _all: bool) {
        let s = self.stride;
        for j in 0..=self.ny {
            for i in 0..=self.nx {
                let idx = self.ix(i, j);
                out[idx] = v[idx + 1] + v[idx - 1] + v[idx + s] + v[idx - s] - 4.0 * v[idx];
            }
        }
    }

    pub fn step_driven(&mut self, drive: Option<(usize, usize)>, force: f64) {
        let (k, h) = (self.k, self.h);
        let (kap, s0, s1) = (self.params.kappa, self.params.sigma0, self.params.sigma1);
        let mu2 = kap * kap * k * k / h.powi(4);
        let theta = 2.0 * s1 * k / (h * h);
        let den = 1.0 + s0 * k;
        let s = self.stride;
        let mut d = core::mem::take(&mut self.d);
        let mut dp = core::mem::take(&mut self.dp);
        self.laplacian(&self.u, &mut d, true);
        self.laplacian(&self.up, &mut dp, true);
        for j in 1..self.ny {
            for i in 1..self.nx {
                let idx = self.ix(i, j);
                let bi = d[idx + 1] + d[idx - 1] + d[idx + s] + d[idx - s] - 4.0 * d[idx];
                self.next[idx] =
                    (2.0 * self.u[idx] - (1.0 - s0 * k) * self.up[idx] - mu2 * bi + theta * (d[idx] - dp[idx])) / den;
            }
        }
        if let Some((i, j)) = drive {
            let idx = self.ix(i, j);
            self.next[idx] += k * k * force / (h * h) / den;
        }
        self.d = d;
        self.dp = dp;
        let mut next = core::mem::take(&mut self.next);
        self.ghosts(&mut next);
        self.next = next;
        core::mem::swap(&mut self.up, &mut self.u);
        core::mem::swap(&mut self.u, &mut self.next);
    }

    pub fn step(&mut self) {
        self.step_driven(None, 0.0);
    }

    pub fn at(&self, x: f64, y: f64) -> f64 {
        let (fx, fy) = (x / self.h, y / self.h);
        let (i, j) = ((fx as usize).min(self.nx - 1), (fy as usize).min(self.ny - 1));
        let (a, b) = (fx - i as f64, fy - j as f64);
        let idx = self.ix(i, j);
        let s = self.stride;
        (1.0 - a) * (1.0 - b) * self.u[idx]
            + a * (1.0 - b) * self.u[idx + 1]
            + (1.0 - a) * b * self.u[idx + s]
            + a * b * self.u[idx + s + 1]
    }

    /// Discrete energy at half step `n - 1/2` (per unit `rho H`): conserved exactly without loss for simply
    /// supported edges.
    pub fn energy(&self) -> f64 {
        let mut du = vec![0.0; self.u.len()];
        let mut dpv = vec![0.0; self.u.len()];
        self.laplacian(&self.u, &mut du, true);
        self.laplacian(&self.up, &mut dpv, true);
        let (k, h) = (self.k, self.h);
        let mut e = 0.0;
        for j in 0..=self.ny {
            for i in 0..=self.nx {
                let idx = self.ix(i, j);
                let v = (self.u[idx] - self.up[idx]) / k;
                e += 0.5 * v * v + 0.5 * self.params.kappa.powi(2) * du[idx] * dpv[idx] / h.powi(4);
            }
        }
        e * h * h
    }

    pub fn max_abs(&self) -> f64 {
        self.u.iter().fold(0.0, |m, v| m.max(v.abs()))
    }
}

pub fn render(cfg: &PlateConfig) -> PlateRender {
    let mut sim = PlateSim::new(cfg);
    let steps = (cfg.duration * cfg.rate) as usize;
    let mut channels: Vec<Vec<f64>> = cfg.points.iter().map(|_| Vec::with_capacity(steps)).collect();
    for _ in 0..steps {
        sim.step();
        for (c, &(x, y)) in channels.iter_mut().zip(&cfg.points) {
            c.push(sim.at(x, y));
        }
    }
    PlateRender { rate: cfg.rate, channels, h: sim.h, lx: sim.nx as f64 * sim.h, ly: sim.ny as f64 * sim.h }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::partials::peak_frequency;

    fn cfg(factor: f64, rate: f64, p: PlateParams) -> PlateConfig {
        PlateConfig {
            params: p,
            lx: 1.0,
            ly: 0.8,
            rate,
            duration: 1.5,
            excite: PlateExcite { x: 0.31, y: 0.27, radius: 0.1, displacement: 1e-4, velocity: 0.0 },
            points: vec![(0.43, 0.19)],
            spacing_factor: factor,
        }
    }

    const P: PlateParams = PlateParams { kappa: 12.0, sigma0: 0.0, sigma1: 0.0, edge: Edge::SimplySupported };

    #[test]
    fn simply_supported_modes_match_kirchhoff() {
        let r = render(&cfg(1.0, 48_000.0, P));
        for (m, n) in [(1.0, 1.0), (2.0, 1.0), (1.0, 2.0), (2.0, 2.0), (3.0, 1.0)] {
            let exact = P.mode_frequency(r.lx, r.ly, m, n);
            let f = peak_frequency(&r.channels[0], r.rate, exact, 2.5).unwrap();
            assert!((f - exact).abs() / exact < 8e-3, "mode ({m},{n}) {f} vs {exact}");
        }
    }

    #[test]
    fn converges_with_refinement() {
        let mut errs = vec![];
        for factor in [4.0, 2.0, 1.0] {
            let r = render(&cfg(factor, 48_000.0, P));
            let exact = P.mode_frequency(r.lx, r.ly, 4.0, 3.0);
            let f = peak_frequency(&r.channels[0], r.rate, exact, exact * 0.05 + 1.0).unwrap();
            errs.push((f - exact).abs() / exact);
        }
        assert!(errs[0] > errs[1] && errs[1] > errs[2], "{errs:?}");
    }

    #[test]
    fn energy_conserved_lossless_and_decays_with_loss() {
        let mut sim = PlateSim::new(&cfg(1.0, 24_000.0, P));
        sim.step();
        let e0 = sim.energy();
        for _ in 0..4000 {
            sim.step();
            assert!((sim.energy() - e0).abs() / e0 < 1e-10);
        }
        let lossy = PlateParams { sigma0: 1.0, sigma1: 1e-3, ..P };
        let mut sim = PlateSim::new(&cfg(1.0, 24_000.0, lossy));
        sim.step();
        let mut prev = sim.energy();
        for _ in 0..4000 {
            sim.step();
            let e = sim.energy();
            assert!(e <= prev * (1.0 + 1e-12));
            prev = e;
        }
        assert!(sim.max_abs().is_finite() && prev < e0);
    }

    #[test]
    fn modal_decay_is_sigma0_plus_sigma1_w_over_kappa() {
        let p = PlateParams { sigma0: 6.0, sigma1: 0.2, ..P };
        let mut c = cfg(1.0, 48_000.0, p);
        c.duration = 3.0;
        let r = render(&c);
        for (m, n) in [(1.0, 1.0), (2.0, 1.0), (2.0, 2.0)] {
            let w = 2.0 * PI * p.mode_frequency(r.lx, r.ly, m, n);
            let s = p.sigma_at(w);
            let want = 3.0 * core::f64::consts::LN_10 / s;
            let wd = libm::sqrt(w * w - s * s) / (2.0 * PI);
            let got = crate::analysis::t60::partial_t60(&r.channels[0], r.rate, wd, 10.0).unwrap().t60;
            assert!((got - want).abs() / want < 0.08, "({m},{n}) {got} vs {want}");
        }
    }

    #[test]
    fn clamped_plate_is_stiffer_than_simply_supported() {
        let ss = render(&cfg(1.0, 48_000.0, P));
        let cl = render(&cfg(1.0, 48_000.0, PlateParams { edge: Edge::Clamped, ..P }));
        let f_ss = P.mode_frequency(ss.lx, ss.ly, 1.0, 1.0);
        let f_cl = peak_frequency(&cl.channels[0], cl.rate, f_ss * 1.8, f_ss).unwrap();
        // the clamped (1,1) frequency is about 1.8x the simply supported one for this aspect ratio
        assert!(f_cl > 1.5 * f_ss && f_cl < 2.2 * f_ss, "{f_cl} vs {f_ss}");
    }

    #[test]
    fn point_drive_excites_the_plate() {
        let mut sim = PlateSim::new(&cfg(1.0, 24_000.0, P));
        for v in sim.u.iter_mut().chain(sim.up.iter_mut()) {
            *v = 0.0;
        }
        for n in 0..200 {
            sim.step_driven(Some((20, 15)), if n == 0 { 1.0 } else { 0.0 });
        }
        assert!(sim.max_abs() > 0.0 && sim.max_abs().is_finite());
    }
}
