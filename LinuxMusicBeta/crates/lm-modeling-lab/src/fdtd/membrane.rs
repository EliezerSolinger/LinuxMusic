//! A damped membrane on a square grid (Bilbao ch. 11):
//!
//! `u_tt = g^2 (u_xx + u_yy) - 2 s0 u_t + 2 s1 (u_xx + u_yy)_t`, fixed (Dirichlet) edge.
//!
//! Scheme: `(1 + s0 k) u^{n+1} = 2 u^n - (1 - s0 k) u^{n-1} + l^2 D u^n + (2 s1 k / h^2) D (u^n - u^{n-1})`
//! with `D` the 5-point Laplacian times `h^2`, `l = g k / h`; stable for
//! `h^2 >= 2 (g^2 k^2 + 4 s1 k)` (the 2-D form of the 1-D bound: the Laplacian spectrum reaches `8 / h^2`).
//!
//! Shapes: a rectangle (analytic modes `f_mn = g/2 sqrt((m/Lx)^2 + (n/Ly)^2)`) and a circle on a staircase mask
//! (modes at `g j_mn / (2 pi R)`, Bessel zeros; first-order accurate at the boundary, so it converges slowly).
//! The decay of mode `w` is `s = s0 + s1 (w / g)^2`.

use core::f64::consts::PI;

#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Rect { lx: f64, ly: f64 },
    Circle { radius: f64 },
}

#[derive(Clone, Copy, Debug)]
pub struct MembraneParams {
    pub gamma: f64,
    pub sigma0: f64,
    pub sigma1: f64,
}

impl MembraneParams {
    pub fn min_spacing(&self, k: f64) -> f64 {
        libm::sqrt(2.0 * (self.gamma * self.gamma * k * k + 4.0 * self.sigma1 * k))
    }
    /// Decay rate (amplitude) of the mode of angular frequency `w`.
    pub fn sigma_at(&self, w: f64) -> f64 {
        self.sigma0 + self.sigma1 * (w / self.gamma).powi(2)
    }
}

/// A strike at `(x, y)` (metres, from the lower left corner of the bounding box; the centre for a circle is
/// `(R, R)`): a raised-cosine bump of `radius` with peak initial displacement `amp` (a pluck) or velocity (a strike).
#[derive(Clone, Copy, Debug)]
pub struct Excite {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub displacement: f64,
    pub velocity: f64,
}

#[derive(Clone, Debug)]
pub struct MembraneConfig {
    pub params: MembraneParams,
    pub shape: Shape,
    pub rate: f64,
    pub duration: f64,
    pub excite: Excite,
    /// Read-out points `(x, y)` in metres (bilinear interpolation).
    pub points: Vec<(f64, f64)>,
    /// Multiplier of the stable spacing (`>= 1`).
    pub spacing_factor: f64,
}

#[derive(Clone, Debug)]
pub struct MembraneRender {
    pub rate: f64,
    pub channels: Vec<Vec<f64>>,
    pub h: f64,
    /// Effective rectangle sides actually simulated (`nx h`, `ny h`), or the diameter for a circle.
    pub lx: f64,
    pub ly: f64,
}

#[derive(Debug)]
pub struct MembraneSim {
    pub params: MembraneParams,
    pub k: f64,
    pub h: f64,
    pub nx: usize,
    pub ny: usize,
    stride: usize,
    inside: Vec<bool>,
    u: Vec<f64>,
    up: Vec<f64>,
    d: Vec<f64>,
    dp: Vec<f64>,
    next: Vec<f64>,
}

