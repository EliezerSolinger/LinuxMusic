//! Behringer ULTRAVOICE VX2000 (lm-plugins-analog `vx2000`): the unit as it is, a 1U panel (the artwork:
//! `assets-src/vx2000/faceplate.py`, from its maker's front view): every knob and lit switch in its section, the LEDs
//! (SIG and CLIP of the input and of the tube, the two gain reduction rows, the de-esser's ACTIVE, the output level);
//! +48V drawn but still (the plugin has no microphone to power).

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Rgba};
use crate::spec::{Bind, PanelSpec, SurfaceCx, SurfaceHandle, SurfaceSpec, button, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "vx2000";

static FRONT: Asset = asset!("vx2000/front.svg");
static BACK: Asset = asset!("vx2000/back.svg");
static FLIP: Asset = asset!("vx2000/flip.png");
static FLIP_LIT: Asset = asset!("vx2000/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The knobs: parameter, x, step, name, label (their row at y 45.3)
const KNOBS: [(&str, f32, f64, &str, &str); 17] = [
    ("gain", 77.7, 0.5, "Gain", "Gain:"),
    ("loCutHz", 107.8, 1.0, "Lo cut frequency", "Lo cut:"),
    ("expThreshold", 153.4, 0.5, "Expander threshold", "Threshold:"),
    ("expDepth", 183.1, 0.01, "Expander depth", "Depth:"),
    ("drive", 231.0, 0.01, "Tube drive", "Drive:"),
    ("tubeHz", 258.8, 10.0, "Tube tuning", "Tuning:"),
    ("threshold", 307.9, 0.5, "Compressor threshold", "Threshold:"),
    ("release", 346.4, 0.01, "Compressor release", "Release:"),
    ("output", 375.3, 0.5, "Compressor output", "Output:"),
    ("enhancer", 403.4, 0.01, "Enhancer", "Enhancer:"),
    ("eqHz", 450.6, 5.0, "Equalizer tuning", "Tuning:"),
    ("warmth", 480.3, 0.5, "Warmth", "Warmth:"),
    ("presence", 507.3, 0.5, "Presence", "Presence:"),
    ("breath", 535.0, 0.5, "Breath", "Breath:"),
    ("deThreshold", 584.5, 0.5, "De-esser threshold", "Threshold:"),
    ("deHz", 611.1, 50.0, "De-esser cut frequency", "Cut freq:"),
    ("master", 660.6, 0.5, "Master fader", "Master:"),
];
const KNOB_Y: f32 = 45.3;
/// The lit switches: parameter, centre, light (0 red, 1 green, 2 orange, 3 white), name
const BUTTONS: [(&str, (f32, f32), u32, &str); 13] = [
    ("line", (57.5, 59.3), 1, "Line"),
    ("invert", (127.6, 33.5), 3, "Phase invert"),
    ("loCut", (127.6, 59.0), 2, "Lo cut"),
    ("gate", (202.9, 33.5), 3, "Gate"),
    ("expander", (202.9, 59.0), 1, "Expander in"),
    ("fullBw", (280.6, 33.5), 2, "Full bandwidth"),
    ("tube", (280.6, 59.0), 1, "Tube in"),
    ("fast", (328.1, 33.5), 2, "Fast attack"),
    ("hard", (328.1, 59.0), 0, "Hard ratio"),
    ("compressor", (423.2, 59.0), 1, "Compressor in"),
    ("absence", (556.8, 33.5), 3, "Absence"),
    ("eq", (556.8, 59.0), 1, "Equalizer in"),
    ("deesser", (631.3, 59.0), 1, "De-esser in"),
];
/// The LEDs' row
const LED_Y: f32 = 17.1;

fn value(frame: &[f32], i: usize) -> f32 {
    frame.get(i).copied().unwrap_or(0.0)
}

fn led(c: &mut Canvas, x: f32, y: f32, rgb: (u8, u8, u8), lit: bool) {
    let (r, g, b) = rgb;
    c.fill_rect(x - 2.6, y - 1.4, 5.2, 2.8, Rgba::rgb(10, 10, 10));
    let color = if lit { Rgba::rgb(r, g, b) } else { Rgba::rgb(r / 6 + 12, g / 6 + 12, b / 6 + 12) };
    c.fill_rect(x - 2.0, y - 0.9, 4.0, 1.8, color);
}

const GREEN: (u8, u8, u8) = (90, 230, 90);
const RED: (u8, u8, u8) = (250, 60, 40);
const ORANGE: (u8, u8, u8) = (250, 150, 40);

/// Every LED of the panel (one surface over their row)
fn draw_leds(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let f = cx.frame;
    let x = |orig: f32| orig * 0.3963 - LEDS.0;
    let y = cx.h / 2.0;
    led(c, x(188.0), y, GREEN, value(f, 0) >= 0.5);
    led(c, x(216.0), y, RED, value(f, 1) >= 0.5);
    for (orig, at) in [(409.0, 30.0), (428.0, 20.0), (446.0, 10.0), (464.0, 5.0)] {
        led(c, x(orig), y, ORANGE, value(f, 4) >= at);
    }
    led(c, x(573.0), y, GREEN, value(f, 2) >= 0.5);
    led(c, x(604.0), y, RED, value(f, 3) >= 0.5);
    for (orig, at) in [(929.0, 24.0), (947.0, 18.0), (965.0, 12.0), (983.0, 9.0), (1002.0, 6.0), (1020.0, 3.0)] {
        led(c, x(orig), y, if at <= 9.0 { RED } else { ORANGE }, value(f, 5) >= at);
    }
    led(c, x(1474.0), y, RED, value(f, 6) >= 0.5);
    // (no frame yet: the output silent)
    let output = if f.is_empty() { -100.0 } else { value(f, 7) };
    for (orig, at) in [(1579.0, -10.0), (1597.0, -5.0), (1614.0, 0.0), (1631.0, 5.0), (1649.0, 10.0), (1666.0, 15.0)] {
        led(c, x(orig), y, if at >= 15.0 { RED } else { ORANGE }, output >= at);
    }
}

/// The LEDs' surface: from the first to the last (logical x) and its height
const LEDS: (f32, f32) = (71.3, 663.4);

/// A lit switch (the tag: its light's colour)
fn draw_button(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let on = (cx.param)(cx.primary) >= 0.5;
    let (r, g, b) = match cx.tag {
        0 => RED,
        1 => GREEN,
        2 => ORANGE,
        _ => (220, 222, 224),
    };
    c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::rgb(14, 14, 14));
    let face = if on { Rgba::rgb(r, g, b) } else { Rgba::rgb(r / 4 + 30, g / 4 + 30, b / 4 + 30) };
    c.fill_rect(0.8, 0.8, cx.w - 1.6, cx.h - 1.6, face);
    c.fill_rect(0.8, 0.8, cx.w - 1.6, 0.7, Rgba::alpha(255, 255, 255, if on { 120 } else { 40 }));
}

fn draw_still(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::rgb(14, 14, 14));
    c.fill_rect(0.8, 0.8, cx.w - 1.6, cx.h - 1.6, Rgba::rgb(110, 30, 24));
}

