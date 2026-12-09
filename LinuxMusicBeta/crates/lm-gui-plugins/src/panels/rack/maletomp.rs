//! Maletomp's rack face: the 19" rack version of a handmade tube vari-mu compressor by Lisciel Franco (Brazil), 2U.
//! A pale champagne metal plate with a fine sparkle, every legend a strip of embossed label-maker tape (a glossy
//! black strip, raised white capitals), black screws; at the left two chrome toggles (BYP, PWR), then one big lit VU
//! in a black bakelite bezel with a green pilot lamp, the maker's name and "Maletomp" in a brush script, three black
//! fluted knobs (LEFT and RIGHT, the two sides' input gain, and the one COMP of both) and, at the right, a
//! chicken-head selector of the four compression modes (OFF, SP, HD, SM, SF).
//!
//! The look is of the photo of the real unit; what is the program's is the drawing of it. The VU reads the live
//! frame's gain reduction (dB, the shared control voltage) with a VU's movement: the needle rests at 0 VU, at the
//! right, and falls to the left as the reduction grows (20 dB at the scale's start). The selector is the `mode`
//! field (its positions fall on the knob's 270 degrees, OFF at the left end). PWR is the rack's own power switch
//! ([`crate::rack_power`]): drawn here as a switch fixed on, its centre is [`POWER`].

use std::sync::LazyLock;

use crate::analogwidgets;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "maletomp";

const PLATE: u32 = 0xd9c9a6;
const BYP: (f32, f32) = (36.0, 40.0);
/// The centre of the PWR toggle (the rack's power switch)
pub const POWER: (f32, f32) = (36.0, 100.0);
/// The VU: its bezel, and the paper inside it
const BEZEL: (f32, f32, f32, f32) = (68.0, 4.0, 198.0, 132.0);
const VU: (f32, f32, f32, f32) = (82.0, 17.0, 170.0, 96.0);
const LAMP: (f32, f32) = (76.0, 11.0);
const KNOB: RackKnob = RackKnob::new(KnobKind::Ribbed, 38, 0x17171a, 0xd8d6cc);
const KNOBS: [(f32, &str, &str, f64); 3] =
    [(334.0, "left", "LEFT", 0.5), (434.0, "comp", "COMP", 0.1), (534.0, "right", "RIGHT", 0.5)];
const KNOB_Y: f32 = 96.0;
const SELECTOR: (f32, f32) = (672.0, 72.0);
const SELECTOR_KNOB: RackKnob = RackKnob::new(KnobKind::ChickenHead, 50, 0x141416, 0xf0efe8);
const MODES: [&str; 5] = ["off", "sp", "hd", "sm", "sf"];
const MODE_LEGENDS: [&str; 5] = ["OFF", "SP", "HD", "SM", "SF"];

/// A strip of label-maker tape: glossy black, raised white capitals; `x` is its centre, `y` its top
fn tape(c: &mut Canvas, x: f32, y: f32, s: &str) {
    let size = 4.6;
    let w = kit::text_width(s, size) + 7.0;
    let h = size + 4.6;
    kit::round_rect(c, x - w / 2.0 + 0.4, y + 0.9, w, h, 1.2, Rgba::alpha(0, 0, 0, 70));
    kit::round_rect(c, x - w / 2.0, y, w, h, 1.2, Rgba::rgb(14, 14, 15));
    kit::gradient_rect(
        c,
        x - w / 2.0 + 0.8,
        y + 0.6,
        w - 1.6,
        h * 0.42,
        Rgba::alpha(255, 255, 255, 40),
        Rgba::alpha(255, 255, 255, 4),
    );
    kit::text(c, x + 0.4, y + 2.5 + 0.6, s, size, 0x000000, Align::Center);
    kit::text(c, x, y + 2.5, s, size, 0xf4f2ea, Align::Center);
}

