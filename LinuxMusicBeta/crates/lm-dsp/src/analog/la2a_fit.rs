//! The LA-2A's equations' measured parts, from its reference circuits (made by `tests/la2a_fit.rs` with `LM_FIT=1`:
//! do not edit).

use super::sections::Section;

/// The input transformer's source resistance, as the attenuator sees it
pub const SOURCE_OHMS: f64 = 11634.5;
/// Its EMF per input volt
pub const EMF_PER_VOLT: f64 = 10.016179;
/// The amplifier's gain from the GAIN pot's wiper (at 1 kHz)
pub const AMP_GAIN: f64 = 38.487926;
/// The audio path's response (the transformers', the amplifier's), 0 dB at 1 kHz
pub static AMP: [Section; 3] = [
    Section { gain_db: -1.01358, fz: 833.6930, qz: 0.094338, fp: 551.2350, qp: 0.059355 },
    Section { gain_db: 3.31266, fz: 456.3066, qz: 0.074615, fp: 706.6590, qp: 0.117379 },
    Section { gain_db: -3.21694, fz: 2031.4027, qz: 0.050000, fp: 1862.7018, qp: 0.052478 },
];
/// The sidechain's, from the wiper to V3's plates
pub static SIDE: [Section; 2] = [
    Section { gain_db: 30.79071, fz: 1493.2601, qz: 0.292637, fp: 1603.3805, qp: 0.131598 },
    Section { gain_db: 3.00715, fz: 1295.1929, qz: 0.327167, fp: 1393.5356, qp: 0.373750 },
];
/// From V3's plates to V4's
pub static PLATE: [Section; 2] = [
    Section { gain_db: 29.88727, fz: 5785.9175, qz: 0.050000, fp: 52.7597, qp: 0.168124 },
    Section { gain_db: -23.68434, fz: 56.8001, qz: 0.061801, fp: 2823.8230, qp: 0.290694 },
];
/// V4's swing: a soft clip of its plate's voltage (V up, V down, its order), fitted to the panel's light and then
/// to the reduction in the loop
pub const SWING_UP: f64 = 231.60;
pub const SWING_DOWN: f64 = 125.03;
pub const SWING_ORDER: f64 = 2.43;
