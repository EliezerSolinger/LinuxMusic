//! Spring reverb's rack face: "VELDRIN ST-2 Spring Tank", an outboard tube spring reverb of the early sixties, 2U.
//! A cream baked-enamel plate, dark brown silk screen, three dark bakelite dials with cream marks (DWELL, TONE, MIX),
//! a chrome damper lever, a recessed window onto the tank (its three springs drawn as coils) and, under it, two rows
//! of LEDs (the drive into the tank and the recovered output), a red jewel lamp that lights when the tank is hit hard
//! enough to boing, and a vent grille where the tubes sit. All the unit's four controls are on the face.
//!
//! The live frame (see the plugin): the drive peak after the driver tube (1 at eight times the 0 VU peak), the
//! tank's boing (0 to 1) and the peak of the recovered wet of each side. The window shows the three springs: the
//! left one trembles with the left side's wet, the right one with the right side's, the middle one (which feeds both
//! sides) with the two; all three bulge and sag as the boing rises. Nothing moves when there is no sound.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "springreverb";

const PLATE: u32 = 0xe4d9b8;
const INK: u32 = 0x2b2118;
const DIM: u32 = 0x6a5a44;
const DIAL_BIG: RackKnob = RackKnob::new(KnobKind::Dial, 46, 0x2a1e16, 0xf0e6c8);
const DIAL: RackKnob = RackKnob::new(KnobKind::Dial, 38, 0x2a1e16, 0xf0e6c8);
const KNOB_Y: f32 = 66.0;
/// The knobs: centre, parameter, name, the legends at the ends of the scale
const KNOBS: [(f32, &str, &str, [&str; 3]); 3] = [
    (474.0, "dwell", "DWELL", ["0", "5", "10"]),
    (566.0, "tone", "TONE", ["DARK", "", "BRIGHT"]),
    (658.0, "mix", "MIX", ["0", "50", "100"]),
];
const LEVER: (f32, f32) = (722.0, 66.0);
/// The tank's window, and the two ladders under it (the drive, the outputs of the two sides)
const WINDOW: (f32, f32, f32, f32) = (214.0, 24.0, 176.0, 68.0);
const DRIVE: (f32, f32, f32, f32) = (214.0, 104.0, 84.0, 6.0);
const OUTPUT: (f32, f32, f32, f32) = (306.0, 104.0, 84.0, 6.0);
const LAMP: (f32, f32) = (186.0, 104.0);
/// How far below 8 times the 0 VU peak (linear 1) the ladders' range goes (dB)
const RANGE: f32 = 40.0;

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    // the maker, in a raised strip
    kit::text_bold(c, 20.0, 14.0, "VELDRIN", 15.0, INK, Align::Left);
    kit::rule(c, (20.0, 36.0), (172.0, 36.0), 0.9, INK);
    kit::text(c, 20.0, 42.0, "ST-2 SPRING TANK", 6.0, INK, Align::Left);
    kit::text(c, 20.0, 53.0, "TUBE DRIVEN", 4.0, DIM, Align::Left);
    kit::text(c, 20.0, 60.0, "REVERBERATION UNIT", 4.0, DIM, Align::Left);
    // the engraved plaque
    kit::round_rect(c, 20.0, 74.0, 76.0, 14.0, 1.5, Rgba::alpha(0, 0, 0, 90));
    kit::round_rect(c, 20.0, 73.0, 76.0, 14.0, 1.5, Rgba::rgb(190, 170, 110));
    kit::text(c, 58.0, 77.5, "THREE SPRINGS", 4.0, 0x2a2410, Align::Center);
    kit::text(c, 106.0, 77.5, "NO. 2417", 3.6, DIM, Align::Left);
    // where the tubes sit: a grille
    kit::vent(c, 20.0, 100.0, 140.0, 24.0, 22);
    kit::text(c, 20.0, 128.0, "12AX7 / 12AT7 / 12AX7", 3.5, DIM, Align::Left);
    // the lamp's legend
    kit::text(c, LAMP.0, LAMP.1 + 9.0, "BOING", 3.8, INK, Align::Center);
    // the tank's window and what it shows
    kit::text(c, WINDOW.0 + WINDOW.2 / 2.0, 10.0, "SPRING TANK", 5.4, INK, Align::Center);
    kit::rule(c, (WINDOW.0, 20.0), (WINDOW.0 + WINDOW.2, 20.0), 0.6, DIM);
    kit::window(c, WINDOW.0 - 3.0, WINDOW.1 - 3.0, WINDOW.2 + 6.0, WINDOW.3 + 6.0, 3.0, 0x0b100f);
    for (k, label) in ["LEFT", "BOTH", "RIGHT"].into_iter().enumerate() {
        // (the springs' legends: where each one goes)
        let y = WINDOW.1 + 11.0 + 23.0 * k as f32;
        kit::text(c, WINDOW.0 + WINDOW.2 + 10.0, y - 2.0, label, 3.5, DIM, Align::Left);
    }
    kit::text(c, DRIVE.0, 121.0, "DRIVE", 4.0, INK, Align::Left);
    kit::text(c, OUTPUT.0, 121.0, "OUTPUT  L / R", 4.0, INK, Align::Left);
    kit::window(c, DRIVE.0 - 2.0, DRIVE.1 - 2.0, DRIVE.2 + 4.0, DRIVE.3 + 4.0, 1.5, 0x0b100f);
    kit::window(c, OUTPUT.0 - 2.0, OUTPUT.1 - 2.0, OUTPUT.2 + 4.0, 2.0 * OUTPUT.3 + 4.0, 1.5, 0x0b100f);
    // the knobs: names above, a scale round each
    for (x, _, name, ends) in KNOBS {
        let big = name == "DWELL";
        let r = if big { 23.0 } else { 19.0 } + 5.0;
        kit::text(c, x, 8.0, name, 5.4, INK, Align::Center);
        kit::scale(c, (x, KNOB_Y), r, 11, 2.2, INK);
        if name == "TONE" {
            kit::text(c, x - 26.0, KNOB_Y + 24.0, ends[0], 3.6, DIM, Align::Center);
            kit::text(c, x + 26.0, KNOB_Y + 24.0, ends[2], 3.6, DIM, Align::Center);
        } else {
            kit::scale_labels(c, (x, KNOB_Y), r + 7.0, &[ends[0], ends[1], ends[2]], 3.8, DIM);
        }
    }
    kit::text(c, KNOBS[2].0, KNOB_Y + 33.0, "WET  %", 3.5, DIM, Align::Center);
    // the damper
    kit::text(c, LEVER.0, 8.0, "DAMPER", 5.4, INK, Align::Center);
    kit::text(c, LEVER.0, 30.0, "ON", 3.8, DIM, Align::Center);
    kit::text(c, LEVER.0, 92.0, "OFF", 3.8, DIM, Align::Center);
    kit::rule(c, (700.0, 20.0), (744.0, 20.0), 0.6, DIM);
    kit::text(c, LEVER.0, 112.0, "FELT ON SPRINGS", 3.5, DIM, Align::Center);
    for (x, y, slot) in [(10.0, 10.0, 0.4), (750.0, 10.0, 1.2), (10.0, 130.0, 2.0), (750.0, 130.0, 0.9)] {
        kit::screw(c, x, y, 3.2, slot);
    }
}