fn black_screw(c: &mut Canvas, x: f32, y: f32, slot: f32) {
    let r = 3.2;
    c.fill_circle(x + 0.5, y + 0.9, r + 0.5, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
    c.fill_circle(
        x,
        y,
        r,
        &Paint::Radial {
            cx: x - r * 0.4,
            cy: y - r * 0.5,
            radius: r * 1.8,
            stops: vec![(0.0, Rgba::rgb(92, 92, 94)), (0.5, Rgba::rgb(30, 30, 31)), (1.0, Rgba::rgb(8, 8, 9))],
        },
    );
    let (p, q) = (kit::polar((x, y), slot, r * 0.8), kit::polar((x, y), slot + 180.0, r * 0.8));
    c.line(p, q, 0.9, Cap::Flat, &Paint::Solid(Rgba::rgb(4, 4, 4)));
}

fn cross_screw(c: &mut Canvas, x: f32, y: f32, r: f32) {
    c.fill_circle(
        x,
        y,
        r,
        &Paint::Radial {
            cx: x - r * 0.4,
            cy: y - r * 0.5,
            radius: r * 1.8,
            stops: vec![(0.0, Rgba::rgb(210, 212, 214)), (0.5, Rgba::rgb(140, 143, 147)), (1.0, Rgba::rgb(60, 62, 66))],
        },
    );
    for a in [20.0, 110.0] {
        c.line(
            kit::polar((x, y), a, r * 0.75),
            kit::polar((x, y), a + 180.0, r * 0.75),
            0.8,
            Cap::Flat,
            &Paint::Solid(Rgba::rgb(30, 31, 33)),
        );
    }
}

/// A Catmull-Rom curve through `pts`, sheared and scaled into the plate, in a heavy brush stroke
fn brush(c: &mut Canvas, origin: (f32, f32), scale: f32, pts: &[(f32, f32)], width: f32, ink: Rgba) {
    let at = |p: (f32, f32)| (origin.0 + (p.0 - 0.40 * (p.1 - 20.0)) * scale, origin.1 + p.1 * scale);
    let n = pts.len();
    let get = |i: isize| pts[i.clamp(0, n as isize - 1) as usize];
    let mut last = at(pts[0]);
    for i in 0..n as isize - 1 {
        let (p0, p1, p2, p3) = (get(i - 1), get(i), get(i + 1), get(i + 2));
        for k in 1..=8 {
            let t = k as f32 / 8.0;
            let f = |a: f32, b: f32, cc: f32, d: f32| {
                0.5 * (2.0 * b
                    + (-a + cc) * t
                    + (2.0 * a - 5.0 * b + 4.0 * cc - d) * t * t
                    + (-a + 3.0 * b - 3.0 * cc + d) * t * t * t)
            };
            let q = at((f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1)));
            // a brush: heavier on the way down than on the way up
            let w = if q.1 > last.1 { width * 1.15 } else { width * 0.75 };
            c.line(last, q, w, Cap::Round, &Paint::Solid(ink));
            last = q;
        }
    }
}

