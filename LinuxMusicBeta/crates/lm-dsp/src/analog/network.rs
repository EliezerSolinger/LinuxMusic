//! A passive network's equations, run as a filter.
//!
//! The network (resistors, capacitors, inductors between nodes, node 0 the ground) is driven by an ideal source at
//! one node; its output is another node's voltage. Each capacitor and inductor is its trapezoidal companion (the
//! bilinear transform): a conductance and a history current, its one state. Whenever the parts' values change, the
//! nodal equations are solved once ([`NetworkFilter::set`]), leaving a state-space system as small as the reactive
//! parts are many: each sample, the parts' voltages from the input and the states, the states from those, the
//! output from both. Exact for the network at the rate it runs at (no roots to find, nothing ill-conditioned), and
//! cheap: about the square of the reactive parts' number in multiplications a sample.
//!
//! Without allocating: fixed sizes ([`MAX_PARTS`], [`MAX_NODES`], [`MAX_STATES`]), for the audio thread's control
//! changes.

pub const MAX_PARTS: usize = 40;
pub const MAX_NODES: usize = 28;
pub const MAX_STATES: usize = 16;
/// Each node's conductance to ground (as the circuit engine's): a node only open switches reach is not singular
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

/// A network to fill
#[derive(Clone, Debug)]
pub struct Network {
    branches: [Branch; MAX_PARTS],
    count: usize,
    nodes: usize,
    input: usize,
    output: usize,
}

type Cx = (f64, f64);

fn cmul(x: Cx, y: Cx) -> Cx {
    (x.0 * y.0 - x.1 * y.1, x.0 * y.1 + x.1 * y.0)
}

fn cdiv(x: Cx, y: Cx) -> Cx {
    let d = y.0 * y.0 + y.1 * y.1;
    ((x.0 * y.0 + x.1 * y.1) / d, (x.1 * y.0 - x.0 * y.1) / d)
}

impl Network {
    /// @p nodes nodes (ground among them), the source at @p input, the output at @p output
    pub fn new(nodes: usize, input: usize, output: usize) -> Self {
        assert!(nodes <= MAX_NODES, "a network of more than {MAX_NODES} nodes");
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

    /// The unknowns' slots: the nodes but ground and the input; how many
    fn slots(&self) -> ([usize; MAX_NODES], usize) {
        let mut slot = [usize::MAX; MAX_NODES];
        let mut m = 0;
        for (i, s) in slot.iter_mut().enumerate().take(self.nodes).skip(1) {
            if i != self.input {
                *s = m;
                m += 1;
            }
        }
        (slot, m)
    }

    /// The analog response at @p f: (real, imaginary) of the output over the input (for tests)
    pub fn response(&self, f: f64) -> (f64, f64) {
        let w = 2.0 * core::f64::consts::PI * f;
        let (slot, m) = self.slots();
        // [the nodal matrix | minus the input's column]
        let mut a = [[(0.0f64, 0.0f64); MAX_NODES + 1]; MAX_NODES];
        for b in &self.branches[..self.count] {
            let y = match b.part {
                Part::R(ohms) => (1.0 / ohms, 0.0),
                Part::C(farads) => (0.0, w * farads),
                Part::L(henries) => (0.0, -1.0 / (w * henries)),
            };
            for (p, q) in [(b.a, b.b), (b.b, b.a)] {
                if p == 0 || p == self.input {
                    continue;
                }
                let r = slot[p];
                a[r][r] = (a[r][r].0 + y.0, a[r][r].1 + y.1);
                if q == self.input {
                    a[r][m] = (a[r][m].0 + y.0, a[r][m].1 + y.1);
                } else if q != 0 {
                    a[r][slot[q]] = (a[r][slot[q]].0 - y.0, a[r][slot[q]].1 - y.1);
                }
            }
        }
        for (r, row) in a.iter_mut().enumerate().take(m) {
            row[r].0 += GMIN;
        }
        for col in 0..m {
            let pivot = (col..m)
                .max_by(|&x, &y| {
                    (a[x][col].0 * a[x][col].0 + a[x][col].1 * a[x][col].1)
                        .total_cmp(&(a[y][col].0 * a[y][col].0 + a[y][col].1 * a[y][col].1))
                })
                .unwrap_or(col);
            a.swap(pivot, col);
            for r in 0..m {
                if r != col {
                    let f = cdiv(a[r][col], a[col][col]);
                    for c in col..=m {
                        let t = cmul(f, a[col][c]);
                        a[r][c] = (a[r][c].0 - t.0, a[r][c].1 - t.1);
                    }
                }
            }
        }
        let k = slot[self.output];
        cdiv(a[k][m], a[k][k])
    }
}

/// A network's equations at a rate: a small state-space filter
#[derive(Clone, Debug)]
pub struct NetworkFilter {
    rate: f64,
    /// The trapezoid's 2 / T, or with a prewarp the w / tan(w T / 2) that makes the network's response exact at w
    warp: f64,
    states: usize,
    /// Each reactive part's nodes, conductance, and kind (true: an inductor)
    parts: [(usize, usize, f64, bool); MAX_STATES],
    /// The parts' voltages: p u + K s; the output: d u + r . s
    p: [f64; MAX_STATES],
    k: [[f64; MAX_STATES]; MAX_STATES],
    d: f64,
    r: [f64; MAX_STATES],
    /// The states (each part's history current, as an injection into its first node)
    s: [f64; MAX_STATES],
    /// The network's shape (its reactive parts' places) the states belong to
    shape: [(usize, usize, bool); MAX_STATES],
}

impl NetworkFilter {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            warp: 2.0 * rate,
            states: 0,
            parts: [(0, 0, 0.0, false); MAX_STATES],
            p: [0.0; MAX_STATES],
            k: [[0.0; MAX_STATES]; MAX_STATES],
            d: 0.0,
            r: [0.0; MAX_STATES],
            s: [0.0; MAX_STATES],
            shape: [(0, 0, false); MAX_STATES],
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// The output's dependence on the input at this sample, `y = feedthrough () u + history ()`: for a network driven
    /// through a nonlinear element, whose operating point has to be found before the sample is processed
    pub fn feedthrough(&self) -> f64 {
        self.d
    }

