//! TAP Dynamics' rack face: a digital dynamics processor of the nineties, 2U. A brushed silver plate with a teal
//! stripe, black rack caps on printed scales, and a fluorescent screen that draws the transfer curve of the chosen
//! function (the output level for each input level, in dB) with a point for each side where the signal is now, and
//! its figures. Two LED columns show the gain reduction of each side.
//!
//! The four parameters and the two choice fields (the function, the stereo link) are on the face. The curve is the
//! port's own table (`lm_plugins_effects::curve_dynamics`), so the screen draws what the port does. The live frame is
//! the envelope volume of each side and its gain adjustment (dB), four values in the port's order.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "curvedynamics";

const INK: u32 = 0x1d1f23;
const DIM: u32 = 0x4b4f57;
const TEAL: u32 = 0x1aa39a;
const PLATE: u32 = 0xbfc2c7;
const CAP: RackKnob = RackKnob::new(KnobKind::RackCap, 30, 0x2b2e33, 0xf2f2f2);
const CURVE_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 36, 0x2b2e33, INK).steps(15);
const LINK_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 24, 0x2b2e33, INK).steps(3);
const ROW: f32 = 78.0;
/// The screen's window and the two LED columns
const SCREEN: (f32, f32, f32, f32) = (18.0, 34.0, 300.0, 100.0);
const BARS: (f32, f32, f32, f32) = (332.0, 34.0, 52.0, 100.0);
/// The knobs' centres: attack, release, offset gain, makeup gain, function, stereo link
const COLS: [f32; 6] = [432.0, 490.0, 548.0, 606.0, 676.0, 732.0];
/// The port's transfer curves and keys, copied from `lm_plugins_effects::curve_dynamics` (the test at the end of
/// this file checks that they are the same)
const FUNCTION_KEYS: [&str; 15] = [
    "compress2to1At6",
    "compress2to1At9",
    "compress2to1At12",
    "compress2to1At18",
    "compress2p5to1At12",
    "compress3to1At12",
    "compress3to1At15",
    "compressGate",
    "expander",
    "limit6",
    "limit12",
    "gateHard35",
    "softLimit",
    "softKneeGate24",
    "softGate36",
];
const LINK_KEYS: [&str; 3] = ["independent", "average", "maximum"];
const CURVES: [&[[f32; 2]]; 15] = [
    &[[-80.0, -80.0], [-6.0, -6.0], [0.0, -3.8], [20.0, 3.5]],
    &[[-80.0, -80.0], [-9.0, -9.0], [0.0, -5.3], [20.0, 2.9]],
    &[[-80.0, -80.0], [-12.0, -12.0], [0.0, -6.8], [20.0, 1.9]],
    &[[-80.0, -80.0], [-18.0, -18.0], [0.0, -9.8], [20.0, -0.7]],
    &[[-80.0, -80.0], [-12.0, -12.0], [0.0, -7.5], [20.0, 0.0]],
    &[[-80.0, -80.0], [-12.0, -12.0], [0.0, -9.0], [20.0, -4.0]],
    &[[-80.0, -80.0], [-15.0, -15.0], [0.0, -10.8], [20.0, -5.2]],
    &[[-80.0, -105.0], [-62.0, -80.0], [-15.4, -15.4], [0.0, -12.0], [20.0, -7.6]],
    &[
        [-80.0, -169.0],
        [-54.0, -80.0],
        [-49.5, -64.6],
        [-41.1, -41.1],
        [-25.8, -15.0],
        [-10.8, -4.5],
        [0.0, 0.0],
        [20.0, 8.3],
    ],
    &[[-80.0, -80.0], [-6.0, -6.0], [20.0, -6.0]],
    &[[-80.0, -80.0], [-12.0, -12.0], [20.0, -12.0]],
    &[[-80.0, -115.0], [-35.1, -80.0], [-35.0, -35.0], [20.0, 20.0]],
    &[[-80.0, -80.0], [-12.4, -12.4], [-6.0, -8.0], [0.0, -6.8], [20.0, -2.8]],
    &[
        [-80.0, -113.7],
        [-46.3, -80.0],
        [-42.0, -56.8],
        [-33.6, -36.3],
        [-24.0, -24.0],
        [-11.1, -15.4],
        [0.0, -12.0],
        [20.0, -5.8],
    ],
    &[[-80.0, -104.0], [-56.0, -80.0], [-51.8, -67.2], [-44.7, -49.3], [-34.0, -34.0], [0.0, 0.0], [20.0, 20.0]],
];

