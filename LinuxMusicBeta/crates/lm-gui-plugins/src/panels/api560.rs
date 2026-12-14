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
static CAP_RED: Asset = asset!("api560/cap_red.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &CAP, &CAP_RED];

/// The places (faceplate.py's)
const SLIDER_X0: f32 = 150.0;
const SLIDER_DX: f32 = 50.0;
const TRACK: (f32, f32) = (36.0, 114.0);
const IN: (f32, f32) = (60.0, 58.0);
/// The live area of the IN switch: the 17 px button on top, the legend, the LED below
const AREA: (f32, f32) = (24.0, 58.0);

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

/// The IN switch: a square white pushbutton (a touch darker while in), its small red LED lit when the equalizer is in
fn draw_in(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let on = (cx.param)("in") >= 0.5;
    let x = cx.w / 2.0;
    let y = 12.5;
    c.fill_rect(x - 8.5, y - 8.5, 17.0, 17.0, Rgba::rgb(138, 138, 136));
    let face = if on { Rgba::rgb(226, 226, 224) } else { Rgba::rgb(244, 244, 242) };
    c.fill_rect(x - 7.9, y - 7.9, 15.8, 15.8, face);
    let (ly, lc) = (cx.h - 5.0, if on { Rgba::rgb(255, 40, 30) } else { Rgba::rgb(84, 14, 12) });
    if on {
        c.fill_circle(x, ly, 4.6, &Paint::Solid(Rgba::alpha(255, 40, 30, 60)));
    }
    c.fill_circle(x, ly, 2.3, &Paint::Solid(lc));
    c.fill_circle(x - 0.6, ly - 0.7, 0.7, &Paint::Solid(Rgba::alpha(255, 255, 255, if on { 160 } else { 50 })));
}

fn handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: 12.5 }]
}

fn press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    vec![("in", if (cx.base)("in") >= 0.5 { 0.0 } else { 1.0 })]
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    for (b, (key, name)) in BANDS.iter().enumerate() {
        let x = SLIDER_X0 + b as f32 * SLIDER_DX;
        let cap = if *key == "g1k" { &CAP_RED } else { &CAP };
        controls.push(slider(key, x - 9.0, TRACK.1, TRACK.0, cap, None, name, ""));
    }
    controls.push(surface(
        SurfaceSpec {
            w: AREA.0,
            h: AREA.1,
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
        IN.0 - AREA.0 / 2.0,
        IN.1 - 12.5,
        "In",
    ));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &[],
        fill: 0x0c0c0d,
        controls,
        labels: Vec::new(),
        file_drop: None,
    }
});
