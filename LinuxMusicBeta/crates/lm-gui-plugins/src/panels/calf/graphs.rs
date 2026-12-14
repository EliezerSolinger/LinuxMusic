//! The graphs Calf's plugins draw into their LCD screens (`<line-graph>`): the screen with its grid and what a unit
//! draws on it, as Calf's `CalfLineGraph` (`ctl_linegraph.cpp`) does with the unit's `get_gridline`, `get_graph` and
//! `get_dot`. Each graph is a *scene*: the grid lines (with their legends), the curves (a value for every pixel
//! column, in Calf's "grid" units: `data = log(gain) / log(res) + ofs`, 1 at the top of the screen and -1 at the
//! bottom) and the dots, built from the unit's parameters and its live frame by the unit's hook; [`draw`] paints the
//! scene and [`texts`] gives its legends. A hook is keyed by the unit and the graph's `param` in the XML ([`hook`]); a
//! unit without one shows its screen with Calf's default grid.
//!
//! The families live in `graphs_freq` (frequency responses), `graphs_dyn` (transfer curves and crossovers),
//! `graphs_mod` (the modulation effects, the crusher, the tape and the pulsator), `graphs_wave` (what the live frame
//! carries); the filters they are made of are in `graphs_dsp`.

use super::layout::text_w;
use super::reg::{GraphKind, ScreenKind, Wd};
use super::{graphs_dyn, graphs_freq, graphs_mod, graphs_wave};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{SurfText, SurfaceCx};

/// Calf's line graphs draw in a 1 pixel frame (the style's thickness)
const PAD: f32 = 1.0;
/// The legends' font (`cairo_set_font_size(ctx, 9)`) and the height of its digits
const LEGEND_PX: f32 = 9.0;
const LEGEND_H: f32 = 6.6;
/// The legends' colour: black at half opacity over the LCD
const LEGEND_COLOR: u32 = 0x5f6c2a;

/// The default colours: the grid's `(0.15, 0.2, 0, 0.66)`, a graph's `(0.15, 0.2, 0, 0.8)`
pub const GRID_DEFAULT: [f32; 4] = [0.15, 0.2, 0.0, 0.66];
pub const GRAPH_DEFAULT: [f32; 4] = [0.15, 0.2, 0.0, 0.8];
const FAINT: [f32; 4] = [0.0, 0.0, 0.0, 0.1];

/// A grid line: Calf's `get_gridline` (`pos` is 0..1 along the screen for a vertical line, a grid value for a
/// horizontal one)
#[derive(Clone, Debug)]
pub struct Line {
    pub vertical: bool,
    pub pos: f32,
    pub rgba: [f32; 4],
    pub dash: bool,
    pub legend: String,
}

/// A curve: Calf's `get_graph` (`mode` 0 is a line, 1 a filled area, 4 bars from the middle line)
#[derive(Clone, Debug)]
pub struct Curve {
    pub data: Vec<f32>,
    pub rgba: [f32; 4],
    pub width: f32,
    pub mode: u8,
}

/// A dot: Calf's `get_dot` (`x` is 0..1 along the screen, `y` a grid value)
#[derive(Clone, Copy, Debug)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

/// Everything a graph shows: the pixel columns of the screen and its lines, curves and dots
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub sx: usize,
    pub sy: usize,
    pub lines: Vec<Line>,
    pub curves: Vec<Curve>,
    pub dots: Vec<Dot>,
    /// Free segments, rectangles and labels in the screen's own pixels (the goniometer's axes and points)
    pub segs: Vec<Seg>,
    pub rects: Vec<([f32; 4], [f32; 4])>,
    pub labels: Vec<(f32, f32, String)>,
}

/// A segment in Calf's pixels of the widget: its ends, colour and width
#[derive(Clone, Copy, Debug)]
pub struct Seg {
    pub a: (f32, f32),
    pub b: (f32, f32),
    pub rgba: [f32; 4],
    pub width: f32,
}

