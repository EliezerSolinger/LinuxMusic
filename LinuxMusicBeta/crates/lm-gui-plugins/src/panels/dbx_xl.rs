//! dbx 166XL and 266XL (lm-plugins-analog `dbx166xl`, `dbx266xl`): the units as they are, 1U rack panels with the two
//! channels side by side (the artwork: `assets-src/dbx_xl/faceplate.py`, from the panel drawings in their manuals).
//! Each channel's knobs and buttons, its threshold LEDs (the gate's, the compressor's) and its GAIN REDUCTION row (and
//! the 166XL's PeakStop LED); STEREO COUPLE after channel one. The 166XL's SC ENABLE is drawn but does nothing: the
//! plugin has no sidechain input yet. Their backs, the button at the right turning them around: the program's choice
//! of the reference unit.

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

pub const ID_166: &str = "dbx166xl";
pub const ID_266: &str = "dbx266xl";

static FRONT_166: Asset = asset!("dbx166xl/front.svg");
static BACK_166: Asset = asset!("dbx166xl/back.svg");
static FLIP_166: Asset = asset!("dbx166xl/flip.png");
static FLIP_LIT_166: Asset = asset!("dbx166xl/flip_lit.png");
static FRONT_266: Asset = asset!("dbx266xl/front.svg");
static BACK_266: Asset = asset!("dbx266xl/back.svg");
static FLIP_266: Asset = asset!("dbx266xl/flip.png");
static FLIP_LIT_266: Asset = asset!("dbx266xl/flip_lit.png");
pub static ASSETS: &[&Asset] =
    &[&FRONT_166, &BACK_166, &FLIP_166, &FLIP_LIT_166, &FRONT_266, &BACK_266, &FLIP_266, &FLIP_LIT_266];
static VIEWS_166: [&Asset; 2] = [&FRONT_166, &BACK_166];
static VIEWS_266: [&Asset; 2] = [&FRONT_266, &BACK_266];

/// The knobs: their parameters (channel one's, two's), channel one's x, step, name, label
const KNOBS_166: &[([&str; 2], f32, f64, &str, &str)] = &[
    (["gateThreshold1", "gateThreshold2"], 81.0, 0.5, "Gate threshold", "Gate threshold:"),
    (["gateRelease1", "gateRelease2"], 125.0, 0.01, "Gate release", "Gate release:"),
    (["threshold1", "threshold2"], 168.0, 0.5, "Threshold", "Threshold:"),
    (["ratio1", "ratio2"], 209.0, 0.01, "Compression ratio", "Ratio:"),
    (["attack1", "attack2"], 247.0, 0.01, "Attack", "Attack:"),
    (["release1", "release2"], 289.0, 0.01, "Release", "Release:"),
    (["output1", "output2"], 329.0, 0.5, "Output gain", "Output gain:"),
    (["peakstop1", "peakstop2"], 370.0, 0.5, "PeakStop level", "PeakStop:"),
];

const KNOBS_266: &[([&str; 2], f32, f64, &str, &str)] = &[
    (["gateThreshold1", "gateThreshold2"], 69.0, 0.5, "Gate threshold", "Gate threshold:"),
    (["gateRatio1", "gateRatio2"], 113.0, 0.05, "Gate ratio", "Gate ratio:"),
    (["threshold1", "threshold2"], 155.0, 0.5, "Threshold", "Threshold:"),
    (["ratio1", "ratio2"], 200.0, 0.01, "Compression ratio", "Ratio:"),
    (["attack1", "attack2"], 241.0, 0.01, "Attack", "Attack:"),
    (["release1", "release2"], 287.0, 0.01, "Release", "Release:"),
    (["output1", "output2"], 329.0, 0.5, "Output gain", "Output gain:"),
];

/// The buttons: their parameters, channel one's x, their light (0 red, 1 green, 2 yellow), name
const BUTTONS_166: &[([&str; 2], f32, u32, &str)] = &[
    (["contour1", "contour2"], 146.0, 0, "Contour"),
    (["overEasy1", "overEasy2"], 188.0, 1, "OverEasy"),
    (["auto1", "auto2"], 268.0, 1, "Auto"),
    (["bypass1", "bypass2"], 349.0, 0, "Bypass"),
];

const BUTTONS_266: &[([&str; 2], f32, u32, &str)] = &[
    (["overEasy1", "overEasy2"], 177.0, 1, "OverEasy"),
    (["auto1", "auto2"], 265.0, 1, "Auto"),
    (["bypass1", "bypass2"], 352.0, 0, "Bypass"),
];

