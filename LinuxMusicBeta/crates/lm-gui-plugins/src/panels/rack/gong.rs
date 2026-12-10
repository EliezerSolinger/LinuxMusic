//! Gong's rack face: an electro-acoustic gong module of the late seventies, a studio percussion box, 4U. Dark bronze
//! hammertone steel, cream silk screen, gold for the model's name. At the top left the membrane's damping and the mic
//! position (oxblood ConsoleCap knobs), then the exciter (a black stepped knob: INPUT, or BEATER, the beater that
//! strikes the gong from the input's transients and from the notes of the track), the beater's impulse and strike
//! gains and the strike's duration; at the right a red lamp that lights while a strike sounds and the OUTPUT needle
//! (the output's peak, the live frame). Below, the eight waveguides of the membrane in two groups, INNER (1 to 4) and
//! OUTER (5 to 8), each with its length (SIZE) and its two stiffnesses (+ and -) as small cream collets. Every
//! parameter and the exciter field are on the face. The invented maker is HALVARD, the model GM-9.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "gong";

const PLATE: u32 = 0x6b5638;
const INK: u32 = 0xf1e7c9;
const DIM: u32 = 0xcdb98e;
const GOLD: u32 = 0xe0a245;
const PAPER: u32 = 0xe6d9a2;
const RED: u32 = 0xff3a2c;
/// The membrane and the beater: oxblood ConsoleCap knobs with a cream line
const MAIN: RackKnob = RackKnob::new(KnobKind::ConsoleCap, 36, 0x8c2f22, 0xf1e7c9);
/// The exciter: a black stepped handle, its two positions printed in cream
const EXCITER: RackKnob = RackKnob::new(KnobKind::Stepped, 34, 0x2b2620, 0xf1e7c9).steps(2);
/// The waveguides: small cream collets with a dark collar
const WG: RackKnob = RackKnob::new(KnobKind::Collet, 24, 0xd8cfb4, 0x2b2620);

/// The knobs' centres: the membrane (INNER DAMPING, OUTER DAMPING, MIC POSITION) at the left, the exciter, the beater
const MEMBRANE_Y: f32 = 92.0;
const MEMBRANE: [(f32, &str, &str, &str, f64); 3] = [
    (90.0, "dampInner", "INNER DAMPING", "Inner damping", 0.01),
    (154.0, "dampOuter", "OUTER DAMPING", "Outer damping", 0.01),
    (218.0, "micPos", "MIC POSITION", "Mic position", 0.01),
];
const EXCITER_X: f32 = 290.0;
const BEATER: [(f32, &str, &str, &str, &str, f64); 3] = [
    (366.0, "impGain", "IMPULSE GAIN", "Impulse gain", "dB", 0.5),
    (430.0, "strikeGain", "STRIKE GAIN", "Strike gain", "dB", 0.5),
    (494.0, "strikeDuration", "STRIKE DURATION", "Strike duration", "s", 0.002),
];
/// The lamp, and the output's two lights (their centre, and the live surface round them)
const LAMP: (f32, f32) = (590.0, 70.0);
const OUTPUT: (f32, f32) = (676.0, 70.0);
const METER: (f32, f32, f32, f32) = (652.0, 60.0, 48.0, 22.0);