impl Scene {
    /// An empty scene for a widget of this size
    pub fn new(d: &Wd) -> Scene {
        Scene {
            sx: (d.w - 2.0 * PAD).floor().max(1.0) as usize,
            sy: (d.h - 2.0 * PAD).floor().max(1.0) as usize,
            ..Scene::default()
        }
    }

    /// The curve of a response in grid units: `f(freq)` is a gain, sampled at each column as `get_graph` samples it
    pub fn response(&self, res: f32, ofs: f32, f: impl Fn(f64) -> f64) -> Vec<f32> {
        (0..self.sx)
            .map(|i| {
                let freq = 20.0 * 1000f64.powf(i as f64 / self.sx as f64);
                grid(f(freq) as f32, res, ofs)
            })
            .collect()
    }

    pub fn curve(&mut self, data: Vec<f32>, rgba: [f32; 4]) {
        self.curves.push(Curve { data, rgba, width: 1.5, mode: 0 });
    }
}

/// `dB_grid(amp, res, ofs)`: the amplitude as a grid value
pub fn grid(amp: f32, res: f32, ofs: f32) -> f32 {
    amp.ln() * (1.0 / res.ln()) + ofs
}

/// `dB_grid_inv`
pub fn grid_inv(pos: f32, res: f32, ofs: f32) -> f32 {
    res.powf(pos - ofs)
}

/// The frequency of Calf's grid line `i` (`subindex_to_freq`)
fn subindex_to_freq(i: usize) -> f32 {
    if i < 9 {
        10.0 * (i + 1) as f32
    } else if i < 18 {
        100.0 * (i - 9 + 1) as f32
    } else if i < 27 {
        1000.0 * (i - 18 + 1) as f32
    } else {
        10_000.0 * (i - 27 + 1) as f32
    }
}

/// `get_freq_gridline` for the dB lines: the line `s` (a gain of 64 / 2^s), absent from the first one under the
/// screen; the legend is on the even ones. The 0 dB line (the sixth) is the solid default colour, the others faint,
/// those with a legend solid and the rest dashed
fn db_line(s: usize, res: f32, ofs: f32) -> Option<Line> {
    if s >= 32 {
        return None;
    }
    let gain = 64.0 / (1u64 << s) as f32;
    let pos = grid(gain, res, ofs);
    if pos < -1.0 {
        return None;
    }
    let legend = if s.is_multiple_of(2) { format!("{} dBFS", 36 - 6 * s as i32) } else { String::new() };
    let (rgba, dash) = if s == 6 { (GRID_DEFAULT, false) } else { (FAINT, legend.is_empty()) };
    Some(Line { vertical: false, pos, rgba, dash, legend })
}

/// `get_freq_gridline(.., use_frequencies = true, res, ofs)`: the 28 frequency lines, then the dB lines
pub fn freq_grid(res: f32, ofs: f32) -> Vec<Line> {
    let mut out = Vec::new();
    for s in 0..28 {
        let legend = match s {
            9 => "100 Hz",
            18 => "1 kHz",
            27 => "10 kHz",
            _ => "",
        };
        out.push(Line {
            vertical: true,
            pos: (subindex_to_freq(s) / 20.0).ln() / 1000f32.ln(),
            rgba: FAINT,
            dash: legend.is_empty(),
            legend: legend.to_owned(),
        });
    }
    out.extend((0..32).map_while(|s| db_line(s, res, ofs)));
    out
}

/// The default grid of a frequency response (`frequency_response_line_graph::get_gridline`)
pub fn default_freq_grid() -> Vec<Line> {
    freq_grid(256.0, 0.4)
}

/// The dB lines alone (`use_frequencies = false`)
pub fn level_grid(res: f32, ofs: f32) -> Vec<Line> {
    (0..32).map_while(|s| db_line(s, res, ofs)).collect()
}