/// The port's gain for a level in dB on a curve (the same as `lm_plugins_effects::curve_dynamics::table_gain`)
fn table_gain(points: &[[f32; 2]], level: f32) -> f32 {
    if level <= -80.0 {
        return table_gain(points, -79.9);
    }
    let (mut x1, mut y1) = (-80.0f32, -80.0f32);
    let mut i = 0;
    while i < points.len() && points[i][0] < level {
        x1 = points[i][0];
        y1 = points[i][1];
        i += 1;
    }
    if i >= points.len() {
        return 0.0;
    }
    let (x2, y2) = (points[i][0], points[i][1]);
    y1 + ((level - x1) * (y2 - y1) / (x2 - x1)) - level
}

/// The window's range, dB: the curve's first and last points
const RANGE: (f32, f32) = (-80.0, 20.0);
/// The figures' names of the functions, in the order of the port's list
const NAMES: [&str; 15] = [
    "2:1 AT -6 DB",
    "2:1 AT -9 DB",
    "2:1 AT -12 DB",
    "2:1 AT -18 DB",
    "2.5:1 AT -12 DB",
    "3:1 AT -12 DB",
    "3:1 AT -15 DB",
    "COMP GATE",
    "EXPANDER",
    "LIMIT -6 DB",
    "LIMIT -12 DB",
    "GATE -35 DB",
    "SOFT LIMIT",
    "SOFT GATE -24 DB",
    "SOFT GATE -36 DB",
];
const LINK_NAMES: [&str; 3] = ["INDEPENDENT", "AVERAGE", "MAXIMUM"];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Brushed });
    // maker, model and a teal stripe
    c.fill_rect(18.0, 12.0, 3.0, 17.0, Rgba::hex(TEAL));
    kit::text_bold(c, 28.0, 11.0, "DRAVEN", 12.0, INK, Align::Left);
    kit::text(c, 106.0, 12.0, "DX-812", 7.0, INK, Align::Left);
    kit::text(c, 106.0, 22.0, "DIGITAL DYNAMICS", 4.2, DIM, Align::Left);
    kit::text(c, 262.0, 22.0, "TRANSFER CURVE", 4.2, DIM, Align::Right);
    kit::window(c, SCREEN.0, SCREEN.1, SCREEN.2, SCREEN.3, 2.0, 0x05080a);
    kit::window(c, BARS.0, BARS.1, BARS.2, BARS.3, 2.0, 0x08090a);
    // the LED columns, labelled
    kit::text(c, BARS.0 + 21.0, 14.0, "GAIN", 4.2, INK, Align::Center);
    kit::text(c, BARS.0 + 21.0, 22.0, "REDUCTION", 3.6, INK, Align::Center);
    kit::text(c, BARS.0 + 11.0, 126.0, "L", 4.2, INK, Align::Center);
    kit::text(c, BARS.0 + 31.0, 126.0, "R", 4.2, INK, Align::Center);
    // groups under a broken line
    let group = |c: &mut Canvas, from: f32, to: f32, name: &str| {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.4) / 2.0 + 5.0;
        kit::rule(c, (from, 13.0), (mid - half, 13.0), 0.8, DIM);
        kit::rule(c, (mid + half, 13.0), (to, 13.0), 0.8, DIM);
        kit::text(c, mid, 10.5, name, 4.4, INK, Align::Center);
    };
    group(c, COLS[0] - 30.0, COLS[1] + 30.0, "DYNAMICS");
    group(c, COLS[2] - 30.0, COLS[3] + 30.0, "LEVEL");
    group(c, COLS[4] - 30.0, COLS[4] + 30.0, "CURVE");
    group(c, COLS[5] - 22.0, COLS[5] + 22.0, "LINK");
    for (x, name, lo, hi) in [
        (COLS[0], "ATTACK MS", "4", "500"),
        (COLS[1], "RELEASE MS", "4", "1000"),
        (COLS[2], "OFFSET DB", "-20", "20"),
        (COLS[3], "MAKEUP DB", "-20", "20"),
    ] {
        kit::scale(c, (x, ROW), 21.0, 11, 2.2, INK);
        kit::text(c, x - 17.0, ROW + 24.0, lo, 3.6, DIM, Align::Center);
        kit::text(c, x + 17.0, ROW + 24.0, hi, 3.6, DIM, Align::Center);
        kit::text(c, x, 118.0, name, 4.6, INK, Align::Center);
    }
    kit::text(c, COLS[4], 118.0, "FUNCTION", 4.6, INK, Align::Center);
    kit::text(c, COLS[5], 118.0, "STEREO", 4.6, INK, Align::Center);
    // a serial line and screws
    kit::text(c, 744.0, 130.0, "SER 12-40861", 3.5, DIM, Align::Right);
    kit::screw(c, 16.0, 130.0, 1.6, 120.0);
}

