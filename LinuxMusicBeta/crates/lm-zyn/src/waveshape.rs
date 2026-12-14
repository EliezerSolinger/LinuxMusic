//! The 14 waveshaping functions of the oscillator (`WaveShapeSmps`), applied to one cycle before it becomes a
//! spectrum again. `drive` is the 0..127 parameter.

use libm::{asinf, atanf, expf, fabsf, floorf, powf, sinf};

/// Shapes `smps` (one cycle, about -1..1) in place; type 0 is "none"
pub fn wave_shape(smps: &mut [f32], kind: u8, drive: u8) {
    let mut ws = drive as f32 / 127.0;
    match kind {
        1 => {
            // arctangent
            ws = powf(10.0, ws * ws * 3.0) - 1.0 + 0.001;
            let d = atanf(ws);
            for s in smps {
                *s = atanf(*s * ws) / d;
            }
        }
        2 => {
            // asymmetric
            ws = ws * ws * 32.0 + 0.0001;
            let tmpv = if ws < 1.0 { sinf(ws) + 0.1 } else { 1.1 };
            for s in smps {
                *s = sinf(*s * (0.1 + ws - ws * *s)) / tmpv;
            }
        }
        3 => {
            // power
            ws = ws * ws * ws * 20.0 + 0.0001;
            for s in smps {
                *s *= ws;
                if fabsf(*s) < 1.0 {
                    *s = (*s - *s * *s * *s) * 3.0;
                    if ws < 1.0 {
                        *s /= ws;
                    }
                } else {
                    *s = 0.0;
                }
            }
        }
        4 => {
            // sine
            ws = ws * ws * ws * 32.0 + 0.0001;
            let tmpv = if ws < 1.57 { sinf(ws) } else { 1.0 };
            for s in smps {
                *s = sinf(*s * ws) / tmpv;
            }
        }
        5 => {
            // quantize
            ws = ws * ws + 0.000_001;
            for s in smps {
                *s = floorf(*s / ws + 0.5) * ws;
            }
        }
        6 => {
            // zigzag
            ws = ws * ws * ws * 32.0 + 0.0001;
            let tmpv = if ws < 1.0 { sinf(ws) } else { 1.0 };
            for s in smps {
                *s = asinf(sinf(*s * ws)) / tmpv;
            }
        }
        7 => {
            // limiter
            ws = powf(2.0, -ws * ws * 8.0);
            for s in smps {
                if fabsf(*s) > ws {
                    *s = if *s >= 0.0 { 1.0 } else { -1.0 };
                } else {
                    *s /= ws;
                }
            }
        }
        8 => {
            // upper limiter
            ws = powf(2.0, -ws * ws * 8.0);
            for s in smps {
                if *s > ws {
                    *s = ws;
                }
                *s *= 2.0;
            }
        }
        9 => {
            // lower limiter
            ws = powf(2.0, -ws * ws * 8.0);
            for s in smps {
                if *s < -ws {
                    *s = -ws;
                }
                *s *= 2.0;
            }
        }
        10 => {
            // inverse limiter
            ws = (powf(2.0, ws * 6.0) - 1.0) / powf(2.0, 6.0);
            for s in smps {
                let t = *s;
                *s = if fabsf(t) > ws {
                    if t >= 0.0 { t - ws } else { t + ws }
                } else {
                    0.0
                };
            }
        }
        11 => {
            // clip (a wrap-around, in fact: the original's name)
            ws = powf(5.0, ws * ws) - 1.0;
            for s in smps {
                let v = *s * (ws + 0.5) * 0.9999;
                *s = v - floorf(0.5 + v);
            }
        }
        12 => {
            // asym 2
            ws = ws * ws * ws * 30.0 + 0.001;
            let tmpv = if ws < 0.3 { ws } else { 1.0 };
            for s in smps {
                let t = *s * ws;
                *s = if t > -2.0 && t < 1.0 { t * (1.0 - t) * (t + 2.0) / tmpv } else { 0.0 };
            }
        }
        13 => {
            // pow 2
            ws = ws * ws * ws * 32.0 + 0.0001;
            let tmpv = if ws < 1.0 { ws * (1.0 + ws) / 2.0 } else { 1.0 };
            for s in smps {
                let t = *s * ws;
                *s = if t > -1.0 && t < 1.618_034 {
                    t * (1.0 - t) / tmpv
                } else if t > 0.0 {
                    -1.0
                } else {
                    -2.0
                };
            }
        }
        14 => {
            // sigmoid
            ws = powf(ws, 5.0) * 80.0 + 0.0001;
            let tmpv = if ws > 10.0 { 0.5 } else { 0.5 - 1.0 / (expf(ws) + 1.0) };
            for s in smps {
                let t = (*s * ws).clamp(-10.0, 10.0);
                *s = (0.5 - 1.0 / (expf(t) + 1.0)) / tmpv;
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(n: usize) -> Vec<f32> {
        (0..n).map(|i| sinf(2.0 * core::f32::consts::PI * i as f32 / n as f32)).collect()
    }

    #[test]
    fn none_is_identity_and_all_are_finite() {
        let x = sine(256);
        let mut y = x.clone();
        wave_shape(&mut y, 0, 100);
        assert_eq!(x, y);
        for kind in 1..=14u8 {
            for drive in [0u8, 1, 32, 64, 100, 127] {
                let mut y = x.clone();
                wave_shape(&mut y, kind, drive);
                assert!(y.iter().all(|v| v.is_finite()), "kind {kind} drive {drive}");
            }
        }
    }

    #[test]
    fn arctangent_normalises_and_saturates() {
        let mut y = sine(256);
        wave_shape(&mut y, 1, 127);
        let peak = y.iter().cloned().fold(0.0f32, f32::max);
        assert!((peak - 1.0).abs() < 0.01);
        assert!(y[10] > 0.95);
        // a light drive stays almost linear
        let mut z = sine(256);
        wave_shape(&mut z, 1, 0);
        for (a, b) in z.iter().zip(&sine(256)) {
            assert!((a - b).abs() < 0.01);
        }
    }

    #[test]
    fn limiter_quantize_and_clip() {
        let mut y = sine(256);
        wave_shape(&mut y, 7, 127); // ws = 2^-8: clips to +-1 nearly everywhere
        assert!(y.iter().filter(|v| v.abs() > 0.999).count() > 240);
        let mut q = sine(256);
        wave_shape(&mut q, 5, 64);
        let mut levels: Vec<i32> = q.iter().map(|v| (v * 1000.0).round() as i32).collect();
        levels.sort_unstable();
        levels.dedup();
        assert!(levels.len() < 12, "{}", levels.len());
        let mut u = sine(256);
        wave_shape(&mut u, 8, 127);
        assert!(u.iter().cloned().fold(0.0f32, f32::max) < 0.02);
        assert!(u.iter().cloned().fold(0.0f32, f32::min) < -1.9);
    }
}
