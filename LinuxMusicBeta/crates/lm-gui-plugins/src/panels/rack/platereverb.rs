//! Plate reverb's rack face: "ARDENVALE SP-9 Steel Plate Reverberator", the control unit of a studio plate of the late
//! sixties, 2U. A pale blue-grey baked-enamel plate, dark navy silk screen, machined aluminium fluted knobs for the
//! send and the return and one big black dial for the damper (DECAY), and at the left a recessed window onto the
//! plate itself: the steel sheet in its frame hung on four springs, the driver coil, the two pickups and the damping
//! pad that the DECAY knob moves toward the sheet (farther away is a longer decay). Under the window, three LED
//! ladders (the driver, the two returns) and a red jewel lamp that lights when the driver stage gets near the
//! clipping of its iron. All the unit's seven controls are on the face.
//!
//! The live frame (see the plugin): the peak since the last frame of the driver's output and of each side's return
//! (linear, full scale 1; the iron clips at 1.26, 20 dB over the peak of 0 VU). The window shows them: rings spread on
//! the sheet from the driver as hard as it is driven, each pickup glows with its side's return. Nothing moves when
//! there is no sound; the pad, which only follows the knob, always does.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "platereverb";

const PLATE: u32 = 0xa9bbc3;
const INK: u32 = 0x131f29;
const DIM: u32 = 0x3b4d5a;
const KNOB: RackKnob = RackKnob::new(KnobKind::Fluted, 30, 0xc7cbcf, 0x131f29);
const DIAL: RackKnob = RackKnob::new(KnobKind::Dial, 46, 0x17191c, 0xe9e5d2);
const KNOB_Y: f32 = 66.0;
/// The window onto the plate, and the ladders and the lamp under it
const WINDOW: (f32, f32, f32, f32) = (20.0, 30.0, 202.0, 82.0);
const LADDERS: [(f32, &str); 3] = [(20.0, "DRIVER"), (84.0, "RETURN L"), (148.0, "RETURN R")];
const LADDER_Y: f32 = 119.0;
const LADDER_W: f32 = 56.0;
const LAMP: (f32, f32) = (212.0, 121.0);
/// How far below full scale the ladders' range goes (dB)
const RANGE: f32 = 48.0;
/// The iron's clipping, linear: 20 dB over the peak of 0 VU
const IRON: f32 = 1.26;

