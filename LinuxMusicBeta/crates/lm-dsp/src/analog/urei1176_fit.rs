//! The 1176's equations' measured parts, from its reference circuits (made by `tests/urei1176_fit.rs` with
//! `LM_FIT=1`: do not edit).

use super::sections::Section;

/// T1's primary to the FET's drain, at rest (the input's network before it plays as its equations)
pub static DRAIN: [Section; 2] = [Section { gain_db: -8.89853, fz: 537.3265, qz: 0.050000, fp: 958.6069, qp: 0.098200 }, Section { gain_db: 4.51118, fz: 894.2336, qz: 0.105118, fp: 496.1923, qp: 0.054086 }];
/// The drain to the preamplifier's output
pub static PREAMP: [Section; 2] = [Section { gain_db: 26.11690, fz: 1000.7451, qz: 0.751052, fp: 1017.5768, qp: 0.733222 }, Section { gain_db: 0.11086, fz: 1011.7627, qz: 0.730570, fp: 995.0945, qp: 0.748529 }];
/// The output amplifier (OUTPUT's wiper to the line)
pub static OUTPUT: [Section; 2] = [Section { gain_db: 29.54121, fz: 600.1294, qz: 0.050000, fp: 589.0169, qp: 0.050000 }, Section { gain_db: -3.00317, fz: 2065.2364, qz: 0.063143, fp: 2401.4971, qp: 0.054504 }];
/// The preamplifier's output to the rectifiers' inputs, each ratio (4, 8, 12, 20, all)
pub static A2: [[Section; 2]; 5] = [[Section { gain_db: -42.35777, fz: 1210.7129, qz: 0.050221, fp: 12.1754, qp: 0.200104 }, Section { gain_db: 47.86126, fz: 31.8381, qz: 0.416611, fp: 1238.3452, qp: 0.050000 }], [Section { gain_db: 23.69745, fz: 78.0170, qz: 0.205890, fp: 18.1553, qp: 0.050000 }, Section { gain_db: -12.77708, fz: 13758.5007, qz: 0.196859, fp: 14156.1698, qp: 0.190964 }], [Section { gain_db: 10.51630, fz: 229.7113, qz: 0.073604, fp: 43.4298, qp: 0.050000 }, Section { gain_db: 3.37650, fz: 932.8555, qz: 0.497824, fp: 1766.4510, qp: 0.428858 }], [Section { gain_db: 22.53259, fz: 289.7008, qz: 0.087384, fp: 166.0526, qp: 0.050000 }, Section { gain_db: -3.94913, fz: 97.2685, qz: 0.246919, fp: 107.8615, qp: 0.270687 }], [Section { gain_db: 40.57587, fz: 113.1565, qz: 0.061720, fp: 114.9549, qp: 0.050000 }, Section { gain_db: -25.40508, fz: 192.2961, qz: 0.087177, fp: 87.9916, qp: 0.050000 }]];
pub static A3: [[Section; 2]; 5] = [[Section { gain_db: 10.27812, fz: 109.5070, qz: 0.155224, fp: 48.3220, qp: 0.069970 }, Section { gain_db: -4.40644, fz: 1773.6790, qz: 0.051945, fp: 1849.0568, qp: 0.050000 }], [Section { gain_db: 10.75792, fz: 184.8210, qz: 0.095816, fp: 921.6699, qp: 13.440113 }, Section { gain_db: -0.45815, fz: 921.8854, qz: 13.456089, fp: 96.4004, qp: 0.050000 }], [Section { gain_db: -1.14733, fz: 175.1361, qz: 0.108434, fp: 96.8835, qp: 0.050000 }, Section { gain_db: 14.98036, fz: 230.8585, qz: 0.123225, fp: 215.3018, qp: 0.137991 }], [Section { gain_db: 19.45790, fz: 329.3327, qz: 0.087441, fp: 342.0229, qp: 0.103450 }, Section { gain_db: -0.88916, fz: 318.0735, qz: 0.086457, fp: 211.7017, qp: 0.050000 }], [Section { gain_db: -4.95788, fz: 7426.6737, qz: 0.287644, fp: 118.5220, qp: 0.050000 }, Section { gain_db: 20.49330, fz: 169.3947, qz: 0.106925, fp: 6266.5485, qp: 0.234684 }]];
/// The rectifiers' bias and the control's rest (the "Q" bias node), each ratio
pub static BIAS: [f64; 5] = [-1.67514, -2.64603, -3.80283, -6.90141, -3.26092];
pub static REST: [f64; 5] = [-1.37908, -1.37910, -1.37910, -1.37910, -2.60041];
/// The gain reduction stage's law: the preamplifier's level against its level at the reference's rest, the control
/// from `LAW_FROM` by `LAW_STEP`
pub static LAW: [f64; 211] = [
    1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0,
    1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0,
    1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0,
    1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0,
    1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0,
    1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0,
    1.000000e0, 1.000000e0, 1.000000e0, 1.000000e0, 7.370049e-1, 5.125295e-1, 3.929027e-1, 3.185729e-1,
    2.679079e-1, 2.311582e-1, 2.032833e-1, 1.814147e-1, 1.637999e-1, 1.493078e-1, 1.371756e-1, 1.268703e-1,
    1.180082e-1, 1.103058e-1, 1.035496e-1, 9.757527e-2, 9.225452e-2, 8.748567e-2, 8.318707e-2, 7.929245e-2,
    7.574740e-2, 7.250689e-2, 6.953328e-2, 6.679492e-2, 6.426494e-2, 6.192043e-2, 5.974172e-2, 5.771182e-2,
    5.581598e-2, 5.404136e-2, 5.237669e-2, 5.081205e-2, 4.933869e-2, 4.794885e-2, 4.663563e-2, 4.539285e-2,
    4.421501e-2, 4.309713e-2, 4.203476e-2, 4.102385e-2, 4.006077e-2, 3.914219e-2, 3.826510e-2, 3.742674e-2,
    3.662462e-2, 3.585643e-2, 3.512006e-2, 3.441357e-2, 3.373518e-2, 3.308326e-2, 3.245627e-2, 3.185282e-2,
    3.127160e-2, 3.071141e-2, 3.017113e-2, 2.964971e-2, 2.914618e-2, 2.865965e-2, 2.818925e-2, 2.773421e-2,
    2.729378e-2, 2.686727e-2, 2.645403e-2, 2.605346e-2, 2.566497e-2, 2.528802e-2, 2.492212e-2, 2.456679e-2,
    2.422156e-2, 2.388603e-2, 2.355978e-2, 2.324244e-2, 2.293367e-2, 2.263312e-2, 2.234052e-2, 2.205562e-2,
    2.177827e-2, 2.150849e-2, 2.124662e-2, 2.099362e-2, 2.075158e-2, 2.052432e-2, 2.031744e-2, 2.013673e-2,
    1.998505e-2, 1.986080e-2, 1.975950e-2, 1.967616e-2, 1.960658e-2, 1.954751e-2, 1.949660e-2, 1.945209e-2,
    1.941271e-2, 1.937750e-2, 1.934572e-2, 1.931680e-2, 1.929031e-2, 1.926588e-2, 1.924325e-2, 1.922216e-2,
    1.920244e-2, 1.918392e-2, 1.916648e-2, 1.914999e-2, 1.913436e-2, 1.911950e-2, 1.910535e-2, 1.909185e-2,
    1.907893e-2, 1.906655e-2, 1.905466e-2, 1.904324e-2, 1.903223e-2, 1.902163e-2, 1.901139e-2, 1.900149e-2,
    1.899191e-2, 1.898263e-2, 1.897364e-2, 1.896491e-2, 1.895643e-2, 1.894818e-2, 1.894016e-2, 1.893235e-2,
    1.892474e-2, 1.891731e-2, 1.891007e-2, 1.890300e-2, 1.889610e-2, 1.888935e-2, 1.888274e-2, 1.887628e-2,
    1.886996e-2, 1.886377e-2, 1.885770e-2, 1.885175e-2, 1.884592e-2, 1.884019e-2, 1.883458e-2, 1.882906e-2,
    1.882364e-2, 1.881832e-2, 1.881309e-2, 1.880795e-2, 1.880289e-2, 1.879792e-2, 1.879302e-2, 1.878820e-2,
    1.878345e-2, 1.877878e-2, 1.877418e-2, 1.876964e-2, 1.876517e-2, 1.876076e-2, 1.875642e-2, 1.875213e-2,
    1.874790e-2, 1.874373e-2, 1.873961e-2,
];
/// The stages' swings: the preamplifier's (its rails'), the output's (fitted)
pub const PREAMP_SWING: f64 = 20.0;
pub const OUTPUT_SWING: f64 = 58.969;
pub const OUTPUT_ORDER: f64 = 3.668;
/// The FET's threshold and beta (the netlist's), the control's rest the "Q" bias leaves (for the meter)
pub const FET_THRESHOLD: f64 = -1.372000;
pub const FET_BETA: f64 = 1.125000e-3;
pub const CALIBRATED_REST: f64 = -1.379100;
/// The FET's drain curve: the drain's signal is its linear one over 1 plus these times `drain_basis`
pub static DRAIN_CURVE: [f64; 6] = [1.155789, 1.559864, -1.103269, 0.485447, -2.420982, 1.351758];
/// Each ratio's gain on the sidechain (4, 8, 12, 20, all), calibrated settled against the circuit
pub static RATIO_GAIN: [f64; 5] = [0.96990, 1.10092, 1.12631, 1.12858, 0.88567];
/// Calibrated in the loop against the circuit: the sidechain's gain, the diodes' resistance, ATTACK's scale, the
/// slow part's depth and time
pub const SIDECHAIN_GAIN: f64 = 0.46514;
pub const DIODE_OHMS: f64 = 55.79;
pub const ATTACK_SCALE: f64 = 0.5000;
pub const SLOW_DEPTH: f64 = 0.8776;
pub const SLOW_TIME: f64 = 1.3763;
