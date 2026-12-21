//! Gamma correction ratios for subpixel text, as in `vendor/gpui-pre/src/platform.rs`
//! (`get_gamma_correction_ratios`, adapted from the Windows Terminal dwrite port).
//!
//! It stays in the core because it is pure math: a 13-row table, a rounding and a clamp, no GL and no
//! framework type. The renderer only uploads the four floats as the `u_gamma_ratios` uniform (backend, F3).

/// Table rows for gamma 1.0, 1.1, ..., 2.2. Each row is four ratios before the `NORM` scaling.
const GAMMA_INCORRECT_TARGET_RATIOS: [[f32; 4]; 13] = [
    [0.0000 / 4.0, 0.0000 / 4.0, 0.0000 / 4.0, 0.0000 / 4.0], // gamma = 1.0
    [0.0166 / 4.0, -0.0807 / 4.0, 0.2227 / 4.0, -0.0751 / 4.0], // gamma = 1.1
    [0.0350 / 4.0, -0.1760 / 4.0, 0.4325 / 4.0, -0.1370 / 4.0], // gamma = 1.2
    [0.0543 / 4.0, -0.2821 / 4.0, 0.6302 / 4.0, -0.1876 / 4.0], // gamma = 1.3
    [0.0739 / 4.0, -0.3963 / 4.0, 0.8167 / 4.0, -0.2287 / 4.0], // gamma = 1.4
    [0.0933 / 4.0, -0.5161 / 4.0, 0.9926 / 4.0, -0.2616 / 4.0], // gamma = 1.5
    [0.1121 / 4.0, -0.6395 / 4.0, 1.1588 / 4.0, -0.2877 / 4.0], // gamma = 1.6
    [0.1300 / 4.0, -0.7649 / 4.0, 1.3159 / 4.0, -0.3080 / 4.0], // gamma = 1.7
    [0.1469 / 4.0, -0.8911 / 4.0, 1.4644 / 4.0, -0.3234 / 4.0], // gamma = 1.8
    [0.1627 / 4.0, -1.0170 / 4.0, 1.6051 / 4.0, -0.3347 / 4.0], // gamma = 1.9
    [0.1773 / 4.0, -1.1420 / 4.0, 1.7385 / 4.0, -0.3426 / 4.0], // gamma = 2.0
    [0.1908 / 4.0, -1.2652 / 4.0, 1.8650 / 4.0, -0.3476 / 4.0], // gamma = 2.1
    [0.2031 / 4.0, -1.3864 / 4.0, 1.9851 / 4.0, -0.3501 / 4.0], // gamma = 2.2
];

/// Gamma correction ratios `[r0, r1, r2, r3]` for `gamma`. The gamma is rounded to one decimal and
/// clamped to 1.0..=2.2 (out-of-range values use the nearest table row; NaN uses 1.0).
pub fn gamma_correction_ratios(gamma: f32) -> [f32; 4] {
    // Scale factors that turn the table values into the shader's units (channels of the 13/24 bit terms).
    const NORM13: f32 = ((0x10000 as f64) / (255.0 * 255.0) * 4.0) as f32;
    const NORM24: f32 = ((0x100 as f64) / (255.0) * 4.0) as f32;

    let index = ((gamma * 10.0).round() as usize).clamp(10, 22) - 10;
    let ratios = GAMMA_INCORRECT_TARGET_RATIOS[index];

    [ratios[0] * NORM13, ratios[1] * NORM24, ratios[2] * NORM13, ratios[3] * NORM24]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= 1e-6 * x.abs().max(1.0))
    }

    #[test]
    fn gamma_one_gives_zero_ratios() {
        assert_eq!(gamma_correction_ratios(1.0), [0.0; 4]);
    }

    #[test]
    fn out_of_range_gammas_clamp_to_the_table_ends() {
        assert_eq!(gamma_correction_ratios(0.0), gamma_correction_ratios(1.0));
        assert_eq!(gamma_correction_ratios(-3.0), gamma_correction_ratios(1.0));
        assert_eq!(gamma_correction_ratios(f32::NAN), gamma_correction_ratios(1.0));
        assert_eq!(gamma_correction_ratios(5.0), gamma_correction_ratios(2.2));
    }

    #[test]
    fn gamma_rounds_to_the_nearest_tenth() {
        assert_eq!(gamma_correction_ratios(1.84), gamma_correction_ratios(1.8));
        assert_eq!(gamma_correction_ratios(1.86), gamma_correction_ratios(1.9));
    }

    #[test]
    fn gamma_1_8_matches_the_table_row_with_the_norm_factors() {
        let norm13 = (65536.0_f64 / 65025.0 * 4.0) as f32;
        let norm24 = (256.0_f64 / 255.0 * 4.0) as f32;
        let expected = [0.1469 / 4.0 * norm13, -0.8911 / 4.0 * norm24, 1.4644 / 4.0 * norm13, -0.3234 / 4.0 * norm24];
        assert!(close(gamma_correction_ratios(1.8), expected), "{:?} vs {:?}", gamma_correction_ratios(1.8), expected);
    }

    #[test]
    fn ratios_have_the_expected_signs_for_non_linear_gamma() {
        let r = gamma_correction_ratios(2.2);
        assert!(r[0] > 0.0 && r[1] < 0.0 && r[2] > 0.0 && r[3] < 0.0);
    }
}
