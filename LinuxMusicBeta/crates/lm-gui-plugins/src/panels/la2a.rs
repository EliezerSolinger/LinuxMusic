//! Teletronix LA-2A (lm-plugins-analog `la2a`): the unit as it is, a 3U rack panel. Its front (the artwork,
//! `assets-src/la2a/faceplate.py`): GAIN and PEAK REDUCTION, the meter selector (OUTPUT +10, GAIN REDUCTION, OUTPUT
//! +4), the VU meter, the LIMIT/COMPRESS switch (the power switch, on, is the artwork's: the insert's bypass is the
//! host's). Its back,
//! the button at the lower right turning the unit around: the LIM. RESP. ADJ. screwdriver pot (R37), the stereo
//! wire on terminals 6, and the two choices the program adds (the economy mode, the reference unit).
//!
//! The meter shows what its selector picks, from the live frame (each channel's gain reduction in dB, and its
//! output's mean square), with a VU's movement; on a stereo pair, the channel that reads more.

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

pub const ID: &str = "la2a";

static FRONT: Asset = asset!("la2a/front.svg");
static BACK: Asset = asset!("la2a/back.svg");
static FLIP: Asset = asset!("la2a/flip.png");
static FLIP_LIT: Asset = asset!("la2a/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places on the artwork (faceplate.py's)
const GAIN: (f32, f32) = (220.0, 127.0);
const PEAK: (f32, f32) = (542.0, 125.0);
const SELECTOR: (f32, f32) = (642.0, 73.0);
const LIMIT_SWITCH: (f32, f32) = (79.0, 145.0);
const FACE: (f32, f32, f32, f32) = (319.0, 58.0, 444.0, 121.0);
const PIVOT: (f32, f32) = (381.5, 145.0);
const RADIUS: f32 = 71.0;
const R37: (f32, f32) = (416.0, 86.0);
/// A switch's surface around its bushing
const SWITCH: (f32, f32) = (20.0, 36.0);
/// Volts peak per full-scale sample: the desk's (lm_dsp::gain_stage::VOLTS_PER_UNIT, -18 dBFS = +4 dBu)
const VOLTS_PER_UNIT: f64 = 1.228 * std::f64::consts::SQRT_2 / 0.125_892_54;

/// The needle's angle (degrees from upright) at a VU reading: the scale is linear in voltage, +3 VU at full
fn deflection(vu: f64) -> f32 {
    let f = 10f64.powf(vu / 20.0) / 10f64.powf(3.0 / 20.0);
    f as f32
}

/// What the meter reads from a live frame: VU of the output against +10 or +4 dBm, or the gain reduction as 0 VU
/// down
fn reading(frame: &[f32], selector: f64) -> f32 {
    let value = |i: usize| frame.get(i).copied().unwrap_or(0.0).max(0.0) as f64;
    match selector.round() as i64 {
        1 => deflection(-value(0).max(value(1))),
        position => {
            let square = value(2).max(value(3)) * VOLTS_PER_UNIT * VOLTS_PER_UNIT;
            if square <= 1e-20 {
                return 0.0;
            }
            let dbu = 10.0 * square.log10() - 20.0 * 0.774_6f64.log10();
            deflection(dbu - if position == 0 { 10.0 } else { 4.0 })
        }
    }
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let selector = (cx.param)("meter");
    let history: Vec<(f32, f32)> = cx
        .history
        .iter()
        .map(|(age, frame)| (*age, reading(frame, selector)))
        .chain([(0.0, reading(cx.frame, selector))])
        .collect();
    let f = analogwidgets::vu_ballistics(&history);
    let angle = -45.0 + 90.0 * f;
    // The lamp behind the face warms it a little
    c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::alpha(255, 190, 110, 14));
    let pivot = (PIVOT.0 - FACE.0, PIVOT.1 - FACE.1);
    // The needle comes out from under the face's lower edge
    let from = (pivot.1 - cx.h + 1.0) / angle.to_radians().cos().max(0.2);
    analogwidgets::draw_needle(c, pivot, angle, from, RADIUS + 3.5);
    // The glass's reflection, a faint band from the upper left
    let band = [(0.0, 0.0), (cx.w * 0.42, 0.0), (cx.w * 0.18, cx.h), (0.0, cx.h)];
    c.fill_polygon(&band, &Paint::Solid(Rgba::alpha(255, 255, 255, 16)));
}

