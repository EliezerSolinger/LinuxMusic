//! Wave Shaper's rack face: a harmonic saturator of the late seventies, 1U. Mustard-yellow baked enamel, black
//! skirted knobs for the input and output gains, a push button with its LED for the input clip, and a small amber
//! window that draws the transfer curve from the plugin's `shape` field. The live frame (the peak of each side after
//! the input gain) puts a dot on the curve where the signal is, and drives a pair of LED bars labelled in dB.
//!
//! The three parameters are all on the face; the curve is edited in the full panel (the face only shows it).

use std::sync::LazyLock;

use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "waveshaper";

const INK: u32 = 0x211c12;
const SOFT: u32 = 0x5f4c1c;
const RED: u32 = 0xb02a1c;
const KNOB: RackKnob = RackKnob::new(KnobKind::Skirted, 28, 0x1b1b1a, 0xf0e8d0);
/// The centres' line, the knobs and the curve window
const ROW: f32 = 35.0;
const IN_X: f32 = 222.0;
const CLIP_X: f32 = 284.0;
const OUT_X: f32 = 544.0;
const SCOPE: (f32, f32, f32, f32) = (326.0, 17.0, 140.0, 38.0);
/// The drive bars: left edge, width, the two rows' tops
const BAR_X: f32 = 596.0;
const BAR_W: f32 = 118.0;
/// The bars read from -36 dB to +12 dB around the input's full scale
const BAR_DB: (f32, f32) = (-36.0, 12.0);

fn dial(c: &mut Canvas, x: f32, name: &str) {
    kit::scale(c, (x, ROW), 18.0, 11, 2.2, INK);
    kit::scale_labels(c, (x, ROW), 23.5, &["0", "1", "2", "3", "4", "5"], 3.8, INK);
    kit::text(c, x, 57.0, name, 4.6, INK, Align::Center);
}

/// A group's name over a line that stops short of it, from `from` to `to`
fn group(c: &mut Canvas, from: f32, to: f32, name: &str) {
    let mid = (from + to) / 2.0;
    let half = kit::text_width(name, 4.2) / 2.0 + 5.0;
    kit::rule(c, (from, 7.0), (mid - half, 7.0), 0.8, INK);
    kit::rule(c, (mid + half, 7.0), (to, 7.0), 0.8, INK);
    kit::text(c, mid, 4.8, name, 4.2, INK, Align::Center);
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0xdcae34, finish: Finish::Enamel });
    // the maker's block
    kit::text_bold(c, 18.0, 11.0, "DUNMORE", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 30.0), (142.0, 30.0), 0.8, RED);
    kit::text(c, 18.0, 35.0, "SIGNAL SYSTEMS", 4.2, INK, Align::Left);
    kit::text_bold(c, 18.0, 47.0, "HS-20", 7.5, INK, Align::Left);
    kit::text(c, 18.0, 58.0, "HARMONIC SATURATOR", 4.2, SOFT, Align::Left);
    kit::rule(c, (170.0, 10.0), (170.0, 60.0), 0.6, SOFT);
    group(c, 196.0, 310.0, "INPUT");
    dial(c, IN_X, "GAIN");
    kit::text(c, CLIP_X, 57.0, "CLIP", 4.6, INK, Align::Center);
    group(c, 322.0, 470.0, "TRANSFER CURVE");
    let (x, y, w, h) = SCOPE;
    kit::window(c, x - 3.0, y - 3.0, w + 6.0, h + 6.0, 2.5, 0x050302);
    kit::text(c, x + w / 2.0, 61.0, "SIGNAL ON CURVE", 3.8, SOFT, Align::Center);
    group(c, 500.0, 586.0, "OUTPUT");
    dial(c, OUT_X, "LEVEL");
    group(c, 592.0, 722.0, "DRIVE");
    // the bars' legends: channel at the left, the dB marks under
    kit::text(c, BAR_X - 6.0, 17.5, "L", 4.2, INK, Align::Right);
    kit::text(c, BAR_X - 6.0, 30.5, "R", 4.2, INK, Align::Right);
    let at = |db: f32| BAR_X + BAR_W * (db - BAR_DB.0) / (BAR_DB.1 - BAR_DB.0);
    for db in [-36.0, -24.0, -12.0, 0.0, 12.0] {
        let color = if db == 0.0 { RED } else { INK };
        let tick = if db == 12.0 { at(db) - 1.0 } else { at(db) };
        kit::rule(c, (tick, 41.0), (tick, 44.0), 0.7, color);
        let label = if db > 0.0 { format!("+{db:.0}") } else { format!("{db:.0}") };
        kit::text(c, at(db).min(BAR_X + BAR_W - 5.0), 46.5, &label, 3.8, color, Align::Center);
    }
    kit::text(c, BAR_X + BAR_W / 2.0, 57.0, "PEAK AFTER INPUT GAIN, DB", 3.8, SOFT, Align::Center);
    kit::screw(c, 744.0, 13.0, 2.6, 35.0);
    kit::screw(c, 744.0, 57.0, 2.6, 120.0);
}

