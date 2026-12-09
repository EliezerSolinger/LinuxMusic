//! UREI 1176LN (lm-plugins-analog `urei1176`): the unit as it is, a 2U rack panel. Its front (the artwork,
//! `assets-src/urei1176/faceplate.py`): INPUT and OUTPUT, ATTACK (its OFF detent at the left) and RELEASE, the RATIO
//! buttons (pushing the one that is in pushes all four in, the "all buttons" trick; with all in, a button leaves only
//! itself in), the VU meter and its METER buttons (GR, +8, +4, OFF). Its back, the button at the lower right turning
//! the unit around: the 1176SA's link on a stereo pair, and the two choices the program adds (the economy mode, the
//! reference unit).
//!
//! The meter shows what its buttons pick, from the live frame (each channel's gain reduction in dB, and its output's
//! mean square), with a VU's movement; on a stereo pair, the channel that reads more.

use std::sync::LazyLock;

use crate::analogwidgets::{self, AnalogKnob};
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{
    Bind, PanelSpec, StaticText, SurfaceCx, SurfaceHandle, SurfaceSpec, Text, button, knob, led, surface,
};
use crate::widgets::{KnobStyle, LedColor};
use crate::{RackWidth, rack_size};

pub const ID: &str = "urei1176";

static FRONT: Asset = asset!("urei1176/front.svg");
static BACK: Asset = asset!("urei1176/back.svg");
static FLIP: Asset = asset!("urei1176/flip.png");
static FLIP_LIT: Asset = asset!("urei1176/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places on the artwork (faceplate.py's)
const INPUT: (f32, f32) = (118.0, 70.0);
const OUTPUT: (f32, f32) = (294.0, 70.0);
const ATTACK: (f32, f32) = (421.0, 41.0);
const RELEASE: (f32, f32) = (421.0, 99.0);
const RATIO_X: f32 = 510.0;
const METER_X: f32 = 683.0;
const BUTTON_YS: [f32; 4] = [35.0, 57.0, 79.0, 101.0];
const FACE: (f32, f32, f32, f32) = (546.0, 36.0, 646.0, 84.0);
const PIVOT: (f32, f32) = (596.0, 108.0);
const RADIUS: f32 = 56.0;
/// A button strip's surface: its width, and its top (the strip spans the four buttons)
const STRIP_W: f32 = 16.0;
const STRIP_TOP: f32 = 25.0;
const STRIP_H: f32 = 86.0;
const BUTTON: f32 = 12.0;
/// The RATIO buttons from the top (20:1) down, as the `ratio` parameter's values; the METER buttons' are 0 to 3
const RATIO_ORDER: [f64; 4] = [3.0, 2.0, 1.0, 0.0];
/// `ratio`'s value with all four in
const ALL: f64 = 4.0;
/// Volts peak per full-scale sample: the desk's (lm_dsp::gain_stage::VOLTS_PER_UNIT, -18 dBFS = +4 dBu)
const VOLTS_PER_UNIT: f64 = 1.228 * std::f64::consts::SQRT_2 / 0.125_892_54;

/// The needle's deflection (0 to 1 of the scale) at a VU reading: the scale is linear in voltage, +3 VU at full
fn deflection(vu: f64) -> f32 {
    (10f64.powf(vu / 20.0) / 10f64.powf(3.0 / 20.0)) as f32
}

/// What the meter reads from a live frame: the gain reduction as 0 VU down (GR), the output's VU against +8 or
/// +4 dBu, or nothing (OFF: the needle at its stop)
fn reading(frame: &[f32], meter: f64) -> f32 {
    let value = |i: usize| frame.get(i).copied().unwrap_or(0.0).max(0.0) as f64;
    match meter.round() as i64 {
        0 => deflection(-value(0).max(value(1))),
        3 => 0.0,
        position => {
            let square = value(2).max(value(3)) * VOLTS_PER_UNIT * VOLTS_PER_UNIT;
            if square <= 1e-20 {
                return 0.0;
            }
            let dbu = 10.0 * square.log10() - 20.0 * 0.774_6f64.log10();
            deflection(dbu - if position == 1 { 8.0 } else { 4.0 })
        }
    }
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let meter = (cx.param)("meter");
    let history: Vec<(f32, f32)> = cx
        .history
        .iter()
        .map(|(age, frame)| (*age, reading(frame, meter)))
        .chain([(0.0, reading(cx.frame, meter))])
        .collect();
    let f = analogwidgets::vu_ballistics(&history);
    let angle = -42.0 + 84.0 * f;
    // The lamp behind the face, off with the meter
    if meter.round() as i64 != 3 {
        c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::alpha(255, 200, 110, 18));
    } else {
        c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::alpha(0, 0, 0, 40));
    }
    let pivot = (PIVOT.0 - FACE.0, PIVOT.1 - FACE.1);
    // The needle comes out from under the face's lower edge
    let from = (pivot.1 - cx.h + 1.0) / angle.to_radians().cos().max(0.2);
    analogwidgets::draw_needle(c, pivot, angle, from, RADIUS + 3.0);
    let band = [(0.0, 0.0), (cx.w * 0.42, 0.0), (cx.w * 0.18, cx.h), (0.0, cx.h)];
    c.fill_polygon(&band, &Paint::Solid(Rgba::alpha(255, 255, 255, 16)));
}

