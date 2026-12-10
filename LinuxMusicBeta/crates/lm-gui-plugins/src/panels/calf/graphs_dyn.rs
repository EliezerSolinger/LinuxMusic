//! The dynamics' graphs: the transfer curves (a compressor's, a gate's, with the knee; Calf's dot is the level the unit
//! has now) and the crossovers' bands (the multiband units' and the X-Over units' frequency screens).

use super::graphs::{Curve, Dot, Env, Scene, freq_grid, grid, grid_inv, square_grid};
use super::graphs_dsp::Crossover;
use super::reg::{GraphKind, Wd};
use crate::spec::SurfaceCx;

pub fn hook(unit: &str, param: &str) -> Option<GraphKind> {
    Some(GraphKind(match (unit, param) {
        ("compressor", "level_in") | ("sidechaincompressor", "bypass") => compressor,
        ("monocompressor", _) => mono_compressor,
        ("gate", "gating") | ("sidechaingate", "bypass") => gate,
        ("multibandcompressor", "bypass") => mbc_bands,
        ("multibandcompressor", "solo0") => mbc_strip0,
        ("multibandcompressor", "solo1") => mbc_strip1,
        ("multibandcompressor", "solo2") => mbc_strip2,
        ("multibandcompressor", "solo3") => mbc_strip3,
        ("multibandgate", "bypass") => mbg_bands,
        ("multibandgate", "solo0") => mbg_strip0,
        ("multibandgate", "solo1") => mbg_strip1,
        ("multibandgate", "solo2") => mbg_strip2,
        ("multibandgate", "solo3") => mbg_strip3,
        ("multibandlimiter" | "sidechainlimiter" | "multibandenhancer", "freq0") => plain_bands,
        ("xover2", "freq0") => xover2,
        ("xover3", "freq0") => xover3,
        ("xover4", "freq0") => xover4,
        _ => return None,
    }))
}

// ---- the transfer laws --------------------------------------------------------------------------------------------

/// Which of Calf's gain computers draws the curve
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Law {
    /// `gain_reduction_audio_module` (Compressor, Sidechain Compressor, the multiband compressor's strips): the curve
    /// in the logarithm of the level, the knee a Hermite spline
    Comp,
    /// `gain_reduction2_audio_module` (Mono Compressor): the knee a parabola in dB
    Mono,
    /// `expander_audio_module` (Gate and the multiband gate's strips): below the threshold, down to a range
    Gate,
}

/// One gain computer's settings as `params_changed` hands them to it, and its curve (`output_level`)
#[derive(Clone, Copy, Debug)]
pub struct Computer {
    pub law: Law,
    pub threshold: f32,
    pub ratio: f32,
    pub knee: f32,
    pub makeup: f32,
    pub rms: bool,
    pub range: f32,
}

/// `hermite_interpolation`
fn hermite(x: f32, x0: f32, x1: f32, p0: f32, p1: f32, m0: f32, m1: f32) -> f32 {
    let width = x1 - x0;
    let t = (x - x0) / width;
    let (m0, m1) = (m0 * width, m1 * width);
    let (t2, t3) = (t * t, t * t * t);
    let ct2 = -3.0 * p0 - 2.0 * m0 + 3.0 * p1 - m1;
    let ct3 = 2.0 * p0 + m0 - 2.0 * p1 + m1;
    ct3 * t3 + ct2 * t2 + m0 * t + p0
}

fn fake_infinity(ratio: f32) -> bool {
    (ratio - 65_536.0 * 65_536.0).abs() < 1.0
}

impl Computer {
    /// `output_level(input)`: the level that comes out for a level (linear) that goes in
    pub fn output_level(&self, input: f32) -> f32 {
        match self.law {
            Law::Comp => input * self.comp_gain(input) * self.makeup,
            Law::Mono => self.mono_gain(input) * self.makeup,
            Law::Gate => {
                let slope = if self.rms { input * input } else { input };
                input * self.gate_gain(slope) * self.makeup
            }
        }
    }

    fn comp_gain(&self, lin_slope: f32) -> f32 {
        let lin_knee_sqrt = self.knee.sqrt();
        let lin_knee_start = self.threshold / lin_knee_sqrt;
        let thres = self.threshold.ln();
        let knee_start = lin_knee_start.ln();
        let knee_stop = (self.threshold * lin_knee_sqrt).ln();
        let compressed_knee_stop = (knee_stop - thres) / self.ratio + thres;
        if lin_slope > lin_knee_start {
            let slope = lin_slope.ln();
            let (mut gain, delta) = if fake_infinity(self.ratio) {
                (thres, 0.0)
            } else {
                ((slope - thres) / self.ratio + thres, 1.0 / self.ratio)
            };
            if self.knee > 1.0 && slope < knee_stop {
                gain = hermite(slope, knee_start, knee_stop, knee_start, compressed_knee_stop, 1.0, delta);
            }
            return (gain - slope).exp();
        }
        1.0
    }