/// The knobs: centre, parameter, name, the legends under its scale (left, middle, right), its unit, its wheel step
const KNOBS: [(f32, &str, &str, [&str; 3], &str, f64); 6] = [
    (268.0, "drive", "DRIVE", ["-12", "0", "+12"], "DB", 0.5),
    (330.0, "predelay", "PRE-DELAY", ["0", "100", "200"], "MS", 1.0),
    (392.0, "lowcut", "LOW CUT", ["20", "100", "500"], "HZ", 1.0),
    (454.0, "highcut", "HIGH CUT", ["2K", "6K", "20K"], "HZ", 100.0),
    (630.0, "width", "WIDTH", ["0", "50", "100"], "%", 1.0),
    (696.0, "level", "LEVEL", ["-40", "", "+12"], "DB", 0.5),
];
const DECAY: (f32, &str) = (546.0, "decay");

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    // the maker
    kit::text_bold(c, 20.0, 8.0, "ARDENVALE", 12.0, INK, Align::Left);
    kit::text_bold(c, 140.0, 7.0, "SP-9", 8.0, INK, Align::Left);
    kit::text(c, 140.0, 18.0, "STEEL PLATE", 3.8, DIM, Align::Left);
    kit::rule(c, (20.0, 25.0), (WINDOW.0 + WINDOW.2, 25.0), 0.6, DIM);
    // the window onto the plate, and the ladders' legends
    kit::window(c, WINDOW.0 - 3.0, WINDOW.1 - 3.0, WINDOW.2 + 6.0, WINDOW.3 + 6.0, 3.0, 0x0e1216);
    for (x, label) in LADDERS {
        kit::window(c, x - 2.0, LADDER_Y - 2.0, LADDER_W + 4.0, 7.0, 1.5, 0x0e1216);
        kit::text(c, x, LADDER_Y + 10.0, label, 3.6, INK, Align::Left);
    }
    kit::text(c, LAMP.0, LAMP.1 + 8.0, "OVER", 3.6, INK, Align::Center);
    // the groups
    group(c, "SEND", 238.0, 486.0);
    group(c, "DAMPER", 504.0, 588.0);
    group(c, "RETURN", 600.0, 726.0);
    // the knobs: names above, a scale round each, the unit under
    for (x, _, name, ends, unit, _) in KNOBS {
        kit::text(c, x, 22.0, name, 4.6, INK, Align::Center);
        let r = KNOB.d as f32 / 2.0 + 5.0;
        kit::scale(c, (x, KNOB_Y), r, 11, 2.2, INK);
        kit::scale_labels(c, (x, KNOB_Y), r + 7.0, &[ends[0], ends[1], ends[2]], 3.6, DIM);
        kit::text(c, x, KNOB_Y + 33.0, unit, 3.6, DIM, Align::Center);
    }
    // LEVEL's scale is not even: its 0 dB sits at three quarters of the travel
    let level = KNOBS[5];
    let zero = kit::polar((level.0, KNOB_Y), -135.0 + 270.0 * 40.0 / 52.0, KNOB.d as f32 / 2.0 + 12.0);
    kit::text(c, zero.0, zero.1 - 1.8, "0", 3.6, DIM, Align::Center);
    // DECAY: a log scale of seconds, 1 to 5
    kit::text(c, DECAY.0, 22.0, "DECAY", 5.4, INK, Align::Center);
    let r = DIAL.d as f32 / 2.0 + 5.0;
    let at = |s: f32| -135.0 + 270.0 * s.ln() / 5f32.ln();
    for k in 0..=16 {
        let s = 1.0 + k as f32 * 0.25;
        let long = k % 4 == 0;
        let a = at(s);
        let (p, q) =
            (kit::polar((DECAY.0, KNOB_Y), a, r), kit::polar((DECAY.0, KNOB_Y), a, r + if long { 3.6 } else { 2.0 }));
        c.line(p, q, 0.9, Cap::Flat, &Paint::Solid(Rgba::hex(INK)));
    }
    for s in 1..=5 {
        let p = kit::polar((DECAY.0, KNOB_Y), at(s as f32), r + 8.4);
        kit::text(c, p.0, p.1 - 1.8, &s.to_string(), 4.0, DIM, Align::Center);
    }
    kit::text(c, DECAY.0, KNOB_Y + 35.0, "RT60 AT 1 KHZ  SECONDS", 3.5, DIM, Align::Center);
    // the engraved plaque
    kit::round_rect(c, 238.0, 113.0, 130.0, 14.0, 1.5, Rgba::alpha(0, 0, 0, 80));
    kit::round_rect(c, 238.0, 112.0, 130.0, 14.0, 1.5, Rgba::rgb(190, 197, 202));
    kit::text(c, 303.0, 116.5, "STEEL PLATE  1 X 2 M  NO. 4117", 3.6, 0x1c2630, Align::Center);
    kit::text(c, 724.0, 129.0, "REVERBERATION  ARDENVALE", 3.5, DIM, Align::Right);
    for (x, y, slot) in [(10.0, 10.0, 0.6), (750.0, 10.0, 1.4), (10.0, 130.0, 2.1), (750.0, 130.0, 0.2)] {
        kit::screw(c, x, y, 3.2, slot);
    }
}

/// A group's name over a line, from `x0` to `x1`
fn group(c: &mut Canvas, name: &str, x0: f32, x1: f32) {
    let mid = (x0 + x1) / 2.0;
    let half = kit::text_width(name, 4.4) / 2.0 + 5.0;
    kit::rule(c, (x0, 8.0), (mid - half, 8.0), 0.6, DIM);
    kit::rule(c, (mid + half, 8.0), (x1, 8.0), 0.6, DIM);
    kit::text(c, mid, 5.6, name, 4.4, INK, Align::Center);
}