/// The grid of a transfer curve (`gain_reduction_audio_module::_get_gridline`): the dB lines of both axes, a
/// horizontal one and the vertical one at the same level (the legend of the odd ones is left out below)
pub fn square_grid() -> Vec<Line> {
    let mut out = Vec::new();
    for sub in 0.. {
        let Some(mut l) = db_line(sub >> 1, 256.0, 0.4) else { break };
        if sub & 1 == 1 {
            l.vertical = true;
            if sub & 4 != 0 && !l.legend.is_empty() {
                l.legend.clear();
            } else if let Some(p) = l.legend.find(" dB") {
                l.legend.truncate(p);
            }
            l.pos = 0.5 + 0.5 * l.pos;
        }
        out.push(l);
    }
    out
}

/// The line of the zero level alone, as the crusher and the pulsator have it
pub fn zero_line() -> Vec<Line> {
    vec![Line { vertical: false, pos: 0.0, rgba: GRID_DEFAULT, dash: false, legend: String::new() }]
}

/// What a graph's builder sees: the surface's parameters, fields and live frame, with the numbers read the way the
/// ports keep them (a Calf choice is a field of keys, a switch a flag field)
#[derive(Debug)]
pub struct Env<'a> {
    pub cx: &'a SurfaceCx<'a>,
    pub d: &'a Wd,
}

impl Env<'_> {
    /// The parameter `key` as Calf sees it: a choice as its position in the list, a switch as 0 or 1
    pub fn val(&self, key: &str) -> f64 {
        let Some(p) = self.d.unit.param(key) else { return 0.0 };
        if p.is_choice() {
            return self.choice(key) as f64;
        }
        if super::build::FLAG_FIELDS.iter().any(|(u, k)| *u == self.d.unit.id && *k == key) {
            return f64::from(u8::from((self.cx.field)(key).as_bool().unwrap_or(false)));
        }
        (self.cx.param)(key)
    }

    pub fn f(&self, key: &str) -> f32 {
        self.val(key) as f32
    }

    pub fn on(&self, key: &str) -> bool {
        self.val(key) > 0.5
    }

    /// The position of a choice field's value in Calf's list
    pub fn choice(&self, key: &str) -> usize {
        let Some(p) = self.d.unit.param(key) else { return 0 };
        let v = (self.cx.field)(key);
        let have = v.as_text();
        p.choices
            .iter()
            .position(|c| Some(super::build::choice_key(&self.d.unit.id, key, c)) == have)
            .unwrap_or((p.def as usize).min(p.choices.len().saturating_sub(1)))
    }

    /// The live frame's value of the output parameter `key` (Calf's order of the outputs)
    pub fn live(&self, key: &str) -> Option<f32> {
        let i = self.d.unit.frame_index(key)?;
        self.cx.frame.get(i).copied().filter(|v| v.is_finite())
    }

    /// The sample rate the filters are designed at
    pub fn sr(&self) -> f64 {
        if self.cx.rate > 0.0 { self.cx.rate } else { 44_100.0 }
    }
}

/// The hook of a unit's graph: what it draws over its screen, by the unit and the graph's `param` in the XML
pub fn hook(unit: &str, param: &str) -> Option<GraphKind> {
    graphs_freq::hook(unit, param)
        .or_else(|| graphs_dyn::hook(unit, param))
        .or_else(|| graphs_mod::hook(unit, param))
        .or_else(|| graphs_wave::hook(unit, param))
}

/// The scene of a screen without a graph: Calf's default grid (a frequency screen or the level lines)
pub fn empty_freq(_cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    Scene { lines: default_freq_grid(), ..Scene::new(d) }
}

pub fn empty_level(_cx: &SurfaceCx<'_>, d: &Wd) -> Scene {
    Scene { lines: level_grid(256.0, 0.4), ..Scene::new(d) }
}

/// The hook of a screen of this kind without a graph of its own
pub fn default_for(kind: ScreenKind) -> Option<GraphKind> {
    match kind {
        ScreenKind::Frequency => Some(GraphKind(empty_freq)),
        ScreenKind::Level => Some(GraphKind(empty_level)),
        ScreenKind::Plain => None,
    }
}

