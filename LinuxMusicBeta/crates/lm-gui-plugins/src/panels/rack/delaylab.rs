//! Stereo Delay Lab's rack face: a studio digital delay of the eighties with three algorithms behind one mode switch,
//! 2U, full width. Sage enamel plate, grey rack-cap knobs with a fine line, cream detent selectors printed round
//! their travel, and a green LCD that reads the mode's own settings (its times in milliseconds, seconds or the tempo).
//! The three sections are in two rows: L/C/R (the three taps and the shared feedback, damping, spread and wet) on the
//! top, Canyon (the two cross times and feedbacks and the cutoff) and Scape (tempo, BPM, division, feedback, dry and
//! blend) below. The section of the mode not chosen is veiled, so the legends say which one is working. Every
//! parameter and field of the plugin is on the face, and every control works whatever the mode: a control of another
//! mode sets its value for when that mode is chosen.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Rgba};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "delaylab";

/// The plate: sage enamel, its legends in a dark green-black
const PLATE: u32 = 0xb4bcae;
const INK: u32 = 0x1d2421;
const DIM: u32 = 0x5d6a60;
const RULE: u32 = 0x39423d;
/// The rack caps: grey plastic with a white line
const CAP: RackKnob = RackKnob::new(KnobKind::RackCap, 26, 0x2d3133, 0xf1f1ec);
const CAP_BIG: RackKnob = RackKnob::new(KnobKind::RackCap, 30, 0x2d3133, 0xf1f1ec);
/// The detent selectors: cream, their marks ink
const DETENT: RackKnob = RackKnob::new(KnobKind::Stepped, 26, 0xdcd8c8, INK);

/// The first control of a row sits at this x; the next ones 49 px further on
const X0: f32 = 218.0;
const PITCH: f32 = 49.0;
/// The rows' knob centres
const ROW_A: f32 = 34.0;
const ROW_B: f32 = 96.0;
/// The mode selector's centre (left column)
const MODE: (f32, f32) = (86.0, 100.0);
/// The LCD, in the left column
const LCD: (f32, f32, f32, f32) = (16.0, 38.0, 150.0, 26.0);

fn x(i: usize) -> f32 {
    X0 + PITCH * i as f32
}

/// A control of row A (L/C/R) or row B (Canyon, Scape) at slot `i`
fn at(i: usize, row: f32) -> (f32, f32) {
    (x(i), row)
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    // the maker's name, the model, the unit's line
    c.fill_rect(16.0, 9.0, 4.0, 14.0, Rgba::hex(INK));
    kit::text_bold(c, 26.0, 8.0, "ORRISTAN", 11.0, INK, Align::Left);
    kit::text(c, 16.0, 25.0, "SDL-80  STEREO DELAY LAB", 4.2, INK, Align::Left);
    kit::text(c, 16.0, 69.0, "S/N 80-1177", 3.4, DIM, Align::Left);
    // the mode's legends
    kit::text(c, MODE.0, MODE.1 + 27.0, "MODE", 4.2, INK, Align::Center);
    // group headers and rules: row A (L/C/R)
    group(c, "LEFT", 0, 1, ROW_A - 29.0);
    group(c, "CENTRE", 2, 3, ROW_A - 29.0);
    group(c, "RIGHT", 4, 5, ROW_A - 29.0);
    group(c, "FEEDBACK  DAMPING  SPREAD  WET", 6, 10, ROW_A - 29.0);
    // row B: Canyon and Scape
    group(c, "CANYON CROSS", 0, 4, ROW_B - 34.0);
    group(c, "SCAPE TEMPO DELAY", 5, 10, ROW_B - 34.0);
    // the knobs' scales
    for (i, d) in [(0, 26), (1, 26), (2, 26), (3, 26), (4, 26), (5, 26), (6, 30), (7, 26), (8, 26), (9, 26), (10, 30)] {
        kit::scale(c, at(i, ROW_A), d as f32 / 2.0 + 5.0, 11, 3.0, INK);
    }
    for (i, d) in [(0, 26), (1, 26), (2, 26), (3, 26), (4, 26), (5, 28), (6, 26), (7, 28), (8, 26), (9, 26), (10, 26)] {
        kit::scale(c, at(i, ROW_B), d as f32 / 2.0 + 5.0, 11, 3.0, INK);
    }
    // the detent selectors' marks
    kit::scale_labels(c, MODE, 25.0, &["LCR", "CANYON", "SCAPE"], 3.9, INK);
    kit::scale_labels(c, at(5, ROW_B), 23.0, &["KNOB", "HOST"], 3.3, INK);
    kit::scale_labels(c, at(7, ROW_B), 23.0, &["1/2", "2/3", "3/4"], 3.3, INK);
    // the legends under the knobs
    for (i, name) in [(0, "DELAY"), (1, "LEVEL"), (2, "DELAY"), (3, "LEVEL"), (4, "DELAY"), (5, "LEVEL")] {
        kit::text(c, x(i), ROW_A + 19.0, name, 3.6, INK, Align::Center);
    }
    for (i, name) in [(6, "FEEDBACK"), (7, "HI DAMP"), (8, "LO DAMP"), (9, "SPREAD"), (10, "WET")] {
        kit::text(c, x(i), ROW_A + 19.0, name, 3.6, INK, Align::Center);
    }
    for (i, name) in [(0, "L>R TIME"), (1, "L>R FDBK"), (2, "R>L TIME"), (3, "R>L FDBK"), (4, "CUTOFF")] {
        kit::text(c, x(i), ROW_B + 19.0, name, 3.6, INK, Align::Center);
    }
    for (i, name) in [(5, "TEMPO"), (6, "BPM"), (7, "DIVISION"), (8, "FEEDBACK"), (9, "DRY"), (10, "BLEND")] {
        kit::text(c, x(i), ROW_B + 19.0, name, 3.6, INK, Align::Center);
    }
}

