//! Filter Bank's rack face: "VERLUND VB-11 MULTI-MODE FILTER", a seventies modular-synth filter module, 2U full width.
//! A black wrinkle panel with ivory silk, black skirted knobs with ivory pointers, a patch-jack row in the corner, an
//! amber readout of the mode the unit is in, and an amber display of the frequency applied last with the sweep's
//! position on a row of LEDs (the plugin's live frame). Two rows of controls: the filter and the state-variable filter
//! (the mode, the frequency, width, slope, resonance; the state-variable type, Q and resonance), and the sweep (depth,
//! shape, rate, beats, sync). Every parameter and choice of the unit is on the face.

use std::sync::LazyLock;

use crate::raster::{Canvas, Paint, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "filterbank";

const PANEL: u32 = 0x1d1d22;
const SILK: u32 = 0xe9e4d4;
const DIM: u32 = 0x9d9887;
const ORANGE: u32 = 0xff7a1a;
const BODY: u32 = 0x101010;
const POINTER: u32 = 0xf2ead0;

const MODE_KEYS: [&str; 11] = [
    "lowpass",
    "highpass",
    "bandpass",
    "bandpassAnalog",
    "notch",
    "butterLow",
    "butterHigh",
    "butterCross",
    "svf",
    "onePoleLow",
    "onePoleHigh",
];
const SVF_KEYS: [&str; 6] = ["none", "lowpass", "highpass", "bandpass", "notch", "allpass"];
const SHAPE_KEYS: [&str; 3] = ["sine", "triangle", "envelope"];

/// Row 1 (filter and state-variable), its knobs' centres: a column every 92 px from 56
const ROW1_Y: f32 = 60.0;
/// Row 2 (sweep): the same columns, lower
const ROW2_Y: f32 = 112.0;
fn column(i: usize) -> f32 {
    56.0 + 92.0 * i as f32
}

/// The mode's name on the readout
fn mode_name(key: &str) -> &'static str {
    match key {
        "lowpass" => "LOW-PASS  CHEBYSHEV",
        "highpass" => "HIGH-PASS  CHEBYSHEV",
        "bandpass" => "BAND-PASS  CHEBYSHEV",
        "bandpassAnalog" => "BAND-PASS  2-POLE",
        "notch" => "NOTCH  CHEBYSHEV",
        "butterLow" => "LOW-PASS  BUTTERWORTH",
        "butterHigh" => "HIGH-PASS  BUTTERWORTH",
        "butterCross" => "X-OVER  BUTTERWORTH",
        "svf" => "STATE VARIABLE",
        "onePoleLow" => "LOW-PASS  1-POLE",
        "onePoleHigh" => "HIGH-PASS  1-POLE",
        _ => "",
    }
}

fn jack(c: &mut Canvas, x: f32, y: f32, name: &str) {
    kit::text(c, x, 4.0, name, 3.6, DIM, Align::Center);
    c.fill_circle(x, y, 7.6, &Paint::Solid(Rgba::alpha(0xc8, 0xc2, 0xb0, 255)));
    c.fill_circle(x, y, 4.6, &Paint::Solid(Rgba::alpha(0x08, 0x08, 0x08, 255)));
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PANEL, finish: Finish::Wrinkle });
    kit::text_bold(c, 22.0, 9.0, "VERLUND", 12.0, SILK, Align::Left);
    kit::text(c, 22.0, 25.0, "VB-11  MULTI-MODE FILTER", 4.2, SILK, Align::Left);
    // the patch jacks: the signal in, the main output, and the crossover's second output
    jack(c, 470.0, 22.0, "IN");
    jack(c, 512.0, 22.0, "OUT");
    jack(c, 554.0, 22.0, "HP OUT");
    // the names above each knob and the units below it
    let row1 = ["MODE", "FREQ", "WIDTH", "SLOPE", "RESO", "SVF TYPE", "SVF Q", "SVF RES"];
    for (i, name) in row1.into_iter().enumerate() {
        kit::text(c, column(i), 37.0, name, 3.8, SILK, Align::Center);
    }
    for (i, unit) in [(1, "HZ"), (2, "HZ"), (3, "STAGES"), (6, "Q"), (7, "RES")] {
        kit::text(c, column(i), ROW1_Y + 20.0, unit, 3.4, DIM, Align::Center);
    }
    let row2 = ["DEPTH", "SHAPE", "RATE", "BEATS", "SYNC"];
    for (i, name) in row2.into_iter().enumerate() {
        kit::text(c, column(i), 87.0, name, 3.8, SILK, Align::Center);
    }
    for (i, unit) in [(0, "OCTAVES"), (2, "HZ")] {
        kit::text(c, column(i), ROW2_Y + 20.0, unit, 3.4, DIM, Align::Center);
    }
}