/// One spring in the tank's window, drawn as a coil from `x0` to `x1` at height `y`. `tremble` (0 to 1) is how hard
/// it moves, `bulge` (0 to 1) how far the coil opens and sags
fn spring(c: &mut Canvas, x0: f32, x1: f32, y: f32, loops: u32, tremble: f32, bulge: f32) {
    let steps = loops * 12;
    let radius = 3.4 + 1.6 * bulge;
    let sag = 3.0 * bulge + 2.2 * tremble;
    let point = |k: u32| {
        let t = k as f32 / steps as f32;
        let a = std::f32::consts::TAU * loops as f32 * t;
        // the coil seen from the side: a circle's front and back, drifting along the spring; the whole sags
        let wobble = (std::f32::consts::PI * t).sin() * sag * (1.0 + 0.5 * (a * 0.23).sin() * tremble);
        (x0 + (x1 - x0) * t + 1.6 * a.cos(), y + radius * a.sin() + wobble)
    };
    let back = Paint::Solid(Rgba::rgb(104, 112, 114));
    let front = Paint::Solid(Rgba::rgb(222, 228, 228));
    for k in 0..steps {
        let (a, b) = (point(k), point(k + 1));
        let facing = (std::f32::consts::TAU * loops as f32 * (k as f32 + 0.5) / steps as f32).sin() >= 0.0;
        c.line(a, b, if facing { 1.5 } else { 1.0 }, Cap::Round, if facing { &front } else { &back });
    }
    // the hooks at the ends, and the rod they hang on
    for x in [x0, x1] {
        c.line((x, y - 8.0), (x, y + 8.0), 1.6, Cap::Round, &Paint::Solid(Rgba::rgb(150, 154, 150)));
        c.fill_rect(x - 2.0, y - 2.0, 4.0, 4.0, Rgba::rgb(188, 192, 188));
    }
}