/// A group's header and its rule, over the slots `from` to `to` of a row at `y`
fn group(c: &mut Canvas, title: &str, from: usize, to: usize, y: f32) {
    let (a, b) = (x(from) - 19.0, x(to) + 19.0);
    kit::text(c, (a + b) / 2.0, y, title, 4.0, INK, Align::Center);
    kit::rule(c, (a, y + 7.0), (b, y + 7.0), 0.8, RULE);
}

/// The LCD: the mode's name, and the values that mode plays on
fn draw_lcd(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::LcdGreen);
    let mode = (cx.field)("mode");
    let mode = mode.as_text().unwrap_or("lcr");
    let division = (cx.field)("division");
    let division = match division.as_text().unwrap_or("half") {
        "twoThirds" => "2/3",
        "threeQuarters" => "3/4",
        _ => "1/2",
    };
    let (top, bottom) = match mode {
        "canyon" => (
            "CANYON  CROSS DELAY".to_string(),
            format!(
                "L>R {} S  R>L {} S  {} HZ",
                kit::number((cx.param)("leftToRightTime"), 2, 4),
                kit::number((cx.param)("rightToLeftTime"), 2, 4),
                kit::number((cx.param)("cutoff"), 0, 5)
            ),
        ),
        "scape" => {
            // the host's tempo drives the delay when it is followed: the BPM knob is not what plays then
            let host = (cx.field)("tempo").as_text() == Some("host");
            let speed = if host {
                "HOST TEMPO".to_string()
            } else {
                format!("{} BPM", kit::number((cx.param)("bpm"), 1, 5))
            };
            (
                "SCAPE  TEMPO DELAY".to_string(),
                format!("{speed}  {division}  FB {}", kit::number((cx.param)("scapeFeedback"), 0, 3)),
            )
        }
        _ => (
            "L/C/R  DELAY".to_string(),
            format!(
                "L {}  C {}  R {} MS",
                kit::number((cx.param)("leftDelay"), 0, 4),
                kit::number((cx.param)("centreDelay"), 0, 4),
                kit::number((cx.param)("rightDelay"), 0, 4)
            ),
        ),
    };
    kit::lcd_text(c, 6.0, 4.0, &top, 5.2, Glass::LcdGreen, Align::Left);
    kit::lcd_text(c, 6.0, 14.0, &bottom, 4.6, Glass::LcdGreen, Align::Left);
}

/// The veil over a section that is not the mode: its legends and scale go pale under it, the knobs stay on top
fn veil(c: &mut Canvas, cx: &SurfaceCx<'_>, of: &str) {
    let mode = (cx.field)("mode");
    if mode.as_text().unwrap_or("lcr") != of {
        c.fill_rect(0.0, 0.0, cx.w, cx.h, Rgba::alpha(0xb4, 0xbc, 0xae, 95));
    }
}

fn veil_lcr(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    veil(c, cx, "lcr");
}