impl MembraneSim {
    pub fn new(cfg: &MembraneConfig) -> Self {
        let k = 1.0 / cfg.rate;
        let hmin = cfg.params.min_spacing(k) * cfg.spacing_factor.max(1.0);
        let (nx, ny, h) = match cfg.shape {
            Shape::Rect { lx, ly } => {
                let nx = ((lx / hmin) as usize).max(4);
                let h = lx / nx as f64;
                (nx, ((ly / h).round() as usize).max(4), h)
            }
            Shape::Circle { radius } => {
                let n = ((2.0 * radius / hmin) as usize).max(8);
                (n, n, 2.0 * radius / n as f64)
            }
        };
        let stride = nx + 1;
        let mut inside = vec![false; stride * (ny + 1)];
        for j in 1..ny {
            for i in 1..nx {
                inside[j * stride + i] = match cfg.shape {
                    Shape::Rect { .. } => true,
                    Shape::Circle { radius } => {
                        let (dx, dy) = (i as f64 * h - radius, j as f64 * h - radius);
                        dx * dx + dy * dy < radius * radius
                    }
                };
            }
        }
        let size = stride * (ny + 1);
        let mut sim = Self {
            params: cfg.params,
            k,
            h,
            nx,
            ny,
            stride,
            inside,
            u: vec![0.0; size],
            up: vec![0.0; size],
            d: vec![0.0; size],
            dp: vec![0.0; size],
            next: vec![0.0; size],
        };
        sim.excite(cfg.excite);
        sim
    }

    fn excite(&mut self, e: Excite) {
        let (stride, h) = (self.stride, self.h);
        for j in 1..self.ny {
            for i in 1..self.nx {
                let idx = j * stride + i;
                if !self.inside[idx] {
                    continue;
                }
                let r = libm::hypot(i as f64 * h - e.x, j as f64 * h - e.y);
                if r < e.radius {
                    let w = 0.5 * (1.0 + libm::cos(PI * r / e.radius));
                    self.u[idx] = e.displacement * w;
                    self.up[idx] = e.displacement * w - self.k * e.velocity * w;
                }
            }
        }
        // second-order start for the displacement part: u^{-1} = u^0 - k v + k^2/2 a  (a from the wave operator)
        let k = self.k;
        let g2 = self.params.gamma.powi(2);
        let mut d = vec![0.0; self.u.len()];
        self.laplacian(&self.u, &mut d);
        for idx in 0..self.u.len() {
            if self.inside[idx] {
                self.up[idx] += 0.5 * k * k * g2 * d[idx] / (h * h);
            }
        }
    }

    fn laplacian(&self, v: &[f64], out: &mut [f64]) {
        let s = self.stride;
        for j in 1..self.ny {
            for i in 1..self.nx {
                let idx = j * s + i;
                out[idx] = if self.inside[idx] {
                    v[idx + 1] + v[idx - 1] + v[idx + s] + v[idx - s] - 4.0 * v[idx]
                } else {
                    0.0
                };
            }
        }
    }

    /// One step; `force` (per `rho`, as an acceleration times area) is applied at `drive` if given.
    pub fn step_driven(&mut self, drive: Option<(usize, usize)>, force: f64) {
        let (k, h) = (self.k, self.h);
        let (g, s0, s1) = (self.params.gamma, self.params.sigma0, self.params.sigma1);
        let lam2 = g * g * k * k / (h * h);
        let theta = 2.0 * s1 * k / (h * h);
        let den = 1.0 + s0 * k;
        let mut d = core::mem::take(&mut self.d);
        let mut dp = core::mem::take(&mut self.dp);
        self.laplacian(&self.u, &mut d);
        self.laplacian(&self.up, &mut dp);
        for idx in 0..self.u.len() {
            if self.inside[idx] {
                self.next[idx] =
                    (2.0 * self.u[idx] - (1.0 - s0 * k) * self.up[idx] + lam2 * d[idx] + theta * (d[idx] - dp[idx]))
                        / den;
            }
        }
        if let Some((i, j)) = drive {
            let idx = j * self.stride + i;
            if self.inside[idx] {
                self.next[idx] += k * k * force / (h * h) / den;
            }
        }
        self.d = d;
        self.dp = dp;
        core::mem::swap(&mut self.up, &mut self.u);
        core::mem::swap(&mut self.u, &mut self.next);
    }