/// "Maletomp" in a heavy cursive brush script: each letter a few strokes on a grid 20 high (baseline at 20)
fn script(c: &mut Canvas, origin: (f32, f32), scale: f32) {
    type Pts = &'static [(f32, f32)];
    let letters: [(&[Pts], f32); 8] = [
        // M
        (
            &[&[
                (0.0, 20.0),
                (1.0, 6.0),
                (2.5, 1.0),
                (4.5, 4.0),
                (5.5, 14.0),
                (6.0, 4.0),
                (8.0, 0.5),
                (10.0, 4.0),
                (10.5, 20.0),
                (12.5, 19.0),
            ]],
            14.0,
        ),
        // a
        (
            &[&[
                (8.0, 11.0),
                (4.5, 9.5),
                (2.0, 12.5),
                (1.5, 17.0),
                (3.5, 20.0),
                (6.5, 18.5),
                (8.5, 10.5),
                (8.5, 17.5),
                (9.5, 20.0),
                (12.0, 18.5),
            ]],
            12.5,
        ),
        // l
        (
            &[&[
                (0.0, 19.0),
                (2.5, 11.0),
                (5.5, 1.0),
                (6.5, -2.0),
                (5.5, 1.5),
                (3.5, 9.0),
                (2.5, 16.0),
                (4.5, 20.0),
                (8.0, 18.5),
            ]],
            9.5,
        ),
        // e
        (
            &[&[
                (1.5, 14.5),
                (6.0, 12.5),
                (7.5, 10.5),
                (5.0, 9.5),
                (2.0, 11.5),
                (1.0, 16.0),
                (3.0, 20.0),
                (6.5, 19.5),
                (9.0, 17.0),
            ]],
            10.5,
        ),
        // t
        (
            &[
                &[(3.5, 2.0), (3.0, 12.0), (3.0, 17.0), (4.5, 20.0), (7.5, 18.5)],
                &[(0.0, 10.5), (4.0, 9.5), (8.0, 9.0)],
            ],
            10.0,
        ),
        // o
        (
            &[&[
                (5.0, 10.0),
                (2.0, 12.5),
                (1.0, 17.0),
                (3.5, 20.0),
                (6.5, 18.0),
                (7.5, 13.5),
                (5.0, 10.0),
                (8.0, 10.5),
                (11.0, 9.0),
            ]],
            12.5,
        ),
        // m
        (
            &[&[
                (0.0, 11.0),
                (1.0, 20.0),
                (1.5, 11.0),
                (3.5, 9.0),
                (5.0, 13.0),
                (5.5, 20.0),
                (6.0, 11.5),
                (8.0, 9.0),
                (10.0, 13.0),
                (10.5, 20.0),
                (13.0, 18.5),
            ]],
            14.5,
        ),
        // p
        (
            &[
                &[(1.5, 9.0), (1.0, 18.0), (-0.5, 27.0)],
                &[(0.5, 13.0), (3.5, 9.0), (7.5, 10.0), (8.5, 14.5), (6.5, 19.0), (2.5, 18.5)],
            ],
            12.0,
        ),
    ];
    let ink = Rgba::rgb(14, 13, 12);
    let mut x = 0.0;
    for (strokes, advance) in letters {
        for pts in strokes {
            let shifted: Vec<(f32, f32)> = pts.iter().map(|p| (p.0 + x, p.1)).collect();
            brush(c, origin, scale, &shifted, 4.3, ink);
        }
        x += advance;
    }
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Anodized });
    // the fine sparkle of the metal: tiny bright and dark grains
    for k in 0..2600u32 {
        let (x, y) = (kit::noise(k * 2 + 401) * cx.w, kit::noise(k * 2 + 402) * cx.h);
        let bright = kit::noise(k + 903) > 0.45;
        let tone = if bright { Rgba::alpha(255, 252, 236, 120) } else { Rgba::alpha(120, 100, 60, 46) };
        c.fill_circle(x, y, 0.35 + kit::noise(k + 57) * 0.35, &Paint::Solid(tone));
    }
    // the screws: black, one by each corner (inboard of the rack's holes), one at the top and one at the bottom
    for (k, (x, y)) in [(18.0, 10.0), (742.0, 10.0), (18.0, 130.0), (742.0, 130.0), (380.0, 7.0), (380.0, 133.0)]
        .into_iter()
        .enumerate()
    {
        black_screw(c, x, y, 20.0 + 47.0 * k as f32);
    }
    // the toggles' tapes, and PWR's toggle (fixed on: the rack's own switch lights over it)
    tape(c, BYP.0, 6.0, "BYP");
    tape(c, POWER.0, 66.0, "PWR");
    c.fill_circle(POWER.0 + 0.5, POWER.1 + 0.8, 7.6, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
    let hex: Vec<(f32, f32)> = (0..6).map(|k| kit::polar(POWER, k as f32 * 60.0 + 30.0, 7.4)).collect();
    c.fill_polygon(
        &hex,
        &Paint::Radial {
            cx: POWER.0 - 2.8,
            cy: POWER.1 - 3.5,
            radius: 12.6,
            stops: vec![(0.0, Rgba::rgb(240, 242, 244)), (0.4, Rgba::rgb(170, 174, 178)), (1.0, Rgba::rgb(60, 62, 66))],
        },
    );
    c.fill_circle(POWER.0, POWER.1, 4.2, &Paint::Solid(Rgba::rgb(40, 41, 44)));
    analogwidgets::draw_toggle(c, POWER, true);
    // the VU's bezel: black bakelite, its lower corners ribbed, two cross-head screws and the zero-adjust screw
    kit::round_rect(c, BEZEL.0 + 1.0, BEZEL.1 + 2.0, BEZEL.2, BEZEL.3, 7.0, Rgba::alpha(0, 0, 0, 90));
    kit::round_rect(c, BEZEL.0, BEZEL.1, BEZEL.2, BEZEL.3, 7.0, Rgba::rgb(16, 16, 17));
    kit::gradient_rect(
        c,
        BEZEL.0 + 5.0,
        BEZEL.1 + 1.0,
        BEZEL.2 - 10.0,
        7.0,
        Rgba::alpha(255, 255, 255, 34),
        Rgba::alpha(255, 255, 255, 0),
    );
    for k in 0..7 {
        let d = 4.0 + k as f32 * 2.4;
        for x in [BEZEL.0 + 5.0 + d, BEZEL.0 + BEZEL.2 - 5.0 - d] {
            c.line(
                (x, BEZEL.1 + BEZEL.3 - 3.0),
                (x, BEZEL.1 + BEZEL.3 - 11.0),
                0.8,
                Cap::Flat,
                &Paint::Solid(Rgba::alpha(255, 255, 255, 22)),
            );
        }
    }
    kit::window(c, VU.0, VU.1, VU.2, VU.3, 2.0, 0x000000);
    cross_screw(c, BEZEL.0 + 11.0, BEZEL.1 + BEZEL.3 - 11.0, 3.3);
    cross_screw(c, BEZEL.0 + BEZEL.2 - 11.0, BEZEL.1 + BEZEL.3 - 11.0, 3.3);
    cross_screw(c, BEZEL.0 + BEZEL.2 / 2.0, BEZEL.1 + BEZEL.3 - 10.0, 2.4);
    // the maker and the name
    tape(c, 311.0, 8.0, "LISCIEL");
    script(c, (300.0, 15.0), 2.6);
    // the knobs' tapes
    for (x, _, name, _) in KNOBS {
        tape(c, x, 121.0, name);
    }
    // the selector's tapes in an arc and its ticks
    for (k, name) in MODE_LEGENDS.iter().enumerate() {
        let p = kit::polar(SELECTOR, -135.0 + 67.5 * k as f32, 40.0);
        tape(c, p.0, p.1 - 5.0, name);
    }
    kit::scale(c, SELECTOR, 27.0, 5, 2.6, 0x1c1c1c);
    tape(c, SELECTOR.0, 124.0, "MODE");
}

