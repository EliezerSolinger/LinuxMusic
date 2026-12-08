//! Dynamics Processor's rack face: a digital dynamics processor of the nineties, 2U. Graphite anodized plate with an
//! orange stripe, a green LCD on the left that draws the gain curve (the output level for each input level) with a
//! point for each side where the signal is now, and its figures in decibels; a pair of LED columns for the levels;
//! light metal encoders on printed scales in three groups (gain, envelope, stereo link).
//!
//! The four parameters and the stereo-link choice field are on the face. The curve itself is edited in the full
//! panel; here it is only read, for the screen. The live frame is the level each side was read at (two values, 0 to 1).

use std::sync::LazyLock;

use crate::raster::{Canvas, Paint, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "dynamicsprocessor";

const INK: u32 = 0xe4e6e8;
const DIM: u32 = 0x9a9fa6;
const ORANGE: u32 = 0xe0832a;
const PLATE: u32 = 0x35383d;
const KNOB: RackKnob = RackKnob::new(KnobKind::Encoder, 38, 0xb9bdc3, 0x16171a);
const SMALL: RackKnob = RackKnob::new(KnobKind::Encoder, 30, 0xb9bdc3, 0x16171a);
const ROW: f32 = 68.0;
/// The screen's window and the LED columns
const SCREEN: (f32, f32, f32, f32) = (18.0, 36.0, 244.0, 90.0);
const BARS: (f32, f32) = (284.0, 36.0);
const COLS: [f32; 4] = [366.0, 440.0, 532.0, 606.0];
const LINK_X: f32 = 700.0;
const MODES: [&str; 3] = ["maximum", "average", "unlinked"];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Anodized });
    // maker, model and a stripe
    c.fill_rect(18.0, 12.0, 3.0, 17.0, Rgba::hex(ORANGE));
    kit::text_bold(c, 28.0, 11.0, "CALDER", 12.0, INK, Align::Left);
    kit::text(c, 106.0, 12.0, "DSP-9", 7.0, ORANGE, Align::Left);
    kit::text(c, 106.0, 22.0, "DYNAMICS PROCESSOR", 4.2, DIM, Align::Left);
    kit::text(c, 262.0, 22.0, "GAIN CURVE", 4.2, DIM, Align::Right);
    kit::window(c, SCREEN.0, SCREEN.1, SCREEN.2, SCREEN.3, 2.0, 0x0a0b08);
    // the LED columns
    kit::window(c, BARS.0 - 5.0, BARS.1 - 4.0, 30.0, 82.0, 2.0, 0x08090a);
    kit::text(c, BARS.0 + 3.0, 14.0, "INPUT", 4.2, INK, Align::Center);
    kit::text(c, BARS.0 + 3.0, 22.0, "LEVEL", 4.2, INK, Align::Center);
    kit::text(c, BARS.0 + 3.0, 124.0, "L", 4.2, INK, Align::Center);
    kit::text(c, BARS.0 + 17.0, 124.0, "R", 4.2, INK, Align::Center);
    for (db, y) in [("0", 40.0), ("-12", 64.0), ("-24", 88.0)] {
        kit::text(c, BARS.0 - 9.0, y, db, 3.5, DIM, Align::Right);
    }
    // groups under a broken line
    let group = |c: &mut Canvas, from: f32, to: f32, name: &str| {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.4) / 2.0 + 5.0;
        kit::rule(c, (from, 13.0), (mid - half, 13.0), 0.8, DIM);
        kit::rule(c, (mid + half, 13.0), (to, 13.0), 0.8, DIM);
        kit::text(c, mid, 10.5, name, 4.4, INK, Align::Center);
    };
    group(c, COLS[0] - 34.0, COLS[1] + 34.0, "GAIN");
    group(c, COLS[2] - 34.0, COLS[3] + 34.0, "ENVELOPE");
    group(c, LINK_X - 34.0, LINK_X + 34.0, "STEREO");
    for (x, name, lo, hi) in [
        (COLS[0], "INPUT", "0", "5"),
        (COLS[1], "OUTPUT", "0", "5"),
        (COLS[2], "ATTACK MS", "1", "500"),
        (COLS[3], "RELEASE MS", "1", "500"),
    ] {
        kit::scale(c, (x, ROW), 25.0, 11, 2.2, INK);
        kit::text(c, x - 17.0, ROW + 28.0, lo, 3.6, DIM, Align::Center);
        kit::text(c, x + 17.0, ROW + 28.0, hi, 3.6, DIM, Align::Center);
        kit::text(c, x, 104.0, name, 4.6, INK, Align::Center);
    }
    kit::scale(c, (LINK_X, ROW), 21.0, 3, 2.6, INK);
    kit::scale_labels(c, (LINK_X, ROW), 30.0, &["MAX", "AVG", "UNL"], 3.6, INK);
    kit::text(c, LINK_X, 104.0, "LINK", 4.6, INK, Align::Center);
    // a serial line and screws
    kit::text(c, 744.0, 126.0, "SER 9-30417", 3.5, DIM, Align::Right);
    kit::screw(c, 744.0, 10.0, 1.6, 40.0);
    kit::screw(c, 16.0, 130.0, 1.6, 120.0);
}

