//! The Pultec EQP-1A's equations' measured parts, from its reference circuit (made by
//! `tests/pultec_eqp1a_fit.rs` with `LM_FIT=1`: do not edit).

use super::sections::Section;

/// The amplifier's gain (the circuit's over the passive network's, at 1 kHz with the equalizer flat)
pub const AMP_GAIN: f64 = 17.387598;
/// The rest of the circuit's response (the transformers', the amplifier's), as one section
pub const BASE: Section = Section { gain_db: -0.2679, fz: 628.709, qz: 0.05005, fp: 608.790, qp: 0.05000 };
/// The amplifier's soft clip (fitted to the circuit's THD at 1 kHz, +20 to +30 dBu)
pub const CLIP_VOLTS: f64 = 65.0;
pub const CLIP_ORDER: f64 = 4.0;
