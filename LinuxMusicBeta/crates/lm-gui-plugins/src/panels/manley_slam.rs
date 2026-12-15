//! Manley SLAM! (lm-plugins-analog `manley-slam`): the unit as the maker's own photographs show it, a 2U rack panel in
//! brushed steel blue with two black brushed control panels, LEFT and RIGHT (the artwork: `assets-src/manley-slam/
//! faceplate.py`): INPUT, OUTPUT, the ELOP and FET thresholds, SC HZ and ATTACK (toggles), RELEASE (11 stops with CLIP)
//! and LIMIT; and in the middle the two VU meters, the two LED ladders, the STEREO LINK and G R / LED / PEAK toggles, the
//! nameplate and the POWER lamp.
//!
//! The VU needles show each channel's output level (the unit's O/P, as a sine's dBu less 4: 0 VU is +4 dBu). The LED
//! ladders show the output's peak (PEAK) or the two gain reductions added up (G R).
//! The live frame is six `f32`: ELOP gain reduction, FET gain reduction and the output's peak dBu for the left channel,
//! then the same for the right. The SOURCE (at LINE), VU select (O/P) and VU attenuator (0 dB) are drawn fixed in the
//! artwork: the plugin has no parameter for them.

use std::sync::LazyLock;

use crate::analogwidgets::{self, AnalogKnob};
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{Bind, toggle};
use crate::spec::{PanelSpec, SurfaceCx, SurfaceSpec, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "manley-slam";

static FRONT: Asset = asset!("manley-slam/front.svg");
pub static ASSETS: &[&Asset] = &[&FRONT];

/// The places on the artwork (faceplate.py's LEFT, RIGHT and the middle)
const L_INPUT: (f32, f32) = (147.9, 38.3);
const L_OUTPUT: (f32, f32) = (147.9, 99.1);
const L_ELOP: (f32, f32) = (90.1, 101.1);
const L_SC: (f32, f32) = (119.8, 70.7);
const L_ATTACK: (f32, f32) = (181.7, 70.7);
const L_RELEASE: (f32, f32) = (207.9, 42.2);
const L_FET: (f32, f32) = (207.9, 100.1);
const L_LIMIT: (f32, f32) = (351.5, 120.3);
const R_INPUT: (f32, f32) = (611.0, 36.3);
const R_OUTPUT: (f32, f32) = (610.4, 99.2);
const R_ELOP: (f32, f32) = (550.6, 99.2);
const R_SC: (f32, f32) = (576.7, 68.7);
const R_ATTACK: (f32, f32) = (638.7, 67.7);
const R_RELEASE: (f32, f32) = (667.8, 40.2);
const R_FET: (f32, f32) = (671.8, 98.2);
const R_LIMIT: (f32, f32) = (409.3, 120.3);
const LINK: (f32, f32) = (270.2, 120.7);
const METER: (f32, f32) = (309.8, 120.3);
/// The VU windows and their pivots (left, right: the scale's centre, below the window), the needle's radius
const VU_L: (f32, f32, f32, f32) = (244.4, 13.7, 356.2, 59.9);
const VU_R: (f32, f32, f32, f32) = (404.5, 13.7, 516.3, 59.9);
const VU_PIVOT_L: (f32, f32) = (294.1, 94.2);
const VU_PIVOT_R: (f32, f32) = (454.4, 94.2);
const VU_RADIUS: f32 = 70.0;
/// The LED ladders' boxes (the two bars between the meters)
const LED_L: (f32, f32, f32, f32) = (368.6, 14.7, 376.2, 58.3);
const LED_R: (f32, f32, f32, f32) = (384.6, 14.7, 392.0, 58.3);
/// The ladder's segments (twenty on the real bar): from the bottom, 1.8 dB apart, the first at -26 dBu
const SEGMENTS: usize = 20;
const SEGMENT_DB: f32 = 1.8;
const SEGMENT_BOTTOM: f32 = -26.0;

/// The VU's scale as the unit's meters print it: the needle's angle (degrees from upright, measured on the maker's
/// photograph) against the level in VU (dB; 0 is the mark): 20 to 3 on the right
const VU_MARKS: [(f32, f32); 11] = [
    (-20.0, -32.6),
    (-10.0, -21.5),
    (-7.0, -14.4),
    (-5.0, -7.5),
    (-3.0, 1.2),
    (-2.0, 6.2),
    (-1.0, 12.4),
    (0.0, 19.8),
    (1.0, 26.0),
    (2.0, 33.5),
    (3.0, 41.0),
];
const VU_ANGLE_MIN: f32 = -32.6;
const VU_ANGLE_SPAN: f32 = 73.6;

/// The fraction along the VU's travel (0 at the 20, 1 at the end of the red) of a level in VU
fn vu_fraction(db: f32) -> f32 {
    let db = db.clamp(-20.0, 3.0);
    for pair in VU_MARKS.windows(2) {
        let ((d0, a0), (d1, a1)) = (pair[0], pair[1]);
        if db <= d1 {
            let angle = a0 + (a1 - a0) * (db - d0) / (d1 - d0);
            return (angle - VU_ANGLE_MIN) / VU_ANGLE_SPAN;
        }
    }
    1.0
}

fn value(frame: &[f32], i: usize) -> f32 {
    frame.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0)
}