fn handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

fn press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    vec![(cx.primary, if (cx.base)(cx.primary) >= 0.5 { 0.0 } else { 1.0 })]
}

#[allow(clippy::too_many_arguments)]
fn spec(
    w: f32,
    h: f32,
    primary: &'static str,
    reads: &'static [&'static str],
    draw: fn(&mut Canvas, &SurfaceCx<'_>),
    live: bool,
    tag: u32,
    pressable: bool,
) -> SurfaceSpec {
    SurfaceSpec {
        w,
        h,
        primary,
        reads,
        field_reads: &[],
        draw,
        texts: None,
        handles: if pressable { Some(handles) } else { None },
        drag: if pressable { Some(press) } else { None },
        grab: if pressable { f32::INFINITY } else { 0.0 },
        set_on_press: pressable,
        live,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        markers: None,
        field_drag: None,
        tag,
    }
}

const BUTTON: (f32, f32) = (11.0, 6.5);

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    let (w, h) = AnalogKnob::DbxXl.size();
    for (key, x, step, name, label) in KNOBS {
        controls.push(
            knob(key, x - w / 2.0, KNOB_Y - h / 2.0, KnobStyle::Analog(AnalogKnob::DbxXl), step, name, label, "")
                .in_view_n(0),
        );
    }
    for (key, (x, y), tag, name) in BUTTONS {
        let reads: &'static [&'static str] = match key {
            "line" => &["line"],
            "invert" => &["invert"],
            "loCut" => &["loCut"],
            "gate" => &["gate"],
            "expander" => &["expander"],
            "fullBw" => &["fullBw"],
            "tube" => &["tube"],
            "fast" => &["fast"],
            "hard" => &["hard"],
            "compressor" => &["compressor"],
            "absence" => &["absence"],
            "eq" => &["eq"],
            "deesser" => &["deesser"],
            _ => &[],
        };
        controls.push(
            surface(
                spec(BUTTON.0, BUTTON.1, key, reads, draw_button, false, tag, true),
                key,
                x - BUTTON.0 / 2.0,
                y - BUTTON.1 / 2.0,
                name,
            )
            .in_view_n(0),
        );
    }
    controls.push(
        surface(
            spec(BUTTON.0, BUTTON.1, "line", &[], draw_still, false, 0, false),
            "phantom",
            57.5 - BUTTON.0 / 2.0,
            34.2 - BUTTON.1 / 2.0,
            "+48V",
        )
        .in_view_n(0),
    );
    controls.push(
        surface(
            spec(LEDS.1 - LEDS.0, 4.0, "gain", &[], draw_leds, true, 0, false),
            "leds",
            LEDS.0,
            LED_Y - 2.0,
            "Meters",
        )
        .in_view_n(0),
    );
    controls.push(button(Bind::View(1), "rear", 744.0, 62.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 744.0, 62.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(1, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0xc8cacc,
        controls,
        labels: Vec::new(),
        file_drop: None,
    }
});