/// The button under @p y (the strip's coordinates)
fn button_at(y: f32) -> usize {
    BUTTON_YS
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - STRIP_TOP - y).abs().total_cmp(&(b.1 - STRIP_TOP - y).abs()))
        .map_or(0, |(i, _)| i)
}

fn draw_strip(c: &mut Canvas, pushed: impl Fn(usize) -> bool) {
    for (i, y) in BUTTON_YS.iter().enumerate() {
        analogwidgets::draw_pushbutton(c, (STRIP_W / 2.0, y - STRIP_TOP), BUTTON, pushed(i));
    }
}

fn draw_ratio(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let ratio = (cx.param)("ratio").round();
    draw_strip(c, |i| ratio == ALL || ratio == RATIO_ORDER[i]);
}

fn draw_meter_buttons(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let meter = (cx.param)("meter").round();
    draw_strip(c, |i| meter == i as f64);
}

/// A strip's buttons as handles, those out first (the ones a press changes)
fn handles(pushed: impl Fn(usize) -> bool) -> Vec<SurfaceHandle> {
    let mut order: Vec<usize> = (0..4).collect();
    order.sort_by_key(|&i| pushed(i));
    order.into_iter().map(|i| SurfaceHandle { x: STRIP_W / 2.0, y: BUTTON_YS[i] - STRIP_TOP }).collect()
}

fn ratio_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    let ratio = (cx.param)("ratio").round();
    handles(|i| ratio == ALL || ratio == RATIO_ORDER[i])
}

fn meter_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    let meter = (cx.param)("meter").round();
    handles(|i| meter == i as f64)
}

/// The button the gesture began on (a press, then wherever the mouse goes: a button is pushed, not dragged)
fn pressed(cx: &SurfaceCx<'_>, y: f32) -> usize {
    button_at(if cx.press == (0.0, 0.0) { y } else { cx.press.1 })
}

/// A RATIO button: in alone; the one that was in, all four in
fn ratio_press(cx: &SurfaceCx<'_>, _: usize, _: f32, y: f32) -> Vec<(&'static str, f64)> {
    let button = RATIO_ORDER[pressed(cx, y)];
    let before = (cx.base)("ratio").round();
    vec![("ratio", if before == button { ALL } else { button })]
}

fn meter_press(cx: &SurfaceCx<'_>, _: usize, _: f32, y: f32) -> Vec<(&'static str, f64)> {
    vec![("meter", pressed(cx, y) as f64)]
}