/// The VU's reading of a channel (0 left, 1 right): its output level in VU (the sine's dBu less the 0 VU's +4)
fn vu_reading(frame: &[f32], channel: usize) -> f32 {
    let peak_dbu = value(frame, 3 * channel + 2);
    vu_fraction(peak_dbu - 4.0)
}

fn draw_vu(c: &mut Canvas, cx: &SurfaceCx<'_>, channel: usize, window: (f32, f32, f32, f32), pivot: (f32, f32)) {
    let history: Vec<(f32, f32)> = cx
        .history
        .iter()
        .map(|(age, frame)| (*age, vu_reading(frame, channel)))
        .chain([(0.0, vu_reading(cx.frame, channel))])
        .collect();
    let f = analogwidgets::vu_ballistics(&history).clamp(0.0, 1.05);
    let angle = VU_ANGLE_MIN + VU_ANGLE_SPAN * f;
    let local = (pivot.0 - window.0, pivot.1 - window.1);
    // The needle comes up from under the window's lower edge
    let from = (local.1 - cx.h + 1.0) / angle.to_radians().cos().max(0.2);
    analogwidgets::draw_needle(c, local, angle, from, VU_RADIUS + 3.0);
}

fn draw_vu_left(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_vu(c, cx, 0, VU_L_BOX, VU_PIVOT_L);
}

fn draw_vu_right(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_vu(c, cx, 1, VU_R_BOX, VU_PIVOT_R);
}

const VU_L_BOX: (f32, f32, f32, f32) = VU_L;
const VU_R_BOX: (f32, f32, f32, f32) = VU_R;

/// The LED ladder of a channel: lit by the output's peak (PEAK) or by the two gain reductions (G R, from the top)
fn draw_ladder(c: &mut Canvas, cx: &SurfaceCx<'_>, channel: usize) {
    let gr_mode = (cx.param)("meter") >= 0.5;
    let slot = cx.h / SEGMENTS as f32;
    let lit = if gr_mode {
        let total = value(cx.frame, 3 * channel) + value(cx.frame, 3 * channel + 1);
        (total / SEGMENT_DB).round() as usize
    } else {
        let peak = value(cx.frame, 3 * channel + 2);
        (0..SEGMENTS).filter(|i| peak >= SEGMENT_BOTTOM + SEGMENT_DB * *i as f32).count()
    };
    for i in 0..SEGMENTS {
        let (lit_here, colour) = if gr_mode {
            // from the top: the first `lit` segments are on, orange
            (i >= SEGMENTS - lit.min(SEGMENTS), (236, 132, 36))
        } else {
            let level = SEGMENT_BOTTOM + SEGMENT_DB * i as f32;
            let colour = if level >= 6.0 {
                (224, 52, 40)
            } else if level >= 0.0 {
                (232, 196, 60)
            } else {
                (84, 200, 96)
            };
            (i < lit, colour)
        };
        let y = cx.h - slot * (i as f32 + 1.0);
        let paint = if lit_here { Rgba::rgb(colour.0, colour.1, colour.2) } else { Rgba::rgb(118, 115, 108) };
        c.fill_rect(0.6, y + 0.45, cx.w - 1.2, slot - 0.9, paint);
    }
}

fn draw_ladder_left(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_ladder(c, cx, 0);
}

fn draw_ladder_right(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_ladder(c, cx, 1);
}

