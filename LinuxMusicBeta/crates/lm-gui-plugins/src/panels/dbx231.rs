//! dbx 231 (lm-plugins-analog `dbx231`): the unit as it is, a 2U rack panel (the artwork: `assets-src/dbx231/faceplate.py`,
//! from the panel drawing in its manual). Each channel's row: OUTPUT LEVEL and CLIP, INPUT GAIN, EQ BYPASS, LOW CUT
//! and RANGE (their lights in them), its 31 sliders. Its back: nothing the program adds yet but the way back.

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{Bind, PanelSpec, SurfaceCx, SurfaceHandle, SurfaceSpec, button, knob, slider, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "dbx231";

static FRONT: Asset = asset!("dbx231/front.svg");
static BACK: Asset = asset!("dbx231/back.svg");
static CAP: Asset = asset!("dbx231/cap.png");
static FLIP: Asset = asset!("dbx231/flip.png");
static FLIP_LIT: Asset = asset!("dbx231/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &CAP, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places (faceplate.py's)
const ROW: f32 = 70.0;
const SLIDER_X0: f32 = 146.0;
const SLIDER_DX: f32 = 17.9;
const TRACK: (f32, f32) = (16.0, 60.0);
const GAIN: (f32, f32) = (92.0, 38.0);
const LEDS: [f32; 4] = [78.0, 87.0, 96.0, 105.0];
const LED_DBU: [f64; 4] = [-10.0, 0.0, 10.0, 18.0];
const CLIP: (f32, f32) = (66.0, 29.0);
const BUTTON: (f32, f32) = (9.0, 8.0);

/// The parameters' keys (lm-plugins-analog's `dbx231::KEYS`): channel 1's 35, then channel 2's
static KEYS: [&str; 70] = [
    "gain1",
    "lowCut1",
    "bypass1",
    "range1",
    "band1_0",
    "band1_1",
    "band1_2",
    "band1_3",
    "band1_4",
    "band1_5",
    "band1_6",
    "band1_7",
    "band1_8",
    "band1_9",
    "band1_10",
    "band1_11",
    "band1_12",
    "band1_13",
    "band1_14",
    "band1_15",
    "band1_16",
    "band1_17",
    "band1_18",
    "band1_19",
    "band1_20",
    "band1_21",
    "band1_22",
    "band1_23",
    "band1_24",
    "band1_25",
    "band1_26",
    "band1_27",
    "band1_28",
    "band1_29",
    "band1_30",
    "gain2",
    "lowCut2",
    "bypass2",
    "range2",
    "band2_0",
    "band2_1",
    "band2_2",
    "band2_3",
    "band2_4",
    "band2_5",
    "band2_6",
    "band2_7",
    "band2_8",
    "band2_9",
    "band2_10",
    "band2_11",
    "band2_12",
    "band2_13",
    "band2_14",
    "band2_15",
    "band2_16",
    "band2_17",
    "band2_18",
    "band2_19",
    "band2_20",
    "band2_21",
    "band2_22",
    "band2_23",
    "band2_24",
    "band2_25",
    "band2_26",
    "band2_27",
    "band2_28",
    "band2_29",
    "band2_30",
];

/// The sliders' names (their frequencies)
const NAMES: [&str; 31] = [
    "20 Hz", "25 Hz", "31.5 Hz", "40 Hz", "50 Hz", "63 Hz", "80 Hz", "100 Hz", "125 Hz", "160 Hz", "200 Hz", "250 Hz",
    "315 Hz", "400 Hz", "500 Hz", "630 Hz", "800 Hz", "1 kHz", "1.25 kHz", "1.6 kHz", "2 kHz", "2.5 kHz", "3.15 kHz",
    "4 kHz", "5 kHz", "6.3 kHz", "8 kHz", "10 kHz", "12.5 kHz", "16 kHz", "20 kHz",
];

fn value(frame: &[f32], i: usize) -> f64 {
    f64::from(frame.get(i).copied().unwrap_or(-100.0))
}

/// One row's meter: the OUTPUT LEVEL bar and CLIP (the tag: the channel)
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let ch = cx.tag as usize;
    let level = if cx.frame.is_empty() { -100.0 } else { value(cx.frame, 2 * ch) };
    let clip = value(cx.frame, 2 * ch + 1) >= 0.5;
    for (k, (x, at)) in LEDS.iter().zip(LED_DBU).enumerate() {
        let lit = level >= at;
        let (r, g, b) = if k == 3 { (250, 50, 40) } else { (90, 230, 90) };
        let color = if lit { Rgba::rgb(r, g, b) } else { Rgba::rgb(r / 6 + 10, g / 6 + 10, b / 6 + 10) };
        c.fill_rect(x - CLIP.0 + 4.0 - 3.0, 1.0, 6.0, 3.0, color);
    }
    let color = if clip { Rgba::rgb(250, 50, 40) } else { Rgba::rgb(52, 18, 16) };
    c.fill_circle(4.0, CLIP.1 - 16.5 + 4.0, 2.0, &Paint::Solid(color));
}

fn meter(ch: u32) -> SurfaceSpec {
    SurfaceSpec {
        w: LEDS[3] - CLIP.0 + 8.0,
        h: CLIP.1 - 16.5 + 8.0,
        primary: "gain1",
        reads: &[],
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
        field_drag: None,
        tag: ch,
    }
}

/// A square button with its light in it (red: the tag 0; green: 1)
fn draw_button(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let on = (cx.param)(cx.primary) >= 0.5;
    c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::rgb(10, 10, 11));
    let face = match (cx.tag, on) {
        (0, true) => Rgba::rgb(240, 60, 48),
        (_, true) => Rgba::rgb(120, 230, 100),
        _ => Rgba::rgb(78, 80, 84),
    };
    c.fill_rect(1.0, 1.0, cx.w - 2.0, cx.h - 2.0, face);
    c.fill_rect(1.0, 1.0, cx.w - 2.0, 0.8, Rgba::alpha(255, 255, 255, 60));
}

