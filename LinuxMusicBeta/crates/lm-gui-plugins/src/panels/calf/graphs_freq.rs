//! The frequency responses Calf draws from the parameters: the equalizers (the summed curve and, with Individual
//! Graphs, each band's), the filter, the envelope filter's range, the de-esser, the emphasis curves, the transient
//! designer's band and the multi spread's two curves.

use std::f64::consts::PI;

use super::graphs::{Env, GRAPH_DEFAULT, Scene, freq_grid};
use super::graphs_dsp::{Bq, cascade_gain, filter_module};
use super::reg::{GraphKind, Wd};
use crate::spec::SurfaceCx;

pub fn hook(unit: &str, param: &str) -> Option<GraphKind> {
    Some(GraphKind(match (unit, param) {
        ("eq5" | "eq8" | "eq12", "ls_freq") => equalizer,
        ("filter", "freq") => filter,
        ("envelopefilter", "res") => envelope_filter,
        ("filterclavier", "mode") => filterclavier,
        ("deesser", "f1_freq") => deesser,
        ("emphasis", _) => emphasis,
        ("transientdesigner", "hipass") => transient_band,
        ("multispread", "amount0") => multispread_left,
        ("multispread", "amount1") => multispread_right,
        _ => return None,
    }))
}

// ---- the equalizers -----------------------------------------------------------------------------------------------

/// One filter of an equalizer: its sections and how many of them (the 12, 24 and 36 dB/oct passes cascade 1 to 3)
struct Band {
    bq: Bq,
    order: usize,
}

/// `equalizerNband_audio_module`: the active filters, as `params_changed` sets them (the high-pass, the low-pass, the
/// shelves and the peaks), in the order Calf draws the individual curves: the peaks, the low shelf, the high shelf, the
/// high-pass, the low-pass
fn eq_bands(e: &Env<'_>) -> Vec<Band> {
    let sr = e.sr();
    let srf = sr as f32;
    let mut out = Vec::new();
    for i in 1.. {
        let key = format!("p{i}_freq");
        if e.d.unit.param(&key).is_none() {
            break;
        }
        if e.on(&format!("p{i}_active")) {
            let bq = Bq::peak_rbj(
                f64::from(e.f(&key)),
                f64::from(e.f(&format!("p{i}_q"))),
                f64::from(e.f(&format!("p{i}_level"))),
                sr,
            );
            out.push(Band { bq, order: 1 });
        }
    }
    if e.on("ls_active") {
        out.push(Band { bq: Bq::low_shelf_rbj(e.f("ls_freq"), e.f("ls_q"), e.f("ls_level"), srf), order: 1 });
    }
    if e.on("hs_active") {
        out.push(Band { bq: Bq::high_shelf_rbj(e.f("hs_freq"), e.f("hs_q"), e.f("hs_level"), srf), order: 1 });
    }
    if e.d.unit.param("hp_freq").is_some() {
        if e.on("hp_active") {
            let order = e.choice("hp_mode") + 1;
            out.push(Band { bq: Bq::hp_rbj(e.f("hp_freq"), e.f("hp_q"), srf, 1.0), order });
        }
        if e.on("lp_active") {
            let order = e.choice("lp_mode") + 1;
            out.push(Band { bq: Bq::lp_rbj(e.f("lp_freq"), e.f("lp_q"), srf, 1.0), order });
        }
    }
    out
}

fn equalizer(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    // the zoom is the range of the screen: the response is drawn with `res = 128 * zoom` and no offset
    let res = 128.0 * e.f("zoom").max(0.0625);
    s.lines = freq_grid(res, 0.0);
    let sr = e.sr();
    let bands = eq_bands(&e);
    let sum = s.response(res, 0.0, |f| bands.iter().fold(1.0, |a, b| a * cascade_gain(&b.bq, b.order, f, sr)));
    s.curve(sum, GRAPH_DEFAULT);
    if e.on("individuals") {
        for b in &bands {
            let data = s.response(res, 0.0, |f| cascade_gain(&b.bq, b.order, f, sr));
            s.curves.push(super::graphs::Curve { data, rgba: [0.0, 0.0, 0.0, 0.075], width: 1.5, mode: 4 });
        }
    }
    s
}

// ---- the filters --------------------------------------------------------------------------------------------------

fn filter(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = freq_grid(256.0, 0.4);
    let sr = e.sr();
    let (bq, order) = filter_module(e.f("freq"), e.f("res"), e.choice("mode"), sr as f32, 1.0);
    let data = s.response(256.0, 0.4, |f| cascade_gain(&bq, order, f, sr));
    s.curve(data, GRAPH_DEFAULT);
    s
}