    /// The part of the output that the states give (see [`feedthrough`](Self::feedthrough))
    pub fn history(&self) -> f64 {
        self.r[..self.states].iter().zip(&self.s).map(|(r, s)| r * s).sum()
    }

    /// The bilinear transform warped so that the network's response is exact at @p hz (a resonance, a dominant pole):
    /// the trapezoid's 2 / T becomes w / tan(w T / 2). Without it (the default) every frequency is warped alike, and a
    /// sharp peak near the rate's half falls a little low. Call it before [`set`](Self::set); the states carry on
    #[must_use]
    pub fn with_prewarp(mut self, hz: f64) -> Self {
        self.set_prewarp(hz);
        self
    }

    /// [`with_prewarp`](Self::with_prewarp) in place (0 or less: the plain trapezoid again); the next `set` uses it
    pub fn set_prewarp(&mut self, hz: f64) {
        let t = 1.0 / self.rate;
        let w = 2.0 * core::f64::consts::PI * hz.min(0.45 * self.rate);
        self.warp = if hz > 0.0 { w / crate::math::tan(0.5 * w * t) } else { 2.0 * self.rate };
    }

    /// The network's equations solved for its parts' present values. Its states stay where the network keeps its
    /// shape (a knob turned), and start again where it does not (a switch)
    pub fn set(&mut self, net: &Network) {
        let (slot, m) = net.slots();
        let mut g = [[0.0f64; MAX_NODES]; MAX_NODES];
        // the right sides: [minus the input's column, then each state's injection]
        let mut rhs = [[0.0f64; MAX_STATES + 1]; MAX_NODES];
        let mut states = 0;
        let mut shape = [(0usize, 0usize, false); MAX_STATES];
        for b in &net.branches[..net.count] {
            let (y, reactive) = match b.part {
                Part::R(ohms) => (1.0 / ohms, None),
                Part::C(farads) => (farads * self.warp, Some(false)),
                Part::L(henries) => (1.0 / (self.warp * henries), Some(true)),
            };
            for (p, q) in [(b.a, b.b), (b.b, b.a)] {
                if p == 0 || p == net.input {
                    continue;
                }
                let r = slot[p];
                g[r][r] += y;
                if q == net.input {
                    rhs[r][0] += y;
                } else if q != 0 {
                    g[r][slot[q]] -= y;
                }
            }
            if let Some(inductor) = reactive {
                assert!(states < MAX_STATES, "a network of more than {MAX_STATES} reactive parts");
                self.parts[states] = (b.a, b.b, y, inductor);
                shape[states] = (b.a, b.b, inductor);
                if b.a != 0 && b.a != net.input {
                    rhs[slot[b.a]][1 + states] += 1.0;
                }
                if b.b != 0 && b.b != net.input {
                    rhs[slot[b.b]][1 + states] -= 1.0;
                }
                states += 1;
            }
        }
        for (i, row) in g.iter_mut().enumerate().take(m) {
            row[i] += GMIN;
        }
        let columns = 1 + states;
        // Gauss-Jordan on g, carrying the right sides: x = q u + sum_e w_e s_e
        for col in 0..m {
            let pivot = (col..m).max_by(|&x, &y| g[x][col].abs().total_cmp(&g[y][col].abs())).unwrap_or(col);
            g.swap(pivot, col);
            rhs.swap(pivot, col);
            let d = g[col][col];
            for r in 0..m {
                if r != col && g[r][col] != 0.0 {
                    let f = g[r][col] / d;
                    for c in col..m {
                        g[r][c] -= f * g[col][c];
                    }
                    for c in 0..columns {
                        rhs[r][c] -= f * rhs[col][c];
                    }
                }
            }
        }
        for r in 0..m {
            let d = g[r][r];
            for c in 0..columns {
                rhs[r][c] /= d;
            }
        }
        // A node's voltage's coefficient c: of u (0) or of a state (1 + e)
        let voltage = |node: usize, c: usize| -> f64 {
            if node == 0 {
                0.0
            } else if node == net.input {
                if c == 0 { 1.0 } else { 0.0 }
            } else {
                rhs[slot[node]][c]
            }
        };
        for e in 0..states {
            let (a, b, _, _) = self.parts[e];
            self.p[e] = voltage(a, 0) - voltage(b, 0);
            for f in 0..states {
                self.k[e][f] = voltage(a, 1 + f) - voltage(b, 1 + f);
            }
        }
        self.d = voltage(net.output, 0);
        for f in 0..states {
            self.r[f] = voltage(net.output, 1 + f);
        }
        if states != self.states || shape != self.shape {
            self.s = [0.0; MAX_STATES];
        }
        self.states = states;
        self.shape = shape;
    }