/// The chosen function's index in the port's list (the first when the field is not there)
fn function_index(cx: &SurfaceCx<'_>) -> usize {
    let key = (cx.field)("function");
    FUNCTION_KEYS.iter().position(|k| Some(*k) == key.as_text()).unwrap_or(0)
}

/// The screen: the transfer curve with its grid at the left, the live points, and the figures at the right
fn draw_screen(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let g = Glass::Vfd;
    let (_, ink, faint) = g.colors();
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, g);
    let curve = CURVES[function_index(cx)];
    let link = (cx.field)("stereoMode");
    let link_index = LINK_KEYS.iter().position(|k| Some(*k) == link.as_text()).unwrap_or(0);
    // the graph's square: input level along the bottom, output level up the side, the range of the curve
    let (gx, gy, gs) = (30.0, 8.0, 64.0);
    let span = RANGE.1 - RANGE.0;
    let at =
        |input: f32, output: f32| (gx + gs * (input - RANGE.0) / span, gy + gs * (1.0 - (output - RANGE.0) / span));
    c.fill_rect(gx, gy, gs, gs, Rgba::alpha(255, 255, 255, 10));
    for k in 0..=4 {
        let t = k as f32 / 4.0;
        let tone = if k == 0 || k == 4 { ink } else { faint };
        kit::rule(c, (gx + gs * t, gy), (gx + gs * t, gy + gs), 0.6, tone);
        kit::rule(c, (gx, gy + gs * t), (gx + gs, gy + gs * t), 0.6, tone);
    }
    // the straight line (no change), faint, then the curve
    kit::rule(c, at(RANGE.0, RANGE.0), at(RANGE.1, RANGE.1), 0.5, faint);
    let steps = 100;
    let output = |x: f32| (x + table_gain(curve, x)).clamp(RANGE.0, RANGE.1);
    for k in 0..steps {
        let x0 = RANGE.0 + span * k as f32 / steps as f32;
        let x1 = RANGE.0 + span * (k + 1) as f32 / steps as f32;
        kit::rule(c, at(x0, output(x0)), at(x1, output(x1)), 1.3, ink);
    }
    // a point for each side: its envelope level, with the offset gain, and where the curve puts it
    let offset = (cx.param)("offsetGain") as f32;
    for side in 0..2 {
        let level = cx.live(side, -60.0);
        if level > -59.0 {
            let x = (level + offset).clamp(RANGE.0, RANGE.1);
            let (px, py) = at(x, output(x));
            c.fill_circle(px, py, 2.6 - side as f32 * 0.5, &Paint::Solid(Rgba::hex(ink)));
            kit::rule(c, (px, py), (px, gy + gs), 0.5, ink);
        }
    }
    kit::lcd_text(c, gx - 1.0, gy + gs + 2.0, "IN", 3.5, g, Align::Left);
    kit::lcd_text(c, gx + gs + 1.0, gy + gs + 2.0, "OUT", 3.5, g, Align::Right);
    // the figures: the function, the link, the settings and the gain reduction of each side
    let x0 = gs + 48.0;
    let right = cx.w - 8.0;
    kit::lcd_text(c, x0, 6.0, "FUNCTION", 3.8, g, Align::Left);
    kit::lcd_text(c, right, 6.0, NAMES[function_index(cx)], 3.8, g, Align::Right);
    kit::rule(c, (x0, 13.0), (right, 13.0), 0.6, ink);
    let p = cx.param;
    let rows = [
        ("LINK", LINK_NAMES[link_index].to_string()),
        ("ATTACK", format!("{} MS", kit::number(p("attack"), 0, 4))),
        ("RELEASE", format!("{} MS", kit::number(p("release"), 0, 4))),
        ("OFFSET", format!("{} DB", kit::number(p("offsetGain"), 1, 5))),
        ("MAKEUP", format!("{} DB", kit::number(p("makeupGain"), 1, 5))),
    ];
    for (k, (name, value)) in rows.iter().enumerate() {
        let y = 18.0 + 9.0 * k as f32;
        kit::lcd_text(c, x0, y, name, 3.8, g, Align::Left);
        kit::lcd_text(c, right, y, value, 3.8, g, Align::Right);
    }
    kit::rule(c, (x0, 66.0), (right, 66.0), 0.6, ink);
    for side in 0..2 {
        let y = 72.0 + 9.0 * side as f32;
        let adjust = cx.live(2 + side, 0.0);
        kit::lcd_text(c, x0, y, if side == 0 { "GAIN L" } else { "GAIN R" }, 3.8, g, Align::Left);
        kit::lcd_text(c, right, y, &format!("{} DB", kit::number(f64::from(adjust), 1, 5)), 3.8, g, Align::Right);
    }
}