/// The filterclavier: Calf draws the filter as it is now (the cutoff of the last note, the velocity's resonance and gain).
/// The port's live frame carries them after the output parameters (cutoff, resonance, gain: the eleven values); without
/// a frame the filter is drawn at the unit's start-up state, no note played (the note before the first, -1)
fn filterclavier(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = freq_grid(256.0, 0.4);
    let sr = e.sr();
    let live = cx.frame.get(8..11).filter(|v| v.iter().all(|x| x.is_finite() && *x > 0.0));
    let (freq, res, gain) = match live {
        Some(v) => (v[0], v[1], v[2]),
        None => {
            let note = -1.0 + f64::from(e.f("transpose")) - 69.0 + f64::from(e.f("detune")) / 100.0;
            ((440.0 * 2.0f64.powf(note / 12.0)) as f32, 0.707, 1.0)
        }
    };
    let (bq, order) = filter_module(freq, res, e.choice("mode"), sr as f32, gain);
    let data = s.response(256.0, 0.4, |f| cascade_gain(&bq, order, f, sr));
    s.curve(data, GRAPH_DEFAULT);
    s
}

/// The envelope filter's range: Calf draws the filter at the frequency the envelope has now (between Lower and Upper);
/// the live frame does not carry the envelope, so the two ends of the range are drawn, the lower one stronger
fn envelope_filter(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = freq_grid(256.0, 0.4);
    let sr = e.sr();
    let mode = e.choice("mode");
    for (key, alpha) in [("upper", 0.3), ("lower", 0.8)] {
        let (bq, order) = filter_module(e.f(key), e.f("res"), mode, sr as f32, 1.0);
        let data = s.response(256.0, 0.4, |f| cascade_gain(&bq, order, f, sr));
        s.curve(data, [0.15, 0.2, 0.0, alpha]);
    }
    s
}

/// `deesser_audio_module::freq_gain`: the split's high-pass (the level at Split Gain) and the peak of the detector
fn deesser(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = freq_grid(256.0, 0.4);
    let sr = e.sr();
    let hp = Bq::hp_rbj(e.f("f1_freq") * (1.0 - 0.17), 0.707, sr as f32, e.f("f1_level"));
    let peak = Bq::peak_rbj(f64::from(e.f("f2_freq")), f64::from(e.f("f2_q")), f64::from(e.f("f2_level")), sr);
    let data = s.response(256.0, 0.4, |f| hp.gain(f, sr) * peak.gain(f, sr));
    s.curve(data, GRAPH_DEFAULT);
    s
}

// ---- the emphasis curves ------------------------------------------------------------------------------------------

/// `riaacurve::set`: the pre- or de-emphasis section of a mode (0 reproduction, 1 production) and a type, and the
/// brick-wall low-pass that goes with the curves of the records' kind
fn riaa(sr: f32, mode: usize, typ: usize) -> (Bq, Option<Bq>) {
    let (mut i, mut j, mut k): (f32, f32, f32);
    let tau = |t1: f32, t2: f32, t3: f32| {
        (
            1.0 / (2.0 * std::f32::consts::PI * t1),
            1.0 / (2.0 * std::f32::consts::PI * t2),
            1.0 / (2.0 * std::f32::consts::PI * t3),
        )
    };
    match typ {
        0 => (i, j, k) = (100.0, 500.0, 1590.0),
        1 => (i, j, k) = (70.0, 500.0, 2500.0),
        2 => (i, j, k) = (50.0, 353.0, 3180.0),
        4 => (i, j, k) = tau(0.000_050, 0.000_015, 0.000_000_1),
        5 => {
            let t1 = 0.000_050_f32;
            (i, j, k) = tau(t1, t1 / 20.0, t1 / 50.0);
        }
        6 => {
            let t1 = 0.000_075_f32;
            (i, j, k) = tau(t1, t1 / 20.0, t1 / 50.0);
        }
        7 | 8 => (i, j, k) = (0.0, 0.0, 0.0),
        _ => (i, j, k) = tau(0.003_180, 0.000_318, 0.000_075),
    }
    let two_pi = 2.0 * std::f32::consts::PI;
    i *= two_pi;
    j *= two_pi;
    k *= two_pi;
    let t = 1.0 / sr;
    let cut = (0.45 * sr).min(21_000.0);
    let brickw = Bq::lp_rbj(cut, 0.707, sr, 1.0);
    if typ == 7 || typ == 8 {
        let tau = if typ == 7 { 0.000_050_f64 } else { 0.000_075 };
        let f = (1.0 / (2.0 * PI * tau)) as f32;
        let nyq = sr * 0.5;
        let gain = (1.0 + f64::from(nyq * nyq / (f * f))).sqrt() as f32;
        let cfreq = ((f64::from(gain) - 1.0) * f64::from(f) * f64::from(f)).sqrt() as f32;
        let q = if typ == 8 {
            ((f64::from(sr) / 3269.0) + 19.5).powf(-0.25) as f32
        } else {
            ((f64::from(sr) / 4750.0) + 19.5).powf(-0.25) as f32
        };
        let r1 = if mode == 0 {
            Bq::high_shelf_rbj(cfreq, q, 1.0 / gain, sr)
        } else {
            Bq::high_shelf_rbj(cfreq, q, gain, sr)
        };
        return (r1, None);
    }
    let (a0, a1, a2, b1, b2);
    if mode == 0 {
        let g = 1.0 / (4.0 + 2.0 * i * t + 2.0 * k * t + i * k * t * t);
        a0 = (2.0 * t + j * t * t) * g;
        a1 = (2.0 * j * t * t) * g;
        a2 = (-2.0 * t + j * t * t) * g;
        b1 = (-8.0 + 2.0 * i * k * t * t) * g;
        b2 = (4.0 - 2.0 * i * t - 2.0 * k * t + i * k * t * t) * g;
    } else {
        let g = 1.0 / (2.0 * t + j * t * t);
        a0 = (4.0 + 2.0 * i * t + 2.0 * k * t + i * k * t * t) * g;
        a1 = (-8.0 + 2.0 * i * k * t * t) * g;
        a2 = (4.0 - 2.0 * i * t - 2.0 * k * t + i * k * t * t) * g;
        b1 = (2.0 * j * t * t) * g;
        b2 = (-2.0 * t + j * t * t) * g;
    }
    let mut c = Bq { a0: f64::from(a0), a1: f64::from(a1), a2: f64::from(a2), b1: f64::from(b1), b2: f64::from(b2) };
    // normalised to 0 dB at 1 kHz
    let gc = 1.0 / c.gain(1000.0, f64::from(sr));
    c.a0 *= gc;
    c.a1 *= gc;
    c.a2 *= gc;
    (c, Some(brickw))
}