fn handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

fn press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    vec![(cx.primary, if (cx.base)(cx.primary) >= 0.5 { 0.0 } else { 1.0 })]
}

fn push(key: &'static str, reads: &'static [&'static str], tag: u32) -> SurfaceSpec {
    SurfaceSpec {
        w: BUTTON.0,
        h: BUTTON.1,
        primary: key,
        reads,
        field_reads: &[],
        draw: draw_button,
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
        tag,
    }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let keys = &KEYS;
    let mut controls = Vec::new();
    let (w, h) = AnalogKnob::DbxXl.size();
    for ch in 0..2 {
        let y0 = ch as f32 * ROW;
        let k = |i: usize| keys[35 * ch + i];
        controls.push(
            knob(
                k(0),
                GAIN.0 - w / 2.0,
                y0 + GAIN.1 - h / 2.0,
                KnobStyle::Analog(AnalogKnob::DbxXl),
                0.5,
                if ch == 0 { "Channel 1 input gain" } else { "Channel 2 input gain" },
                "Input gain:",
                "",
            )
            .in_view_n(0),
        );
        let buttons: [(usize, f32, u32, &str, &str); 3] =
            [(2, 66.0, 0, "EQ bypass", "bypass"), (1, 114.0, 1, "Low cut", "lowCut"), (3, 128.0, 0, "Range", "range")];
        for (i, x, tag, name, _) in buttons {
            let key = k(i);
            let reads: &'static [&'static str] = std::slice::from_ref(&keys[35 * ch + i]);
            controls.push(
                surface(push(key, reads, tag), key, x - BUTTON.0 / 2.0, y0 + 54.0 - BUTTON.1 / 2.0, name).in_view_n(0),
            );
        }
        controls.push(
            surface(
                meter(ch as u32),
                if ch == 0 { "meter1" } else { "meter2" },
                CLIP.0 - 4.0,
                y0 + 16.5 - 4.0,
                "Output level",
            )
            .in_view_n(0),
        );
        for (b, name) in NAMES.iter().enumerate() {
            let x = SLIDER_X0 + b as f32 * SLIDER_DX;
            controls.push(slider(k(4 + b), x - 6.0, y0 + TRACK.1, y0 + TRACK.0, &CAP, None, name, "").in_view_n(0));
        }
    }
    controls.push(button(Bind::View(1), "rear", 728.0, 120.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 728.0, 120.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x181919,
        controls,
        labels: Vec::new(),
        file_drop: None,
    }
});