fn strip(
    primary: &'static str,
    draw: crate::spec::SurfDrawFn,
    drag: crate::spec::SurfDragFn,
    handles: fn(&SurfaceCx<'_>) -> Vec<SurfaceHandle>,
    reads: &'static [&'static str],
) -> SurfaceSpec {
    SurfaceSpec {
        w: STRIP_W,
        h: STRIP_H,
        primary,
        reads,
        field_reads: &[],
        draw,
        texts: None,
        handles: Some(handles),
        drag: Some(drag),
        grab: f32::INFINITY,
        set_on_press: true,
        live: false,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        markers: None,
        tag: 0,
    }
}

fn back_label(x: f32, y: f32, text: &'static str) -> StaticText {
    StaticText { x, y, px: 9.0, text: Text::new(text), color: 0xd4d8da, view: Some(1) }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let large = KnobStyle::Analog(AnalogKnob::Urei1176Large);
    let small = KnobStyle::Analog(AnalogKnob::Urei1176Small);
    let (lw, lh) = AnalogKnob::Urei1176Large.size();
    let (sw, sh) = AnalogKnob::Urei1176Small.size();
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x161719,
        controls: vec![
            knob("input", INPUT.0 - lw / 2.0, INPUT.1 - lh / 2.0, large.clone(), 1.0, "Input", "Input:", "")
                .in_view_n(0),
            knob("output", OUTPUT.0 - lw / 2.0, OUTPUT.1 - lh / 2.0, large, 1.0, "Output", "Output:", "").in_view_n(0),
            knob("attack", ATTACK.0 - sw / 2.0, ATTACK.1 - sh / 2.0, small.clone(), 0.05, "Attack", "Attack:", "")
                .in_view_n(0),
            knob("release", RELEASE.0 - sw / 2.0, RELEASE.1 - sh / 2.0, small, 0.05, "Release", "Release:", "")
                .in_view_n(0),
            surface(
                strip("ratio", draw_ratio, ratio_press, ratio_handles, &["ratio"]),
                "ratio",
                RATIO_X - STRIP_W / 2.0,
                STRIP_TOP,
                "Ratio",
            )
            .in_view_n(0),
            surface(
                strip("meter", draw_meter_buttons, meter_press, meter_handles, &["meter"]),
                "meterButtons",
                METER_X - STRIP_W / 2.0,
                STRIP_TOP,
                "Meter",
            )
            .in_view_n(0),
            surface(
                SurfaceSpec {
                    w: FACE.2 - FACE.0,
                    h: FACE.3 - FACE.1,
                    primary: "meter",
                    reads: &["meter"],
                    field_reads: &[],
                    draw: draw_meter,
                    texts: None,
                    handles: None,
                    drag: None,
                    grab: 0.0,
                    set_on_press: false,
                    live: true,
                    wheel: false,
                    wheel_edit: None,
                    wheel_at: None,
                    peaks: None,
                    markers: None,
                    tag: 0,
                },
                "vu",
                FACE.0,
                FACE.1,
                "Meter",
            )
            .in_view_n(0),
            // The back
            led(Bind::Switch { param: "link" }, "link", 160.0, 104.0, LedColor::Green, "", "Stereo link").in_view_n(1),
            led(Bind::Switch { param: "economy" }, "economy", 420.0, 104.0, LedColor::Yellow, "", "Economy mode")
                .in_view_n(1),
            led(Bind::Flag { field: "reference" }, "reference", 420.0, 122.0, LedColor::Yellow, "", "Reference unit")
                .in_view_n(1),
            button(Bind::View(1), "rear", 700.0, 121.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0),
            button(Bind::View(0), "front", 700.0, 121.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1),
        ],
        labels: vec![
            back_label(180.0, 103.0, "Stereo pair: 1176SA link"),
            back_label(440.0, 103.0, "Economy mode (linearized circuit)"),
            back_label(440.0, 121.0, "Reference unit (every part at its value)"),
        ],
        file_drop: None,
    }
});