fn emphasis(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    // the screen is 32 over the unit gain, with no offset
    s.lines = freq_grid(32.0, 0.0);
    let sr = e.sr();
    let (r1, brick) = riaa(sr as f32, e.choice("mode"), e.choice("type"));
    let data = s.response(32.0, 0.0, |f| r1.gain(f, sr) * brick.map_or(1.0, |b| b.gain(f, sr)));
    s.curve(data, GRAPH_DEFAULT);
    s
}

// ---- the transient designer's band --------------------------------------------------------------------------------

/// The filters of the detector: the high-pass and the low-pass, as many sections of each as the mode says (off, 12, 24
/// and 36 dB/oct are 0 to 3)
fn transient_band(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = freq_grid(256.0, 0.4);
    let sr = e.sr();
    let hp = Bq::hp_rbj(e.f("hipass"), 0.707, sr as f32, 1.0);
    let lp = Bq::lp_rbj(e.f("lopass"), 0.707, sr as f32, 1.0);
    let (hn, ln) = (e.choice("hp_mode"), e.choice("lp_mode"));
    let data = s.response(256.0, 0.4, |f| cascade_gain(&hp, hn, f, sr) * cascade_gain(&lp, ln, f, sr));
    s.curve(data, GRAPH_DEFAULT);
    s
}

// ---- the multi spread ---------------------------------------------------------------------------------------------

/// `multispread_audio_module`: `filters * 4` peaks across the spectrum, each as many dB up as the next is down; the
/// left side has the even ones up, the right side the odd ones
fn spread(e: &Env<'_>, right: bool) -> Vec<Bq> {
    let sr = e.sr();
    let filters = e.val("filters").round().max(1.0) as usize;
    let amount = filters * 4;
    let q = filters as f64 / 3.0;
    let j = 1.0 + (1.0 - f64::from(e.f("intensity"))).powi(4) * 99.0;
    let fcoeff = 20f64.log10();
    (0..amount)
        .map(|i| {
            let a = e.f(&format!("amount{}", (i / filters).min(3)));
            let f = f64::from(a).powf(1.0 / j);
            let (gain1, gain2) = (f, 1.0 / f);
            let freq = 10f64.powf(fcoeff + (0.5 + i as f64) * 3.0 / amount as f64);
            let up = (i % 2 == 1) != right;
            Bq::peak_rbj(freq, q, if up { gain1 } else { gain2 }, sr)
        })
        .collect()
}

fn multispread_side(cx: &SurfaceCx<'_>, d: &Wd, right: bool) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    // the screen is 64 over the unit gain, with no offset; only the frequencies are written
    s.lines = freq_grid(64.0, 0.0);
    for l in &mut s.lines {
        if !l.vertical {
            l.legend.clear();
        }
    }
    let sr = e.sr();
    let filters = spread(&e, right);
    let data = s.response(64.0, 0.0, |f| filters.iter().fold(1.0, |a, b| a * b.gain(f, sr)));
    s.curve(data, GRAPH_DEFAULT);
    s
}

