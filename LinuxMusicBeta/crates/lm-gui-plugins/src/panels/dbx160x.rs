//! dbx 160X (lm-plugins-analog `dbx160x`): the unit as it is, a 1U rack panel. Its front (the artwork,
//! `assets-src/dbx160x/faceplate.py`): BYPASS and SLAVE, THRESHOLD with its BELOW and ABOVE LEDs, OVER EASY, COMPRESSION
//! RATIO, OUTPUT GAIN, DISPLAY with its INPUT and OUTPUT LEDs, and the two LED rows (LEVEL, the input's or the output's as
//! DISPLAY picks; GAIN REDUCTION). Its back, the button at the right turning the unit around: the two choices the
//! program adds (the economy mode, the reference unit).
//!
//! The LEDs read the live frame's first channel (the unit; a stereo channel's two are strapped).

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{
    Bind, PanelSpec, StaticText, SurfaceCx, SurfaceHandle, SurfaceSpec, Text, button, knob, led, surface,
};
use crate::widgets::{KnobStyle, LedColor};
use crate::{RackWidth, rack_size};

pub const ID: &str = "dbx160x";

static FRONT: Asset = asset!("dbx160x/front.svg");
static BACK: Asset = asset!("dbx160x/back.svg");
static FLIP: Asset = asset!("dbx160x/flip.png");
static FLIP_LIT: Asset = asset!("dbx160x/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places on the artwork (faceplate.py's)
const THRESHOLD: (f32, f32) = (282.0, 29.0);
const RATIO: (f32, f32) = (392.0, 29.0);
const OUTPUT: (f32, f32) = (462.0, 29.0);
/// A button: its parameter, centre, width, height and name
type ButtonAt = (&'static str, (f32, f32), f32, f32, &'static str);
const BUTTONS: [ButtonAt; 4] = [
    ("bypass", (176.0, 38.0), 26.0, 14.0, "Bypass"),
    ("slave", (214.0, 38.0), 26.0, 14.0, "Slave"),
    ("overEasy", (334.0, 40.0), 26.0, 12.0, "OverEasy"),
    ("display", (510.0, 40.0), 24.0, 12.0, "Display"),
];
const LEVEL_DBU: [f64; 19] =
    [-40.0, -30.0, -20.0, -15.0, -10.0, -8.0, -6.0, -5.0, -4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 4.0, 6.0, 10.0, 20.0];
const GR_DB: [f64; 12] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 15.0, 20.0, 30.0, 40.0];
const LEDS_X0: f32 = 540.0;
const LEDS_DX: f32 = 8.2;
const LEVEL_Y: f32 = 24.0;
const GR_Y: f32 = 44.0;
/// The LED rows' surface: its corner on the panel and its size
const ROWS: (f32, f32, f32, f32) = (534.0, 18.0, 160.0, 32.0);
/// The threshold LEDs (BELOW, ABOVE) and DISPLAY's (INPUT, OUTPUT)
const REGION_LEDS: [(f32, f32); 2] = [(326.0, 14.0), (350.0, 14.0)];
const DISPLAY_LEDS: [(f32, f32); 2] = [(500.0, 12.0), (500.0, 22.0)];
const SMALL: (f32, f32, f32, f32) = (316.0, 8.0, 44.0, 12.0);
const SMALL_DISPLAY: (f32, f32, f32, f32) = (494.0, 6.0, 12.0, 22.0);

fn value(frame: &[f32], i: usize) -> f64 {
    f64::from(frame.get(i).copied().unwrap_or(0.0))
}

/// A round LED, lit or dark
fn draw_led(c: &mut Canvas, (x, y): (f32, f32), color: (u8, u8, u8), lit: bool) {
    c.fill_circle(x, y, 2.4, &Paint::Solid(Rgba::rgb(6, 6, 7)));
    let (r, g, b) = color;
    if lit {
        c.fill_circle(x, y, 4.5, &Paint::Solid(Rgba::alpha(r, g, b, 50)));
        c.fill_circle(x, y, 1.9, &Paint::Solid(Rgba::rgb(r, g, b)));
        c.fill_circle(x - 0.5, y - 0.5, 0.7, &Paint::Solid(Rgba::alpha(255, 255, 255, 160)));
    } else {
        c.fill_circle(x, y, 1.9, &Paint::Solid(Rgba::rgb(r / 5 + 10, g / 5 + 10, b / 5 + 10)));
    }
}

const GREEN: (u8, u8, u8) = (90, 230, 90);
const YELLOW: (u8, u8, u8) = (250, 200, 50);
const RED: (u8, u8, u8) = (250, 50, 40);

fn draw_rows(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let output = (cx.param)("display") >= 0.5;
    let level = value(cx.frame, if output { 2 } else { 1 });
    let gr = value(cx.frame, 0);
    let local = |x: f32, y: f32| (x - ROWS.0, y - ROWS.1);
    for (k, at) in LEVEL_DBU.iter().enumerate() {
        let color = if *at > 6.0 {
            RED
        } else if *at > 0.0 {
            YELLOW
        } else {
            GREEN
        };
        draw_led(c, local(LEDS_X0 + k as f32 * LEDS_DX, LEVEL_Y), color, !cx.frame.is_empty() && level >= *at);
    }
    let x0 = LEDS_X0 + (LEVEL_DBU.len() - GR_DB.len()) as f32 * LEDS_DX;
    for (k, at) in GR_DB.iter().enumerate() {
        let color = if *at >= 20.0 { RED } else { YELLOW };
        draw_led(c, local(x0 + k as f32 * LEDS_DX, GR_Y), color, gr >= *at);
    }
}