/// The waveguides: the centre of column k (inner 0 to 3, outer 4 to 7), and the rows (length, stiffness +, stiffness -)
const COLUMNS: [f32; 8] = [100.0, 184.0, 268.0, 352.0, 436.0, 520.0, 604.0, 688.0];
const ROWS: [(f32, &str); 3] = [(180.0, "SIZE"), (218.0, "STIFF +"), (256.0, "STIFF -")];
/// The waveguide's keys and names, in the order of the plugin's parameters (each waveguide: length, +, -)
const WAVEGUIDES: [(&str, &str); 24] = [
    ("innerSize1", "Inner size 1"),
    ("innerStiffPlus1", "Inner stiffness 1 +"),
    ("innerStiffMinus1", "Inner stiffness 1 -"),
    ("innerSize2", "Inner size 2"),
    ("innerStiffPlus2", "Inner stiffness 2 +"),
    ("innerStiffMinus2", "Inner stiffness 2 -"),
    ("innerSize3", "Inner size 3"),
    ("innerStiffPlus3", "Inner stiffness 3 +"),
    ("innerStiffMinus3", "Inner stiffness 3 -"),
    ("innerSize4", "Inner size 4"),
    ("innerStiffPlus4", "Inner stiffness 4 +"),
    ("innerStiffMinus4", "Inner stiffness 4 -"),
    ("outerSize1", "Outer size 1"),
    ("outerStiffPlus1", "Outer stiffness 1 +"),
    ("outerStiffMinus1", "Outer stiffness 1 -"),
    ("outerSize2", "Outer size 2"),
    ("outerStiffPlus2", "Outer stiffness 2 +"),
    ("outerStiffMinus2", "Outer stiffness 2 -"),
    ("outerSize3", "Outer size 3"),
    ("outerStiffPlus3", "Outer stiffness 3 +"),
    ("outerStiffMinus3", "Outer stiffness 3 -"),
    ("outerSize4", "Outer size 4"),
    ("outerStiffPlus4", "Outer stiffness 4 +"),
    ("outerStiffMinus4", "Outer stiffness 4 -"),
];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Hammertone });
    // the maker and the model
    kit::text_bold(c, 18.0, 12.0, "HALVARD", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 27.0), (190.0, 27.0), 1.0, GOLD);
    kit::text(c, 18.0, 33.0, "ELECTRO-ACOUSTIC GONG", 4.6, INK, Align::Left);
    kit::text_bold(c, 18.0, 43.0, "MODEL GM-9", 5.6, GOLD, Align::Left);
    // the groups over the controls
    for (x0, x1, name) in [(70.0, 240.0, "MEMBRANE"), (270.0, 310.0, "EXCITER"), (346.0, 514.0, "BEATER"), (626.0, 726.0, "OUTPUT"), (566.0, 614.0, "STRIKE")] {
        kit::rule(c, (x0, 54.0), (x1, 54.0), 0.6, DIM);
        kit::text(c, (x0 + x1) / 2.0, 46.0, name, 3.8, GOLD, Align::Center);
    }
    for (x, _, legend, _, _) in MEMBRANE {
        kit::text(c, x, 61.0, legend, 3.9, INK, Align::Center);
    }
    for (x, _, _, legend, _, _) in BEATER {
        kit::text(c, x, 61.0, legend, 3.9, INK, Align::Center);
    }
    kit::text(c, EXCITER_X - 22.0, MEMBRANE_Y + 25.0, "INPUT", 3.5, DIM, Align::Center);
    kit::text(c, EXCITER_X + 22.0, MEMBRANE_Y + 25.0, "BEATER", 3.5, DIM, Align::Center);
    // the output's two lights under their legends
    kit::text(c, OUTPUT.0 - 10.2, OUTPUT.1 + 15.0, "SIGNAL", 3.5, INK, Align::Center);
    kit::text(c, OUTPUT.0 + 10.2, OUTPUT.1 + 15.0, "PEAK", 3.5, INK, Align::Center);
    // the waveguides: two groups under a rule each
    kit::rule(c, (60.0, 146.0), (396.0, 146.0), 0.6, DIM);
    kit::rule(c, (408.0, 146.0), (728.0, 146.0), 0.6, DIM);
    kit::text(c, 228.0, 138.0, "INNER", 4.2, GOLD, Align::Center);
    kit::text(c, 568.0, 138.0, "OUTER", 4.2, GOLD, Align::Center);
    for (k, x) in COLUMNS.into_iter().enumerate() {
        kit::text(c, x, 156.0, &format!("{}", k + 1), 4.2, INK, Align::Center);
    }
    for (y, name) in ROWS {
        kit::text(c, 18.0, y - 2.0, name, 3.8, INK, Align::Left);
    }
    // the frame of the module: a screw at each corner, a little ventilation under the meter
    for (x, y) in [(12.0, 268.0), (748.0, 268.0), (12.0, 12.0), (748.0, 12.0)] {
        kit::screw(c, x, y, 2.6, 30.0);
    }
    kit::vent(c, 560.0, 16.0, 150.0, 8.0, 14);
}

/// The lamp: lit while a strike sounds (the live frame's second value)
fn draw_lamp(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let on = if cx.live(1, 0.0) >= 0.5 { 1.0 } else { 0.0 };
    kit::panel_lamp(c, 12.0, 12.0, 5.5, RED, on);
}

/// The output: the signal's level in dB on the green light (silent at the left, -48 dB at the bottom of the scale; full at
/// 0 dBFS) and the red one lit by the peak since the last frame above -1 dBFS (the live frame's first value)
fn draw_output(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let peak = cx.live(0, 0.0).max(0.0);
    let level = ((20.0 * peak.max(1e-6).log10() + 48.0) / 48.0).clamp(0.0, 1.0);
    let clipped = if peak > 0.89 { 1.0 } else { 0.0 };
    kit::peak_pair(c, cx.w / 2.0, cx.h / 2.0, 4.0, level, clipped);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 280.0, draw_face),
        kit::live("lamp", LAMP.0 - 12.0, LAMP.1 - 12.0, 24.0, 24.0, &[], draw_lamp),
        kit::live("output", METER.0, METER.1, METER.2, METER.3, &[], draw_output),
    ];
    for (x, key, _, name, step) in MEMBRANE {
        controls.push(kit::knob(key, x, MEMBRANE_Y, MAIN, step, name, ""));
    }
    controls.push(kit::knob("exciter", EXCITER_X, MEMBRANE_Y, EXCITER, 1.0, "Exciter", "").choices(&["input", "beater"]));
    for (x, key, _, name, unit, step) in BEATER {
        controls.push(kit::knob(key, x, MEMBRANE_Y, MAIN, step, name, unit));
    }
    for (i, (key, name)) in WAVEGUIDES.into_iter().enumerate() {
        // the waveguide's column, and its row: length, then the two stiffnesses
        controls.push(kit::knob(key, COLUMNS[i / 3], ROWS[i % 3].0, WG, 0.01, name, ""));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(4, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