    pub fn step(&mut self) {
        self.step_driven(None, 0.0);
    }

    /// Bilinear displacement at `(x, y)` metres.
    pub fn at(&self, x: f64, y: f64) -> f64 {
        let (fx, fy) = (x / self.h, y / self.h);
        let (i, j) = ((fx as usize).min(self.nx - 1), (fy as usize).min(self.ny - 1));
        let (a, b) = (fx - i as f64, fy - j as f64);
        let s = self.stride;
        let idx = j * s + i;
        (1.0 - a) * (1.0 - b) * self.u[idx]
            + a * (1.0 - b) * self.u[idx + 1]
            + (1.0 - a) * b * self.u[idx + s]
            + a * b * self.u[idx + s + 1]
    }

    /// Discrete energy (per unit density) at half step `n - 1/2`; conserved exactly without loss.
    pub fn energy(&self) -> f64 {
        let mut d = vec![0.0; self.u.len()];
        self.laplacian(&self.up, &mut d); // D u^{n-1}
        let (k, h) = (self.k, self.h);
        let g2 = self.params.gamma.powi(2);
        let mut e = 0.0;
        for idx in 0..self.u.len() {
            if self.inside[idx] {
                let v = (self.u[idx] - self.up[idx]) / k;
                e += 0.5 * v * v;
                // potential: g^2/2 <-D u^{n-1}, u^n> / h^2
                e += -0.5 * g2 * d[idx] * self.u[idx] / (h * h);
            }
        }
        e * h * h
    }

    pub fn state(&self) -> &[f64] {
        &self.u
    }
}

pub fn render(cfg: &MembraneConfig) -> MembraneRender {
    let mut sim = MembraneSim::new(cfg);
    let steps = (cfg.duration * cfg.rate) as usize;
    let mut channels: Vec<Vec<f64>> = cfg.points.iter().map(|_| Vec::with_capacity(steps)).collect();
    for _ in 0..steps {
        sim.step();
        for (c, &(x, y)) in channels.iter_mut().zip(&cfg.points) {
            c.push(sim.at(x, y));
        }
    }
    MembraneRender { rate: cfg.rate, channels, h: sim.h, lx: sim.nx as f64 * sim.h, ly: sim.ny as f64 * sim.h }
}

/// The first zeros of the Bessel function `J_0` and `J_1` (and a few others), for the circular-membrane references.
pub const BESSEL_J0_ZEROS: [f64; 4] =
    [2.404_825_557_695_773, 5.520_078_110_286_311, 8.653_727_912_911_012, 11.791_534_439_014_28];
