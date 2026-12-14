//! Juicy Limiter's rack face: a compressor, a look-ahead limiter and a gate in one rack unit, 4U. A graphite plate with
//! three tabs (COMPRESSOR, LIMITADOR, GATE) that choose which knobs the unit shows, a live screen in the window at the
//! left, and two switches on the top (the 0.2 dB safety and the true peak).
//!
//! The screen draws the plugin's live frame over the last seconds (the history the panel keeps): the input's peaks and
//! the output's peaks as two columns, the part they share in grey (the overlap), the RMS detector's level as a line,
//! the gain reduction of the compressor and the limiter as a lane hanging from the top, and the markers of THRESH, GAIN
//! and CEIL. While one of the compressor's knobs (threshold, ratio, knee) moves, the screen shows its static transfer
//! curve instead. Under it, the layers' switches, the window's speed (2, 4 or 6 s) and the pause; a click on the screen
//! pauses it too. The panel's own switches are not saved in the plugin; the frame and the parameters are the plugin's.

use std::sync::LazyLock;

use crate::i18n::tr;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{Bind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "juicy-limiter";

/// The plugin's delays (its estimator's, its saturator's, in samples) and its static gain law, copied from
/// `lm_plugins_effects::juicy_core`: the tests of this crate check them against it
const TP_DELAY: usize = 24;
const OS_DELAY: usize = 64;

/// Samples of a time in milliseconds at `rate` (the plugin's rounding)
fn samples(ms: f64, rate: f64) -> usize {
    (ms * 0.001 * rate).round().max(0.0) as usize
}

fn to_db(x: f64) -> f64 {
    20.0 * (x.max(1e-30)).log10()
}

/// The compressor's static law: the reduction (dB) of a level (dB) over `thresh`, with the slope `s` (1 - 1/ratio) and
/// the knee's width (dB), quadratic inside the knee (the plugin's `Static::gr`, without the Vintage curve)
struct Static {
    thresh: f64,
    s: f64,
    width: f64,
}

impl Static {
    fn gr(&self, level: f64) -> f64 {
        let o = level - self.thresh;
        let w = self.width;
        let gr = if o <= -w / 2.0 {
            0.0
        } else if o < w / 2.0 {
            self.s * (o + w / 2.0).powi(2) / (2.0 * w)
        } else {
            self.s * o
        };
        gr.clamp(-24.0, 240.0)
    }
}

const PLATE: u32 = 0x2a2e35;
const INK: u32 = 0xe4e8ee;
const DIM: u32 = 0x8e98a6;
const TAB_ON: u32 = 0x3fd0c8;
const KNOB_BODY: u32 = 0x17191d;
const KNOB_MARK: u32 = 0xf2f2ee;
const BIG: RackKnob = RackKnob::new(KnobKind::Skirted, 40, KNOB_BODY, KNOB_MARK);
const STEPS: RackKnob = RackKnob::new(KnobKind::Stepped, 40, KNOB_BODY, KNOB_MARK).steps(8);

/// The screen: its window in the face, and the plot inside it (the screen's own coordinates)
const SCREEN: (f32, f32, f32, f32) = (14.0, 52.0, 420.0, 176.0);
const PLOT_L: f32 = 34.0;
const PLOT_R: f32 = 412.0;
const PLOT_T: f32 = 26.0;
const PLOT_B: f32 = 160.0;
/// The plot's levels, in dB (the bottom and the top)
const DB_LO: f32 = -48.0;
const DB_HI: f32 = 6.0;
/// The gain reduction lane, hanging from the top of the screen, and its full scale (dB)
const LANE_H: f32 = 16.0;
const LANE_DB: f32 = 24.0;

/// The knob grid: the columns' and the rows' centres
const COLS: [f32; 4] = [486.0, 556.0, 626.0, 696.0];
const ROWS: [f32; 2] = [94.0, 178.0];
/// The section readouts' window: the knob area (the origin subtracted from the face's coordinates)
const AREA: (f32, f32, f32, f32) = (440.0, 44.0, 306.0, 190.0);

/// The tabs and the top switches
const TABS: [(f32, u8); 3] = [(300.0, 0), (402.0, 1), (504.0, 2)];
const TAB_W: f32 = 96.0;
const TAB_H: f32 = 22.0;
const TAB_Y: f32 = 10.0;

/// The layers of the screen (the panel's own switches, on when nothing is set)
const LAYERS: [(&str, &str, u32); 5] = [
    ("layer.in", "Input", 0x3fd0c8),
    ("layer.out", "Output", 0xffb02e),
    ("layer.rms", "RMS", 0xf2f6fa),
    ("layer.gr", "Reduction", 0xff5a44),
    ("layer.marks", "Markers", 0xb9c2cc),
];
/// The screen's window of time (seconds), by the speed's key (the panel's own value: 1, 2 or 3; 2 when nothing is set)
const SPAN_KEY: &str = "span";

/// The colours of the screen
const SCREEN_BG: u32 = 0x06090b;
const GRID: u32 = 0x17212b;
const GRID_0: u32 = 0x2d3d4b;
const SCREEN_DIM: u32 = 0x6f8291;
const SCREEN_INK: u32 = 0xc9d6e0;
const RMS_COL: u32 = 0xf2f6fa;
const GR_COL: u32 = 0xff5a44;
const THRESH_COL: u32 = 0xf2d24b;
const GAIN_COL: u32 = 0x7ee787;
const CEIL_COL: u32 = 0xff4fa3;

/// The frame's values (the plugin's layout): the peaks, the RMS level, the reductions, the shown parameters
const V_IN: usize = 0;
const V_OUT: usize = 2;
const V_RMS: usize = 4;
const V_COMP_GR: usize = 5;
const V_LIM_GR: usize = 6;

pub fn draw_tab(c: &mut Canvas, on: bool, label: &str) {
    let (w, h) = (TAB_W, TAB_H);
    let fill = if on { TAB_ON } else { 0x1d2126 };
    c.fill_rrect(0.0, 0.0, w, h, 3.0, &Paint::Solid(Rgba::hex(fill)));
    c.stroke_rrect(
        0.5,
        0.5,
        w - 1.0,
        h - 1.0,
        3.0,
        1.0,
        &Paint::Solid(Rgba::hex(if on { 0x9ff2ea } else { 0x4a525c })),
    );
    let ink = if on { 0x0c1a1c } else { INK };
    kit::text_bold(c, w / 2.0, 7.0, label, 7.0, ink, Align::Center);
}

fn tab_compressor(c: &mut Canvas, on: bool) {
    draw_tab(c, on, tr("Compressor"));
}
fn tab_limiter(c: &mut Canvas, on: bool) {
    draw_tab(c, on, tr("Limiter"));
}
fn tab_gate(c: &mut Canvas, on: bool) {
    draw_tab(c, on, tr("Gate"));
}

/// A layer's switch: a lamp of its colour and its name (lit while the layer shows)
fn draw_layer(c: &mut Canvas, on: bool, name: &str, color: u32) {
    let (w, h) = (66.0, 22.0);
    let fill = if on { 0x1a2128 } else { 0x111418 };
    c.fill_rrect(0.0, 0.0, w, h, 3.0, &Paint::Solid(Rgba::hex(fill)));
    c.stroke_rrect(0.5, 0.5, w - 1.0, h - 1.0, 3.0, 1.0, &Paint::Solid(Rgba::hex(if on { color } else { 0x3a424c })));
    let lamp = if on { color } else { 0x2a3038 };
    c.fill_circle(9.0, h / 2.0, 2.6, &Paint::Solid(Rgba::hex(lamp)));
    kit::text(c, 16.0, 8.0, name, 4.6, if on { INK } else { DIM }, Align::Left);
}

macro_rules! layer_draw {
    ($name:ident, $index:expr) => {
        fn $name(c: &mut Canvas, on: bool) {
            let (_, label, color) = LAYERS[$index];
            draw_layer(c, on, tr(label), color);
        }
    };
}
layer_draw!(layer_in, 0);
layer_draw!(layer_out, 1);
layer_draw!(layer_rms, 2);
layer_draw!(layer_gr, 3);
layer_draw!(layer_marks, 4);

/// The speed's buttons: the window of 2, 4 or 6 seconds
fn draw_speed(c: &mut Canvas, on: bool, text: &str) {
    let (w, h) = (40.0, 22.0);
    let fill = if on { TAB_ON } else { 0x1d2126 };
    c.fill_rrect(0.0, 0.0, w, h, 3.0, &Paint::Solid(Rgba::hex(fill)));
    c.stroke_rrect(
        0.5,
        0.5,
        w - 1.0,
        h - 1.0,
        3.0,
        1.0,
        &Paint::Solid(Rgba::hex(if on { 0x9ff2ea } else { 0x4a525c })),
    );
    kit::text_bold(c, w / 2.0, 7.0, text, 6.6, if on { 0x0c1a1c } else { INK }, Align::Center);
}

fn speed_2(c: &mut Canvas, on: bool) {
    draw_speed(c, on, "2 S");
}
fn speed_4(c: &mut Canvas, on: bool) {
    draw_speed(c, on, "4 S");
}
fn speed_6(c: &mut Canvas, on: bool) {
    draw_speed(c, on, "6 S");
}

/// A hot spot that draws nothing: the screen's pause (a click on the screen)
fn draw_nothing(_: &mut Canvas, _: bool) {}

/// The pause's button: a lamp and its name
fn draw_pause(c: &mut Canvas, on: bool) {
    let (w, h) = (54.0, 22.0);
    let fill = if on { 0x3a1d18 } else { 0x111418 };
    c.fill_rrect(0.0, 0.0, w, h, 3.0, &Paint::Solid(Rgba::hex(fill)));
    c.stroke_rrect(0.5, 0.5, w - 1.0, h - 1.0, 3.0, 1.0, &Paint::Solid(Rgba::hex(if on { GR_COL } else { 0x4a525c })));
    kit::text_bold(c, w / 2.0, 7.0, tr("Pause"), 6.6, if on { 0xffd7d0 } else { INK }, Align::Center);
}

/// The tabs, the name and the top switches' legends
fn draw_header(c: &mut Canvas, _: &SurfaceCx<'_>) {
    kit::plate(c, 760.0, 280.0, Plate { color: PLATE, finish: Finish::Brushed });
    kit::text_bold(c, 18.0, 13.0, "JUICY LIMITER", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 31.0), (222.0, 31.0), 0.8, DIM);
    kit::text(c, 18.0, 36.0, tr("Compressor, limiter and gate"), 4.4, DIM, Align::Left);
    kit::text(c, 640.0, 36.0, tr("Safety"), 4.4, INK, Align::Center);
    kit::text(c, 716.0, 36.0, tr("True peak"), 4.4, INK, Align::Center);
    kit::rule(c, (440.0, 42.0), (746.0, 42.0), 0.6, 0x434a54);
    // the screen's window and its toolbar
    kit::window(c, SCREEN.0 - 4.0, SCREEN.1 - 4.0, SCREEN.2 + 8.0, SCREEN.3 + 8.0, 2.0, 0x030405);
    kit::text(c, 530.0, 243.0, tr("Speed"), 4.6, INK, Align::Right);
}