fn draw_region(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let region = value(cx.frame, 3).round() as i32;
    let empty = cx.frame.is_empty();
    let local = |(x, y): (f32, f32)| (x - SMALL.0, y - SMALL.1);
    // In the OverEasy region both are lit
    draw_led(c, local(REGION_LEDS[0]), GREEN, !empty && region <= 0);
    draw_led(c, local(REGION_LEDS[1]), RED, !empty && region >= 0);
}

fn draw_display(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let output = (cx.param)("display") >= 0.5;
    let local = |(x, y): (f32, f32)| (x - SMALL_DISPLAY.0, y - SMALL_DISPLAY.1);
    draw_led(c, local(DISPLAY_LEDS[0]), RED, !output);
    draw_led(c, local(DISPLAY_LEDS[1]), RED, output);
}

fn lights(
    w: f32,
    h: f32,
    primary: &'static str,
    reads: &'static [&'static str],
    draw: fn(&mut Canvas, &SurfaceCx<'_>),
) -> SurfaceSpec {
    SurfaceSpec {
        w,
        h,
        primary,
        reads,
        field_reads: &[],
        draw,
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
    }
}

/// A black rectangular pushbutton: in (latched) or out
fn draw_button(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let pushed = (cx.param)(cx.primary) >= 0.5;
    let sink = if pushed { 0.8 } else { 0.0 };
    c.fill_rect(1.0, 1.5, cx.w - 1.0, cx.h - 1.0, Rgba::alpha(0, 0, 0, if pushed { 60 } else { 150 }));
    let top = if pushed { (34, 16) } else { (58, 22) };
    c.fill_rect(0.5, sink, cx.w - 1.5, cx.h - 1.5, Rgba::rgb(top.1, top.1, top.1 + 1));
    c.fill_rect(
        0.5,
        sink,
        cx.w - 1.5,
        (cx.h - 1.5) * 0.45,
        Rgba::rgb(top.0 / 2 + top.1 / 2, top.0 / 2 + top.1 / 2, top.0 / 2 + top.1 / 2 + 1),
    );
    c.fill_rect(0.5, sink, cx.w - 1.5, 0.8, Rgba::alpha(255, 255, 255, if pushed { 18 } else { 40 }));
}

fn button_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

/// A press latches the button or releases it
fn button_press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    let before = (cx.base)(cx.primary) >= 0.5;
    vec![(cx.primary, if before { 0.0 } else { 1.0 })]
}

fn back_label(x: f32, y: f32, text: &'static str) -> StaticText {
    StaticText { x, y, px: 9.0, text: Text::new(text), color: 0xd4d8da, view: Some(1) }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    for (key, style, (x, y), step, name, label) in [
        ("threshold", AnalogKnob::DbxRed, THRESHOLD, 0.5, "Threshold", "Threshold:"),
        ("ratio", AnalogKnob::DbxBlue, RATIO, 0.05, "Compression ratio", "Ratio:"),
        ("output", AnalogKnob::DbxGreen, OUTPUT, 0.5, "Output gain", "Output gain:"),
    ] {
        let (w, h) = style.size();
        controls
            .push(knob(key, x - w / 2.0, y - h / 2.0, KnobStyle::Analog(style), step, name, label, "").in_view_n(0));
    }
    for (key, (x, y), w, h, name) in BUTTONS {
        let reads: &'static [&'static str] = match key {
            "bypass" => &["bypass"],
            "slave" => &["slave"],
            "overEasy" => &["overEasy"],
            _ => &["display"],
        };
        controls.push(
            surface(
                SurfaceSpec {
                    w,
                    h,
                    primary: reads[0],
                    reads,
                    field_reads: &[],
                    draw: draw_button,
                    texts: None,
                    handles: Some(button_handles),
                    drag: Some(button_press),
                    grab: f32::INFINITY,
                    set_on_press: true,
                    live: false,
                    wheel: false,
                    wheel_edit: None,
                    wheel_at: None,
                    peaks: None,
                    markers: None,
                    tag: 0,
                },
                key,
                x - w / 2.0,
                y - h / 2.0,
                name,
            )
            .in_view_n(0),
        );
    }
    controls.push(
        surface(
            lights(ROWS.2, ROWS.3, "display", &["display"], draw_rows),
            "leds",
            ROWS.0,
            ROWS.1,
            "Level and gain reduction",
        )
        .in_view_n(0),
    );
    controls.push(
        surface(
            lights(SMALL.2, SMALL.3, "overEasy", &["overEasy"], draw_region),
            "region",
            SMALL.0,
            SMALL.1,
            "Threshold LEDs",
        )
        .in_view_n(0),
    );
    controls.push(
        surface(
            lights(SMALL_DISPLAY.2, SMALL_DISPLAY.3, "display", &["display"], draw_display),
            "displayLeds",
            SMALL_DISPLAY.0,
            SMALL_DISPLAY.1,
            "Display LEDs",
        )
        .in_view_n(0),
    );
    controls.push(
        led(Bind::Switch { param: "economy" }, "economy", 300.0, 36.0, LedColor::Yellow, "", "Economy mode")
            .in_view_n(1),
    );
    controls.push(
        led(Bind::Flag { field: "reference" }, "reference", 300.0, 54.0, LedColor::Yellow, "", "Reference unit")
            .in_view_n(1),
    );
    controls.push(button(Bind::View(1), "rear", 728.0, 52.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 728.0, 52.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(1, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x141516,
        controls,
        labels: vec![
            back_label(320.0, 35.0, "Economy mode (the control circuit's static curve)"),
            back_label(320.0, 53.0, "Reference unit (every part at its value)"),
        ],
        file_drop: None,
    }
});
