//! RCA BA-6A limiting amplifier (lm-plugins-analog `rca-ba6a`): the unit as it is, a 5U rack panel in olive grey with
//! its two steps (the artwork: `assets-src/rca-ba6a/faceplate.py`). The upper panel has the meter in its window and the
//! two pilot jewels; the lower, four black knobs on cream skirt rings: INPUT, METER, BAL LIMIT and OUTPUT (the order
//! of the legends of the real panel). The unit's DIODE BIAS is inside on the real unit; here a small trim on the
//! lower panel.
//!
//! The meter's needle reads what the METER selector picks, from the live frame (gain reduction dB, a 6SK7's cathode
//! mA, a 6V6-GT's cathode mA): GR on the unit's DB GAIN REDUCTION scale (0 at the right, the needle at the left
//! with 20 dB or more); V1 and V2 as a fraction of their nominal current, the red CHECK band being the nominal;
//! BAL and FIL have no data in the frame and the needle sits at the scale's mark for a balanced pair (the CHECK
//! band's centre) and for the nominal heater voltage (the HEATER mark).

use std::sync::LazyLock;

use crate::analogwidgets::{self, AnalogKnob};
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx, SurfaceSpec, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "rca-ba6a";

static FRONT: Asset = asset!("rca-ba6a/front.svg");
pub static ASSETS: &[&Asset] = &[&FRONT];

/// The places on the artwork (faceplate.py's)
const INPUT: (f32, f32) = (150.0, 268.0);
const METER: (f32, f32) = (266.0, 268.0);
const LIMIT: (f32, f32) = (494.0, 268.0);
const OUTPUT: (f32, f32) = (610.0, 268.0);
const BIAS: (f32, f32) = (380.0, 322.0);
const FACE: (f32, f32, f32, f32) = (307.0, 50.0, 453.0, 134.0);
const PIVOT: (f32, f32) = (380.0, 142.0);
const RADIUS: f32 = 72.0;
const SPAN: f32 = 56.0;
/// Measured on the unit's scale: (dB of gain reduction, the fraction along the scale from the left end)
const MARKS: [(f32, f32); 8] =
    [(0.0, 1.0), (2.0, 0.92), (4.0, 0.75), (6.0, 0.59), (8.0, 0.47), (10.0, 0.34), (15.0, 0.16), (20.0, 0.08)];
/// The CHECK band's centre and the HEATER mark, along the scale
const CHECK: f32 = 0.5;
const HEATER: f32 = 0.8;
/// Nominal cathode currents (mA): a 6SK7's (the circuit's quiescent) and a 6V6-GT pair's (the reference for the CHECK band)
const V1_NOMINAL: f32 = 9.2;
const V2_NOMINAL: f32 = 35.0;

/// The fraction along the scale (0 at the left end) of a gain reduction in dB
fn gain_reduction_fraction(db: f32) -> f32 {
    let db = db.max(0.0);
    for pair in MARKS.windows(2) {
        let ((d0, f0), (d1, f1)) = (pair[0], pair[1]);
        if db <= d1 {
            return f0 + (f1 - f0) * (db - d0) / (d1 - d0);
        }
    }
    // beyond the 20: the last stretch to the rest at the left end, at 25 dB
    (0.08 * (1.0 - (db - 20.0) / 5.0)).max(0.0)
}

/// What the needle reads from a live frame with the selector at `position`
fn reading(frame: &[f32], position: f64) -> f32 {
    let value = |i: usize| frame.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
    match position.round() as i64 {
        1 => (CHECK * value(1) / V1_NOMINAL).clamp(0.0, 1.0),
        2 => (CHECK * value(2) / V2_NOMINAL).clamp(0.0, 1.0),
        3 => CHECK,
        4 => HEATER,
        _ => gain_reduction_fraction(value(0)),
    }
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let position = (cx.param)("meter");
    let history: Vec<(f32, f32)> = cx
        .history
        .iter()
        .map(|(age, frame)| (*age, reading(frame, position)))
        .chain([(0.0, reading(cx.frame, position))])
        .collect();
    let f = analogwidgets::vu_ballistics(&history).clamp(0.0, 1.05);
    let angle = -SPAN + 2.0 * SPAN * f;
    let pivot = (PIVOT.0 - FACE.0, PIVOT.1 - FACE.1);
    // The needle comes up from under the window's lower edge
    let from = (pivot.1 - cx.h + 1.0) / angle.to_radians().cos().max(0.2);
    analogwidgets::draw_needle(c, pivot, angle, from, RADIUS + 3.0);
    let band = [(0.0, 0.0), (cx.w * 0.42, 0.0), (cx.w * 0.16, cx.h), (0.0, cx.h)];
    c.fill_polygon(&band, &Paint::Solid(Rgba::alpha(255, 255, 255, 16)));
}

fn meter() -> SurfaceSpec {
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
    }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let at = |style: AnalogKnob, (x, y): (f32, f32)| {
        let (w, h) = style.size();
        (x - w / 2.0, y - h / 2.0)
    };
    let (x, y) = at(AnalogKnob::Ba6aDial, INPUT);
    let input = knob("input", x, y, KnobStyle::Analog(AnalogKnob::Ba6aDial), 0.1, "Input attenuator", "Input attenuator:", "");
    let (x, y) = at(AnalogKnob::Ba6aMeter, METER);
    let selector = knob("meter", x, y, KnobStyle::Analog(AnalogKnob::Ba6aMeter), 1.0, "Meter selector", "Meter:", "");
    let (x, y) = at(AnalogKnob::Ba6aLimit, LIMIT);
    let limit = knob("mode", x, y, KnobStyle::Analog(AnalogKnob::Ba6aLimit), 1.0, "Balance-limit switch", "Balance-limit:", "");
    let (x, y) = at(AnalogKnob::Ba6aDial, OUTPUT);
    let output = knob("output", x, y, KnobStyle::Analog(AnalogKnob::Ba6aDial), 0.1, "Output attenuator", "Output attenuator:", "");
    let (x, y) = at(AnalogKnob::Trim, BIAS);
    let bias = knob("bias", x, y, KnobStyle::Analog(AnalogKnob::Trim), 0.1, "Diode bias (inside)", "Diode bias:", "");
    PanelSpec {
        plugin: ID,
        size: rack_size(5, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &[],
        fill: 0x636250,
        controls: vec![
            input,
            selector,
            limit,
            output,
            bias,
            surface(meter(), "gainreduction", FACE.0, FACE.1, "Gain reduction meter"),
        ],
        labels: vec![],
        file_drop: None,
    }
});