/// The plate in its window: the steel sheet in its frame on four springs, the driver coil at the left and the two
/// pickups at the right, the damping pad
fn draw_plate(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (w, h) = (cx.w, cx.h);
    let driver = kit::meter_level(kit::held(cx, 0, 20.0).max(0.0), RANGE);
    let left = kit::meter_level(kit::held(cx, 1, 20.0).max(0.0), RANGE);
    let right = kit::meter_level(kit::held(cx, 2, 20.0).max(0.0), RANGE);
    c.fill_rect(0.0, 0.0, w, h, Rgba::rgb(12, 16, 20));
    let (x0, y0, x1, y1) = (22.0, 9.0, w - 22.0, h - 9.0);
    // the springs: from the frame's corners to the window's edge, a zigzag each
    let wire = Paint::Solid(Rgba::rgb(168, 176, 182));
    for (cxp, cyp, ex, ey) in [
        (x0, y0 + 5.0, 3.0, 5.0),
        (x0, y1 - 5.0, 3.0, h - 5.0),
        (x1, y0 + 5.0, w - 3.0, 5.0),
        (x1, y1 - 5.0, w - 3.0, h - 5.0),
    ] {
        let n = 9;
        let mut last = (cxp, cyp);
        for k in 1..=n {
            let t = k as f32 / n as f32;
            let side = if k % 2 == 0 { -1.6 } else { 1.6 };
            let p = (cxp + (ex - cxp) * t, cyp + (ey - cyp) * t + if k < n { side } else { 0.0 });
            c.line(last, p, 0.9, Cap::Round, &wire);
            last = p;
        }
    }
    // the frame: angle iron
    kit::gradient_rect(
        c,
        x0 - 3.0,
        y0 - 3.0,
        x1 - x0 + 6.0,
        y1 - y0 + 6.0,
        Rgba::rgb(104, 112, 120),
        Rgba::rgb(52, 58, 64),
    );
    // the sheet: brushed steel, a soft highlight across it
    kit::gradient_rect(c, x0, y0, x1 - x0, y1 - y0, Rgba::rgb(216, 223, 228), Rgba::rgb(128, 138, 147));
    for k in 0..46 {
        let y = y0 + (y1 - y0) * kit::noise(k);
        let a = (8.0 + 22.0 * kit::noise(k + 100)) as u8;
        let dark = kit::noise(k + 200) > 0.5;
        let col = if dark { Rgba::alpha(40, 52, 62, a) } else { Rgba::alpha(255, 255, 255, a) };
        let (xa, xb) = (x0 + (x1 - x0) * 0.2 * kit::noise(k + 300), x1 - (x1 - x0) * 0.2 * kit::noise(k + 400));
        c.line((xa, y), (xb, y), 0.6, Cap::Flat, &Paint::Solid(col));
    }
    c.fill_polygon(
        &[(x0 + 44.0, y0), (x0 + 70.0, y0), (x0 + 34.0, y1), (x0 + 8.0, y1)],
        &Paint::Solid(Rgba::alpha(255, 255, 255, 34)),
    );
    // the rings the driver sends over the sheet
    let driver_at = (x0 + 26.0, (y0 + y1) / 2.0 + 4.0);
    for k in 1..=4 {
        let r = 6.0 + 11.0 * k as f32;
        let a = (110.0 * driver * (1.0 - 0.2 * k as f32)).max(0.0) as u8;
        if a > 0 {
            c.arc(driver_at.0 - r, driver_at.1 - r, 2.0 * r, -50.0, 100.0, 1.2, Cap::Round, Rgba::alpha(30, 44, 58, a));
            c.arc(
                driver_at.0 - r,
                driver_at.1 - r,
                2.0 * r,
                130.0,
                100.0,
                1.2,
                Cap::Round,
                Rgba::alpha(30, 44, 58, a / 2),
            );
        }
    }
    // the driver: a voice coil on a little block
    kit::shadow(c, driver_at.0, driver_at.1, 7.0, 0.5);
    c.fill_circle(driver_at.0, driver_at.1, 6.2, &Paint::Solid(Rgba::rgb(36, 40, 46)));
    c.fill_circle(driver_at.0, driver_at.1, 4.4, &Paint::Solid(Rgba::rgb(176, 120, 64)));
    c.fill_circle(driver_at.0, driver_at.1, 2.4, &Paint::Solid(Rgba::rgb(30, 34, 40)));
    let glow = 1.0 + 0.8 * driver;
    c.fill_circle(
        driver_at.0 - 1.2,
        driver_at.1 - 1.4,
        1.3 * glow,
        &Paint::Solid(Rgba::alpha(255, 214, 150, (60.0 + 190.0 * driver) as u8)),
    );
    // the pickups: two little cells, each glowing with its side's return
    for (k, (px, py, level)) in [(x1 - 34.0, y0 + 17.0, left), (x1 - 52.0, y1 - 18.0, right)].into_iter().enumerate() {
        kit::shadow(c, px, py, 5.0, 0.4);
        c.fill_circle(px, py, 4.6, &Paint::Solid(Rgba::rgb(40, 44, 50)));
        kit::led(c, px, py, 2.6, 0xff9a3c, level);
        kit::text(c, px, py + 7.0, if k == 0 { "L" } else { "R" }, 3.5, 0x26323c, Align::Center);
    }
    // the damper: a felt pad on an arm, and the farther from the sheet the longer the decay. Its shadow on the sheet
    // shows the gap
    let decay = ((cx.param)("decay") as f32).clamp(1.0, 5.0);
    let gap = (decay - 1.0) / 4.0;
    let pad = (x0 + (x1 - x0) * 0.52, (y0 + y1) / 2.0 - 3.0);
    let (dx, dy) = (4.0 + 8.0 * gap, 3.0 + 6.0 * gap);
    kit::round_rect(
        c,
        pad.0 - 8.0 + dx,
        pad.1 - 13.0 + dy,
        16.0,
        26.0,
        2.0,
        Rgba::alpha(10, 16, 24, (120.0 - 60.0 * gap) as u8),
    );
    // the arm, from the motor below
    let motor = (pad.0 - 2.0, y1 + 3.0);
    c.line((motor.0, motor.1), (pad.0, pad.1 + 12.0), 2.4, Cap::Round, &Paint::Solid(Rgba::rgb(70, 76, 82)));
    kit::round_rect(c, pad.0 - 8.0, pad.1 - 13.0, 16.0, 26.0, 2.0, Rgba::rgb(104, 72, 52));
    kit::gradient_rect(
        c,
        pad.0 - 7.0,
        pad.1 - 12.0,
        14.0,
        8.0,
        Rgba::alpha(255, 220, 180, 70),
        Rgba::alpha(255, 220, 180, 0),
    );
    for k in 0..6 {
        let y = pad.1 - 10.0 + 4.0 * k as f32;
        c.line((pad.0 - 6.0, y), (pad.0 + 6.0, y + 0.6), 0.5, Cap::Flat, &Paint::Solid(Rgba::alpha(40, 24, 16, 90)));
    }
    kit::text(c, pad.0 - 13.0, pad.1 - 2.0, "PAD", 3.5, 0x26323c, Align::Right);
}