/// Decibels as the screen writes them
fn db(level: f32) -> String {
    if level < 1e-4 { "-INF".to_string() } else { kit::number(f64::from(20.0 * level.log10()), 1, 5) }
}

/// The curve's value at an input level 0 to 1 (a straight line when the field is not a list)
fn curve_at(points: &[f32], x: f32) -> f32 {
    if points.len() < 2 {
        return x;
    }
    let p = x.clamp(0.0, 1.0) * points.len() as f32 - 1.0;
    let i = p.floor().clamp(0.0, points.len() as f32 - 2.0);
    let t = (p - i).clamp(0.0, 1.0);
    points[i as usize] * (1.0 - t) + points[i as usize + 1] * t
}

/// The screen: the curve with its grid at the left, the live points, and the figures at the right
fn draw_screen(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let g = Glass::LcdGreen;
    let (_, ink, faint) = g.colors();
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, g);
    let points: Vec<f32> = (cx.field)("curve").items().filter_map(|v| v.as_real()).map(|v| v as f32).collect();
    // the graph's square
    let (gx, gy, gs) = (9.0, 7.0, 76.0);
    c.fill_rect(gx, gy, gs, gs, Rgba::alpha(0, 0, 0, 14));
    for k in 0..=4 {
        let t = k as f32 / 4.0;
        let tone = if k == 0 || k == 4 { ink } else { faint };
        kit::rule(c, (gx + gs * t, gy), (gx + gs * t, gy + gs), 0.6, tone);
        kit::rule(c, (gx, gy + gs * t), (gx + gs, gy + gs * t), 0.6, tone);
    }
    // the straight line (no change), faint, then the curve
    kit::rule(c, (gx, gy + gs), (gx + gs, gy), 0.5, faint);
    let at = |x: f32| (gx + gs * x, gy + gs * (1.0 - curve_at(&points, x).clamp(0.0, 1.0)));
    let steps = 76;
    for k in 0..steps {
        let (a, b) = (at(k as f32 / steps as f32), at((k + 1) as f32 / steps as f32));
        kit::rule(c, a, b, 1.3, ink);
    }
    // a point for each side where its gain was read
    let levels = [cx.live(0, 0.0).clamp(0.0, 1.0), cx.live(1, 0.0).clamp(0.0, 1.0)];
    for (k, l) in levels.iter().enumerate() {
        if *l > 1e-4 {
            let (px, py) = at(*l);
            c.fill_circle(px, py, 2.6 - k as f32 * 0.5, &Paint::Solid(Rgba::hex(ink)));
            kit::rule(c, (px, py), (px, gy + gs), 0.5, ink);
        }
    }
    kit::lcd_text(c, gx - 1.0, gy + gs + 1.0, "IN", 3.5, g, Align::Left);
    kit::lcd_text(c, gx + gs, gy + gs + 1.0, "OUT", 3.5, g, Align::Right);
    // the figures: levels in and out of each side, then the settings
    let x0 = gs + 20.0;
    let right = cx.w - 8.0;
    kit::lcd_text(c, x0, 6.0, "DB", 3.8, g, Align::Left);
    kit::lcd_text(c, x0 + 68.0, 6.0, "IN", 3.8, g, Align::Right);
    kit::lcd_text(c, right, 6.0, "OUT", 3.8, g, Align::Right);
    for (k, l) in levels.iter().enumerate() {
        let y = 16.0 + 10.0 * k as f32;
        let out = if *l > 1e-4 { db(curve_at(&points, *l).max(0.0)) } else { "-INF".to_string() };
        kit::lcd_text(c, x0, y, if k == 0 { "L" } else { "R" }, 4.6, g, Align::Left);
        kit::lcd_text(c, x0 + 68.0, y, &db(*l), 4.6, g, Align::Right);
        kit::lcd_text(c, right, y, &out, 4.6, g, Align::Right);
    }
    kit::rule(c, (x0, 40.0), (right, 40.0), 0.6, ink);
    let (p, gain_db) = (cx.param, |v: f64| if v < 1e-3 { "-INF".to_string() } else { kit::number(20.0 * v.log10(), 1, 5) });
    let rows = [
        ("IN GAIN", format!("{} DB", gain_db(p("inputGain")))),
        ("OUT GAIN", format!("{} DB", gain_db(p("outputGain")))),
        ("ATTACK", format!("{} MS", kit::number(p("attackTime"), 0, 3))),
        ("RELEASE", format!("{} MS", kit::number(p("releaseTime"), 0, 3))),
    ];
    for (k, (name, value)) in rows.iter().enumerate() {
        let y = 45.0 + 8.0 * k as f32;
        kit::lcd_text(c, x0, y, name, 3.8, g, Align::Left);
        kit::lcd_text(c, right, y, value, 3.8, g, Align::Right);
    }
    let mode = (cx.field)("stereoMode");
    let name = match mode.as_text().unwrap_or("maximum") {
        "average" => "AVERAGE",
        "unlinked" => "UNLINKED",
        _ => "MAXIMUM",
    };
    kit::lcd_text(c, x0, 78.0, "LINK", 3.8, g, Align::Left);
    kit::lcd_text(c, right, 78.0, name, 3.8, g, Align::Right);
}

