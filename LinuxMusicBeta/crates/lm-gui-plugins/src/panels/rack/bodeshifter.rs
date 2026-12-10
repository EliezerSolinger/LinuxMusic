//! Bode shifter's rack face: a 70s analogue lab frequency shifter of the Bode school, 2U. Slate hammertone plate with
//! cream silk screen, a knurled aluminium knob for the shift and console caps for the rest, a stepped mode knob, two
//! needle meters (in and out, from the live frame's peaks) and an amber lamp for the CV input. All its six parameters
//! and its mode are on the face.

use std::sync::LazyLock;

use crate::raster::Canvas;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "bodeshifter";

const INK: u32 = 0xf0e6c8;
const DIM: u32 = 0xa9b5ae;
const AMBER: u32 = 0xffb020;
const PAPER: u32 = 0xf4efe0;
const KNOB_Y: f32 = 84.0;
const SHIFT_X: f32 = 180.0;
const SHIFT_KNOB: RackKnob = RackKnob::new(KnobKind::Knurled, 42, 0xc9ccd0, 0x202428);
const KNOB: RackKnob = RackKnob::new(KnobKind::ConsoleCap, 30, 0xe8dcc0, 0x202020);
const MODE_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 30, 0x1f2224, 0xf0e6c8);
/// The row after the shift knob: centre, name, the legends at the two ends of the scale
const ROW: [(f32, &str, &str, &str); 4] = [
    (252.0, "FEEDBACK", "0", "1"),
    (312.0, "LFO DEPTH", "0", "1K"),
    (372.0, "LFO RATE", "0.01", "20"),
    (432.0, "MIX", "UP", "DOWN"),
];
const CV_X: f32 = 492.0;
const MODE_X: f32 = 552.0;
const IN_X: f32 = 640.0;
const OUT_X: f32 = 712.0;
const METER_R: f32 = 24.0;
/// The most a peak can be before the meter's scale ends (linear peak at the scale's top, dB)
const RANGE: f32 = 20.0;

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x2c3b3e, finish: Finish::Hammertone });
    kit::text_bold(c, 18.0, 13.0, "ORRIN LABS", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 34.0), (150.0, 34.0), 0.8, DIM);
    kit::text(c, 18.0, 39.0, "SSB-2 SINGLE SIDEBAND SHIFTER", 4.4, INK, Align::Left);
    kit::text(c, 18.0, 50.0, "BODE SCHOOL FREQUENCY LAB", 3.8, DIM, Align::Left);

    // the shift: the big aluminium knob, its scale in Hz
    kit::scale(c, (SHIFT_X, KNOB_Y), 25.0, 11, 2.4, INK);
    kit::text(c, SHIFT_X, 46.0, "SHIFT", 4.6, INK, Align::Center);
    kit::text(c, SHIFT_X - 30.0, KNOB_Y + 16.0, "0", 3.8, DIM, Align::Center);
    kit::text(c, SHIFT_X + 30.0, KNOB_Y + 16.0, "5K", 3.8, DIM, Align::Center);
    kit::text(c, SHIFT_X, KNOB_Y + 30.0, "HZ", 3.5, DIM, Align::Center);

    for (x, name, low, high) in ROW {
        kit::scale(c, (x, KNOB_Y), 19.5, 11, 2.4, INK);
        kit::text(c, x, 52.0, name, 4.4, INK, Align::Center);
        kit::text(c, x - 22.0, KNOB_Y + 17.0, low, 3.6, DIM, Align::Center);
        kit::text(c, x + 22.0, KNOB_Y + 17.0, high, 3.6, DIM, Align::Center);
    }

    // the CV lamp and the mode
    kit::text(c, CV_X, 52.0, "CV ATT", 4.4, INK, Align::Center);
    kit::text(c, CV_X, 130.0, "CV IN", 3.6, DIM, Align::Center);
    kit::text(c, MODE_X, 52.0, "MODE", 4.4, INK, Align::Center);
    kit::text(c, CV_X - 22.0, KNOB_Y + 17.0, "0", 3.6, DIM, Align::Center);
    kit::text(c, CV_X + 22.0, KNOB_Y + 17.0, "1", 3.6, DIM, Align::Center);
    kit::text(c, MODE_X - 22.0, KNOB_Y + 17.0, "SHIFT", 3.4, DIM, Align::Center);
    kit::text(c, MODE_X + 22.0, KNOB_Y + 17.0, "CV", 3.4, DIM, Align::Center);

    // the meters: their windows and their legends
    kit::text(c, (IN_X + OUT_X) / 2.0, 22.0, "LEVEL  DBFS", 4.0, INK, Align::Center);
    kit::rule(c, (IN_X - 28.0, 30.0), (OUT_X + 28.0, 30.0), 0.6, DIM);
    kit::text(c, (IN_X + OUT_X) / 2.0, 118.0, "PEAK, WITH THE SHIFT", 3.4, DIM, Align::Center);
}

/// A needle for one of the frame's peaks (linear), in the scale of [`RANGE`] dB
fn needle(c: &mut Canvas, cx: &SurfaceCx<'_>, peak: f32, legend: &str) {
    let deflection = kit::meter_level(peak, RANGE);
    kit::needle_meter(c, cx.w / 2.0, cx.h / 2.0, METER_R, deflection, PAPER, legend, 0.8);
}

/// The input's needle: the frame's input peak (value 0)
fn draw_in(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    needle(c, cx, cx.live(0, 0.0), "IN");
}

/// The output's needle: the frame's output peak (value 3)
fn draw_out(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    needle(c, cx, cx.live(3, 0.0), "OUT");
}

/// The CV lamp: lit by the key's peak (value 4), full at a quarter of a volt
fn draw_cv(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let level = (cx.live(4, 0.0) * 4.0).clamp(0.0, 1.0);
    kit::led(c, cx.w / 2.0, cx.h / 2.0, 6.0, AMBER, level);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0x2c3b3e,
    controls: vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("in", IN_X - METER_R - 6.0, KNOB_Y - METER_R - 6.0, 2.0 * METER_R + 12.0, 2.0 * METER_R + 12.0, &[], draw_in),
        kit::live("out", OUT_X - METER_R - 6.0, KNOB_Y - METER_R - 6.0, 2.0 * METER_R + 12.0, 2.0 * METER_R + 12.0, &[], draw_out),
        kit::live("cv", CV_X - 8.0, 112.0, 16.0, 16.0, &[], draw_cv),
        kit::knob("shift", SHIFT_X, KNOB_Y, SHIFT_KNOB, 1.0, "Shift", "Hz"),
        kit::knob("feedback", ROW[0].0, KNOB_Y, KNOB, 0.01, "Feedback", ""),
        kit::knob("lfoAmount", ROW[1].0, KNOB_Y, KNOB, 1.0, "LFO depth", "Hz"),
        kit::knob("lfoRate", ROW[2].0, KNOB_Y, KNOB, 0.05, "LFO rate", "Hz").log(),
        kit::knob("mix", ROW[3].0, KNOB_Y, KNOB, 0.02, "Mix", ""),
        kit::knob("mode", MODE_X, KNOB_Y, MODE_KNOB.steps(2), 1.0, "Mode", "").choices(&["shifter", "cv"]),
        kit::knob("cvAtten", CV_X, KNOB_Y, KNOB, 0.01, "CV attenuation", ""),
    ],
    labels: vec![],
    file_drop: None,
});