    fn mono_gain(&self, input: f32) -> f32 {
        let width = (self.knee - 0.99) * 8.0;
        let thresdb = 20.0 * self.threshold.log10();
        let xg = if input == 0.0 { -160.0 } else { 20.0 * input.abs().log10() };
        let mut yg = 0.0;
        if 2.0 * (xg - thresdb) < -width {
            yg = xg;
        }
        if 2.0 * (xg - thresdb).abs() <= width {
            yg = xg
                + (1.0 / self.ratio - 1.0) * (xg - thresdb + width / 2.0) * (xg - thresdb + width / 2.0)
                    / (2.0 * width);
        }
        if 2.0 * (xg - thresdb) > width {
            yg = thresdb + (xg - thresdb) / self.ratio;
        }
        (yg / 20.0 * std::f32::consts::LN_10).exp()
    }

    fn gate_gain(&self, lin_slope: f32) -> f32 {
        let lin_thr = if self.rms { self.threshold * self.threshold } else { self.threshold };
        let lin_knee_sqrt = self.knee.sqrt();
        let lin_knee_start = lin_thr / lin_knee_sqrt;
        let lin_knee_stop = lin_thr * lin_knee_sqrt;
        let thres = lin_thr.ln();
        let knee_start = lin_knee_start.ln();
        let knee_stop = lin_knee_stop.ln();
        if lin_slope < lin_knee_stop {
            let slope = lin_slope.ln();
            let tratio = if fake_infinity(self.ratio) { 1000.0 } else { self.ratio };
            let mut gain = (slope - thres) * tratio + thres;
            if self.knee > 1.0 && slope > knee_start {
                gain = hermite(
                    slope,
                    knee_start,
                    knee_stop,
                    (knee_start - thres) * tratio + thres,
                    knee_stop,
                    tratio,
                    1.0,
                );
            }
            return self.range.max((gain - slope).exp());
        }
        1.0
    }
}

/// `_get_graph` of the three computers: the diagonal (its two ends, a straight line between) then the curve, over the
/// range -1..1 of the grid on both axes. `bypass` and `mute` dim them: the dimmed one is the curve that is not in use
fn transfer(s: &mut Scene, c: &Computer, bypass: bool, mute: bool, alphas: (f32, f32), curve_alpha: Option<f32>) {
    let n = s.sx;
    let mut diag = Vec::with_capacity(n);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let input = grid_inv(-1.0 + i as f32 * 2.0 / (n as f32 - 1.0).max(1.0), 256.0, 0.4);
        diag.push(if i == 0 || i + 1 >= n { grid(input, 256.0, 0.4) } else { f32::INFINITY });
        out.push(grid(c.output_level(input), 256.0, 0.4));
    }
    let dim = |sub: usize| sub == usize::from(bypass) || mute;
    let alpha = |sub: usize| if dim(sub) { alphas.0 } else { alphas.1 };
    s.curves.push(Curve { data: diag, rgba: [0.15, 0.2, 0.0, alpha(0)], width: 1.0, mode: 0 });
    s.curves.push(Curve {
        data: out,
        rgba: [0.15, 0.2, 0.0, curve_alpha.unwrap_or_else(|| alpha(1))],
        width: 1.5,
        mode: 0,
    });
}

/// `_get_dot`: the dot on the curve at the level the unit detects. The live frame has the input meter (after Input),
/// which is the level the curve is read at
fn dot(s: &mut Scene, c: &Computer, level: Option<f32>) {
    let Some(det) = level.filter(|v| *v > 1e-6) else { return };
    s.dots.push(Dot { x: 0.5 + 0.5 * grid(det, 256.0, 0.4), y: grid(c.output_level(det), 256.0, 0.4), size: 3.0 });
}

fn computer(e: &Env<'_>, law: Law, suffix: &str) -> Computer {
    let k = |name: &str| e.f(&format!("{name}{suffix}"));
    Computer {
        law,
        threshold: k("threshold"),
        ratio: k("ratio"),
        knee: k("knee"),
        makeup: k("makeup"),
        rms: law != Law::Mono && e.choice(&format!("detection{suffix}")) == 0,
        range: if law == Law::Gate { k("range") } else { 0.0 },
    }
}