fn draw_tank(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let left = kit::meter_level(cx.live(2, 0.0), RANGE);
    let right = kit::meter_level(cx.live(3, 0.0), RANGE);
    let bulge = cx.live(1, 0.0).clamp(0.0, 1.0);
    // the springs: three lengths, three coil counts
    spring(c, 8.0, cx.w - 8.0, 13.0, 30, left, bulge);
    spring(c, 8.0, cx.w - 8.0, 34.0, 27, 0.5 * (left + right), bulge);
    spring(c, 8.0, cx.w - 8.0, 55.0, 24, right, bulge);
}

fn draw_drive(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let level = kit::meter_level(kit::held(cx, 0, 20.0).max(0.0), RANGE);
    kit::led_bar(c, 0.0, 0.0, cx.w, cx.h, 14, level, 0.7, 0.9);
}

fn draw_output(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let half = cx.h / 2.0;
    for (k, i) in [2usize, 3].into_iter().enumerate() {
        let level = kit::meter_level(kit::held(cx, i, 20.0).max(0.0), RANGE);
        kit::led_bar(c, 0.0, k as f32 * half, cx.w, half - 0.5, 14, level, 0.75, 0.92);
    }
}

fn draw_lamp(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::jewel(c, cx.w / 2.0, cx.h / 2.0, 4.6, 0xff3a2a, kit::held(cx, 1, 1.5).clamp(0.0, 1.0));
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: PLATE,
    controls: vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("tank", WINDOW.0, WINDOW.1, WINDOW.2, WINDOW.3, &[], draw_tank),
        kit::live("drive", DRIVE.0, DRIVE.1, DRIVE.2, DRIVE.3, &[], draw_drive),
        kit::live("output", OUTPUT.0, OUTPUT.1, OUTPUT.2, 2.0 * OUTPUT.3, &[], draw_output),
        kit::live("lamp", LAMP.0 - 8.0, LAMP.1 - 8.0, 16.0, 16.0, &[], draw_lamp),
        kit::knob("dwell", KNOBS[0].0, KNOB_Y, DIAL_BIG, 0.1, "Dwell", ""),
        kit::knob("tone", KNOBS[1].0, KNOB_Y, DIAL, 0.1, "Tone", ""),
        kit::knob("mix", KNOBS[2].0, KNOB_Y, DIAL, 1.0, "Mix", "%"),
        kit::switch("damp", LEVER.0, LEVER.1, SwitchKind::Lever, 0xe8e0c0, "Damper"),
    ],
    labels: vec![],
    file_drop: None,
});