    pub fn reset(&mut self) {
        self.s = [0.0; MAX_STATES];
    }

    /// One sample in, one out
    #[inline]
    pub fn process(&mut self, u: f64) -> f64 {
        let k = self.states;
        let mut v = [0.0f64; MAX_STATES];
        let mut y = self.d * u;
        for e in 0..k {
            let mut sum = self.p[e] * u;
            for f in 0..k {
                sum += self.k[e][f] * self.s[f];
            }
            v[e] = sum;
            y += self.r[e] * self.s[e];
        }
        // The histories: a capacitor's current i = g v - h, then h = 2 g v - h (injected into its first node); an
        // inductor's i = g v + j, then j = 2 g v + j (drawn from its first node: injected, -j)
        for e in 0..k {
            let g = self.parts[e].2;
            self.s[e] = if self.parts[e].3 { self.s[e] - 2.0 * g * v[e] } else { 2.0 * g * v[e] - self.s[e] };
        }
        y
    }

    /// The number of reactive parts (states) the network has
    pub fn states(&self) -> usize {
        self.states
    }

    /// [`process`](Self::process) through [`process_fixed`](Self::process_fixed) when the network has one of the sizes
    /// the Pultec equalizers have (3: OUT, 8 and 9: IN), otherwise the general loop; bit for bit the same
    #[inline]
    pub fn process_sized(&mut self, u: f64) -> f64 {
        match self.states {
            3 => self.process_fixed::<3>(u),
            8 => self.process_fixed::<8>(u),
            9 => self.process_fixed::<9>(u),
            _ => self.process(u),
        }
    }