fn paint(c: [f32; 4]) -> Paint {
    Paint::Solid(Rgba { r: c[0], g: c[1], b: c[2], a: c[3] })
}

/// The row of a grid value, as `calf_line_graph_draw_graph` has it: `oy + sy/2 - (sy/2 - 1) * data` (the half is an
/// integer division there)
fn row(sy: usize, data: f32) -> f32 {
    let half = (sy / 2) as f32;
    PAD + half - (half - 1.0) * data
}

/// Where a legend goes (left of its text, baseline) in Calf's pixels; `None` when its line is off the screen
fn legend_at(s: &Scene, l: &Line) -> Option<(f32, f32, bool)> {
    if l.legend.is_empty() {
        return None;
    }
    let (sx, sy) = (s.sx as f32, s.sy as f32);
    let tw = text_w(&l.legend, LEGEND_PX);
    if l.vertical {
        let x = (PAD + l.pos * sx).floor() + 0.5;
        if x < PAD || x > PAD + sx {
            return None;
        }
        Some((x, PAD + sy - 2.0, true))
    } else {
        let y = row(s.sy, l.pos).floor() + 0.5;
        if y < PAD + LEGEND_H || y > PAD + sy {
            return None;
        }
        Some((PAD + sx - 4.0 - tw, y + LEGEND_H / 2.0 - 2.0, false))
    }
}

/// Clips a segment to the screen (Liang-Barsky), in canvas pixels
fn clip(a: (f32, f32), b: (f32, f32), r: (f32, f32, f32, f32)) -> Option<((f32, f32), (f32, f32))> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-dx, a.0 - r.0), (dx, r.2 - a.0), (-dy, a.1 - r.1), (dy, r.3 - a.1)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return None;
            }
        }
    }
    Some(((a.0 + t0 * dx, a.1 + t0 * dy), (a.0 + t1 * dx, a.1 + t1 * dy)))
}

/// A dashed line (cairo's dash of 2 on, 2 off)
fn dashed(c: &mut Canvas, a: (f32, f32), b: (f32, f32), k: f32, p: &Paint) {
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    let step = 2.0 * k;
    let (ux, uy) = ((b.0 - a.0) / len.max(1e-6), (b.1 - a.1) / len.max(1e-6));
    let mut t = 0.0;
    while t < len {
        let e = (t + step).min(len);
        c.line((a.0 + ux * t, a.1 + uy * t), (a.0 + ux * e, a.1 + uy * e), 1.0, Cap::Flat, p);
        t += 2.0 * step;
    }
}

/// Draws the unit's scene over its screen
pub fn draw(c: &mut Canvas, cx: &SurfaceCx<'_>, kind: GraphKind, d: &Wd) {
    let s = (kind.0)(cx, d);
    let k = d.k;
    let (sx, sy) = (s.sx as f32, s.sy as f32);
    let rect = (PAD * k, PAD * k, (PAD + sx) * k, (PAD + sy) * k);
    // the grid
    for l in &s.lines {
        let p = paint(l.rgba);
        let size = if l.legend.is_empty() {
            0.0
        } else if l.vertical {
            LEGEND_H + 5.0
        } else {
            text_w(&l.legend, LEGEND_PX) + 5.0
        };
        let (a, b) = if l.vertical {
            let x = (PAD + l.pos * sx).floor() + 0.5;
            ((x, PAD), (x, PAD + sy - size))
        } else {
            let y = row(s.sy, l.pos).floor() + 0.5;
            ((PAD, y), (PAD + sx - size, y))
        };
        let Some((a, b)) = clip((a.0 * k, a.1 * k), (b.0 * k, b.1 * k), rect) else { continue };
        if l.dash {
            dashed(c, a, b, k, &p);
        } else {
            c.line(a, b, 1.0, Cap::Flat, &p);
        }
    }
    // the curves
    for cv in &s.curves {
        let p = paint(cv.rgba);
        match cv.mode {
            2..=7 => bars(c, &s, cv, k, rect, &p),
            _ => polyline(c, &s, cv, k, rect, &p),
        }
    }
    free_parts(c, &s, k, rect);
    // the dots
    for dot in &s.dots {
        if !(dot.x.is_finite() && dot.y.is_finite()) {
            continue;
        }
        let (x, y) = (PAD + dot.x * sx, row(s.sy, dot.y));
        if x >= PAD && x <= PAD + sx && y >= PAD && y <= PAD + sy {
            c.fill_circle(x * k, y * k, dot.size * k, &paint([0.15, 0.2, 0.0, 1.0]));
        }
    }
}

