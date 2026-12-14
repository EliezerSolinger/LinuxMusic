//! Cheap closed forms and tables for the dynamics units' soft clips (no power, exponential or logarithm per sample):
//! x / (1 + |x / v|^n)^(1/n) by square roots for n = 4, 6 and 8, and as a table for any order.

/// x / (1 + (x / v)^4)^(1/4), by multiplications and square roots
#[inline]
pub fn clip4(x: f64, v: f64) -> f64 {
    let r = x / v;
    let r2 = r * r;
    x / (1.0 + r2 * r2).sqrt().sqrt()
}

/// x / (1 + (x / v)^6)^(1/6): a square root and a cube root
#[inline]
pub fn clip6(x: f64, v: f64) -> f64 {
    let r = x / v;
    let r2 = r * r;
    x / libm::cbrt((1.0 + r2 * r2 * r2).sqrt())
}

/// x / (1 + (x / v)^8)^(1/8), by multiplications and square roots
#[inline]
pub fn clip8(x: f64, v: f64) -> f64 {
    let r = x / v;
    let r2 = r * r;
    let r4 = r2 * r2;
    x / (1.0 + r4 * r4).sqrt().sqrt().sqrt()
}

/// A soft clip x / (1 + |x / v|^n)^(1/n) as a table: v x / (1 + |x / v|^n)^(1/n) is v phi(x / v), phi(s) = s (1 +
/// s^n)^(-1/n), odd, with its slope (1 + s^n)^(-1/n - 1) explicit: a cubic Hermite interpolation on a grid that is
/// geometric (128 nodes to the octave, found from the float's own bits: no search, no logarithm, no power), 2^-16 to
/// 2^16 (below, phi is s to 1e-12; above, 1 to 1e-12). The relative error is under 2e-9
#[derive(Clone, Debug)]
pub struct DriveClip {
    /// (phi, phi') at the nodes
    nodes: Vec<[f64; 2]>,
}

impl DriveClip {
    const SUB: u32 = 7;
    const OCTAVES: i32 = 16;

    /// The table of order @p order (allocates: never on the audio thread)
    pub fn new(order: f64) -> Self {
        let count = 2 * Self::OCTAVES as usize * (1usize << Self::SUB) + 1;
        let mut t = Self { nodes: vec![[0.0; 2]; count] };
        t.refill(order);
        t
    }

    /// The table for @p order, overwritten in place (no allocation)
    pub fn refill(&mut self, order: f64) {
        let first = ((1023 - Self::OCTAVES) as u64) << Self::SUB;
        for (k, n) in self.nodes.iter_mut().enumerate() {
            let s = f64::from_bits((first + k as u64) << (52 - Self::SUB));
            let t = crate::math::pow(s, order);
            *n = [s * crate::math::pow(1.0 + t, -1.0 / order), crate::math::pow(1.0 + t, -1.0 / order - 1.0)];
        }
    }

    /// v phi(x / v)
    #[inline]
    pub fn clip(&self, x: f64, v: f64) -> f64 {
        let s = (x / v).abs();
        let low = f64::from_bits(((1023 - Self::OCTAVES) as u64) << 52);
        let high = f64::from_bits(((1023 + Self::OCTAVES) as u64) << 52);
        if s < low || s.is_nan() {
            return x;
        }
        if s >= high {
            return v.copysign(x) * 1.0;
        }
        let bits = s.to_bits();
        let k = (bits >> (52 - Self::SUB)) as usize - (((1023 - Self::OCTAVES) as usize) << Self::SUB);
        let node = f64::from_bits(bits & !((1u64 << (52 - Self::SUB)) - 1));
        let octave = f64::from_bits(bits & (0x7ffu64 << 52));
        // (the octave's power of two, exactly, and its inverse)
        let inverse = f64::from_bits(((2046 << 52) - (bits & (0x7ffu64 << 52))) & (0x7ffu64 << 52));
        let h = octave * (1.0 / (1u32 << Self::SUB) as f64);
        let t = (s - node) * inverse * (1u32 << Self::SUB) as f64;
        let (a, b) = (self.nodes[k], self.nodes[k + 1]);
        let (t2, t3) = (t * t, t * t * t);
        let phi = (2.0 * t3 - 3.0 * t2 + 1.0) * a[0]
            + (t3 - 2.0 * t2 + t) * h * a[1]
            + (-2.0 * t3 + 3.0 * t2) * b[0]
            + (t3 - t2) * h * b[1];
        v.copysign(x) * phi
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact(x: f64, v: f64, n: f64) -> f64 {
        x * crate::math::exp(-crate::math::log(1.0 + crate::math::pow((x / v).abs(), n)) / n)
    }

    /// The closed forms and the table against the formula, over every decade of the argument and both signs
    #[test]
    fn clips_match_the_formula() {
        let v = 13.0;
        let table = DriveClip::new(3.668);
        let sharp = DriveClip::new(10.0);
        let mut worst = [0.0f64; 5];
        let mut x = 1e-6;
        while x < 1e5 {
            for sign in [1.0, -1.0] {
                let x = sign * x;
                let rel = |a: f64, b: f64| (a - b).abs() / b.abs();
                worst[0] = worst[0].max(rel(clip4(x, v), exact(x, v, 4.0)));
                worst[1] = worst[1].max(rel(clip6(x, v), exact(x, v, 6.0)));
                worst[2] = worst[2].max(rel(clip8(x, v), exact(x, v, 8.0)));
                worst[3] = worst[3].max(rel(table.clip(x, v), exact(x, v, 3.668)));
                worst[4] = worst[4].max(rel(sharp.clip(x, v), exact(x, v, 10.0)));
            }
            x *= 1.0137;
        }
        assert!(worst[0] < 1e-13 && worst[1] < 1e-13 && worst[2] < 1e-13, "{worst:?}");
        assert!(worst[3] < 5e-9 && worst[4] < 5e-9, "{worst:?}");
        assert_eq!(table.clip(0.0, v), 0.0);
        assert!(table.clip(f64::NAN, v).is_nan());
    }
}