/// The needle: 0 VU with no reduction, to the left as the gain goes down (20 dB at the scale's start); a second small
/// scale, 0 to 100, under it
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let deflection = |frame: &[f32]| {
        let reduction = frame.first().copied().filter(|g| g.is_finite() && *g > 0.0).unwrap_or(0.0);
        0.71 * (1.0 - (reduction / 20.0).clamp(0.0, 1.0))
    };
    let history: Vec<(f32, f32)> =
        cx.history.iter().map(|(age, frame)| (*age, deflection(frame))).chain([(0.0, deflection(cx.frame))]).collect();
    let at = if cx.history.is_empty() { deflection(cx.frame) } else { analogwidgets::vu_ballistics(&history) };
    kit::vu(c, 0.0, 0.0, cx.w, cx.h, at, 0xe6d9a2, "VU", 1.0);
    // the second scale: 0, 50 and 100 along a short line low on the paper
    let (x0, x1, y) = (cx.w * 0.3, cx.w * 0.7, cx.h * 0.84);
    let ink = 0x1a1814;
    kit::rule(c, (x0, y), (x1, y), 0.7, ink);
    for k in 0..=10 {
        let x = x0 + (x1 - x0) * k as f32 / 10.0;
        let long = k % 5 == 0;
        c.line((x, y), (x, y + if long { 3.2 } else { 2.0 }), 0.7, Cap::Flat, &Paint::Solid(Rgba::hex(ink)));
    }
    for (x, label) in [(x0, "0"), ((x0 + x1) / 2.0, "50"), (x1, "100")] {
        kit::text(c, x, y + 4.4, label, 3.5, ink, Align::Center);
    }
}

/// The green pilot lamp at the bezel's corner: lit while the unit is in the rack
fn draw_lamp(c: &mut Canvas, _cx: &SurfaceCx<'_>) {
    kit::led(c, 5.0, 5.0, 2.8, 0x40e070, 1.0);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("meter", VU.0, VU.1, VU.2, VU.3, &[], draw_meter),
        kit::live("lamp", LAMP.0 - 5.0, LAMP.1 - 5.0, 10.0, 10.0, &[], draw_lamp),
        kit::switch("bypass", BYP.0, BYP.1, SwitchKind::Lever, 0x000000, "Bypass"),
    ];
    for (x, key, name, step) in KNOBS {
        let unit = if key == "comp" { "" } else { "dB" };
        controls.push(kit::knob(key, x, KNOB_Y, KNOB, step, name, unit));
    }
    controls.push(kit::knob("mode", SELECTOR.0, SELECTOR.1, SELECTOR_KNOB, 1.0, "Mode", "").choices(&MODES));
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