/// The free parts of a scene (the goniometer)
fn free_parts(c: &mut Canvas, s: &Scene, k: f32, rect: (f32, f32, f32, f32)) {
    for g in &s.segs {
        if let Some((a, b)) = clip((g.a.0 * k, g.a.1 * k), (g.b.0 * k, g.b.1 * k), rect) {
            c.line(a, b, g.width, Cap::Flat, &paint(g.rgba));
        }
    }
    for (r, col) in &s.rects {
        let (x0, y0) = ((r[0] * k).max(rect.0), (r[1] * k).max(rect.1));
        let (x1, y1) = (((r[0] + r[2]) * k).min(rect.2), ((r[1] + r[3]) * k).min(rect.3));
        if x1 > x0 && y1 > y0 {
            c.fill_rect(x0, y0, x1 - x0, y1 - y0, Rgba { r: col[0], g: col[1], b: col[2], a: col[3] });
        }
    }
}

/// `calf_line_graph_draw_graph` for a line (mode 0) or a filled area (mode 1): the columns whose value is infinite
/// are skipped (a straight line joins the ones around them)
fn polyline(c: &mut Canvas, s: &Scene, cv: &Curve, k: f32, rect: (f32, f32, f32, f32), p: &Paint) {
    let mut pts: Vec<(f32, f32)> = Vec::new();
    let mut last: Option<(f32, f32)> = None;
    let n = s.sx.min(cv.data.len());
    for i in 0..n {
        let v = cv.data[i];
        let y = row(s.sy, v);
        let pt = (PAD + i as f32, y);
        if i > 0 && (v < f32::INFINITY || i == n - 1) {
            if v.is_nan() {
                continue;
            }
            if let (Some(l), true) = (last, cv.mode != 1)
                && let Some((a, b)) = clip((l.0 * k, l.1 * k), (pt.0 * k, pt.1 * k), rect)
            {
                c.line(a, b, cv.width.max(1.0), Cap::Round, p);
            }
            pts.push(pt);
            last = Some(pt);
        } else if i > 0 && last.is_some() {
            continue;
        } else {
            let st = (PAD, y);
            pts.push(st);
            last = Some(st);
        }
    }
    if cv.mode == 1 && pts.len() > 1 {
        let bottom = PAD + s.sy as f32;
        let mut poly: Vec<(f32, f32)> = pts.iter().map(|q| (q.0 * k, q.1.clamp(PAD, bottom) * k)).collect();
        poly.push((poly[poly.len() - 1].0, bottom * k));
        poly.push((poly[0].0, bottom * k));
        c.fill_polygon(&poly, p);
    }
}

/// The bar modes: 2 and 7 bars up from the bottom, 3 little boxes at the value, 4 and 5 bars from the middle line
fn bars(c: &mut Canvas, s: &Scene, cv: &Curve, k: f32, rect: (f32, f32, f32, f32), p: &Paint) {
    let mid = PAD + (s.sy / 2) as f32;
    let bottom_edge = PAD + s.sy as f32;
    let Paint::Solid(col) = p else { return };
    for i in 1..s.sx.min(cv.data.len()) {
        let v = cv.data[i];
        if !v.is_finite() {
            continue;
        }
        let y = row(s.sy, v);
        let (a, b) = match cv.mode {
            2 | 7 => (y, bottom_edge),
            3 => (y - 1.0, y + 1.0),
            _ => (y.min(mid), y.max(mid)),
        };
        let (top, bottom) = (a.max(rect.1 / k), b.min(rect.3 / k));
        if bottom > top {
            c.fill_rect((PAD + i as f32 - 1.0) * k, top * k, k, (bottom - top) * k, *col);
        }
    }
}