/// The curve point for an input level `t` (0 to 1), read from the stored list as a curve over the same range
fn curve_at(points: &[f64], t: f32) -> f32 {
    match points.len() {
        0 => t,
        1 => points[0] as f32,
        n => {
            let x = (t.clamp(0.0, 1.0) * (n - 1) as f32).min((n - 1) as f32);
            let j = (x.floor() as usize).min(n - 2);
            let f = x - j as f32;
            points[j] as f32 * (1.0 - f) + points[j + 1] as f32 * f
        }
    }
}

/// The window: the curve mirrored about the middle (the shaper treats both signs alike), its grid, and where the
/// two sides' peaks are
fn draw_scope(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Amber);
    let (lit, dim) = (Rgba::hex(0xffa41e), Rgba::alpha(255, 164, 30, 46));
    let (mx, my) = (cx.w / 2.0, cx.h / 2.0);
    let (ax, ay) = (mx - 4.0, my - 4.0);
    // graticule: the axes and quarter marks
    c.line((2.0, my), (cx.w - 2.0, my), 0.5, Cap::Flat, &Paint::Solid(dim));
    c.line((mx, 2.0), (mx, cx.h - 2.0), 0.5, Cap::Flat, &Paint::Solid(dim));
    for k in [-1.0f32, -0.5, 0.5, 1.0] {
        c.line((mx + ax * k, my - 1.5), (mx + ax * k, my + 1.5), 0.5, Cap::Flat, &Paint::Solid(dim));
        c.line((mx - 1.5, my + ay * k), (mx + 1.5, my + ay * k), 0.5, Cap::Flat, &Paint::Solid(dim));
    }
    // the unshaped line, faint, to compare with
    c.line((mx - ax, my + ay), (mx + ax, my - ay), 0.5, Cap::Flat, &Paint::Solid(dim));
    let shape = (cx.field)("shape");
    let points: Vec<f64> = shape.items().filter_map(|v| v.as_real()).collect();
    let steps = 70;
    let pt = |s: f32| {
        let t = s.abs();
        let v = curve_at(&points, t).clamp(0.0, 1.0) * s.signum();
        (mx + ax * s, my - ay * v)
    };
    let mut prev = pt(-1.0);
    for k in 1..=2 * steps {
        let next = pt(-1.0 + k as f32 / steps as f32);
        c.line((prev.0 - 0.0, prev.1), next, 1.5, Cap::Round, &Paint::Solid(lit));
        prev = next;
    }
    // the signal: a dot at each side's peak (an input past full scale sits at the end of the curve)
    for (i, side) in [1.0f32, -1.0].into_iter().enumerate() {
        let peak = kit::held(cx, i, 1.5);
        if peak > 0.0 {
            let (x, y) = pt(peak.min(1.0) * side);
            c.fill_circle(x, y, 3.2, &Paint::Solid(Rgba::alpha(255, 200, 90, 70)));
            c.fill_circle(x, y, 1.7, &Paint::Solid(Rgba::rgb(255, 236, 170)));
        }
    }
}

/// The bars: each side's peak after the input gain, 24 segments of 2 dB, red from full scale up
fn draw_bars(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let span = BAR_DB.1 - BAR_DB.0;
    let zero = -BAR_DB.0 / span;
    for side in 0..2 {
        let level = kit::meter_level(kit::held(cx, side, 1.2) * 0.25, span);
        kit::led_bar(c, 0.0, side as f32 * 13.0, cx.w, 8.0, 24, level, zero - 0.2, zero);
    }
}

/// A readout that also redraws when the curve changes
fn reading(mut control: Control, fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = fields;
    }
    control
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let (sx, sy, sw, sh) = SCOPE;
    let controls = vec![
        kit::backdrop(760.0, 70.0, draw_face),
        reading(kit::live("curve", sx, sy, sw, sh, &[], draw_scope), &["shape"]),
        kit::live("drive", BAR_X, 17.0, BAR_W, 21.0, &[], draw_bars),
        kit::knob("inputGain", IN_X, ROW, KNOB, 0.05, "Input gain", ""),
        kit::knob("outputGain", OUT_X, ROW, KNOB, 0.05, "Output level", ""),
        kit::switch("clipInput", CLIP_X, ROW, SwitchKind::LedButton, 0xff3a22, "Clip input"),
    ];
    PanelSpec {
        plugin: ID,
        size: rack_size(1, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: 0xdcae34,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