/// A unit's places (faceplate.py's)
struct Layout {
    shift: f32,
    knob_y: f32,
    button_y: f32,
    led_y: f32,
    couple_x: f32,
    gate_leds: [f32; 2],
    comp_leds: [f32; 3],
    gr: (f32, f32, &'static [f64]),
    peakstop_led: Option<f32>,
}

const LAYOUT_166: Layout = Layout {
    shift: 340.0,
    knob_y: 39.0,
    button_y: 55.0,
    led_y: 14.0,
    couple_x: 395.0,
    gate_leds: [76.0, 86.0],
    comp_leds: [156.0, 165.0, 174.0],
    gr: (206.0, 7.9, &[30.0, 25.0, 20.0, 15.0, 12.0, 10.0, 8.0, 6.0, 4.0, 2.0]),
    peakstop_led: Some(370.0),
};

const LAYOUT_266: Layout = Layout {
    shift: 345.0,
    knob_y: 36.0,
    button_y: 54.0,
    led_y: 13.0,
    couple_x: 377.0,
    gate_leds: [65.0, 73.0],
    comp_leds: [146.0, 154.0, 162.0],
    gr: (238.0, 7.9, &[30.0, 25.0, 20.0, 15.0, 10.0, 6.0, 3.0, 1.0]),
    peakstop_led: None,
};

/// The LED row's surface: from the gate's LEDs to the last one, a little either side
fn leds_span(l: &Layout) -> (f32, f32) {
    let last = l.peakstop_led.unwrap_or(l.gr.0 + l.gr.1 * (l.gr.2.len() - 1) as f32);
    (l.gate_leds[0] - 4.0, last + 4.0)
}

const BUTTON_W: f32 = 11.0;
const BUTTON_H: f32 = 9.0;
const LED_H: f32 = 8.0;

fn value(frame: &[f32], i: usize) -> f64 {
    f64::from(frame.get(i).copied().unwrap_or(0.0))
}

fn draw_led(c: &mut Canvas, (x, y): (f32, f32), color: (u8, u8, u8), lit: bool) {
    let (r, g, b) = color;
    if lit {
        c.fill_circle(x, y, 3.8, &Paint::Solid(Rgba::alpha(r, g, b, 60)));
        c.fill_circle(x, y, 2.0, &Paint::Solid(Rgba::rgb(r, g, b)));
        c.fill_circle(x - 0.5, y - 0.5, 0.7, &Paint::Solid(Rgba::alpha(255, 255, 255, 170)));
    } else {
        c.fill_circle(x, y, 2.0, &Paint::Solid(Rgba::rgb(r / 5 + 12, g / 5 + 12, b / 5 + 12)));
    }
}

const RED: (u8, u8, u8) = (248, 52, 40);
const GREEN: (u8, u8, u8) = (96, 232, 88);
const YELLOW: (u8, u8, u8) = (250, 212, 56);

fn layout_of(tag: u32) -> &'static Layout {
    if tag & 2 == 0 { &LAYOUT_166 } else { &LAYOUT_266 }
}

/// One channel's LEDs (the tag: bit 0 the channel, bit 1 the 266XL)
fn draw_leds(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let l = layout_of(cx.tag);
    let channel = (cx.tag & 1) as usize;
    let offset = if channel == 1 { l.shift } else { 0.0 };
    let left = leds_span(l).0 + offset;
    let at = |x: f32| (x + offset - left, LED_H / 2.0);
    let live = !cx.frame.is_empty();
    let gr = value(cx.frame, 4 * channel);
    let region = value(cx.frame, 4 * channel + 1).round() as i32;
    let open = value(cx.frame, 4 * channel + 2) >= 0.5;
    draw_led(c, at(l.gate_leds[0]), RED, live && !open);
    draw_led(c, at(l.gate_leds[1]), GREEN, live && open);
    draw_led(c, at(l.comp_leds[0]), GREEN, live && region < 0);
    draw_led(c, at(l.comp_leds[1]), YELLOW, live && region == 0);
    draw_led(c, at(l.comp_leds[2]), RED, live && region > 0);
    for (k, db) in l.gr.2.iter().enumerate() {
        draw_led(c, at(l.gr.0 + l.gr.1 * k as f32), RED, gr >= *db);
    }
    if let Some(x) = l.peakstop_led {
        draw_led(c, at(x), RED, value(cx.frame, 4 * channel + 3) >= 0.5);
    }
}

fn leds(tag: u32) -> SurfaceSpec {
    let (a, b) = leds_span(layout_of(tag));
    SurfaceSpec {
        w: b - a,
        h: LED_H,
        primary: "threshold1",
        reads: &[],
        field_reads: &[],
        draw: draw_leds,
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
        field_drag: None,
        tag,
    }
}