fn draw_mode(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Amber);
    let value = (cx.field)("mode");
    // (the bench gives no field values: the readout then shows the unit's default mode)
    let name = value.as_text().map(mode_name).filter(|n| !n.is_empty()).unwrap_or("LOW-PASS  CHEBYSHEV");
    kit::lcd_text(c, 10.0, cx.h / 2.0 - 4.5, name, 8.0, Glass::Amber, Align::Left);
}

/// The frequency applied last, the sweep's position (-1 to 1) on a row of LEDs
fn draw_display(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Amber);
    let freq = cx.live(0, 2637.24);
    kit::seg7(c, cx.w * 0.6, 7.0, &kit::number(f64::from(freq), 0, 5), 24.0, Glass::Amber);
    kit::lcd_text(c, cx.w - 9.0, 12.0, "HZ", 7.0, Glass::Amber, Align::Right);
    let sweep = cx.live(1, 0.0);
    kit::led_bar(c, 10.0, cx.h - 13.0, cx.w - 20.0, 5.0, 21, (sweep + 1.0) / 2.0, 0.0, 0.0);
}

fn knob(body: u32, kind: KnobKind, d: u8) -> RackKnob {
    RackKnob::new(kind, d, body, POINTER)
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: PANEL,
    controls: vec![
        kit::backdrop(760.0, 140.0, draw_face),
        reading(kit::readout("mode", 200.0, 6.0, 226.0, 26.0, &[], draw_mode), &["mode"]),
        kit::live("display", 520.0, 84.0, 218.0, 48.0, &[], draw_display),
        // row 1: the filter, then the state-variable filter
        kit::knob("mode", column(0), ROW1_Y, knob(BODY, KnobKind::Stepped, 34).steps(11), 1.0, "Mode", "")
            .choices(&MODE_KEYS),
        kit::knob("freq", column(1), ROW1_Y, knob(BODY, KnobKind::Skirted, 36), 100.0, "Frequency", "Hz").log(),
        kit::knob("width", column(2), ROW1_Y, knob(BODY, KnobKind::Skirted, 30), 100.0, "Width", "Hz").log(),
        kit::knob("stages", column(3), ROW1_Y, knob(BODY, KnobKind::Stepped, 30).steps(10), 1.0, "Slope", ""),
        kit::knob("reso", column(4), ROW1_Y, knob(BODY, KnobKind::Skirted, 30), 0.01, "Resonance", ""),
        kit::knob("svfType", column(5), ROW1_Y, knob(BODY, KnobKind::Stepped, 30).steps(6), 1.0, "SVF Output", "")
            .choices(&SVF_KEYS),
        kit::knob("svfQ", column(6), ROW1_Y, knob(BODY, KnobKind::Skirted, 30), 0.01, "SVF Q", ""),
        kit::knob("svfRes", column(7), ROW1_Y, knob(BODY, KnobKind::Skirted, 30), 0.01, "SVF Res", ""),
        // row 2: the sweep
        kit::knob("sweepDepth", column(0), ROW2_Y, knob(BODY, KnobKind::Skirted, 30), 0.04, "Depth", "Oct"),
        kit::knob("sweepShape", column(1), ROW2_Y, knob(BODY, KnobKind::Stepped, 30).steps(3), 1.0, "Shape", "")
            .choices(&SHAPE_KEYS),
        kit::knob("sweepRate", column(2), ROW2_Y, knob(BODY, KnobKind::Skirted, 30), 0.01, "Rate", "Hz").log(),
        kit::knob("sweepBeats", column(3), ROW2_Y, knob(BODY, KnobKind::Skirted, 30), 0.01, "Beats", "").log(),
        kit::switch("sweepSync", column(4), ROW2_Y, SwitchKind::LitButton, ORANGE, "Sync"),
    ],
    labels: vec![],
    file_drop: None,
});

/// The readout reads the mode field: it is redrawn when the field changes
fn reading(mut control: Control, fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = fields;
    }
    control
}