    /// [`process`](Self::process) for a network of exactly `K` reactive parts (checked in debug builds): the loops have
    /// a fixed length, so the compiler unrolls them and keeps the states in registers; the same arithmetic in the same
    /// order, bit for bit
    #[inline]
    pub fn process_fixed<const K: usize>(&mut self, u: f64) -> f64 {
        debug_assert_eq!(self.states, K);
        let mut v = [0.0f64; K];
        let mut y = self.d * u;
        for e in 0..K {
            let mut sum = self.p[e] * u;
            for f in 0..K {
                sum += self.k[e][f] * self.s[f];
            }
            v[e] = sum;
            y += self.r[e] * self.s[e];
        }
        for e in 0..K {
            let g = self.parts[e].2;
            self.s[e] = if self.parts[e].3 { self.s[e] - 2.0 * g * v[e] } else { 2.0 * g * v[e] - self.s[e] };
        }
        y
    }

    /// [`process_fixed`](Self::process_fixed) that also gives the output of @p other, a filter of the same network read at
    /// another node (same input, same parts, so the same states: `other` is only set, never run): `(self's, other's)`
    #[inline]
    pub fn process_fixed_with<const K: usize>(&mut self, u: f64, other: &NetworkFilter) -> (f64, f64) {
        debug_assert!(self.states == K && other.states == K && other.p[..K] == self.p[..K]);
        let mut v = [0.0f64; K];
        let mut y = self.d * u;
        let mut z = other.d * u;
        for e in 0..K {
            let mut sum = self.p[e] * u;
            for f in 0..K {
                sum += self.k[e][f] * self.s[f];
            }
            v[e] = sum;
            y += self.r[e] * self.s[e];
            z += other.r[e] * self.s[e];
        }
        for e in 0..K {
            let g = self.parts[e].2;
            self.s[e] = if self.parts[e].3 { self.s[e] - 2.0 * g * v[e] } else { 2.0 * g * v[e] - self.s[e] };
        }
        (y, z)
    }

    /// The filter's response at @p f (its magnitude): its impulse response's, 0.5 s (for tests)
    pub fn magnitude(&self, f: f64) -> f64 {
        let mut copy = self.clone();
        copy.reset();
        let n = (0.5 * self.rate) as usize;
        let w = 2.0 * core::f64::consts::PI * f / self.rate;
        let (mut re, mut im) = (0.0, 0.0);
        for i in 0..n {
            let h = copy.process(if i == 0 { 1.0 } else { 0.0 });
            re += h * crate::math::cos(w * i as f64);
            im -= h * crate::math::sin(w * i as f64);
        }
        (re * re + im * im).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(x: f64) -> f64 {
        20.0 * crate::math::log10(x)
    }

    /// An RC low pass: its corner where 1 / (2 pi R C) puts it
    #[test]
    fn rc_low_pass() {
        let mut n = Network::new(3, 1, 2);
        n.add(1, 2, Part::R(1000.0));
        n.add(2, 0, Part::C(159.155e-9));
        let (re, im) = n.response(1000.0);
        assert!((db((re * re + im * im).sqrt()) + 3.01).abs() < 0.02);
        let mut filter = NetworkFilter::new(192000.0);
        filter.set(&n);
        assert!((db(filter.magnitude(1000.0)) + 3.01).abs() < 0.02, "{}", db(filter.magnitude(1000.0)));
    }

    /// A series RLC to ground after a resistor: a notch at its resonance, the filter as the analog response
    #[test]
    fn rlc_notch() {
        let mut n = Network::new(4, 1, 2);
        n.add(1, 2, Part::R(1000.0));
        n.add(2, 3, Part::L(0.1));
        let w = 2.0 * core::f64::consts::PI * 5000.0;
        n.add(3, 0, Part::C(1.0 / (w * w * 0.1)));
        let mut filter = NetworkFilter::new(192000.0);
        filter.set(&n);
        for f in [100.0, 2000.0, 4000.0, 6000.0, 15000.0] {
            let (re, im) = n.response(f);
            let a = (re * re + im * im).sqrt();
            assert!((db(filter.magnitude(f) / a.max(1e-9))).abs() < 0.3, "{f}: {a}");
        }
    }
}