/// The two LED columns: each side's level, 36 dB of them
fn draw_bars(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for i in 0..2 {
        let level = kit::held(cx, i, 1.2);
        kit::led_bar(c, i as f32 * 14.0, 0.0, 8.0, cx.h, 18, kit::meter_level(level, 36.0), 0.75, 0.92);
    }
}

/// A surface that also redraws when the curve or the link field changes
fn reading(mut control: Control, fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = fields;
    }
    control
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: PLATE,
    controls: vec![
        kit::backdrop(760.0, 140.0, draw_face),
        reading(
            kit::live("screen", SCREEN.0, SCREEN.1, SCREEN.2, SCREEN.3, &["inputGain", "outputGain", "attackTime", "releaseTime"], draw_screen),
            &["curve", "stereoMode"],
        ),
        kit::live("bars", BARS.0, BARS.1 + 2.0, 22.0, 78.0, &[], draw_bars),
        kit::knob("inputGain", COLS[0], ROW, KNOB, 0.05, "Input gain", ""),
        kit::knob("outputGain", COLS[1], ROW, KNOB, 0.05, "Output gain", ""),
        kit::knob("attackTime", COLS[2], ROW, KNOB, 1.0, "Attack", "ms").log(),
        kit::knob("releaseTime", COLS[3], ROW, KNOB, 5.0, "Release", "ms").log(),
        kit::knob("stereoMode", LINK_X, ROW, SMALL, 1.0, "Stereo link", "").choices(&MODES),
    ],
    labels: vec![],
    file_drop: None,
});