/// The compressor's knob legends, in the knob area: its names, the scales' ends and the ticks
fn legends(c: &mut Canvas, rows: &[(usize, usize, &'static str, &'static str, &'static str)]) {
    let (ox, oy) = (AREA.0, AREA.1);
    for &(col, row, name, lo, hi) in rows {
        let (x, y) = (COLS[col] - ox, ROWS[row] - oy);
        kit::scale(c, (x, y), 28.0, 11, 3.0, INK);
        kit::text(c, x, y + 34.0, tr(name), 5.0, INK, Align::Center);
        kit::text(c, x - 30.0, y + 24.0, lo, 3.6, DIM, Align::Center);
        // (the infinite stop's sign is drawn larger: its strokes are small)
        let hi_size = if hi == "∞" { 6.0 } else { 3.6 };
        kit::text(c, x + 30.0, y + 24.0, hi, hi_size, DIM, Align::Center);
    }
}

const COMP_LEGENDS: [(usize, usize, &'static str, &'static str, &'static str); 7] = [
    (0, 0, "Threshold", "-60", "0"),
    (1, 0, "Ratio", "1", "∞"),
    (2, 0, "Knee", "0", "100"),
    (3, 0, "Curve", "1", "8"),
    (0, 1, "Attack", "0", "1 s"),
    (1, 1, "Release", "0", "1 s"),
    (2, 1, "Sustain", "0", "1 s"),
];
const LIMIT_LEGENDS: [(usize, usize, &'static str, &'static str, &'static str); 7] = [
    (0, 0, "Gain", "-24", "24"),
    (1, 0, "Ceiling", "-24", "12"),
    (2, 0, "Saturation", "-24", "0"),
    (3, 0, "Curve", "1", "8"),
    (0, 1, "Look-ahead", "0", "100"),
    (1, 1, "Release", "0", "1 s"),
    (2, 1, "Sustain", "0", "1 s"),
];
const GATE_LEGENDS: [(usize, usize, &'static str, &'static str, &'static str); 3] =
    [(0, 0, "Threshold", "-80", "0"), (1, 0, "Gain", "0", "100"), (2, 0, "Release", "1", "1 s")];

fn draw_comp_legends(c: &mut Canvas, _: &SurfaceCx<'_>) {
    legends(c, &COMP_LEGENDS);
}
fn draw_limit_legends(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    legends(c, &LIMIT_LEGENDS);
    // the latency of the look-ahead: its samples, the estimator's and the saturator's, in ms
    let rate = cx.rate.max(1.0);
    let att = (cx.param)("limitAttack").clamp(0.0, 100.0);
    let tp = if (cx.param)("truePeak") >= 0.5 { TP_DELAY } else { 0 };
    let sat = if (cx.param)("sat") < 0.0 { OS_DELAY } else { 0 };
    let latency = (samples(att, rate) + tp + sat) as f64 / rate * 1000.0;
    let (x, y) = (COLS[3] - AREA.0, ROWS[1] - AREA.1);
    kit::text(c, x, y + 34.0, tr("Latency"), 5.0, INK, Align::Center);
    let shown = format!("{:.1} ms", latency).replace('.', ",");
    kit::text_bold(c, x, y + 48.0, &shown, 7.0, TAB_ON, Align::Center);
}
fn draw_gate_legends(c: &mut Canvas, _: &SurfaceCx<'_>) {
    legends(c, &GATE_LEGENDS);
}

/// The screen's grid and its figures, in the plot's coordinates
fn draw_grid(c: &mut Canvas) {
    let db_of = |db: f32| PLOT_B - (db - DB_LO) / (DB_HI - DB_LO) * (PLOT_B - PLOT_T);
    for (db, label) in [(-48.0f32, "-48"), (-36.0, "-36"), (-24.0, "-24"), (-12.0, "-12"), (0.0, "0"), (6.0, "+6")] {
        let y = db_of(db);
        c.fill_rect(PLOT_L, y, PLOT_R - PLOT_L, 1.0, Rgba::hex(if db == 0.0 { GRID_0 } else { GRID }));
        kit::text(c, PLOT_L - 6.0, y - 3.0, label, 4.0, SCREEN_DIM, Align::Right);
    }
    kit::text(c, PLOT_R, PLOT_B + 6.0, "0", 4.0, SCREEN_DIM, Align::Right);
}

/// A column of a plot from the bottom of the plot up to `db`, `width` pixels, at `x`, in `color` (with alpha)
fn column(c: &mut Canvas, x: f32, db: f32, width: f32, color: Rgba) {
    let top = (PLOT_B - (db.clamp(DB_LO, DB_HI) - DB_LO) / (DB_HI - DB_LO) * (PLOT_B - PLOT_T)).max(PLOT_T);
    c.fill_rect(x, top, width, PLOT_B - top, color);
}

/// The x of an age (ms) in a window of `span` ms: the newest at the right edge
fn x_of(age: f32, span: f32) -> f32 {
    PLOT_R - (age / span).clamp(0.0, 1.0) * (PLOT_R - PLOT_L)
}

/// The window's span (ms) from the panel's speed value (1, 2, 3 for 2, 4 and 6 seconds; 2 while none is set)
fn span_of(cx: &SurfaceCx<'_>) -> f32 {
    match (cx.local)(SPAN_KEY).unwrap_or(2.0).round() as i32 {
        1 => 2000.0,
        3 => 6000.0,
        _ => 4000.0,
    }
}

fn layer_on(cx: &SurfaceCx<'_>, key: &str) -> bool {
    (cx.local)(key).unwrap_or(1.0) >= 0.5
}

/// A dashed line across the plot at `db`, in `color`
/// The label sits under its line, at the left (`left`) or the right of the plot
fn marker(c: &mut Canvas, db: f32, color: u32, label: &str, left: bool) {
    let y = PLOT_B - (db.clamp(DB_LO, DB_HI) - DB_LO) / (DB_HI - DB_LO) * (PLOT_B - PLOT_T);
    let paint = Paint::Solid(Rgba::hex(color));
    let mut x = PLOT_L;
    while x < PLOT_R - 2.0 {
        c.line((x, y), ((x + 5.0).min(PLOT_R), y), 1.0, Cap::Flat, &paint);
        x += 8.0;
    }
    if left {
        kit::text(c, PLOT_L + 3.0, y + 2.0, label, 4.0, color, Align::Left);
    } else {
        kit::text(c, PLOT_R - 3.0, y + 2.0, label, 4.0, color, Align::Right);
    }
}

/// The static transfer curve of the compressor (input level, output level, both in dB), while its knob moves: the
/// shape the parameters give, with the gain, and the diagonal of unity
fn draw_transfer(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_grid(c);
    let thresh = (cx.param)("compThresh").clamp(-60.0, 0.0);
    let ratio = (cx.param)("compRatio").clamp(0.4, 31.0);
    let knee = (cx.param)("compKnee").clamp(0.0, 100.0) / 100.0 * 24.0;
    let s = if ratio >= 30.5 { 1.0 } else { 1.0 - 1.0 / ratio };
    let gain = (cx.param)("gain");
    let law = Static { thresh, s, width: knee };
    let at = |db: f32| {
        let y = PLOT_B - (db - DB_LO) / (DB_HI - DB_LO) * (PLOT_B - PLOT_T);
        let x = PLOT_L + (db - DB_LO) / (DB_HI - DB_LO) * (PLOT_R - PLOT_L);
        (x, y)
    };
    // the unity line
    let dotted = Paint::Solid(Rgba::hex(0x3d4b58));
    c.line(at(DB_LO), at(DB_HI), 1.0, Cap::Flat, &dotted);
    // the threshold's line
    marker(c, thresh as f32, THRESH_COL, tr("Threshold"), false);
    // the curve: the output (input + gain - reduction) for each input level
    let mut prev: Option<(f32, f32)> = None;
    let mut db = DB_LO;
    while db <= DB_HI {
        let out = db + gain as f32 - law.gr(f64::from(db)) as f32;
        let p = at(db);
        let p = (p.0, PLOT_B - (out.clamp(DB_LO, DB_HI) - DB_LO) / (DB_HI - DB_LO) * (PLOT_B - PLOT_T));
        if let Some(q) = prev {
            c.line(q, p, 2.0, Cap::Round, &Paint::Solid(Rgba::hex(0x3fd0c8)));
        }
        prev = Some(p);
        db += 0.5;
    }
    kit::text(c, PLOT_L + 4.0, PLOT_T + 2.0, tr("Transfer curve"), 4.6, SCREEN_INK, Align::Left);
}

/// The screen: the history of the frame as columns and lines, the gain reduction lane, the markers, the pause
fn draw_screen(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (w, h) = (cx.w, cx.h);
    c.fill_rect(0.0, 0.0, w, h, Rgba::hex(SCREEN_BG));
    let paused = (cx.local)(crate::spec::PAUSE).is_some_and(|v| v >= 0.5);
    let dragging = matches!(cx.dragging, Some("compThresh" | "compRatio" | "compKnee"));
    if dragging {
        draw_transfer(c, cx);
    } else {
        draw_grid(c);
        let span = span_of(cx);
        let (left, middle) = match span as u32 {
            2000 => ("-2 s", "-1 s"),
            6000 => ("-6 s", "-3 s"),
            _ => ("-4 s", "-2 s"),
        };
        kit::text(c, PLOT_L, PLOT_B + 6.0, left, 4.0, SCREEN_DIM, Align::Left);
        kit::text(c, (PLOT_L + PLOT_R) / 2.0, PLOT_B + 6.0, middle, 4.0, SCREEN_DIM, Align::Center);
        let history = cx.history;
        if layer_on(cx, "layer.marks") {
            marker(c, (cx.param)("compThresh").clamp(-60.0, 0.0) as f32, THRESH_COL, tr("Threshold"), false);
            marker(c, (cx.param)("gain") as f32, GAIN_COL, tr("Gain"), true);
            marker(c, (cx.param)("ceil") as f32, CEIL_COL, tr("Ceiling"), false);
        }
        let col_w = 2.0;
        let shared = Rgba::alpha(0xa9, 0xb4, 0xc0, 150);
        if layer_on(cx, "layer.in") || layer_on(cx, "layer.out") {
            for (age, frame) in history {
                let x = x_of(*age, span) - col_w;
                let input = frame.get(V_IN).copied().unwrap_or(0.0).max(frame.get(V_IN + 1).copied().unwrap_or(0.0));
                let output = frame.get(V_OUT).copied().unwrap_or(0.0).max(frame.get(V_OUT + 1).copied().unwrap_or(0.0));
                let (di, dout) = (to_db(f64::from(input)) as f32, to_db(f64::from(output)) as f32);
                if layer_on(cx, "layer.in") {
                    column(c, x, di, col_w, Rgba::alpha(0x3f, 0xd0, 0xc8, 110));
                }
                if layer_on(cx, "layer.out") {
                    column(c, x, dout, col_w, Rgba::alpha(0xff, 0xb0, 0x2e, 150));
                }
                if layer_on(cx, "layer.in") && layer_on(cx, "layer.out") {
                    // the overlap: where both reach, the neutral colour
                    column(c, x, di.min(dout), col_w, shared);
                }
            }
        }
        if layer_on(cx, "layer.rms") {
            let mut prev: Option<(f32, f32)> = None;
            for (age, frame) in history {
                let rms = frame.get(V_RMS).copied().unwrap_or(-200.0);
                if rms < -120.0 {
                    prev = None;
                    continue;
                }
                let p = (
                    x_of(*age, span),
                    PLOT_B - (rms.clamp(DB_LO, DB_HI) - DB_LO) / (DB_HI - DB_LO) * (PLOT_B - PLOT_T),
                );
                if let Some(q) = prev {
                    c.line(q, p, 1.2, Cap::Round, &Paint::Solid(Rgba::hex(RMS_COL)));
                }
                prev = Some(p);
            }
        }
        if layer_on(cx, "layer.gr") {
            for (age, frame) in history {
                let total = frame.get(V_COMP_GR).copied().unwrap_or(0.0) + frame.get(V_LIM_GR).copied().unwrap_or(0.0);
                let depth = (total.clamp(0.0, LANE_DB) / LANE_DB) * LANE_H;
                if depth > 0.05 {
                    c.fill_rect(x_of(*age, span) - 2.0, 4.0, 2.0, depth, Rgba::hex(GR_COL));
                }
            }
        }
    }
    if paused {
        kit::text_bold(c, PLOT_R, 6.0, tr("Pause"), 6.0, GR_COL, Align::Right);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let (sx, sy, sw, sh) = SCREEN;
    let mut controls = vec![
        kit::backdrop(760.0, 280.0, draw_header),
        // the tabs: which knobs the unit shows
        view_tab(TABS[0], "tab-compressor", tab_compressor, "Compressor"),
        view_tab(TABS[1], "tab-limiter", tab_limiter, "Limiter"),
        view_tab(TABS[2], "tab-gate", tab_gate, "Gate"),
        // the screen, its pause and its layers
        kit::live("screen", sx, sy, sw, sh, SCREEN_READS, draw_screen),
        crate::spec::toggle(
            Bind::Local { key: crate::spec::PAUSE, def: false },
            "pause-screen",
            sx,
            sy,
            sw,
            sh,
            draw_nothing,
            "Pause",
        )
        .tip("Pause the screen"),
    ];
    // the section legends, under the knobs of each tab
    controls.push(kit::readout("comp-legends", AREA.0, AREA.1, AREA.2, AREA.3, &[], draw_comp_legends).in_view_n(0));
    controls.push(
        kit::readout("limit-legends", AREA.0, AREA.1, AREA.2, AREA.3, LIMIT_READS, draw_limit_legends).in_view_n(1),
    );
    controls.push(kit::readout("gate-legends", AREA.0, AREA.1, AREA.2, AREA.3, &[], draw_gate_legends).in_view_n(2));
    // the layers' switches, the pause button and the speed
    for (k, (key, name, _)) in LAYERS.iter().enumerate() {
        let draw: fn(&mut Canvas, bool) = [layer_in, layer_out, layer_rms, layer_gr, layer_marks][k];
        let id: &'static str = Box::leak(format!("layer-{key}").into_boxed_str());
        controls.push(
            crate::spec::toggle(
                Bind::Local { key, def: true },
                id,
                14.0 + k as f32 * 70.0,
                236.0,
                66.0,
                22.0,
                draw,
                name,
            )
            .tip(name),
        );
    }
    controls.push(
        crate::spec::toggle(
            Bind::Local { key: crate::spec::PAUSE, def: false },
            "pause",
            366.0,
            236.0,
            54.0,
            22.0,
            draw_pause,
            "Pause",
        )
        .tip("Pause"),
    );
    for (id, value, def, draw, name) in [
        ("span-2", 1.0, false, speed_2 as fn(&mut Canvas, bool), "2 s"),
        ("span-4", 2.0, true, speed_4 as fn(&mut Canvas, bool), "4 s"),
        ("span-6", 3.0, false, speed_6 as fn(&mut Canvas, bool), "6 s"),
    ] {
        let x = 540.0 + [0.0, 46.0, 92.0][(value as usize) - 1];
        controls.push(
            crate::spec::toggle(Bind::LocalStep { key: SPAN_KEY, value, def }, id, x, 236.0, 40.0, 22.0, draw, name)
                .tip(name),
        );
    }
    // the knobs of each tab
    let knob = |key: &'static str,
                col: usize,
                row: usize,
                k: RackKnob,
                step: f64,
                name: &'static str,
                unit: &'static str,
                view: u8| { kit::knob(key, COLS[col], ROWS[row], k, step, name, unit).in_view_n(view) };
    // COMPRESSOR
    controls.push(knob("compThresh", 0, 0, BIG, 0.5, "Threshold", "dB", 0));
    controls.push(knob("compRatio", 1, 0, BIG, 0.1, "Ratio", ":1", 0).log());
    controls.push(knob("compKnee", 2, 0, BIG, 1.0, "Knee", "%", 0));
    controls.push(knob("compCurve", 3, 0, STEPS, 1.0, "Curve", "", 0));
    controls.push(knob("compAttack", 0, 1, BIG, 1.0, "Attack", "ms", 0));
    controls.push(knob("compRelease", 1, 1, BIG, 5.0, "Release", "ms", 0));
    controls.push(knob("compSustain", 2, 1, BIG, 1.0, "Sustain", "ms", 0));
    // LIMITER
    controls.push(knob("gain", 0, 0, BIG, 0.5, "Gain", "dB", 1));
    controls.push(knob("ceil", 1, 0, BIG, 0.5, "Ceiling", "dB", 1));
    controls.push(knob("sat", 2, 0, BIG, 0.5, "Saturation", "dB", 1));
    controls.push(knob("limitCurve", 3, 0, STEPS, 1.0, "Curve", "", 1));
    controls.push(knob("limitAttack", 0, 1, BIG, 0.1, "Look-ahead", "ms", 1));
    controls.push(knob("limitRelease", 1, 1, BIG, 5.0, "Release", "ms", 1));
    controls.push(knob("limitSustain", 2, 1, BIG, 1.0, "Sustain", "ms", 1));
    // GATE
    controls.push(knob("gateThresh", 0, 0, BIG, 0.5, "Threshold", "dB", 2));
    controls.push(knob("gateGain", 1, 0, BIG, 1.0, "Gain", "%", 2));
    controls.push(knob("gateRelease", 2, 0, BIG, 5.0, "Release", "ms", 2).log());
    // the switches on the top
    controls.push(kit::switch("safety", 640.0, 22.0, SwitchKind::LitButton, 0xffb02e, "Safety"));
    controls.push(kit::switch("truePeak", 716.0, 22.0, SwitchKind::LitButton, 0x3fd0c8, "True peak"));
    PanelSpec {
        plugin: ID,
        size: rack_size(4, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});

/// What the LIMIT tab's latency reads: the look-ahead, the true peak and the saturator (their delays add up)
const LIMIT_READS: &[&str] = &["limitAttack", "truePeak", "sat"];

/// What the screen reads of the parameters (its transfer curve)
const SCREEN_READS: &[&str] = &["compThresh", "compRatio", "compKnee", "gain", "ceil"];

/// A view's tab: a toggle that selects the view, drawn by `draw`
fn view_tab(at: (f32, u8), id: &'static str, draw: fn(&mut Canvas, bool), name: &'static str) -> crate::spec::Control {
    let (x, view) = (at.0, at.1);
    crate::spec::toggle(Bind::View(view), id, x, TAB_Y, TAB_W, TAB_H, draw, name).tip(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rackkit::{Shown, check, preview_shown};

    /// The plugin's parameters: (key, default, min, max)
    fn params() -> Vec<(&'static str, f64, f64, f64)> {
        lm_plugins_effects::juicy_limiter::DESCRIPTOR
            .schema()
            .params
            .iter()
            .map(|p| (p.key, p.def, p.min, p.max))
            .collect()
    }

    /// The face passes the kit's checks with the plugin's parameters, and every one of them is on the face
    #[test]
    fn the_face_is_sound_and_binds_every_parameter() {
        let notes = check(&FACE, ID, &params()).expect("the face's checks");
        assert!(notes.is_empty(), "every parameter on the face: {notes:?}");
    }

    /// The constants and the static law copied from the plugin's core are the plugin's own
    #[test]
    fn the_copied_constants_are_the_plugins() {
        use lm_plugins_effects::juicy_core as core;
        assert_eq!(TP_DELAY, core::TP_DELAY);
        assert_eq!(OS_DELAY, core::OS_DELAY);
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            for ms in [0.0, 2.0, 100.0] {
                assert_eq!(samples(ms, rate), core::samples(ms, rate));
            }
        }
        for (thresh, s, width) in [(-14.0, 0.75, 6.0), (-60.0, 1.0, 0.0), (-30.0, 0.5, 24.0)] {
            let mine = Static { thresh, s, width };
            let theirs = core::Static { thresh, s, width, vintage: false };
            for level in (-60..=6).map(f64::from) {
                assert!((mine.gr(level) - theirs.gr(level)).abs() < 1e-12, "the law at {level} dB");
            }
        }
    }

    /// The screen draws the history it is given: a picture with a loud history differs from one without
    #[test]
    fn the_screen_draws_its_history() {
        let params = params();
        let of = |key: &str| {
            let p = params.iter().find(|p| p.0 == key).expect("a parameter");
            (p.1, p.2, p.3)
        };
        let history: Vec<(f32, Vec<f32>)> = (0..200)
            .map(|i| {
                let age = (199 - i) as f32 * 30.0;
                let kick = if i % 16 == 0 { 0.95f32 } else { 0.4 };
                let mut frame = vec![0.0f32; 36];
                frame[0] = kick;
                frame[1] = kick * 0.9;
                frame[2] = 0.9;
                frame[3] = 0.9;
                frame[4] = -12.0;
                frame[5] = 3.0;
                (age, frame)
            })
            .collect();
        let quiet = preview_shown(&FACE, &of, &Shown::default(), 1.0);
        let loud = preview_shown(&FACE, &of, &Shown { history: &history, ..Shown::default() }, 1.0);
        let differ = (52..228)
            .flat_map(|y| (14..434).map(move |x| (x, y)))
            .filter(|&(x, y)| quiet.pixel(x, y) != loud.pixel(x, y))
            .count();
        assert!(differ > 2000, "the history is drawn on the screen: {differ} pixels differ");
    }
}
