//! A small f64 biquad (RBJ cookbook, transposed direct form II) for the pickups' EQ and mount resonances.

use crate::numeric::flush64;
use core::f64::consts::PI;

/// One second-order section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Default for Biquad {
    fn default() -> Self {
        Self::identity()
    }
}

impl Biquad {
    /// Passes the signal unchanged.
    pub const fn identity() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: 0.0, z2: 0.0 }
    }

    fn set(&mut self, b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) {
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    fn guard(f: f64, rate: f64) -> f64 {
        f.clamp(1.0, 0.49 * rate)
    }

    /// Peaking EQ (negative `db` makes a notch). Keeps the state.
    pub fn set_peak(&mut self, f: f64, q: f64, db: f64, rate: f64) {
        let f = Self::guard(f, rate);
        let a = libm::pow(10.0, db / 40.0);
        let w = 2.0 * PI * f / rate;
        let alpha = libm::sin(w) / (2.0 * q.max(0.05));
        let c = libm::cos(w);
        self.set(1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a);
    }

    /// Low shelf of slope 1.
    pub fn set_low_shelf(&mut self, f: f64, db: f64, rate: f64) {
        let f = Self::guard(f, rate);
        let a = libm::pow(10.0, db / 40.0);
        let w = 2.0 * PI * f / rate;
        let (s, c) = (libm::sin(w), libm::cos(w));
        let alpha = s / 2.0 * libm::sqrt(2.0);
        let r = 2.0 * libm::sqrt(a) * alpha;
        self.set(
            a * ((a + 1.0) - (a - 1.0) * c + r),
            2.0 * a * ((a - 1.0) - (a + 1.0) * c),
            a * ((a + 1.0) - (a - 1.0) * c - r),
            (a + 1.0) + (a - 1.0) * c + r,
            -2.0 * ((a - 1.0) + (a + 1.0) * c),
            (a + 1.0) + (a - 1.0) * c - r,
        );
    }

    /// High shelf of slope 1.
    pub fn set_high_shelf(&mut self, f: f64, db: f64, rate: f64) {
        let f = Self::guard(f, rate);
        let a = libm::pow(10.0, db / 40.0);
        let w = 2.0 * PI * f / rate;
        let (s, c) = (libm::sin(w), libm::cos(w));
        let alpha = s / 2.0 * libm::sqrt(2.0);
        let r = 2.0 * libm::sqrt(a) * alpha;
        self.set(
            a * ((a + 1.0) + (a - 1.0) * c + r),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
            a * ((a + 1.0) + (a - 1.0) * c - r),
            (a + 1.0) - (a - 1.0) * c + r,
            2.0 * ((a - 1.0) - (a + 1.0) * c),
            (a + 1.0) - (a - 1.0) * c - r,
        );
    }

    /// Low-pass of quality `q`.
    pub fn set_low_pass(&mut self, f: f64, q: f64, rate: f64) {
        let f = Self::guard(f, rate);
        let w = 2.0 * PI * f / rate;
        let alpha = libm::sin(w) / (2.0 * q.max(0.05));
        let c = libm::cos(w);
        self.set((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha);
    }

    /// One sample.
    #[inline]
    pub fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        // the denormal guard of both states (a decaying tail must not sit in the subnormal range)
        self.z1 = flush64(self.z1);
        self.z2 = flush64(self.z2);
        y
    }

    /// Silence the state.
    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    /// Magnitude of the response at `f` (for tests).
    pub fn magnitude(&self, f: f64, rate: f64) -> f64 {
        let w = 2.0 * PI * f / rate;
        let (c1, s1, c2, s2) = (libm::cos(w), libm::sin(w), libm::cos(2.0 * w), libm::sin(2.0 * w));
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        libm::sqrt((nr * nr + ni * ni) / (dr * dr + di * di))
    }
}
