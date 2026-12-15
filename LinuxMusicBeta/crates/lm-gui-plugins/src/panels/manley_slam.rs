//! Manley SLAM! (lm-plugins-analog `manley-slam`): the unit as its front-panel figure has it, a 2U rack panel in dark
//! plum (the artwork: `assets-src/manley-slam/faceplate.py`), with its two control sections, LEFT and RIGHT: INPUT,
//! OUTPUT, the ELOP and FET thresholds, SC HZ, ATTACK, RELEASE (with CLIP) and LIMIT; and in the middle the STEREO LINK
//! and G R / PEAK switches, the POWER lamp, two VU meters and two LED ladders.
//!
//! The VU needles show each channel's output level (the figure's O/P, as a sine's dBu less 4: 0 VU is +4 dBu). The LED
//! ladders show the output's peak (PEAK) or the two gain reductions added up (G R, the figure's orange and red dots).
//! The live frame is six `f32`: ELOP gain reduction, FET gain reduction and the output's peak dBu for the left channel,
//! then the same for the right. The SOURCE, VU select and VU attenuator are the figure's fixed positions (LINE, O/P, 0 dB):
//! drawn, not parameters.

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
const L_INPUT: (f32, f32) = (151.0, 35.0);
const L_OUTPUT: (f32, f32) = (151.0, 99.0);
const L_ELOP: (f32, f32) = (91.0, 95.0);
const L_SC: (f32, f32) = (121.0, 69.0);
const L_ATTACK: (f32, f32) = (184.0, 69.0);
const L_RELEASE: (f32, f32) = (210.0, 40.0);
const L_FET: (f32, f32) = (210.0, 95.0);
const L_LIMIT: (f32, f32) = (349.0, 118.0);
const R_INPUT: (f32, f32) = (610.0, 35.0);
const R_OUTPUT: (f32, f32) = (610.0, 99.0);
const R_ELOP: (f32, f32) = (549.0, 95.0);
const R_SC: (f32, f32) = (581.0, 69.0);
const R_ATTACK: (f32, f32) = (640.0, 69.0);
const R_RELEASE: (f32, f32) = (667.0, 40.0);
const R_FET: (f32, f32) = (655.0, 95.0);
const R_LIMIT: (f32, f32) = (408.0, 118.0);
const LINK: (f32, f32) = (268.0, 118.0);
const METER: (f32, f32) = (306.0, 118.0);
/// The VU windows and their pivots (left, right), the needle's radius
const VU_L: (f32, f32, f32, f32) = (242.0, 10.0, 358.0, 60.0);
const VU_R: (f32, f32, f32, f32) = (402.0, 10.0, 518.0, 60.0);
const VU_PIVOT_L: (f32, f32) = (300.0, 76.0);
const VU_PIVOT_R: (f32, f32) = (460.0, 76.0);
const VU_RADIUS: f32 = 58.0;
/// The LED ladders' boxes
const LED_L: (f32, f32, f32, f32) = (367.0, 12.0, 374.0, 56.0);
const LED_R: (f32, f32, f32, f32) = (380.0, 12.0, 387.0, 56.0);
/// The ladder's segments: from the bottom, 1.5 dB apart, the first at -26 dBu
const SEGMENTS: usize = 24;
const SEGMENT_DB: f32 = 1.5;
const SEGMENT_BOTTOM: f32 = -26.0;

/// The VU's scale (fraction along the arc from the left end) against its dB (the figure's 0 VU at 0.70, 3 at the right)
const VU_MARKS: [(f32, f32); 7] =
    [(-20.0, 0.0), (-10.0, 0.15), (-5.0, 0.36), (0.0, 0.70), (1.0, 0.78), (2.0, 0.87), (3.0, 0.97)];

/// The fraction along the VU scale of a level in VU (dB; 0 is the mark)
fn vu_fraction(db: f32) -> f32 {
    let db = db.clamp(-20.0, 3.0);
    for pair in VU_MARKS.windows(2) {
        let ((d0, f0), (d1, f1)) = (pair[0], pair[1]);
        if db <= d1 {
            return f0 + (f1 - f0) * (db - d0) / (d1 - d0);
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
    let angle = -34.0 + 68.0 * f;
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
        let paint = if lit_here { Rgba::rgb(colour.0, colour.1, colour.2) } else { Rgba::alpha(255, 255, 255, 18) };
        c.fill_rect(1.0, y + 0.3, cx.w - 2.0, slot - 0.6, paint);
    }
}

fn draw_ladder_left(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_ladder(c, cx, 0);
}

fn draw_ladder_right(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_ladder(c, cx, 1);
}

/// The LIMIT LEFT and RIGHT buttons: a black push button, its lamp blue when it is in (the switch's value 1)
fn draw_limit(c: &mut Canvas, on: bool) {
    if on {
        c.fill_circle(11.0, 11.0, 10.0, &Paint::Solid(Rgba::alpha(60, 130, 255, 120)));
    }
    analogwidgets::draw_pushbutton(c, (11.0, 11.0), 14.0, on);
}

/// The G R / PEAK lever: up is G R (the value 1), down is PEAK
fn draw_meter(c: &mut Canvas, on: bool) {
    analogwidgets::draw_toggle(c, (14.0, 14.0), on);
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
            METER.1 - 14.0,
            28.0,
            28.0,
            draw_meter,
            "Meter switch",
        )
    };
    let mut controls = vec![
        dial("input", L_INPUT, "Input (left)", "Input (left):"),
        dial("output", L_OUTPUT, "Output (left)", "Output (left):"),
        dial("elop", L_ELOP, "ELOP limiter threshold (left)", "ELOP threshold (left):"),
        dial("fet", L_FET, "FET limiter threshold (left)", "FET threshold (left):"),
        selector("sc", AnalogKnob::SlamSc, L_SC, "SC HZ (left)", "SC HZ (left):"),
        selector("attack", AnalogKnob::SlamAttack, L_ATTACK, "Attack (left)", "Attack (left):"),
        selector("release", AnalogKnob::SlamRelease, L_RELEASE, "Release (left)", "Release (left):"),
        limit("limit", L_LIMIT, "Limit left", "Limit left:"),
        dial("input_r", R_INPUT, "Input (right)", "Input (right):"),
        dial("output_r", R_OUTPUT, "Output (right)", "Output (right):"),
        dial("elop_r", R_ELOP, "ELOP limiter threshold (right)", "ELOP threshold (right):"),
        dial("fet_r", R_FET, "FET limiter threshold (right)", "FET threshold (right):"),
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
        fill: 0x2c2233,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
