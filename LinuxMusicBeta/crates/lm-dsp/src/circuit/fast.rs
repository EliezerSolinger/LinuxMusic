//! What the devices evaluate many times a sample, written for speed: exp and ln accurate to a few ulps (range
//! reduction and polynomials, the same on every platform), and a dot product the compiler vectorizes.

const LN2_HI: f64 = 6.931_471_803_691_238_164_90e-1;
const LN2_LO: f64 = 1.908_214_929_270_587_700_02e-10;
const LOG2_E: f64 = core::f64::consts::LOG2_E;

/// e^x, within a few ulps; 0 below -745, infinity above 709
#[inline]
pub fn exp(x: f64) -> f64 {
    if x > 709.0 {
        return f64::INFINITY;
    }
    if x < -745.0 {
        return 0.0;
    }
    // x = k ln 2 + r, |r| <= ln 2 / 2
    let k = (x * LOG2_E).round();
    let r = (x - k * LN2_HI) - k * LN2_LO;
    // e^r: its Taylor series to r^13 (|r| < 0.347: the next term is under 1e-17)
    let mut p = 1.0 / 6_227_020_800.0;
    for d in [479_001_600.0, 39_916_800.0, 3_628_800.0, 362_880.0, 40_320.0, 5_040.0, 720.0, 120.0, 24.0, 6.0, 2.0] {
        p = p * r + 1.0 / d;
    }
    let e = (p * r + 1.0) * r + 1.0;
    // Times 2^k, in two halves so that subnormals come out right
    let k = k as i64;
    let half = k / 2;
    e * f64::from_bits(((1023 + half) as u64) << 52) * f64::from_bits(((1023 + k - half) as u64) << 52)
}

/// ln x for x > 0, within a few ulps; -infinity at 0, NaN below
#[inline]
pub fn ln(x: f64) -> f64 {
    if x.is_nan() || x <= 0.0 || x == f64::INFINITY {
        return if x == 0.0 {
            f64::NEG_INFINITY
        } else if x == f64::INFINITY {
            x
        } else {
            f64::NAN
        };
    }
    let (mut bits, mut shift) = (x.to_bits(), 0i64);
    if bits >> 52 == 0 {
        // Subnormal: scale up first
        bits = (x * f64::from_bits(((1023 + 54) as u64) << 52)).to_bits();
        shift = -54;
    }
    let mut e = ((bits >> 52) as i64) - 1023 + shift;
    let mut m = f64::from_bits((bits & ((1u64 << 52) - 1)) | (1023u64 << 52));
    if m > core::f64::consts::SQRT_2 {
        m /= 2.0;
        e += 1;
    }
    // ln m = 2 atanh(s), s = (m - 1) / (m + 1), |s| < 0.172
    let s = (m - 1.0) / (m + 1.0);
    let s2 = s * s;
    let mut p = 1.0 / 23.0;
    for d in [21.0, 19.0, 17.0, 15.0, 13.0, 11.0, 9.0, 7.0, 5.0, 3.0] {
        p = p * s2 + 1.0 / d;
    }
    let ln_m = 2.0 * s * (p * s2 + 1.0);
    let e = e as f64;
    e * LN2_HI + (e * LN2_LO + ln_m)
}

/// x^y for x > 0
#[inline]
pub fn pow(x: f64, y: f64) -> f64 {
    exp(y * ln(x))
}

/// ln(1 + e^x), without overflow
#[inline]
pub fn softplus(x: f64) -> f64 {
    if x > 36.0 {
        x
    } else if x < -36.0 {
        exp(x)
    } else {
        let e = exp(x);
        // ln(1 + e), accurate where e is small too
        let u = 1.0 + e;
        ln(u) - ((u - 1.0) - e) / u
    }
}

/// The logistic function, the derivative of [`softplus`]
#[inline]
pub fn logistic(x: f64) -> f64 {
    1.0 / (1.0 + exp(-x))
}

/// a . b, over the shorter length, in four lanes
#[inline]
pub fn dot(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    let (a, b) = (&a[..n], &b[..n]);
    let mut lanes = [0.0f64; 4];
    let (ac, ar) = a.as_chunks::<4>();
    let (bc, br) = b.as_chunks::<4>();
    for (x, y) in ac.iter().zip(bc) {
        for l in 0..4 {
            lanes[l] += x[l] * y[l];
        }
    }
    let mut sum = (lanes[0] + lanes[2]) + (lanes[1] + lanes[3]);
    for (x, y) in ar.iter().zip(br) {
        sum += x * y;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ulps(a: f64, b: f64) -> f64 {
        ((a - b) / b).abs() / f64::EPSILON
    }

    #[test]
    fn exp_and_ln_are_within_a_few_ulps() {
        let mut worst = (0.0f64, 0.0f64);
        let mut x = -700.0;
        while x < 700.0 {
            worst.0 = worst.0.max(ulps(exp(x), crate::math::exp(x)));
            x += 0.0137;
        }
        let mut x = 1e-300;
        while x < 1e300 {
            worst.1 =
                worst.1.max((ln(x) - crate::math::log(x)).abs() / crate::math::log(x).abs().max(1.0) / f64::EPSILON);
            x *= 1.0173;
        }
        assert!(worst.0 < 4.0 && worst.1 < 4.0, "{worst:?}");
        assert_eq!(exp(-800.0), 0.0);
        assert!(ln(0.0) == f64::NEG_INFINITY && ln(-1.0).is_nan());
        assert!(ulps(ln(5e-310), crate::math::log(5e-310)) < 4.0);
        assert!(ulps(softplus(-30.0), crate::math::log1p(crate::math::exp(-30.0))) < 4.0);
        assert!(ulps(softplus(0.3), crate::math::log1p(crate::math::exp(0.3))) < 4.0);
    }

    #[test]
    fn dot_products() {
        let a: Vec<f64> = (0..11).map(f64::from).collect();
        assert_eq!(dot(&a, &a), 385.0);
    }
}
