//! API 560 (lm-plugins-analog `api560`): the ten-band graphic equalizer as a 500 series module, laid out horizontally
//! (2U, full width; the artwork: `assets-src/api560/faceplate.py`). Ten sliders, 31 Hz to
//! 16 kHz, +-12 dB, and the IN switch with its light.

use std::sync::LazyLock;

use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx, SurfaceHandle, SurfaceSpec, slider, surface};
use crate::{RackWidth, rack_size};

pub const ID: &str = "api560";

static FRONT: Asset = asset!("api560/front.svg");
static CAP: Asset = asset!("api560/cap.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &CAP];

/// The places (faceplate.py's)
const SLIDER_X0: f32 = 216.0;
const SLIDER_DX: f32 = 50.0;
const TRACK: (f32, f32) = (24.0, 100.0);
const IN: (f32, f32) = (725.0, 66.0);
const BUTTON: f32 = 17.0;

/// The sliders: parameter, name
const BANDS: [(&str, &str); 10] = [
    ("g31", "31 Hz"),
    ("g63", "63 Hz"),
    ("g125", "125 Hz"),
    ("g250", "250 Hz"),
    ("g500", "500 Hz"),
    ("g1k", "1 kHz"),
    ("g2k", "2 kHz"),
    ("g4k", "4 kHz"),
    ("g8k", "8 kHz"),
    ("g16k", "16 kHz"),
];

/// The IN switch: a round button, its light green when the equalizer is in
fn draw_in(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let on = (cx.param)("in") >= 0.5;
    let (x, y) = (cx.w / 2.0, cx.h / 2.0);
    c.fill_circle(x, y, 7.6, &Paint::Solid(Rgba::rgb(58, 60, 64)));
    let face = if on { Rgba::rgb(110, 230, 96) } else { Rgba::rgb(40, 52, 40) };
    c.fill_circle(x, y, 5.6, &Paint::Solid(face));
    c.fill_circle(x - 1.4, y - 1.8, 1.8, &Paint::Solid(Rgba::alpha(255, 255, 255, if on { 110 } else { 40 })));
}

fn handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

fn press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    vec![("in", if (cx.base)("in") >= 0.5 { 0.0 } else { 1.0 })]
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    for (b, (key, name)) in BANDS.iter().enumerate() {
        let x = SLIDER_X0 + b as f32 * SLIDER_DX;
        controls.push(slider(key, x - 6.0, TRACK.1, TRACK.0, &CAP, None, name, ""));
    }
    controls.push(surface(
        SurfaceSpec {
            w: BUTTON,
            h: BUTTON,
            primary: "in",
            reads: &["in"],
            field_reads: &[],
            draw: draw_in,
            texts: None,
            handles: Some(handles),
            drag: Some(press),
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
        IN.0 - BUTTON / 2.0,
        IN.1 - BUTTON / 2.0,
        "In",
    ));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &[],
        fill: 0x232427,
        controls,
        labels: Vec::new(),
        file_drop: None,
    }
});
