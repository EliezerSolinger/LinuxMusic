//! Fairchild 670 (lm-plugins-analog `fairchild670`): the unit as it is, an 8U rack panel. Its front (the artwork,
//! `assets-src/fairchild670/faceplate.py`): for each channel its meter, METERING switch (BAL, ZERO, BAL), INPUT GAIN,
//! THRESHOLD and TIME CONSTANT; the AGC switch (LEFT-RIGHT, LAT-VERT) between them. Its back, the button at the lower
//! right turning the unit around: what is inside the chassis, each channel's DC THRESHOLD, and the two choices the
//! program adds (the economy mode, the reference unit).
//!
//! Each meter shows what its METERING switch picks, from the live frame: at ZERO the gain reduction (0 VU at rest,
//! the needle falling with the limiting), at BAL each half's plate current against the two's mean (0 VU balanced).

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

pub const ID: &str = "fairchild670";

static FRONT: Asset = asset!("fairchild670/front.svg");
static BACK: Asset = asset!("fairchild670/back.svg");
static FLIP: Asset = asset!("fairchild670/flip.png");
static FLIP_LIT: Asset = asset!("fairchild670/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places on the artwork (faceplate.py's)
const METERS: [(f32, f32); 2] = [(185.0, 106.0), (185.0, 252.0)];
const METERING: [(f32, f32); 2] = [(280.0, 114.0), (280.0, 262.0)];
const INPUT: [(f32, f32); 2] = [(378.0, 114.0), (378.0, 264.0)];
const THRESHOLD: [(f32, f32); 2] = [(482.0, 116.0), (482.0, 266.0)];
const TIME: [(f32, f32); 2] = [(597.0, 104.0), (597.0, 300.0)];
const AGC: (f32, f32) = (597.0, 205.0);
const DC: [(f32, f32); 2] = [(300.0, 190.0), (300.0, 260.0)];
/// A meter's window (from its case's centre) and its needle's pivot and radius
const METER_W: f32 = 104.0;
const METER_H: f32 = 106.0;
const FACE: (f32, f32, f32, f32) = (-45.0, -46.0, 45.0, 13.0);
const PIVOT_BELOW: f32 = 24.0;
const RADIUS: f32 = 58.0;

/// The needle's deflection (0 to 1 of the scale) at a VU reading: linear in voltage, +3 VU at full
fn deflection(vu: f64) -> f32 {
    (10f64.powf(vu / 20.0) / 10f64.powf(3.0 / 20.0)) as f32
}

/// What channel @p c's meter reads from a live frame (its gain reductions, then each channel's two plate currents)
/// with its switch at @p position
fn reading(frame: &[f32], c: usize, position: f64) -> f32 {
    let value = |i: usize| f64::from(frame.get(i).copied().unwrap_or(0.0));
    match position.round() as i64 {
        1 => deflection(-value(c).max(0.0)),
        p => {
            let (a, b) = (value(2 + 2 * c), value(3 + 2 * c));
            if a <= 0.0 || b <= 0.0 {
                return deflection(0.0);
            }
            let mean = 0.5 * (a + b);
            let half = if p == 0 { a } else { b };
            deflection(20.0 * (half / mean).log10())
        }
    }
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let channel = cx.tag as usize;
    let key = if channel == 0 { "meterL" } else { "meterR" };
    let position = (cx.param)(key);
    let history: Vec<(f32, f32)> = cx
        .history
        .iter()
        .map(|(age, frame)| (*age, reading(frame, channel, position)))
        .chain([(0.0, reading(cx.frame, channel, position))])
        .collect();
    let f = analogwidgets::vu_ballistics(&history);
    let angle = -42.0 + 84.0 * f;
    c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::alpha(255, 196, 110, 14));
    let pivot = (cx.w / 2.0, cx.h + PIVOT_BELOW);
    let from = (pivot.1 - cx.h + 1.0) / angle.to_radians().cos().max(0.2);
    analogwidgets::draw_needle(c, pivot, angle, from, RADIUS + 3.0);
    let band = [(0.0, 0.0), (cx.w * 0.42, 0.0), (cx.w * 0.18, cx.h), (0.0, cx.h)];
    c.fill_polygon(&band, &Paint::Solid(Rgba::alpha(255, 255, 255, 16)));
}

fn meter_surface(channel: u32) -> SurfaceSpec {
    SurfaceSpec {
        w: FACE.2 - FACE.0,
        h: FACE.3 - FACE.1,
        primary: if channel == 0 { "meterL" } else { "meterR" },
        reads: if channel == 0 { &["meterL"] } else { &["meterR"] },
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
        tag: channel,
    }
}

/// The AGC switch's surface: the knob's box
const AGC_SIZE: f32 = 44.0;

fn draw_agc(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let right = (cx.param)("mode") >= 0.5;
    analogwidgets::draw_knob(c, AnalogKnob::FairchildMode, if right { 90 } else { -90 }, true);
}

