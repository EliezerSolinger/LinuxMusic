//! Valve Warmth's rack face: a tube line amplifier of the late fifties, 2U. A hammertone plate in sage grey, black
//! silk screen, black valve-skirt knobs with white pointers (the skirt is the scale) in five groups, one per mode
//! (OVERDRIVE, SIGMOID, TUBE WARMTH, VALVE, RECTIFIER), and a stepped selector of the five modes at the left. An
//! amber pilot lamp above each group lights when its mode is selected, and a neon power lamp at the right. Every
//! control is on the face: the selector is the `mode` field, the nine knobs are the modes' parameters. The unit has
//! no live frame, so no meter.

use std::sync::LazyLock;

use crate::raster::Canvas;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::spec::{Control, Kind, PanelSpec, SurfDrawFn, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "valvewarmth";

const PLATE: u32 = 0x8c9790;
const INK: u32 = 0x141414;
const LAMP: u32 = 0xf2a03a;
const SELECTOR: (f32, f32) = (58.0, 82.0);
const SELECTOR_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 40, 0x1e1e1e, 0xeee4c4).steps(5);
const KNOB_Y: f32 = 82.0;
const SKIRT_36: RackKnob = RackKnob::new(KnobKind::TubeSkirt, 36, 0x101010, 0xf4f1e6);
const SKIRT_30: RackKnob = RackKnob::new(KnobKind::TubeSkirt, 30, 0x101010, 0xf4f1e6);

/// The five modes, in the selector's order, with their names around the selector and over their groups
const MODES: [&str; 5] = ["overdrive", "sigmoid", "tubeWarmth", "valve", "valveRect"];
const MODE_LEGENDS: [&str; 5] = ["OD", "SIG", "TUBE", "VALVE", "RECT"];
/// The mode a new unit starts in (the program's default)
const DEFAULT_MODE: &str = "valve";
/// Each group's header: its name, and the span of its knobs (the rule runs under the name)
const GROUPS: [(&str, f32, f32); 5] = [
    ("OVERDRIVE", 116.0, 160.0),
    ("SIGMOID", 192.0, 292.0),
    ("TUBE WARMTH", 324.0, 424.0),
    ("VALVE", 456.0, 556.0),
    ("RECTIFIER", 588.0, 688.0),
];
/// The pilot lamp of each mode group: its centre
const LAMP_Y: f32 = 25.0;

/// Knobs: the parameter, its centre, its knob, the step of the wheel, the legend, the names at its two ends
struct Dial {
    param: &'static str,
    x: f32,
    knob: RackKnob,
    step: f64,
    legend: &'static str,
    lo: &'static str,
    hi: &'static str,
}

