//! The synthetic signal of the Juicy units' pictures: a drum loop (a kick every half second over a body) through the
//! units' own laws (the compressor's static curve from `juicy_core`, the limiter's ceiling), so the frames the faces
//! draw are the ones a real limiting unit publishes, in the plugins' layouts (see their module docs).

use lm_plugins_effects::juicy_core::Static;

/// The frames of the limiter's screen: `seconds` of history, one frame each `step` seconds, oldest first, with their
/// ages (ms, from the newest). The plugin's values: input and output peaks (linear), the RMS level, the reductions
/// (dB), the gate's lowest gain, the shown parameters, and the gain reduction envelope
pub fn limiter_history(seconds: f64, step: f64) -> Vec<(f32, Vec<f32>)> {
    let end = 3.0;
    let n = (seconds / step) as usize;
    (0..n)
        .map(|i| {
            let t = end - (n - 1 - i) as f64 * step;
            let age = ((end - t) * 1000.0) as f32;
            (age, limiter_frame(t))
        })
        .collect()
}

/// One limiter frame at time `t` (seconds)
pub fn limiter_frame(t: f64) -> Vec<f32> {
    let law = |t: f64| {
        let pk = drum_peak_db(t);
        let comp = Static { thresh: -14.0, s: 0.75, width: 6.0, vintage: false };
        let comp_gr = comp.gr(pk).max(0.0);
        let out_pre = pk + 6.0 - comp_gr;
        let ceil = -0.3;
        let out = out_pre.min(ceil);
        (pk, comp_gr, out_pre - out, out)
    };
    let (pk, comp_gr, lim_gr, out) = law(t);
    let mut v = vec![0.0f32; 36];
    let lin = |db: f64| 10f64.powf(db / 20.0) as f32;
    v[0] = lin(pk);
    v[1] = lin(pk - 0.6);
    v[2] = lin(out);
    v[3] = lin(out - 0.5);
    v[4] = (pk - 7.0) as f32;
    v[5] = comp_gr as f32;
    v[6] = lim_gr as f32;
    v[7] = -80.0;
    v[8] = -14.0;
    v[9] = 4.0;
    v[10] = 6.0;
    v[11] = 6.0;
    v[12] = -0.3;
    v[13] = 0.0;
    // the reduction envelope: the largest reduction of the last 16 short frames, oldest first
    for (k, e) in v[14..30].iter_mut().enumerate() {
        let back = (15 - k) as f64 * 0.005;
        let (_, c, l, _) = law(t - back);
        *e = (c + l) as f32;
    }
    v
}

/// The input's level (dBFS) of the drum loop at `t` seconds: a kick every half second, decaying, over a body that
/// swells, so the compressor works on the kicks and the limiter catches the loudest of them
fn drum_peak_db(t: f64) -> f64 {
    let beat = t.rem_euclid(0.5);
    let kick = (-beat / 0.06).exp();
    -16.0 + 17.0 * kick + 2.5 * (2.0 * std::f64::consts::PI * 1.7 * t).sin()
}

/// The frames of the compressor's screen (its layout: the peaks, the reductions, the shown parameters, the type's
/// index), the same signal through the compressor at +3 dB of gain and its fixed 0 dBFS limiter
pub fn compressor_history(seconds: f64, step: f64) -> Vec<(f32, Vec<f32>)> {
    let end = 3.0;
    let n = (seconds / step) as usize;
    (0..n)
        .map(|i| {
            let t = end - (n - 1 - i) as f64 * step;
            let age = ((end - t) * 1000.0) as f32;
            (age, compressor_frame(t))
        })
        .collect()
}

/// One compressor frame at time `t` (seconds)
pub fn compressor_frame(t: f64) -> Vec<f32> {
    let pk = drum_peak_db(t);
    let comp = Static { thresh: -18.0, s: 0.6, width: 6.0, vintage: false };
    let comp_gr = comp.gr(pk).max(0.0);
    let out_pre = pk + 3.0 - comp_gr;
    let lim_gr = (out_pre - 0.0).max(0.0);
    let out = out_pre.min(0.0);
    let lin = |db: f64| 10f64.powf(db / 20.0) as f32;
    let mut v = vec![0.0f32; 16];
    v[0] = lin(pk);
    v[1] = lin(pk - 0.6);
    v[2] = lin(out);
    v[3] = lin(out - 0.5);
    v[4] = comp_gr as f32;
    v[5] = lim_gr as f32;
    v[6] = -18.0;
    v[7] = 2.5;
    v[8] = 6.0;
    v[9] = 3.0;
    v[10] = 0.0;
    v
}

/// The values of a face's picture at work (the plugin's parameters as a unit runs with them, the loop's setting): the
/// key's value, or `None` for the range's 80 % of the others
pub fn work_value(plugin: &str, key: &str) -> Option<f64> {
    match (plugin, key) {
        ("juicy-limiter", "compThresh") => Some(-14.0),
        ("juicy-limiter", "compRatio") => Some(4.0),
        ("juicy-limiter", "compKnee") => Some(25.0),
        ("juicy-limiter", "compAttack") => Some(5.0),
        ("juicy-limiter", "compRelease") => Some(100.0),
        ("juicy-limiter", "compSustain") => Some(1.0),
        ("juicy-limiter", "compCurve") => Some(1.0),
        ("juicy-limiter", "gain") => Some(6.0),
        ("juicy-limiter", "ceil") => Some(-0.3),
        ("juicy-limiter", "limitAttack") => Some(2.0),
        ("juicy-limiter", "limitRelease") => Some(100.0),
        ("juicy-limiter", "limitSustain") => Some(1.0),
        ("juicy-limiter", "limitCurve") => Some(4.0),
        ("juicy-limiter", "sat") => Some(0.0),
        ("juicy-limiter", "gateGain") => Some(100.0),
        ("juicy-limiter", "gateThresh") => Some(-60.0),
        ("juicy-limiter", "gateRelease") => Some(100.0),
        ("juicy-limiter", "safety") => Some(0.0),
        ("juicy-limiter", "truePeak") => Some(1.0),
        ("juicy-compressor", "thresh") => Some(-18.0),
        ("juicy-compressor", "ratio") => Some(2.5),
        ("juicy-compressor", "gain") => Some(3.0),
        ("juicy-compressor", "attack") => Some(5.0),
        ("juicy-compressor", "release") => Some(200.0),
        _ => None,
    }
}