/// The ladder of the frame's peak `I`
fn draw_ladder<const I: usize>(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let level = kit::meter_level(kit::held(cx, I, 20.0).max(0.0), RANGE);
    kit::led_bar(c, 0.0, 0.0, cx.w, cx.h, 14, level, 0.78, 0.94);
}

fn draw_lamp(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    // lit when the driver's iron is within 6 dB of its clipping
    let lit = if kit::held(cx, 0, 4.0) > IRON * 0.5 { 1.0 } else { 0.0 };
    kit::jewel(c, cx.w / 2.0, cx.h / 2.0, 4.4, 0xff3a2a, lit);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("plate", WINDOW.0, WINDOW.1, WINDOW.2, WINDOW.3, &["decay"], draw_plate),
        kit::live("lamp", LAMP.0 - 8.0, LAMP.1 - 8.0, 16.0, 16.0, &[], draw_lamp),
    ];
    controls.push(kit::live("driver", LADDERS[0].0, LADDER_Y, LADDER_W, 3.0, &[], draw_ladder::<0>));
    controls.push(kit::live("return_l", LADDERS[1].0, LADDER_Y, LADDER_W, 3.0, &[], draw_ladder::<1>));
    controls.push(kit::live("return_r", LADDERS[2].0, LADDER_Y, LADDER_W, 3.0, &[], draw_ladder::<2>));
    for (x, key, name, _, unit, step) in KNOBS {
        let mut knob = kit::knob(key, x, KNOB_Y, KNOB, step, name, unit);
        if key == "lowcut" || key == "highcut" {
            knob = knob.log();
        }
        controls.push(knob);
    }
    controls.push(kit::knob(DECAY.1, DECAY.0, KNOB_Y, DIAL, 0.05, "Decay", "s").log());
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