fn agc_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    // the position it is not in first (a press there moves it)
    let right = (cx.param)("mode") >= 0.5;
    let x = if right { AGC_SIZE * 0.2 } else { AGC_SIZE * 0.8 };
    vec![SurfaceHandle { x, y: AGC_SIZE / 2.0 }]
}

/// The pointer goes to the side that is pressed: LEFT-RIGHT at the left, LAT-VERT at the right
fn agc_press(cx: &SurfaceCx<'_>, _: usize, x: f32, _: f32) -> Vec<(&'static str, f64)> {
    let at = if cx.press == (0.0, 0.0) { x } else { cx.press.0 };
    vec![("mode", if at >= AGC_SIZE / 2.0 { 1.0 } else { 0.0 })]
}

fn back_label(x: f32, y: f32, text: &'static str) -> StaticText {
    StaticText { x, y, px: 9.0, text: Text::new(text), color: 0xd4d8da, view: Some(1) }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let at = |style: AnalogKnob, (x, y): (f32, f32)| {
        let (w, h) = style.size();
        (x - w / 2.0, y - h / 2.0)
    };
    let mut controls = Vec::new();
    for c in 0..2 {
        let side = |l: &'static str, r: &'static str| if c == 0 { l } else { r };
        let (x, y) = at(AnalogKnob::FairchildLarge, INPUT[c]);
        controls.push(
            knob(
                side("inputL", "inputR"),
                x,
                y,
                KnobStyle::Analog(AnalogKnob::FairchildLarge),
                1.0,
                side("Left channel input gain", "Right channel input gain"),
                "Input gain:",
                "",
            )
            .in_view_n(0),
        );
        let (x, y) = at(AnalogKnob::FairchildLarge, THRESHOLD[c]);
        controls.push(
            knob(
                side("thresholdL", "thresholdR"),
                x,
                y,
                KnobStyle::Analog(AnalogKnob::FairchildLarge),
                0.1,
                side("Left-lat threshold", "Right-vert threshold"),
                "Threshold:",
                "",
            )
            .in_view_n(0),
        );
        let (x, y) = at(AnalogKnob::FairchildPointer, TIME[c]);
        controls.push(
            knob(
                side("timeL", "timeR"),
                x,
                y,
                KnobStyle::Analog(AnalogKnob::FairchildPointer),
                1.0,
                side("Left-lat time constant", "Right-vert time constant"),
                "Time constant:",
                "",
            )
            .in_view_n(0),
        );
        let (x, y) = at(AnalogKnob::La2aSelector, METERING[c]);
        controls.push(
            knob(
                side("meterL", "meterR"),
                x,
                y,
                KnobStyle::Analog(AnalogKnob::La2aSelector),
                1.0,
                side("Left-lat metering", "Right-vert metering"),
                "Metering:",
                "",
            )
            .in_view_n(0),
        );
        let (mx, my) = METERS[c];
        controls.push(
            surface(
                meter_surface(c as u32),
                side("vuL", "vuR"),
                mx + FACE.0,
                my + FACE.1,
                side("Left-lat meter", "Right-vert meter"),
            )
            .in_view_n(0),
        );
        let (x, y) = at(AnalogKnob::Trim, DC[c]);
        controls.push(
            knob(
                side("dcL", "dcR"),
                x,
                y,
                KnobStyle::Analog(AnalogKnob::Trim),
                0.01,
                side("Left-lat DC threshold", "Right-vert DC threshold"),
                "DC threshold:",
                "",
            )
            .in_view_n(1),
        );
    }
    controls.push(
        surface(
            SurfaceSpec {
                w: AGC_SIZE,
                h: AGC_SIZE,
                primary: "mode",
                reads: &["mode"],
                field_reads: &[],
                draw: draw_agc,
                texts: None,
                handles: Some(agc_handles),
                drag: Some(agc_press),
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
            "agc",
            AGC.0 - AGC_SIZE / 2.0,
            AGC.1 - AGC_SIZE / 2.0,
            "AGC",
        )
        .in_view_n(0),
    );
    controls.push(
        led(Bind::Switch { param: "economy" }, "economy", 470.0, 180.0, LedColor::Yellow, "", "Economy mode")
            .in_view_n(1),
    );
    controls.push(
        led(Bind::Flag { field: "reference" }, "reference", 470.0, 202.0, LedColor::Yellow, "", "Reference unit")
            .in_view_n(1),
    );
    controls.push(button(Bind::View(1), "rear", 706.0, 528.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 706.0, 528.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    let _ = (METER_W, METER_H);
    PanelSpec {
        plugin: ID,
        size: rack_size(8, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0xa9b0b4,
        controls,
        labels: vec![
            back_label(490.0, 179.0, "Economy mode (linearized circuit)"),
            back_label(490.0, 201.0, "Reference unit (every part at its value)"),
        ],
        file_drop: None,
    }
});