fn single(cx: &SurfaceCx<'_>, d: &Wd, law: Law, alphas: (f32, f32)) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = square_grid();
    let c = computer(&e, law, "");
    transfer(&mut s, &c, false, false, alphas, None);
    dot(&mut s, &c, e.live("meter_in"));
    s
}

fn compressor(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    single(cx, d, Law::Comp, (0.3, 0.8))
}

fn mono_compressor(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    single(cx, d, Law::Mono, (0.15, 0.5))
}

fn gate(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    single(cx, d, Law::Gate, (0.15, 0.5))
}

// ---- the multiband units ------------------------------------------------------------------------------------------

/// A strip of the multiband compressor (law `Comp`, `reduction` the meter of its gain) or gate: its curve, dimmed when
/// the band is bypassed or not soloed, and the dot at its level (the frame has the band's output and its gain, from
/// which the level that went in follows)
fn strip(cx: &SurfaceCx<'_>, d: &Wd, i: usize, law: Law) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    s.lines = square_grid();
    let c = computer(&e, law, &i.to_string());
    let bypass = e.on(&format!("bypass{i}"));
    let solo = (0..4).any(|b| e.on(&format!("solo{b}")));
    let mute = !(e.on(&format!("solo{i}")) || !solo);
    let alphas = if law == Law::Comp { (0.3, 0.8) } else { (0.15, 0.5) };
    // the multiband units dim the curve of a bypassed band by their own rule
    transfer(&mut s, &c, bypass, mute, alphas, Some(if bypass { 0.15 } else { 0.5 }));
    if !bypass && !mute {
        let reduction = e.live(&format!("{}{i}", if law == Law::Comp { "compression" } else { "gating" }));
        let out = e.live(&format!("output{i}"));
        if let (Some(g), Some(o)) = (reduction, out) {
            let det = o / (g.max(1e-6) * c.makeup);
            dot(&mut s, &c, Some(det));
        }
    }
    s
}

macro_rules! strips {
    ($($name:ident: $i:expr, $law:expr;)*) => {$(
        fn $name(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
            strip(cx, d, $i, $law)
        }
    )*};
}

strips! {
    mbc_strip0: 0, Law::Comp;
    mbc_strip1: 1, Law::Comp;
    mbc_strip2: 2, Law::Comp;
    mbc_strip3: 3, Law::Comp;
    mbg_strip0: 0, Law::Gate;
    mbg_strip1: 1, Law::Gate;
    mbg_strip2: 2, Law::Gate;
    mbg_strip3: 3, Law::Gate;
}

/// The bands of a crossover as curves: each band's low- and high-pass chain (`crossover::get_graph`). `alpha(b)`
/// is the opacity of the band
fn bands(e: &Env<'_>, s: &mut Scene, bands: usize, mode: i32, levels: &[f64], alpha: impl Fn(usize) -> f32) {
    s.lines = freq_grid(256.0, 0.4);
    let sr = e.sr() as f32;
    let targets: Vec<f32> = (0..bands - 1).map(|b| e.f(&format!("freq{b}"))).collect();
    let x = Crossover::new(bands, mode, sr, &targets);
    for b in 0..bands {
        let level = levels.get(b).copied().unwrap_or(1.0);
        let data = s.response(256.0, 0.4, |f| x.band_gain(b, level, f));
        s.curves.push(Curve { data, rgba: [0.15, 0.2, 0.0, alpha(b)], width: 1.5, mode: 0 });
    }
}

/// The multiband units' crossover mode: the choice (LR4, LR8) is 1 or 2
fn multiband_mode(e: &Env<'_>) -> i32 {
    e.choice("mode") as i32 + 1
}

fn mbc_bands(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    multiband_screen(cx, d)
}

fn mbg_bands(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    multiband_screen(cx, d)
}

/// The compressor's and the gate's screen: the bands, a bypassed one dim
fn multiband_screen(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    bands(&e, &mut s, 4, multiband_mode(&e), &[], |b| if e.on(&format!("bypass{b}")) { 0.15 } else { 0.5 });
    s
}

fn plain_bands(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    bands(&e, &mut s, 4, multiband_mode(&e), &[], |_| 0.8);
    s
}

