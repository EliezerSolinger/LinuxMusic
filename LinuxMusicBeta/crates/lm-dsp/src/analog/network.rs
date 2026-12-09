//! A passive network's equations: its transfer function from its parts' values, as biquads.
//!
//! The network (resistors, capacitors, inductors between nodes, node 0 the ground) is driven by an ideal source at
//! one node; its output is another node's voltage. Its modified nodal equations, (G + s C) x = b with the inductors'
//! currents among the unknowns, are affine in s: their determinant and the output's cofactor (Cramer) are polynomials
//! in s of at most the number of reactive parts. Both are evaluated at points on a circle and their coefficients
//! recovered by an inverse DFT, then factored (Aberth's method) into first and second order factors, each turned into
//! a digital one by the bilinear transform prewarped at its own frequency (so that a resonance stays where it is near
//! Nyquist), and the gain matched at 1 kHz.
//!
//! Without allocating: fixed sizes ([`MAX_PARTS`], [`MAX_UNKNOWNS`]), for the audio thread's control changes.

use crate::filters::Biquad;
use crate::math::{cos, sin, tan};

pub const MAX_PARTS: usize = 40;
pub const MAX_UNKNOWNS: usize = 28;
/// The polynomials' points (more than the highest degree)
const POINTS: usize = 32;
/// The most biquads a network gives
pub const MAX_BIQUADS: usize = 8;
/// Each node's conductance to ground (as the circuit engine's)
const GMIN: f64 = 1e-12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    R(f64),
    C(f64),
    L(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Branch {
    a: usize,
    b: usize,
    part: Part,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Cx {
    re: f64,
    im: f64,
}

impl Cx {
    const ZERO: Cx = Cx { re: 0.0, im: 0.0 };
    const ONE: Cx = Cx { re: 1.0, im: 0.0 };
    fn new(re: f64, im: f64) -> Cx {
        Cx { re, im }
    }
    fn add(self, o: Cx) -> Cx {
        Cx::new(self.re + o.re, self.im + o.im)
    }
    fn sub(self, o: Cx) -> Cx {
        Cx::new(self.re - o.re, self.im - o.im)
    }
    fn mul(self, o: Cx) -> Cx {
        Cx::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
    fn scale(self, k: f64) -> Cx {
        Cx::new(self.re * k, self.im * k)
    }
    fn norm(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
    fn abs(self) -> f64 {
        self.norm().sqrt()
    }
    fn div(self, o: Cx) -> Cx {
        let n = o.norm();
        Cx::new((self.re * o.re + self.im * o.im) / n, (self.im * o.re - self.re * o.im) / n)
    }
    fn polar(angle: f64) -> Cx {
        Cx::new(cos(angle), sin(angle))
    }
}

/// A network to fill and solve
#[derive(Clone, Debug)]
pub struct Network {
    branches: [Branch; MAX_PARTS],
    count: usize,
    nodes: usize,
    input: usize,
    output: usize,
}

/// A polynomial in p = s / scale, lowest power first
#[derive(Clone, Copy, Debug)]
struct Poly {
    c: [Cx; POINTS],
    degree: usize,
}

impl Network {
    /// @p nodes nodes (ground among them), the source at @p input, the output at @p output
    pub fn new(nodes: usize, input: usize, output: usize) -> Self {
        Self { branches: [Branch { a: 0, b: 0, part: Part::R(1.0) }; MAX_PARTS], count: 0, nodes, input, output }
    }

    /// Empties it (the same nodes)
    pub fn clear(&mut self) {
        self.count = 0;
    }

    pub fn add(&mut self, a: usize, b: usize, part: Part) {
        assert!(self.count < MAX_PARTS, "a network of more than {MAX_PARTS} parts");
        self.branches[self.count] = Branch { a, b, part };
        self.count += 1;
    }

    /// The unknowns: the nodes but ground, the inductors' currents, the source's current
    fn unknowns(&self) -> usize {
        let inductors = self.branches[..self.count].iter().filter(|b| matches!(b.part, Part::L(_))).count();
        self.nodes - 1 + inductors + 1
    }

    /// The equations at s, and (Cramer) the determinant and the output's cofactor
    fn determinants(&self, s: Cx) -> (Cx, Cx) {
        let n = self.unknowns();
        assert!(n <= MAX_UNKNOWNS, "a network of more than {MAX_UNKNOWNS} unknowns");
        let mut m = [[Cx::ZERO; MAX_UNKNOWNS]; MAX_UNKNOWNS];
        let v = |node: usize| if node == 0 { None } else { Some(node - 1) };
        let stamp = |m: &mut [[Cx; MAX_UNKNOWNS]; MAX_UNKNOWNS], a: usize, b: usize, y: Cx| {
            if let Some(i) = v(a) {
                m[i][i] = m[i][i].add(y);
                if let Some(j) = v(b) {
                    m[i][j] = m[i][j].sub(y);
                }
            }
            if let Some(j) = v(b) {
                m[j][j] = m[j][j].add(y);
                if let Some(i) = v(a) {
                    m[j][i] = m[j][i].sub(y);
                }
            }
        };
        let mut extra = self.nodes - 1;
        for b in &self.branches[..self.count] {
            match b.part {
                Part::R(ohms) => stamp(&mut m, b.a, b.b, Cx::new(1.0 / ohms, 0.0)),
                Part::C(farads) => stamp(&mut m, b.a, b.b, s.scale(farads)),
                Part::L(henries) => {
                    // its current i from a to b: KCL, and V(a) - V(b) - s L i = 0
                    let k = extra;
                    extra += 1;
                    if let Some(i) = v(b.a) {
                        m[i][k] = m[i][k].add(Cx::ONE);
                        m[k][i] = m[k][i].add(Cx::ONE);
                    }
                    if let Some(j) = v(b.b) {
                        m[j][k] = m[j][k].sub(Cx::ONE);
                        m[k][j] = m[k][j].sub(Cx::ONE);
                    }
                    m[k][k] = m[k][k].sub(s.scale(henries));
                }
            }
        }
        // (every node a little conductance to ground: a node only open switches reach is not singular)
        for (i, row) in m.iter_mut().enumerate().take(self.nodes - 1) {
            row[i] = row[i].add(Cx::new(GMIN, 0.0));
        }
        // The source: V(input) = 1, its current into the node
        let k = extra;
        let i = self.input - 1;
        m[i][k] = m[i][k].add(Cx::ONE);
        m[k][i] = m[k][i].add(Cx::ONE);
        let det = determinant(&m, n);
        // The output's column replaced by b (1 on the source's row)
        let o = self.output - 1;
        for (r, row) in m.iter_mut().enumerate().take(n) {
            row[o] = if r == k { Cx::ONE } else { Cx::ZERO };
        }
        (det, determinant(&m, n))
    }

    /// The transfer function's polynomials (numerator, denominator) in p = s / @p scale
    fn polynomials(&self, scale: f64) -> (Poly, Poly) {
        let mut num = [Cx::ZERO; POINTS];
        let mut den = [Cx::ZERO; POINTS];
        for k in 0..POINTS {
            let p = Cx::polar(2.0 * core::f64::consts::PI * k as f64 / POINTS as f64);
            let (d, c) = self.determinants(p.scale(scale));
            den[k] = d;
            num[k] = c;
        }
        (inverse_dft(&num), inverse_dft(&den))
    }

    /// The network's analog response at @p f (complex gain)
    pub fn response(&self, f: f64) -> (f64, f64) {
        let (d, c) = self.determinants(Cx::new(0.0, 2.0 * core::f64::consts::PI * f));
        let h = c.div(d);
        (h.re, h.im)
    }

    /// Its biquads at @p rate (the gain matched at 1 kHz), and how many
    pub fn biquads(&self, rate: f64) -> ([Biquad; MAX_BIQUADS], usize) {
        // (the variable scaled to 2 kHz: the coefficients of a network from 10 Hz to 20 kHz stay within range)
        let scale = 2.0 * core::f64::consts::PI * 2000.0;
        let (num, den) = self.polynomials(scale);
        let mut zeros = [Cx::ZERO; POINTS];
        let mut poles = [Cx::ZERO; POINTS];
        roots(&num, &mut zeros);
        roots(&den, &mut poles);
        let mut out = [Biquad::IDENTITY; MAX_BIQUADS];
        let (mut zf, mut nz) = ([(0.0f64, [0.0f64; 3], 0usize); POINTS], 0);
        let (mut pf, mut np) = ([(0.0f64, [0.0f64; 3], 0usize); POINTS], 0);
        factors(&zeros[..num.degree], scale, &mut zf, &mut nz);
        factors(&poles[..den.degree], scale, &mut pf, &mut np);
        // Each side's factors merged into second order ones, by frequency
        let mut zq = [[0.0f64; 3]; MAX_BIQUADS];
        let mut pq = [[0.0f64; 3]; MAX_BIQUADS];
        let nzq = merge(&mut zf[..nz], rate, &mut zq);
        let npq = merge(&mut pf[..np], rate, &mut pq);
        let n = nzq.max(npq).min(MAX_BIQUADS);
        for (i, b) in out.iter_mut().enumerate().take(n) {
            let z = if i < nzq { zq[i] } else { [1.0, 0.0, 0.0] };
            let p = if i < npq { pq[i] } else { [1.0, 0.0, 0.0] };
            *b = Biquad { b0: z[0] / p[0], b1: z[1] / p[0], b2: z[2] / p[0], a1: p[1] / p[0], a2: p[2] / p[0] };
        }
        let n = n.max(1);
        // The gain: the analog magnitude at 1 kHz
        let (re, im) = self.response(1000.0);
        let analog = (re * re + im * im).sqrt();
        let digital: f64 = out[..n].iter().map(|b| b.magnitude(1000.0, rate)).product();
        if digital > 0.0 && analog.is_finite() {
            let g = analog / digital;
            out[0].b0 *= g;
            out[0].b1 *= g;
            out[0].b2 *= g;
        }
        (out, n)
    }
}

fn determinant(m: &[[Cx; MAX_UNKNOWNS]; MAX_UNKNOWNS], n: usize) -> Cx {
    let mut a = *m;
    let mut det = Cx::ONE;
    for col in 0..n {
        let pivot = (col..n).max_by(|&x, &y| a[x][col].norm().total_cmp(&a[y][col].norm())).unwrap_or(col);
        if a[pivot][col].norm() == 0.0 {
            return Cx::ZERO;
        }
        if pivot != col {
            a.swap(pivot, col);
            det = det.scale(-1.0);
        }
        det = det.mul(a[col][col]);
        for r in col + 1..n {
            let f = a[r][col].div(a[col][col]);
            if f.norm() == 0.0 {
                continue;
            }
            for c in col..n {
                a[r][c] = a[r][c].sub(f.mul(a[col][c]));
            }
        }
    }
    det
}

fn inverse_dft(values: &[Cx; POINTS]) -> Poly {
    let mut c = [Cx::ZERO; POINTS];
    for (j, cj) in c.iter_mut().enumerate() {
        let mut sum = Cx::ZERO;
        for (k, v) in values.iter().enumerate() {
            sum = sum.add(v.mul(Cx::polar(-2.0 * core::f64::consts::PI * (j * k) as f64 / POINTS as f64)));
        }
        *cj = sum.scale(1.0 / POINTS as f64);
    }
    // The degree: the last coefficient that is not rounding's
    let top = c.iter().map(|v| v.abs()).fold(0.0, f64::max);
    let degree = (0..POINTS).rev().find(|&j| c[j].abs() > 1e-9 * top).unwrap_or(0);
    Poly { c, degree }
}

/// The roots of @p p (its degree of them, in @p out): Laguerre's method on the polynomial deflated root by root,
/// each root polished on the whole polynomial after
fn roots(p: &Poly, out: &mut [Cx; POINTS]) {
    let n = p.degree;
    if n == 0 {
        return;
    }
    let mut a = [Cx::ZERO; POINTS];
    a[..=n].copy_from_slice(&p.c[..=n]);
    for m in (1..=n).rev() {
        let root = laguerre(&a[..=m], Cx::ZERO);
        out[m - 1] = root;
        // deflate: a(x) = (x - root) q(x), q by synthetic division from the top
        let mut q = [Cx::ZERO; POINTS];
        q[m - 1] = a[m];
        for j in (1..m).rev() {
            q[j - 1] = a[j].add(root.mul(q[j]));
        }
        a[..m].copy_from_slice(&q[..m]);
        a[m] = Cx::ZERO;
    }
    for r in out.iter_mut().take(n) {
        *r = laguerre(&p.c[..=n], *r);
    }
}

/// One root of the polynomial @p a (lowest power first) from @p start: Laguerre's iteration
fn laguerre(a: &[Cx], start: Cx) -> Cx {
    let m = a.len() - 1;
    let mf = m as f64;
    let mut x = start;
    for iteration in 0..200 {
        let (mut b, mut d, mut f) = (a[m], Cx::ZERO, Cx::ZERO);
        for j in (0..m).rev() {
            f = x.mul(f).add(d);
            d = x.mul(d).add(b);
            b = x.mul(b).add(a[j]);
        }
        if b.norm() == 0.0 {
            return x;
        }
        let g = d.div(b);
        let g2 = g.mul(g);
        let h = g2.sub(f.scale(2.0).div(b));
        let disc = h.scale(mf).sub(g2).scale(mf - 1.0);
        let sq = sqrt(disc);
        let (plus, minus) = (g.add(sq), g.sub(sq));
        let den = if plus.norm() >= minus.norm() { plus } else { minus };
        let step = if den.norm() > 0.0 {
            Cx::new(mf, 0.0).div(den)
        } else {
            // (a stall: a nudge)
            Cx::polar(iteration as f64).scale(1.0 + x.abs())
        };
        x = x.sub(step);
        if step.abs() <= 1e-15 * x.abs().max(1e-30) {
            break;
        }
    }
    x
}

fn sqrt(z: Cx) -> Cx {
    let r = z.abs();
    let re = ((r + z.re) / 2.0).max(0.0).sqrt();
    let im = ((r - z.re) / 2.0).max(0.0).sqrt();
    Cx::new(re, if z.im < 0.0 { -im } else { im })
}

/// Roots (in p) into real factors of s: (frequency, analog coefficients [s^0, s^1, s^2], order)
fn factors(roots: &[Cx], scale: f64, out: &mut [(f64, [f64; 3], usize); POINTS], count: &mut usize) {
    *count = 0;
    let mut used = [false; POINTS];
    for i in 0..roots.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let r = roots[i].scale(scale);
        if r.im.abs() > 1e-7 * r.abs().max(1.0) {
            // its conjugate
            if let Some(j) = (i + 1..roots.len()).filter(|&j| !used[j]).min_by(|&x, &y| {
                let dx = roots[x].scale(scale).sub(Cx::new(r.re, -r.im)).norm();
                let dy = roots[y].scale(scale).sub(Cx::new(r.re, -r.im)).norm();
                dx.total_cmp(&dy)
            }) {
                used[j] = true;
            }
            out[*count] = (r.abs(), [r.norm(), -2.0 * r.re, 1.0], 2);
        } else {
            out[*count] = (r.re.abs(), [-r.re, 1.0, 0.0], 1);
        }
        *count += 1;
    }
}

/// Analog factors (sorted by frequency, first orders paired) into digital second order polynomials [z^0, z^-1, z^-2],
/// each by the bilinear transform prewarped at its frequency; how many
fn merge(factors: &mut [(f64, [f64; 3], usize)], rate: f64, out: &mut [[f64; 3]; MAX_BIQUADS]) -> usize {
    factors.sort_by(|a, b| a.0.total_cmp(&b.0));
    let t = 1.0 / rate;
    // s -> k (1 - z^-1) / (1 + z^-1), k = w / tan(w T / 2) (2 / T at w = 0)
    let k_of = |w: f64| {
        let w = w.min(0.49 * core::f64::consts::PI * 2.0 * rate);
        if w < 1e-9 { 2.0 / t } else { w / tan(w * t / 2.0) }
    };
    let first = |c: [f64; 3], w: f64| {
        // (c0 + s): times (1 + z^-1): [c0 + k, c0 - k]
        let k = k_of(w);
        [c[0] + k, c[0] - k]
    };
    let second = |c: [f64; 3], w: f64| {
        let k = k_of(w);
        [c[0] + c[1] * k + c[2] * k * k, 2.0 * c[0] - 2.0 * c[2] * k * k, c[0] - c[1] * k + c[2] * k * k]
    };
    let mut n = 0;
    let mut pending: Option<[f64; 2]> = None;
    for &(w, c, order) in factors.iter() {
        if n >= MAX_BIQUADS {
            break;
        }
        // (a factor far above the band is a constant in it: the gain matched at 1 kHz takes it)
        if w > 2.0 * core::f64::consts::PI * 0.45 * rate {
            continue;
        }
        if order == 2 {
            out[n] = second(c, w);
            n += 1;
        } else {
            let f = first(c, w);
            match pending.take() {
                None => pending = Some(f),
                Some(g) => {
                    out[n] = [f[0] * g[0], f[0] * g[1] + f[1] * g[0], f[1] * g[1]];
                    n += 1;
                }
            }
        }
    }
    if let Some(g) = pending
        && n < MAX_BIQUADS
    {
        out[n] = [g[0], g[1], 0.0];
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An RC low pass: its corner where 1 / (2 pi R C) puts it
    #[test]
    fn rc_low_pass() {
        let mut n = Network::new(3, 1, 2);
        n.add(1, 2, Part::R(1000.0));
        n.add(2, 0, Part::C(159.155e-9));
        let (b, count) = n.biquads(96000.0);
        let g = |f: f64| b[..count].iter().map(|b| b.magnitude(f, 96000.0)).product::<f64>();
        assert!((20.0 * crate::math::log10(g(1000.0)) + 3.01).abs() < 0.02, "{}", g(1000.0));
        assert!(g(10.0) > 0.999);
    }

    /// A series RLC to ground after a resistor: a notch at its resonance, the analog response matched
    #[test]
    fn rlc_notch() {
        let mut n = Network::new(4, 1, 2);
        n.add(1, 2, Part::R(1000.0));
        n.add(2, 3, Part::L(0.1));
        let w = 2.0 * core::f64::consts::PI * 5000.0;
        n.add(3, 0, Part::C(1.0 / (w * w * 0.1)));
        let (b, count) = n.biquads(96000.0);
        for f in [100.0, 2000.0, 4000.0, 6000.0, 15000.0] {
            let (re, im) = n.response(f);
            let a = (re * re + im * im).sqrt();
            let d = b[..count].iter().map(|b| b.magnitude(f, 96000.0)).product::<f64>();
            assert!((20.0 * crate::math::log10(d / a)).abs() < 0.3, "{f}: {a} {d}");
        }
    }
}