/// The two LED columns: each side's gain reduction, 24 dB of full scale
fn draw_bars(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for side in 0..2 {
        let reduction = (-cx.live(2 + side, 0.0)).clamp(0.0, 24.0);
        let x = BARS.0 + 6.0 + side as f32 * 20.0;
        kit::led_bar(c, x, BARS.1 + 6.0, 10.0, 80.0, 16, reduction / 24.0, 0.5, 0.8);
    }
}

/// A surface that also redraws when the function or the link field changes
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
            kit::live(
                "screen",
                SCREEN.0,
                SCREEN.1,
                SCREEN.2,
                SCREEN.3,
                &["attack", "release", "offsetGain", "makeupGain"],
                draw_screen,
            ),
            &["function", "stereoMode"],
        ),
        kit::live("bars", BARS.0, BARS.1, BARS.2, BARS.3, &[], draw_bars),
        kit::knob("attack", COLS[0], ROW, CAP, 1.0, "Attack", "ms"),
        kit::knob("release", COLS[1], ROW, CAP, 5.0, "Release", "ms"),
        kit::knob("offsetGain", COLS[2], ROW, CAP, 0.5, "Offset gain", "dB"),
        kit::knob("makeupGain", COLS[3], ROW, CAP, 0.5, "Makeup gain", "dB"),
        kit::knob("function", COLS[4], ROW, CURVE_KNOB, 1.0, "Function", "").choices(&FUNCTION_KEYS),
        kit::knob("stereoMode", COLS[5], ROW, LINK_KNOB, 1.0, "Stereo link", "").choices(&LINK_KEYS),
    ],
    labels: vec![],
    file_drop: None,
});

#[cfg(test)]
mod tests {
    use lm_plugins_effects::curve_dynamics as port;

    /// The face's curves and keys are the port's: the screen draws what the port does
    #[test]
    fn the_curves_are_the_ports() {
        assert_eq!(super::FUNCTION_KEYS, port::FUNCTION_KEYS);
        assert_eq!(super::LINK_KEYS, port::LINK_KEYS);
        for (face, own) in super::CURVES.iter().zip(port::CURVES.iter()) {
            assert_eq!(*face, *own);
        }
        for curve in port::CURVES.iter() {
            for level in (-80..=20).map(|x| x as f32 * 0.5) {
                assert_eq!(super::table_gain(curve, level), port::table_gain(curve, level));
            }
        }
    }
}