/// The LIMIT LEFT and RIGHT buttons: a round push button in a black bezel, its lamp blue when it is in (the value 1)
fn draw_limit(c: &mut Canvas, on: bool) {
    let (x, y) = (11.0, 11.0);
    if on {
        c.fill_circle(x, y, 10.5, &Paint::Solid(Rgba::alpha(70, 120, 255, 70)));
    }
    c.fill_circle(x + 0.4, y + 0.8, 7.6, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
    c.fill_circle(x, y, 7.4, &Paint::Solid(Rgba::rgb(14, 15, 18)));
    let stops = if on {
        vec![(0.0, Rgba::rgb(196, 216, 255)), (0.35, Rgba::rgb(70, 110, 250)), (1.0, Rgba::rgb(24, 40, 190))]
    } else {
        vec![(0.0, Rgba::rgb(44, 52, 96)), (1.0, Rgba::rgb(14, 18, 48))]
    };
    c.fill_circle(x, y, 6.0, &Paint::Radial { cx: x, cy: y - 0.4, radius: 6.2, stops });
}

/// The G R / LED / PEAK toggle: up is G R (the value 1), the middle PEAK (0)
fn draw_meter(c: &mut Canvas, on: bool) {
    analogwidgets::draw_slam_toggle(c, (14.0, 15.0), if on { 0 } else { 1 }, true);
}

fn spec(w: f32, h: f32, draw: fn(&mut Canvas, &SurfaceCx<'_>), reads: &'static [&'static str]) -> SurfaceSpec {
    SurfaceSpec {
        w,
        h,
        primary: "meter",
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

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let at = |style: AnalogKnob, (x, y): (f32, f32)| {
        let (w, h) = style.size();
        (x - w / 2.0, y - h / 2.0)
    };
    let dial = |param: &'static str, pos: (f32, f32), name: &'static str, hint: &'static str| {
        let (x, y) = at(AnalogKnob::SlamDial, pos);
        knob(param, x, y, KnobStyle::Analog(AnalogKnob::SlamDial), 0.1, name, hint, "")
    };
    let thresh = |param: &'static str, pos: (f32, f32), name: &'static str, hint: &'static str| {
        let (x, y) = at(AnalogKnob::SlamThreshold, pos);
        knob(param, x, y, KnobStyle::Analog(AnalogKnob::SlamThreshold), 0.1, name, hint, "")
    };
    let selector = |param: &'static str, style: AnalogKnob, pos: (f32, f32), name: &'static str, hint: &'static str| {
        let (x, y) = at(style, pos);
        knob(param, x, y, KnobStyle::Analog(style), 1.0, name, hint, "")
    };
    let limit = |param: &'static str, pos: (f32, f32), name: &'static str, _hint: &'static str| {
        toggle(Bind::Switch { param }, param, pos.0 - 11.0, pos.1 - 11.0, 22.0, 22.0, draw_limit, name)
    };
    let meter_switch = || {
        toggle(
            Bind::Switch { param: "meter" },
            "meter",
            METER.0 - 14.0,
            METER.1 - 15.0,
            28.0,
            30.0,
            draw_meter,
            "Meter switch",
        )
    };
    let mut controls = vec![
        dial("input", L_INPUT, "Input (left)", "Input (left):"),
        dial("output", L_OUTPUT, "Output (left)", "Output (left):"),
        thresh("elop", L_ELOP, "ELOP limiter threshold (left)", "ELOP threshold (left):"),
        thresh("fet", L_FET, "FET limiter threshold (left)", "FET threshold (left):"),
        selector("sc", AnalogKnob::SlamSc, L_SC, "SC HZ (left)", "SC HZ (left):"),
        selector("attack", AnalogKnob::SlamAttack, L_ATTACK, "Attack (left)", "Attack (left):"),
        selector("release", AnalogKnob::SlamRelease, L_RELEASE, "Release (left)", "Release (left):"),
        limit("limit", L_LIMIT, "Limit left", "Limit left:"),
        dial("input_r", R_INPUT, "Input (right)", "Input (right):"),
        dial("output_r", R_OUTPUT, "Output (right)", "Output (right):"),
        thresh("elop_r", R_ELOP, "ELOP limiter threshold (right)", "ELOP threshold (right):"),
        thresh("fet_r", R_FET, "FET limiter threshold (right)", "FET threshold (right):"),
        selector("sc_r", AnalogKnob::SlamSc, R_SC, "SC HZ (right)", "SC HZ (right):"),
        selector("attack_r", AnalogKnob::SlamAttack, R_ATTACK, "Attack (right)", "Attack (right):"),
        selector("release_r", AnalogKnob::SlamRelease, R_RELEASE, "Release (right)", "Release (right):"),
        limit("limit_r", R_LIMIT, "Limit right", "Limit right:"),
    ];
    controls.push(selector("link", AnalogKnob::SlamLink, LINK, "Stereo link switch", "Stereo link:"));
    controls.push(meter_switch());
    let vu = |b: (f32, f32, f32, f32)| (b.2 - b.0, b.3 - b.1);
    let (vw, vh) = vu(VU_L);
    controls.push(surface(spec(vw, vh, draw_vu_left, &[]), "vu_left", VU_L.0, VU_L.1, "VU meter (left)"));
    let (vw, vh) = vu(VU_R);
    controls.push(surface(spec(vw, vh, draw_vu_right, &[]), "vu_right", VU_R.0, VU_R.1, "VU meter (right)"));
    let (lw, lh) = (LED_L.2 - LED_L.0, LED_L.3 - LED_L.1);
    controls.push(surface(
        spec(lw, lh, draw_ladder_left, &["meter"]),
        "led_left",
        LED_L.0,
        LED_L.1,
        "LED ladder (left)",
    ));
    let (lw, lh) = (LED_R.2 - LED_R.0, LED_R.3 - LED_R.1);
    controls.push(surface(
        spec(lw, lh, draw_ladder_right, &["meter"]),
        "led_right",
        LED_R.0,
        LED_R.1,
        "LED ladder (right)",
    ));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &[],
        fill: 0x42566e,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
