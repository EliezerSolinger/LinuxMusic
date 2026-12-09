//! The 6G15 driver's equations' measured parts, from its reference circuit (made by `tests/fender6g15_fit.rs`
//! with `LM_FIT=1`: do not edit).

/// At each DWELL position (0 to 1 by 0.1): the gain (the coil's amperes per input volt, in the band), the two
/// high-passes' corners (Hz), the second-order low-pass's corner (Hz) and Q
pub const DRIVER: [(f64, f64, f64, f64, f64); 11] = [
    (3.571383e-5, 170.536, 170.580, 12092.94, 1.36),
    (6.158849e-2, 170.552, 170.562, 12074.69, 1.35),
    (1.571609e-1, 170.541, 170.570, 12046.90, 1.35),
    (3.054612e-1, 170.546, 170.557, 12005.61, 1.34),
    (5.355828e-1, 170.515, 170.578, 11944.76, 1.32),
    (8.926551e-1, 170.473, 170.609, 11858.86, 1.30),
    (1.446666e0, 170.489, 170.580, 11743.97, 1.27),
    (2.306158e0, 170.515, 170.539, 11606.62, 1.24),
    (3.639348e0, 170.528, 170.518, 11482.08, 1.21),
    (5.705970e0, 170.468, 170.565, 11485.06, 1.20),
    (8.913419e0, 170.606, 170.620, 11989.50, 1.30),
];
/// The power tube's ceiling (A of the coil's current: y = A tanh(g x / A))
pub const SATURATION: f64 = 0.807546;
