//! Gates Sta-Level (lm-plugins-analog `gates-sta-level`): the Gates Radio Co. M5167 as it is, a 3U rack panel. Its
//! front (the artwork, `assets-src/gates-sta-level/faceplate.py`): INPUT and OUTPUT (0 to 20), the RECOVERY TIME
//! switch (SINGLE above, DOUBLE below), the DB COMPRESSION meter, the POWER pilot and switch (on: the insert's bypass is
//! the host's).
//!
//! What the real unit keeps inside is behind the button at the lower right, which turns the panel down on its hinge
//! as the real front does: the RATIO (the delay's resistor R29), the RECOVERY (R24), the 6AL5 in its socket or
//! pulled (leveling), and the choice the program adds (the reference unit).
//!
//! The meter reads the gain reduction of the live frame, in dB, with a moving coil's movement; on a stereo pair, the
//! channel that reduces more.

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

pub const ID: &str = "gates-sta-level";

static FRONT: Asset = asset!("gates-sta-level/front.svg");
static BACK: Asset = asset!("gates-sta-level/back.svg");
static FLIP: Asset = asset!("gates-sta-level/flip.png");
static FLIP_LIT: Asset = asset!("gates-sta-level/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places on the artwork (faceplate.py's)
const INPUT: (f32, f32) = (174.0, 109.0);
const OUTPUT: (f32, f32) = (650.0, 96.0);
const RECOVERY_SWITCH: (f32, f32) = (288.0, 107.0);
pub const POWER_SWITCH: (f32, f32) = (549.0, 124.0);
const FACE: (f32, f32, f32, f32) = (345.0, 35.0, 499.0, 124.0);
const PIVOT: (f32, f32) = (422.0, 119.0);
const RADIUS: f32 = 72.0;
/// The meter's scale: 0 dB at this angle (degrees from upright), 40 dB at the other
const A0: f32 = 41.0;
const A40: f32 = -42.0;
const R29: (f32, f32) = (190.0, 112.0);
const R24: (f32, f32) = (370.0, 112.0);
const LEVELING: (f32, f32) = (560.0, 150.0);
/// A switch's surface around its bushing
const SWITCH: (f32, f32) = (20.0, 36.0);

/// What the meter reads from a live frame: the larger gain reduction of the channels, as a deflection (0 to 1 of the
/// 40 dB of the scale)
fn reading(frame: &[f32]) -> f32 {
    let value = |i: usize| frame.get(i).copied().unwrap_or(0.0).max(0.0);
    (value(0).max(value(1)) / 40.0).min(1.1)
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let history: Vec<(f32, f32)> = cx
        .history
        .iter()
        .map(|(age, frame)| (*age, reading(frame)))
        .chain([(0.0, reading(cx.frame))])
        .collect();
    let f = analogwidgets::vu_ballistics(&history).max(0.0);
    let angle = A0 + (A40 - A0) * f;
    let pivot = (PIVOT.0 - FACE.0, PIVOT.1 - FACE.1);
    // The needle comes out of the movement's housing
    analogwidgets::draw_needle(c, pivot, angle, 12.0, RADIUS - 1.0);
    // The case's reflection, a faint band from the upper left
    let band = [(0.0, 0.0), (cx.w * 0.4, 0.0), (cx.w * 0.16, cx.h), (0.0, cx.h)];
    c.fill_polygon(&band, &Paint::Solid(Rgba::alpha(255, 255, 255, 18)));
}

fn draw_recovery(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    // SINGLE is the lever up, DOUBLE down
    analogwidgets::draw_toggle(c, (SWITCH.0 / 2.0, SWITCH.1 / 2.0), (cx.param)("dual") < 0.5);
}

fn switch_handles(_: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: SWITCH.0 / 2.0, y: SWITCH.1 / 2.0 }]
}

/// The lever goes to the half of the switch that is clicked: up is SINGLE
fn recovery_drag(_: &SurfaceCx<'_>, _: usize, _: f32, y: f32) -> Vec<(&'static str, f64)> {
    vec![("dual", if y < SWITCH.1 / 2.0 { 0.0 } else { 1.0 })]
}

fn label(x: f32, y: f32, text: &'static str) -> StaticText {
    StaticText { x, y, px: 9.0, text: Text::new(text), color: 0xd4d8da, view: Some(1) }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let (iw, ih) = AnalogKnob::GatesInput.size();
    let (ow, oh) = AnalogKnob::GatesOutput.size();
    let (tw, th) = AnalogKnob::Trim.size();
    PanelSpec {
        plugin: ID,
        size: rack_size(3, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x80857d,
        controls: vec![
            knob(
                "input",
                INPUT.0 - iw / 2.0,
                INPUT.1 - ih / 2.0,
                KnobStyle::Analog(AnalogKnob::GatesInput),
                1.0,
                "Input",
                "Input:",
                "",
            )
            .in_view_n(0),
            knob(
                "output",
                OUTPUT.0 - ow / 2.0,
                OUTPUT.1 - oh / 2.0,
                KnobStyle::Analog(AnalogKnob::GatesOutput),
                1.0,
                "Output",
                "Output:",
                "",
            )
            .in_view_n(0),
            surface(
                SurfaceSpec {
                    w: SWITCH.0,
                    h: SWITCH.1,
                    primary: "dual",
                    reads: &["dual"],
                    field_reads: &[],
                    draw: draw_recovery,
                    texts: None,
                    handles: Some(switch_handles),
                    drag: Some(recovery_drag),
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
                "recoveryTime",
                RECOVERY_SWITCH.0 - SWITCH.0 / 2.0,
                RECOVERY_SWITCH.1 - SWITCH.1 / 2.0,
                "Recovery time (single or double)",
            )
            .in_view_n(0),
            surface(
                SurfaceSpec {
                    w: FACE.2 - FACE.0,
                    h: FACE.3 - FACE.1,
                    primary: "output",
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
                    tag: 0,
                },
                "compression",
                FACE.0,
                FACE.1,
                "Compression meter",
            )
            .in_view_n(0),
            // Inside, behind the hinged panel
            knob(
                "ratio",
                R29.0 - tw / 2.0,
                R29.1 - th / 2.0,
                KnobStyle::Analog(AnalogKnob::Trim),
                0.01,
                "Ratio (R29, the delay's resistor)",
                "Ratio:",
                "",
            )
            .in_view_n(1),
            knob(
                "recovery",
                R24.0 - tw / 2.0,
                R24.1 - th / 2.0,
                KnobStyle::Analog(AnalogKnob::Trim),
                0.01,
                "Recovery (R24)",
                "Recovery:",
                "",
            )
            .in_view_n(1),
            led(Bind::Switch { param: "leveling" }, "leveling", LEVELING.0, LEVELING.1, LedColor::Green, "", "6AL5 in its socket (leveling)")
                .in_view_n(1),
            led(Bind::Flag { field: "reference" }, "reference", 470.0, 172.0, LedColor::Yellow, "", "Reference unit")
                .in_view_n(1),
            button(Bind::View(1), "rear", 727.0, 186.0, &FLIP_LIT, &FLIP, "Inside").in_view_n(0),
            button(Bind::View(0), "front", 727.0, 186.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1),
        ],
        labels: vec![
            label(580.0, 154.0, "6AL5 in its socket (leveling)"),
            label(490.0, 171.0, "Reference unit (every part at its value)"),
        ],
        file_drop: None,
    }
});