/// The X-Over units: the mode is LR2, LR4 or LR8 (0 to 2), a band has its level and its active switch
fn xover(cx: &SurfaceCx<'_>, d: &Wd, n: usize) -> Scene {
    let e = Env { cx, d };
    let mut s = Scene::new(d);
    let levels: Vec<f64> = (1..=n).map(|b| e.val(&format!("level{b}"))).collect();
    let mode = e.choice("mode") as i32;
    bands(&e, &mut s, n, mode, &levels, |b| if e.on(&format!("active{}", b + 1)) { 0.8 } else { 0.3 });
    s
}

fn xover2(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    xover(cx, d, 2)
}

fn xover3(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    xover(cx, d, 3)
}

fn xover4(cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    xover(cx, d, 4)
}

#[cfg(test)]
mod tests {
    use super::super::graphs::tests_scene;
    use super::*;

    /// The level a curve gives, read at the input `db`, in dB
    fn out_db(s: &Scene, curve: usize, db: f32) -> f32 {
        let pos = grid(10f32.powf(db / 20.0), 256.0, 0.4);
        let i = (((pos + 1.0) / 2.0) * (s.sx as f32 - 1.0)).round() as usize;
        let v = s.curves[curve].data[i];
        20.0 * grid_inv(v, 256.0, 0.4).log10()
    }

    #[test]
    fn a_compressor_at_ten_db_over_the_threshold_with_ratio_four_reads_two_and_a_half() {
        // threshold -20 dB, no knee, no makeup
        let s = tests_scene(
            "compressor",
            "level_in",
            &[("threshold", 0.1), ("ratio", 4.0), ("knee", 1.0), ("makeup", 1.0)],
            &[],
            &[],
        );
        let got = out_db(&s, 1, -10.0);
        assert!((got - (-20.0 + 2.5)).abs() < 0.4, "{got}");
        // below the threshold it is the diagonal
        assert!((out_db(&s, 1, -40.0) + 40.0).abs() < 0.4);
    }

    #[test]
    fn the_mono_compressor_follows_the_same_law() {
        let s = tests_scene(
            "monocompressor",
            "level_in",
            &[("threshold", 0.1), ("ratio", 4.0), ("knee", 1.0), ("makeup", 1.0)],
            &[],
            &[],
        );
        let got = out_db(&s, 1, -10.0);
        assert!((got - (-20.0 + 2.5)).abs() < 0.4, "{got}");
    }

    #[test]
    fn a_gate_pulls_the_signal_below_the_threshold_down() {
        let s = tests_scene(
            "gate",
            "gating",
            &[("threshold", 0.1), ("ratio", 4.0), ("knee", 1.0), ("makeup", 1.0), ("range", 0.001)],
            &[("detection", "peak")],
            &[],
        );
        // above the threshold it is the diagonal; 10 dB under it the level is cut by the ratio
        assert!((out_db(&s, 1, -10.0) + 10.0).abs() < 0.4);
        let got = out_db(&s, 1, -30.0);
        assert!((got - (-20.0 - 10.0 * 4.0)).abs() < 1.0, "{got}");
    }

    #[test]
    fn the_dot_sits_on_the_curve_at_the_level_of_the_frame() {
        let s = tests_scene(
            "compressor",
            "level_in",
            &[("threshold", 0.1), ("ratio", 4.0), ("knee", 1.0), ("makeup", 1.0)],
            &[],
            &[0.316, 0.2, 0.0, 0.0, 0.5],
        );
        assert_eq!(s.dots.len(), 1);
        let dot = s.dots[0];
        // -10 dB in: the dot is at that input and at the curve's output (-17.5 dB)
        let want = grid(10f32.powf(-17.5 / 20.0), 256.0, 0.4);
        assert!((dot.y - want).abs() < 0.01, "{} {want}", dot.y);
        assert!((dot.x - (0.5 + 0.5 * grid(0.316, 256.0, 0.4))).abs() < 1e-4);
    }

    #[test]
    fn the_crossover_bands_cross_at_minus_six_db() {
        let s = tests_scene(
            "multibandcompressor",
            "bypass",
            &[("freq0", 120.0), ("freq1", 1000.0), ("freq2", 6000.0)],
            &[("mode", "lr4")],
            &[],
        );
        assert_eq!(s.curves.len(), 4);
        let at = |c: usize, f: f64| {
            let i = ((f / 20.0).log10() / 3.0 * s.sx as f64).round() as usize;
            20.0 * grid_inv(s.curves[c].data[i], 256.0, 0.4).log10()
        };
        assert!((at(1, 1000.0) + 6.0).abs() < 1.0, "{}", at(1, 1000.0));
        assert!(at(0, 8000.0) < -40.0);
    }
}