fn draw_limit(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    analogwidgets::draw_toggle(c, (SWITCH.0 / 2.0, SWITCH.1 / 2.0), (cx.param)("limit") >= 0.5);
}

fn switch_handles(_: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: SWITCH.0 / 2.0, y: SWITCH.1 / 2.0 }]
}

/// The lever goes to the half of the switch that is clicked: up is LIMIT
fn limit_drag(_: &SurfaceCx<'_>, _: usize, _: f32, y: f32) -> Vec<(&'static str, f64)> {
    vec![("limit", if y < SWITCH.1 / 2.0 { 1.0 } else { 0.0 })]
}

fn switch(
    primary: &'static str,
    reads: &'static [&'static str],
    draw: crate::spec::SurfDrawFn,
    drag: crate::spec::SurfDragFn,
) -> SurfaceSpec {
    SurfaceSpec {
        w: SWITCH.0,
        h: SWITCH.1,
        primary,
        reads,
        field_reads: &[],
        draw,
        texts: None,
        handles: Some(switch_handles),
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
    let large = KnobStyle::Analog(AnalogKnob::La2aLarge);
    let (lw, lh) = AnalogKnob::La2aLarge.size();
    let (sw, sh) = AnalogKnob::La2aSelector.size();
    let (tw, th) = AnalogKnob::Trim.size();
    PanelSpec {
        plugin: ID,
        size: rack_size(3, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x18191b,
        controls: vec![
            knob("gain", GAIN.0 - lw / 2.0, GAIN.1 - lh / 2.0, large.clone(), 1.0, "Gain", "Gain:", "").in_view_n(0),
            knob(
                "peakReduction",
                PEAK.0 - lw / 2.0,
                PEAK.1 - lh / 2.0,
                large,
                1.0,
                "Peak reduction",
                "Peak reduction:",
                "",
            )
            .in_view_n(0),
            knob(
                "meter",
                SELECTOR.0 - sw / 2.0,
                SELECTOR.1 - sh / 2.0,
                KnobStyle::Analog(AnalogKnob::La2aSelector),
                1.0,
                "Meter",
                "Meter:",
                "",
            )
            .in_view_n(0),
            surface(
                switch("limit", &["limit"], draw_limit, limit_drag),
                "limit",
                LIMIT_SWITCH.0 - SWITCH.0 / 2.0,
                LIMIT_SWITCH.1 - SWITCH.1 / 2.0,
                "Limit",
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
            knob(
                "emphasis",
                R37.0 - tw / 2.0,
                R37.1 - th / 2.0,
                KnobStyle::Analog(AnalogKnob::Trim),
                1.0,
                "Limiter response",
                "High frequency emphasis:",
                "%",
            )
            .in_view_n(1),
            led(Bind::Switch { param: "link" }, "link", 160.0, 150.0, LedColor::Green, "", "Stereo link").in_view_n(1),
            led(Bind::Switch { param: "economy" }, "economy", 470.0, 150.0, LedColor::Yellow, "", "Economy mode")
                .in_view_n(1),
            led(Bind::Flag { field: "reference" }, "reference", 470.0, 172.0, LedColor::Yellow, "", "Reference unit")
                .in_view_n(1),
            button(Bind::View(1), "rear", 727.0, 186.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0),
            button(Bind::View(0), "front", 727.0, 186.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1),
        ],
        labels: vec![
            back_label(180.0, 149.0, "Stereo pair: terminals 6 wired together"),
            back_label(490.0, 149.0, "Economy mode (linearized circuit)"),
            back_label(490.0, 171.0, "Reference unit (every part at its value)"),
        ],
        file_drop: None,
    }
});
