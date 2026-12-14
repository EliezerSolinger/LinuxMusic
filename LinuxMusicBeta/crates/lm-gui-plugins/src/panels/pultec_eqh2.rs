//! Pultec EQH-2 (lm-plugins-analog `pultec-eqh2`): the unit as it is, a 2U rack panel (the artwork:
//! `assets-src/pultec-eqh2/faceplate.py`). LOW FREQUENCY, BOOST, ATTEN; HIGH FREQUENCY, BOOST, ATTEN; the IN toggle. Its back, the button at the lower right turning
//! it around: the reference unit.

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

pub const ID: &str = "pultec-eqh2";

static FRONT: Asset = asset!("pultec-eqh2/front.svg");
static BACK: Asset = asset!("pultec-eqh2/back.svg");
static FLIP: Asset = asset!("pultec-eqh2/flip.png");
static FLIP_LIT: Asset = asset!("pultec-eqh2/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places on the artwork (faceplate.py's): parameter, centre, style, step, name, label
/// A knob: its parameter, centre, style, step, name, label
type KnobAt = (&'static str, (f32, f32), AnalogKnob, f64, &'static str, &'static str);
const KNOBS: [KnobAt; 6] = [
    ("lowFrequency", (176.0, 70.0), AnalogKnob::PultecBar, 1.0, "Low frequency", "Low frequency:"),
    ("lowBoost", (264.0, 70.0), AnalogKnob::PultecLarge, 0.1, "Low frequency boost", "Boost:"),
    ("lowAtten", (354.0, 70.0), AnalogKnob::PultecLarge, 0.1, "Low frequency atten", "Atten:"),
    ("highFrequency", (448.0, 70.0), AnalogKnob::PultecBar, 1.0, "High frequency", "High frequency:"),
    ("highBoost", (536.0, 70.0), AnalogKnob::PultecLarge, 0.1, "High frequency boost", "Boost:"),
    ("highAtten", (626.0, 70.0), AnalogKnob::PultecLarge, 0.1, "High frequency atten", "Atten:"),
];
const IN: (f32, f32) = (126.0, 96.0);
const TOGGLE: f32 = 20.0;

/// The IN toggle: a bat lever up (in) or down
fn draw_toggle(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let on = (cx.param)("in") >= 0.5;
    let (x, y) = (cx.w / 2.0, cx.h / 2.0);
    let tip = if on { y - 8.5 } else { y + 8.5 };
    c.fill_polygon(
        &[(x - 1.6, y), (x + 1.6, y), (x + 2.6, tip), (x - 2.6, tip)],
        &Paint::Solid(Rgba::rgb(196, 198, 200)),
    );
    c.fill_circle(x, tip, 2.8, &Paint::Solid(Rgba::rgb(220, 222, 224)));
    c.fill_circle(x, y, 3.0, &Paint::Solid(Rgba::rgb(60, 60, 62)));
}

fn toggle_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

fn toggle_press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    vec![("in", if (cx.base)("in") >= 0.5 { 0.0 } else { 1.0 })]
}

fn back_label(x: f32, y: f32, text: &'static str) -> StaticText {
    StaticText { x, y, px: 9.0, text: Text::new(text), color: 0xd4d8da, view: Some(1) }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    for (key, (x, y), style, step, name, label) in KNOBS {
        let (w, h) = style.size();
        controls
            .push(knob(key, x - w / 2.0, y - h / 2.0, KnobStyle::Analog(style), step, name, label, "").in_view_n(0));
    }
    controls.push(
        surface(
            SurfaceSpec {
                w: TOGGLE,
                h: TOGGLE,
                primary: "in",
                reads: &["in"],
                field_reads: &[],
                draw: draw_toggle,
                texts: None,
                handles: Some(toggle_handles),
                drag: Some(toggle_press),
                grab: f32::INFINITY,
                set_on_press: true,
                live: false,
                wheel: false,
                wheel_edit: None,
                wheel_at: None,
                peaks: None,
                markers: None,
                field_drag: None,
                tag: 0,
            },
            "in",
            IN.0 - TOGGLE / 2.0,
            IN.1 - TOGGLE / 2.0,
            "In",
        )
        .in_view_n(0),
    );
    controls.push(
        led(Bind::Flag { field: "reference" }, "reference", 300.0, 60.0, LedColor::Yellow, "", "Reference unit")
            .in_view_n(1),
    );
    controls.push(button(Bind::View(1), "rear", 728.0, 122.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 728.0, 122.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x56708b,
        controls,
        labels: vec![back_label(320.0, 59.0, "Reference unit (every part at its value)")],
        file_drop: None,
    }
});