pub const BESSEL_J1_ZEROS: [f64; 3] = [3.831_705_970_207_512, 7.015_586_669_815_619, 10.173_468_135_062_72];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::partials::peak_frequency;

    fn rect_cfg(factor: f64, rate: f64) -> MembraneConfig {
        MembraneConfig {
            params: MembraneParams { gamma: 100.0, sigma0: 0.0, sigma1: 0.0 },
            shape: Shape::Rect { lx: 1.0, ly: 0.7 },
            rate,
            duration: 1.0,
            excite: Excite { x: 0.31, y: 0.23, radius: 0.1, displacement: 1e-3, velocity: 0.0 },
            points: vec![(0.37, 0.29)],
            spacing_factor: factor,
        }
    }

    fn rect_mode(lx: f64, ly: f64, g: f64, m: f64, n: f64) -> f64 {
        0.5 * g * libm::sqrt((m / lx).powi(2) + (n / ly).powi(2))
    }

    #[test]
    fn rectangular_modes_match_the_analytic_values() {
        let r = render(&rect_cfg(1.0, 16_000.0));
        for (m, n) in [(1.0, 1.0), (2.0, 1.0), (1.0, 2.0), (3.0, 1.0), (2.0, 2.0)] {
            let exact = rect_mode(r.lx, r.ly, 100.0, m, n);
            let f = peak_frequency(&r.channels[0], r.rate, exact, 3.0).unwrap();
            assert!((f - exact).abs() / exact < 2e-3, "mode ({m},{n}) {f} vs {exact}");
        }
    }

    #[test]
    fn rectangular_membrane_converges() {
        let mut errs = vec![];
        for factor in [4.0, 2.0, 1.0] {
            let r = render(&rect_cfg(factor, 16_000.0));
            let exact = rect_mode(r.lx, r.ly, 100.0, 2.0, 1.0); // an isolated mode (neighbours 25 Hz away)
            let f = peak_frequency(&r.channels[0], r.rate, exact, 8.0).unwrap();
            errs.push((f - exact).abs() / exact);
        }
        assert!(errs[0] > errs[1] && errs[1] > errs[2], "{errs:?}");
    }

    #[test]
    fn energy_conserved_without_loss_and_monotone_with_loss() {
        let mut cfg = rect_cfg(1.0, 8_000.0);
        let mut sim = MembraneSim::new(&cfg);
        sim.step();
        let e0 = sim.energy();
        for _ in 0..5000 {
            sim.step();
            assert!((sim.energy() - e0).abs() / e0 < 1e-10);
        }
        cfg.params = MembraneParams { gamma: 100.0, sigma0: 2.0, sigma1: 1e-4 };
        let mut sim = MembraneSim::new(&cfg);
        sim.step();
        let mut prev = sim.energy();
        for _ in 0..5000 {
            sim.step();
            let e = sim.energy();
            assert!(e <= prev * (1.0 + 1e-12));
            prev = e;
        }
        assert!(prev < 0.9 * e0);
    }

    #[test]
    fn modal_decay_follows_sigma0_plus_sigma1_w2() {
        let mut cfg = rect_cfg(1.0, 16_000.0);
        cfg.params = MembraneParams { gamma: 100.0, sigma0: 3.0, sigma1: 2e-4 };
        cfg.duration = 2.5;
        let r = render(&cfg);
        for (m, n) in [(1.0, 1.0), (2.0, 1.0), (3.0, 2.0)] {
            let w = 2.0 * PI * rect_mode(r.lx, r.ly, 100.0, m, n);
            let s = cfg.params.sigma_at(w);
            let want = 3.0 * core::f64::consts::LN_10 / s;
            let wd = libm::sqrt(w * w - s * s) / (2.0 * PI);
            let got = crate::analysis::t60::partial_t60(&r.channels[0], r.rate, wd, 10.0).unwrap().t60;
            assert!((got - want).abs() / want < 0.06, "({m},{n}) {got} vs {want}");
        }
    }

    #[test]
    fn circular_membrane_approaches_the_bessel_zeros() {
        let mut errs = vec![];
        for factor in [4.0, 1.0] {
            let radius = 0.5;
            let cfg = MembraneConfig {
                params: MembraneParams { gamma: 100.0, sigma0: 0.0, sigma1: 0.0 },
                shape: Shape::Circle { radius },
                rate: 24_000.0,
                duration: 1.5,
                excite: Excite { x: radius + 0.05, y: radius + 0.07, radius: 0.08, displacement: 1e-3, velocity: 0.0 },
                points: vec![(radius + 0.12, radius - 0.1)],
                spacing_factor: factor,
            };
            let r = render(&cfg);
            // mode (0,1) at g j01 / 2 pi R and (1,1) at g j11 / 2 pi R
            let mut worst = 0.0f64;
            for z in [BESSEL_J0_ZEROS[0], BESSEL_J1_ZEROS[0]] {
                let exact = 100.0 * z / (2.0 * PI * radius);
                let f = peak_frequency(&r.channels[0], r.rate, exact, 8.0).unwrap();
                worst = worst.max((f - exact).abs() / exact);
            }
            errs.push(worst);
        }
        assert!(errs[1] < 0.02, "{errs:?}");
        assert!(errs[1] <= errs[0] * 1.2, "{errs:?}");
    }
}