/// The legends of the screen, right aligned (the level lines) and centred (the frequency lines)
pub fn texts(cx: &SurfaceCx<'_>, graph: Option<GraphKind>, d: &Wd) -> Vec<SurfText> {
    let Some(g) = graph else { return Vec::new() };
    let s = (g.0)(cx, d);
    let k = d.k;
    let labels = s.labels.iter().map(|(x, y, t)| SurfText {
        x: x * k,
        y: y * k,
        px: LEGEND_PX * k,
        text: t.clone(),
        color: 0x59661f,
        centered: false,
    });
    s.lines
        .iter()
        .filter_map(|l| {
            let (x, y, centered) = legend_at(&s, l)?;
            Some(SurfText {
                x: x * k,
                y: y * k,
                px: LEGEND_PX * k,
                text: l.legend.clone(),
                color: LEGEND_COLOR,
                centered,
            })
        })
        .chain(labels)
        .collect()
}

/// The scene of a unit's graph with its parameters at Calf's defaults except `set`, its choice fields at the defaults
/// except `fields`, and a live frame (for the tests of every family)
#[cfg(test)]
pub fn tests_scene(unit: &str, param: &str, set: &[(&str, f64)], fields: &[(&str, &str)], frame: &[f32]) -> Scene {
    use super::reg::Wk;
    let u = super::params::unit(unit).expect("unit");
    let (w, h) = (400.0f32, 200.0f32);
    let wd = Wd { kind: Wk::Screen { kind: ScreenKind::Frequency, graph: None }, k: 1.0, w, h, unit: u };
    let value = |k: &str| {
        set.iter().find(|s| s.0 == k).map(|s| s.1).or_else(|| u.param(k).map(|p| f64::from(p.def))).unwrap_or(0.0)
    };
    let field = |k: &str| {
        if let Some(f) = fields.iter().find(|f| f.0 == k) {
            return lm_state::Value::text(f.1);
        }
        u.param(k)
            .filter(|p| p.is_choice())
            .map_or(lm_state::Value::default(), |p| {
                lm_state::Value::text(super::build::choice_key(&u.id, k, &p.choices[(p.def as usize).min(p.choices.len() - 1)]))
            })
    };
    let range = |k: &str| u.param(k).map_or((0.0, 1.0), |p| (f64::from(p.min), f64::from(p.max)));
    let cx = SurfaceCx {
        w,
        h,
        param: &value,
        field: &field,
        frame,
        active: None,
        range: &range,
        peaks: None,
        window: (0.0, 1.0),
        rate: 48_000.0,
        primary: "",
        tag: 0,
        zoom: 0.0,
        history: &[],
        press: (0.0, 0.0),
        base: &value,
        hover: None,
        bypass: false,
        local: &|_| None,
        dragging: None,
    };
    (hook(unit, param).unwrap_or_else(|| panic!("no hook for {unit} {param}")).0)(&cx, &wd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zero_db_line_is_at_four_tenths() {
        let l = db_line(6, 256.0, 0.4).unwrap();
        assert!((l.pos - 0.4).abs() < 1e-5);
        assert!(l.legend == "0 dBFS");
    }

    #[test]
    fn the_square_grid_pairs_horizontal_and_vertical_lines() {
        let g = square_grid();
        assert!(g.len() > 10);
        assert!(!g[0].vertical && g[1].vertical);
        assert!((g[1].pos - (0.5 + 0.5 * g[0].pos)).abs() < 1e-6);
    }
}