const DIALS: [Dial; 9] = [
    Dial { param: "drive", x: 138.0, knob: SKIRT_36, step: 0.02, legend: "DRIVE", lo: "1", hi: "3" },
    Dial { param: "preGain", x: 214.0, knob: SKIRT_30, step: 0.5, legend: "PRE", lo: "-90", hi: "+20" },
    Dial { param: "postGain", x: 270.0, knob: SKIRT_30, step: 0.5, legend: "POST", lo: "-90", hi: "+20" },
    Dial { param: "tubeDrive", x: 346.0, knob: SKIRT_30, step: 0.1, legend: "DRIVE", lo: "0.1", hi: "10" },
    Dial { param: "tubeBlend", x: 402.0, knob: SKIRT_30, step: 0.5, legend: "BLEND", lo: "TAPE", hi: "TUBE" },
    Dial { param: "valveLevel", x: 478.0, knob: SKIRT_30, step: 0.02, legend: "LEVEL", lo: "0", hi: "1" },
    Dial { param: "valveCharacter", x: 534.0, knob: SKIRT_30, step: 0.02, legend: "CHARACTER", lo: "SOFT", hi: "HARD" },
    Dial { param: "sag", x: 610.0, knob: SKIRT_30, step: 0.02, legend: "SAG", lo: "0", hi: "1" },
    Dial { param: "rectDistortion", x: 666.0, knob: SKIRT_30, step: 0.02, legend: "DIST", lo: "0", hi: "1" },
];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Hammertone });
    for (x, y) in [(10.0, 10.0), (750.0, 10.0), (10.0, 130.0), (750.0, 130.0)] {
        kit::screw(c, x, y, 2.4, 40.0);
    }
    // the maker's name and the model, at the bottom left
    kit::text_bold(c, 18.0, 114.0, "LUMARD", 11.0, INK, Align::Left);
    kit::rule(c, (18.0, 127.0), (84.0, 127.0), 0.8, INK);
    kit::text(c, 18.0, 130.0, "VT-62 CHANNEL PREAMP", 3.4, INK, Align::Left);
    // the group headers, each over a rule with its name
    for (name, from, to) in GROUPS {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.0) / 2.0 + 4.0;
        kit::rule(c, (from, 9.0), (mid - half, 9.0), 0.8, INK);
        kit::rule(c, (mid + half, 9.0), (to, 9.0), 0.8, INK);
        kit::text(c, mid, 5.5, name, 4.0, INK, Align::Center);
    }
    // the selector's header and its five positions' names around it
    kit::text(c, SELECTOR.0, 5.5, "MODE", 4.0, INK, Align::Center);
    kit::rule(c, (34.0, 9.0), (46.0, 9.0), 0.8, INK);
    kit::rule(c, (70.0, 9.0), (82.0, 9.0), 0.8, INK);
    for (k, legend) in MODE_LEGENDS.iter().enumerate() {
        let angle = -135.0 + 67.5 * k as f32;
        let (x, y) = kit::polar(SELECTOR, angle, 35.0);
        kit::text(c, x, y - 2.0, legend, 3.6, INK, Align::Center);
    }
    // the knobs' scales and legends
    for d in &DIALS {
        let radius = f32::from(d.knob.d) / 2.0 + 5.0;
        kit::scale(c, (d.x, KNOB_Y), radius, 11, 2.2, INK);
        // the scale's two ends, at the arc's ends (-135 and +135 degrees: the lower corners of the ring)
        let off = std::f32::consts::FRAC_1_SQRT_2 * (radius + 1.5);
        kit::text(c, d.x - off, KNOB_Y + off + 1.0, d.lo, 3.6, INK, Align::Right);
        kit::text(c, d.x + off, KNOB_Y + off + 1.0, d.hi, 3.6, INK, Align::Left);
        kit::text(c, d.x, 116.0, d.legend, 4.2, INK, Align::Center);
    }
    // the power: a neon lamp, always lit while the rack is on
    kit::neon(c, 728.0, 44.0, 5.0, 1.0);
    kit::text(c, 728.0, 54.0, "POWER", 3.6, INK, Align::Center);
    kit::text(c, 728.0, 62.0, "ON", 3.6, INK, Align::Center);
}

/// The lamp of one mode group: lit when the `mode` field is its mode
fn draw_lamp(c: &mut Canvas, cx: &SurfaceCx<'_>, mode: &str) {
    // (a field with no value in the bench lights the default mode's lamp, as the unit starts in it)
    let value = (cx.field)("mode");
    let current = value.as_text().filter(|v| !v.is_empty()).unwrap_or(DEFAULT_MODE);
    let on = current == mode;
    kit::panel_lamp(c, cx.w / 2.0, cx.h / 2.0, 3.6, LAMP, if on { 1.0 } else { 0.1 });
}

fn lamp_overdrive(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_lamp(c, cx, MODES[0]);
}

fn lamp_sigmoid(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_lamp(c, cx, MODES[1]);
}

fn lamp_tube(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_lamp(c, cx, MODES[2]);
}

fn lamp_valve(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_lamp(c, cx, MODES[3]);
}

fn lamp_rect(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_lamp(c, cx, MODES[4]);
}

/// The lamps, one for each mode's group, each a small display that redraws when the `mode` field changes
const LAMP_DRAWS: [SurfDrawFn; 5] = [lamp_overdrive, lamp_sigmoid, lamp_tube, lamp_valve, lamp_rect];

fn lamp(index: usize) -> Control {
    let (_, from, to) = GROUPS[index];
    let x = (from + to) / 2.0;
    let mut control = kit::readout("lamp", x - 8.0, LAMP_Y - 8.0, 16.0, 16.0, &[], LAMP_DRAWS[index]);
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = &["mode"];
    }
    control
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![kit::backdrop(760.0, 140.0, draw_face)];
    // the lamps, over the plate and under the knobs
    for index in 0..MODES.len() {
        controls.push(lamp(index));
    }
    controls.push(kit::knob("mode", SELECTOR.0, SELECTOR.1, SELECTOR_KNOB, 1.0, "Mode", "").choices(&MODES));
    for d in &DIALS {
        controls.push(kit::knob(d.param, d.x, KNOB_Y, d.knob, d.step, d.legend, ""));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