/// A square rubber button with its light (the tag: the light's colour)
fn draw_button(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let on = (cx.param)(cx.primary) >= 0.5;
    let color = match cx.tag {
        0 => RED,
        1 => GREEN,
        _ => YELLOW,
    };
    c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::rgb(14, 14, 16));
    let (r, g, b) = color;
    let face = if on { Rgba::rgb(r, g, b) } else { Rgba::rgb(r / 3 + 20, g / 3 + 20, b / 3 + 20) };
    c.fill_rect(1.2, 1.2, cx.w - 2.4, cx.h - 2.4, face);
    c.fill_rect(1.2, 1.2, cx.w - 2.4, 1.0, Rgba::alpha(255, 255, 255, if on { 110 } else { 40 }));
}

fn button_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

/// A press latches the button or releases it
fn button_press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    let before = (cx.base)(cx.primary) >= 0.5;
    vec![(cx.primary, if before { 0.0 } else { 1.0 })]
}

fn reads_of(key: &'static str) -> &'static [&'static str] {
    Box::leak(Box::new([key]))
}

fn rubber(key: &'static str, color: u32) -> SurfaceSpec {
    SurfaceSpec {
        w: BUTTON_W,
        h: BUTTON_H,
        primary: key,
        reads: reads_of(key),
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
        field_drag: None,
        tag: color,
    }
}

fn back_label(x: f32, y: f32, text: &'static str) -> StaticText {
    StaticText { x, y, px: 9.0, text: Text::new(text), color: 0xd4d8da, view: Some(1) }
}

#[allow(clippy::too_many_arguments)]
fn panel(
    plugin: &'static str,
    l: &'static Layout,
    knobs: &[([&'static str; 2], f32, f64, &'static str, &'static str)],
    buttons: &[([&'static str; 2], f32, u32, &'static str)],
    views: &'static [&'static Asset; 2],
    front: &'static Asset,
    flip: (&'static Asset, &'static Asset),
    model: u32,
) -> PanelSpec {
    let mut controls = Vec::new();
    let (w, h) = AnalogKnob::DbxXl.size();
    for channel in 0..2 {
        let offset = if channel == 1 { l.shift } else { 0.0 };
        let side = |one: &'static str, two: &'static str| if channel == 0 { one } else { two };
        for (keys, x, step, name, label) in knobs {
            controls.push(
                knob(
                    keys[channel],
                    x + offset - w / 2.0,
                    l.knob_y - h / 2.0,
                    KnobStyle::Analog(AnalogKnob::DbxXl),
                    *step,
                    name,
                    label,
                    "",
                )
                .in_view_n(0),
            );
        }
        for (keys, x, color, name) in buttons {
            controls.push(
                surface(
                    rubber(keys[channel], *color),
                    keys[channel],
                    x + offset - BUTTON_W / 2.0,
                    l.button_y - BUTTON_H / 2.0,
                    name,
                )
                .in_view_n(0),
            );
        }
        let (a, _) = leds_span(l);
        controls.push(
            surface(
                leds(channel as u32 | model << 1),
                side("leds1", "leds2"),
                a + offset,
                l.led_y - LED_H / 2.0,
                side("Channel one LEDs", "Channel two LEDs"),
            )
            .in_view_n(0),
        );
    }
    controls.push(
        surface(
            rubber("couple", 2),
            "couple",
            l.couple_x - BUTTON_W / 2.0,
            l.button_y - BUTTON_H / 2.0,
            "Stereo couple",
        )
        .in_view_n(0),
    );
    controls.push(
        led(Bind::Flag { field: "reference" }, "reference", 300.0, 36.0, LedColor::Yellow, "", "Reference unit")
            .in_view_n(1),
    );
    controls.push(button(Bind::View(1), "rear", 732.0, 52.0, flip.1, flip.0, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 732.0, 52.0, flip.1, flip.0, "Front panel").in_view_n(1));
    PanelSpec {
        plugin,
        size: rack_size(1, RackWidth::Full),
        background: Some(front),
        view_backgrounds: views,
        fill: if model == 0 { 0x1c2b4c } else { 0x4f5154 },
        controls,
        labels: vec![back_label(320.0, 35.0, "Reference unit (every part at its value)")],
        file_drop: None,
    }
}

pub static PANEL_166: LazyLock<PanelSpec> = LazyLock::new(|| {
    panel(ID_166, &LAYOUT_166, KNOBS_166, BUTTONS_166, &VIEWS_166, &FRONT_166, (&FLIP_166, &FLIP_LIT_166), 0)
});

pub static PANEL_266: LazyLock<PanelSpec> = LazyLock::new(|| {
    panel(ID_266, &LAYOUT_266, KNOBS_266, BUTTONS_266, &VIEWS_266, &FRONT_266, (&FLIP_266, &FLIP_LIT_266), 1)
});
