//! The half-band coefficients of the oversampler for every valid rate are bit-identical to what the code gave before
//! the guard against rates whose passband is at or above Nyquist (the guard changes only the invalid ones): `old` is
//! the previous algorithm, verbatim.

use lm_dsp::math::{cos, pow, sin, tan};
use lm_dsp::oversampling::half_band_coefficients;

const PI: f64 = std::f64::consts::PI;

mod old {
    use super::*;

    pub fn half_band_coefficients(coefficients: &mut [f64], transition: f64) {
        let (k, q) = transition_parameters(transition);
        let order = coefficients.len() as i32 * 2 + 1;
        for (index, c) in coefficients.iter_mut().enumerate() {
            *c = coefficient(index as i32, k, q, order);
        }
    }

    fn transition_parameters(transition: f64) -> (f64, f64) {
        let mut k = tan((1.0 - transition * 2.0) * PI / 4.0);
        k *= k;
        let kksqrt = pow(1.0 - k * k, 0.25);
        let e = 0.5 * (1.0 - kksqrt) / (1.0 + kksqrt);
        let e2 = e * e;
        let e4 = e2 * e2;
        let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
        (k, q)
    }

    /// x^n by squaring, as HIIR's `ipowp`
    fn ipowp(mut x: f64, mut n: i64) -> f64 {
        let mut z = 1.0;
        while n != 0 {
            if n & 1 != 0 {
                z *= x;
            }
            n >>= 1;
            x *= x;
        }
        z
    }

    fn coefficient(index: i32, k: f64, q: f64, order: i32) -> f64 {
        let c = index + 1;
        let num = accumulated_numerator(q, order, c) * pow(q, 0.25);
        let den = accumulated_denominator(q, order, c) + 0.5;
        let ww = num / den;
        let wwsq = ww * ww;
        let x = ((1.0 - wwsq * k) * (1.0 - wwsq / k)).sqrt() / (1.0 + wwsq);
        (1.0 - x) / (1.0 + x)
    }

    fn accumulated_numerator(q: f64, order: i32, c: i32) -> f64 {
        let mut i: i64 = 0;
        let mut j = 1.0;
        let mut acc = 0.0;
        loop {
            let mut q_ii1 = ipowp(q, i * (i + 1));
            q_ii1 *= sin(f64::from((i as i32 * 2 + 1) * c) * PI / f64::from(order)) * j;
            acc += q_ii1;
            j = -j;
            i += 1;
            if q_ii1.abs() <= 1e-100 {
                break;
            }
        }
        acc
    }

    fn accumulated_denominator(q: f64, order: i32, c: i32) -> f64 {
        let mut i: i64 = 1;
        let mut j = -1.0;
        let mut acc = 0.0;
        loop {
            let mut q_i2 = ipowp(q, i * i);
            q_i2 *= cos(f64::from(i as i32 * 2 * c) * PI / f64::from(order)) * j;
            acc += q_i2;
            j = -j;
            i += 1;
            if q_i2.abs() <= 1e-100 {
                break;
            }
        }
        acc
    }

}

#[test]
fn valid_rates_give_the_same_coefficients_bit_for_bit() {
    for rate in [22_050.0f32, 32_000.0, 44_100.0, 48_000.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0, 384_000.0, 768_000.0] {
        for passband in [19_600.0f32, 18_000.0, 15_000.0, 10_000.0] {
            if passband >= rate * 0.5 {
                continue;
            }
            let mut transition = 0.5 - passband / rate;
            for n in [8usize, 4, 2, 2, 2] {
                let (mut a, mut b) = (vec![0.0; n], vec![0.0; n]);
                old::half_band_coefficients(&mut a, f64::from(transition));
                half_band_coefficients(&mut b, f64::from(transition));
                assert_eq!(
                    a.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                    b.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                    "rate {rate} passband {passband} n {n}"
                );
                transition = (transition + 0.5) * 0.5;
            }
        }
    }
}

#[test]
fn a_passband_above_nyquist_terminates_with_finite_coefficients() {
    for rate in [1.0f32, 8000.0, 16_000.0, 39_000.0] {
        let mut c = [0.0; 8];
        half_band_coefficients(&mut c, f64::from(0.5 - 19_600.0 / rate));
        assert!(c.iter().all(|x| x.is_finite()), "rate {rate}");
    }
    let mut c = [0.0; 4];
    half_band_coefficients(&mut c, f64::NAN);
    assert!(c.iter().all(|x| x.is_finite()));
}