fn multispread_left(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    multispread_side(cx, d, false)
}

fn multispread_right(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    multispread_side(cx, d, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The face of a unit with its parameters at the given values (the rest at Calf's defaults)
    pub fn scene_of(unit: &str, param: &str, set: &[(&str, f64)], fields: &[(&str, &str)], frame: &[f32]) -> Scene {
        super::super::graphs::tests_scene(unit, param, set, fields, frame)
    }

    fn db_at(s: &Scene, curve: usize, res: f32, ofs: f32, freq: f64) -> f64 {
        let i = ((freq / 20.0).log10() / 3.0 * s.sx as f64).round() as usize;
        let v = s.curves[curve].data[i.min(s.sx - 1)];
        // back from grid to dB
        20.0 * f64::from(super::super::graphs::grid_inv(v, res, ofs)).log10()
    }

    #[test]
    fn the_eq_curve_reads_the_gain_of_a_bell_at_its_centre() {
        let s = scene_of(
            "eq8",
            "ls_freq",
            &[("zoom", 0.5), ("p1_freq", 1000.0), ("p1_level", 10f64.powf(6.0 / 20.0)), ("p1_q", 1.0)],
            &[
                ("p1_active", "on"),
                ("ls_active", "off"),
                ("hs_active", "off"),
                ("hp_active", "off"),
                ("lp_active", "off"),
            ],
            &[],
        );
        let db = db_at(&s, 0, 64.0, 0.0, 1000.0);
        assert!((db - 6.0).abs() < 0.2, "{db}");
        // far from the bell the curve is flat at 0 dB
        assert!(db_at(&s, 0, 64.0, 0.0, 30.0).abs() < 0.3);
    }

    #[test]
    fn the_eq_draws_each_band_with_individual_graphs() {
        let s = scene_of(
            "eq8",
            "ls_freq",
            &[("individuals", 1.0), ("p1_freq", 500.0), ("p2_freq", 3000.0)],
            &[("p1_active", "on"), ("p2_active", "on"), ("hp_active", "on"), ("lp_active", "off")],
            &[],
        );
        // the sum, then the two peaks and the high-pass, as bars
        assert_eq!(s.curves.len(), 4);
        assert!(s.curves[1..].iter().all(|c| c.mode == 4));
        assert!(s.curves.iter().all(|c| c.data.iter().all(|v| v.is_finite())));
    }

    #[test]
    fn the_filter_is_down_6_db_at_its_cutoff_with_the_default_q() {
        let s = scene_of("filter", "freq", &[("freq", 2000.0), ("res", 0.707)], &[("mode", "12db_oct_lowpass")], &[]);
        let db = db_at(&s, 0, 256.0, 0.4, 2000.0);
        assert!((db + 3.0).abs() < 0.5, "{db}");
        assert!(db_at(&s, 0, 256.0, 0.4, 100.0).abs() < 0.2);
    }

    #[test]
    fn the_emphasis_curve_is_zero_at_one_kilohertz() {
        let s = scene_of("emphasis", "", &[], &[("mode", "reproduction"), ("type", "riaa")], &[]);
        let db = db_at(&s, 0, 32.0, 0.0, 1000.0);
        assert!(db.abs() < 0.6, "{db}");
        // RIAA reproduction cuts the highs and boosts the lows
        assert!(db_at(&s, 0, 32.0, 0.0, 10_000.0) < -10.0);
    }

    #[test]
    fn the_multispread_curves_are_finite_and_mirror_each_other() {
        let l = scene_of("multispread", "amount0", &[("amount0", 4.0), ("filters", 2.0)], &[], &[]);
        let r = scene_of("multispread", "amount1", &[("amount0", 4.0), ("filters", 2.0)], &[], &[]);
        assert!(l.curves[0].data.iter().all(|v| v.is_finite()));
        let sum: f32 = l.curves[0].data.iter().zip(&r.curves[0].data).map(|(a, b)| a + b).sum();
        // the sides are the same curve with the peaks and dips swapped: their dB add up to about nothing
        assert!(sum.abs() / (l.sx as f32) < 0.2, "{sum}");
    }

    #[test]
    fn the_transient_band_cuts_the_lows_with_a_highpass() {
        let s = scene_of(
            "transientdesigner",
            "hipass",
            &[("hipass", 1000.0), ("lopass", 20_000.0)],
            &[("hp_mode", "24db"), ("lp_mode", "off")],
            &[],
        );
        assert!(db_at(&s, 0, 256.0, 0.4, 50.0) < -40.0);
        assert!(db_at(&s, 0, 256.0, 0.4, 8000.0).abs() < 0.5);
    }
}