fn veil_canyon(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    veil(c, cx, "canyon");
}

fn veil_scape(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    veil(c, cx, "scape");
}

/// A readout that also redraws when the choice fields change
fn reading(mut control: Control, fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = fields;
    }
    control
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![kit::backdrop(760.0, 140.0, draw_face)];
    let (lx, ly, lw, lh) = LCD;
    controls.push(reading(
        kit::readout(
            "lcd",
            lx,
            ly,
            lw,
            lh,
            &[
                "leftDelay",
                "centreDelay",
                "rightDelay",
                "leftToRightTime",
                "rightToLeftTime",
                "cutoff",
                "bpm",
                "scapeFeedback",
            ],
            draw_lcd,
        ),
        &["mode", "division", "tempo"],
    ));
    // the veils of the two sections not chosen (under the knobs: they dim the legends only)
    controls
        .push(reading(kit::readout("veil_lcr", x(0) - 28.0, 0.0, x(10) - x(0) + 56.0, 62.0, &[], veil_lcr), &["mode"]));
    controls.push(reading(kit::readout("veil_canyon", 190.0, 58.0, 250.0, 82.0, &[], veil_canyon), &["mode"]));
    controls.push(reading(kit::readout("veil_scape", 440.0, 58.0, 312.0, 82.0, &[], veil_scape), &["mode"]));

    // the mode, the L/C/R taps and the shared controls
    controls.push(
        kit::knob(
            "mode",
            MODE.0,
            MODE.1,
            RackKnob::new(KnobKind::Stepped, 30, 0xdcd8c8, INK).steps(3),
            1.0,
            "Mode",
            "",
        )
        .choices(&["lcr", "canyon", "scape"]),
    );
    controls.extend([
        kit::knob("leftDelay", x(0), ROW_A, CAP, 10.0, "Left delay", "ms"),
        kit::knob("leftLevel", x(1), ROW_A, CAP, 0.5, "Left level", "%"),
        kit::knob("centreDelay", x(2), ROW_A, CAP, 10.0, "Centre delay", "ms"),
        kit::knob("centreLevel", x(3), ROW_A, CAP, 0.5, "Centre level", "%"),
        kit::knob("rightDelay", x(4), ROW_A, CAP, 10.0, "Right delay", "ms"),
        kit::knob("rightLevel", x(5), ROW_A, CAP, 0.5, "Right level", "%"),
        kit::knob("feedback", x(6), ROW_A, CAP_BIG, 1.0, "Feedback", "%"),
        kit::knob("highDamp", x(7), ROW_A, CAP, 1.0, "High damp", "%"),
        kit::knob("lowDamp", x(8), ROW_A, CAP, 1.0, "Low damp", "%"),
        kit::knob("spread", x(9), ROW_A, CAP, 0.5, "Spread", "%"),
        kit::knob("wet", x(10), ROW_A, CAP_BIG, 1.0, "Wet", "%"),
    ]);
    // Canyon, then Scape
    controls.extend([
        kit::knob("leftToRightTime", x(0), ROW_B, CAP, 0.01, "Left to right time", "s"),
        kit::knob("leftToRightFeedback", x(1), ROW_B, CAP, 1.0, "Left to right feedback", "%"),
        kit::knob("rightToLeftTime", x(2), ROW_B, CAP, 0.01, "Right to left time", "s"),
        kit::knob("rightToLeftFeedback", x(3), ROW_B, CAP, 1.0, "Right to left feedback", "%"),
        kit::knob("cutoff", x(4), ROW_B, CAP, 25.0, "Cutoff", "Hz"),
        kit::knob("tempo", x(5), ROW_B, DETENT.steps(2), 1.0, "Tempo", "").choices(&["knob", "host"]),
        kit::knob("bpm", x(6), ROW_B, CAP, 2.0, "BPM", ""),
        kit::knob("division", x(7), ROW_B, DETENT.steps(3), 1.0, "Division", "").choices(&[
            "half",
            "twoThirds",
            "threeQuarters",
        ]),
        kit::knob("scapeFeedback", x(8), ROW_B, CAP, 1.0, "Scape feedback", "%"),
        kit::knob("scapeDry", x(9), ROW_B, CAP, 1.0, "Scape dry", "%"),
        kit::knob("scapeBlend", x(10), ROW_B, CAP, 1.0, "Scape blend", "%"),
    ]);
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: 0xb4bcae,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
