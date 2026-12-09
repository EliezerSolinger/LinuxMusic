//! Tape echo's rack face: the Elstrand TE-3 "Tapeloop Echo", a loop-of-tape echo of the seventies, 2U. Dark teal baked
//! enamel, cream and amber silk screen, a recessed deck window at the left where the tape loop runs past one record
//! head and three playback heads (their lamps show the heads that are on, the tape's marks move at the tape's speed,
//! the flywheel turns with it), then big dials and aluminium fluted knobs: REPEAT RATE, INTENSITY, RECORD LEVEL, ECHO
//! LEVEL, WOW, FLUTTER, TONE; the tempo-sync selector, an ECHO ONLY / MIX rocker, and at the right the head selector
//! (seven combinations of the three heads) with two LED ladders, the level going on to the tape and the echo leaving.
//!
//! All of it reads the plugin's live frame (the record peak, the echo peak, the reels' turns, the speed, the heads'
//! bits, the tempo lock) or its parameters and fields; nothing on it is for show. With the repeat time locked to the
//! tempo the REPEAT RATE knob does nothing (the SYNC lamp in the deck says so).

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "tapeecho";

const PLATE: u32 = 0x1d3a37;
const INK: u32 = 0xeae1c6;
const DIM: u32 = 0xa4ad9c;
const AMBER: u32 = 0xe8892e;

const DIAL: RackKnob = RackKnob::new(KnobKind::Dial, 44, 0x151515, 0xeae1c6);
const BIG: RackKnob = RackKnob::new(KnobKind::Fluted, 38, 0xc9cbcd, 0x1b1b1b);
const MID: RackKnob = RackKnob::new(KnobKind::Fluted, 32, 0xc9cbcd, 0x1b1b1b);
const SMALL: RackKnob = RackKnob::new(KnobKind::Fluted, 26, 0xc9cbcd, 0x1b1b1b);
const SYNC_KNOB: RackKnob = RackKnob::new(KnobKind::Pointer, 30, 0xe6dcc2, 0x1b1b1b);
const HEADS_KNOB: RackKnob = RackKnob::new(KnobKind::Pointer, 46, 0xe6dcc2, 0x1b1b1b);

const ROW_A: f32 = 48.0;
const ROW_B: f32 = 108.0;
/// The knobs: parameter, centre x and y, name, the two end legends, the wheel step, the unit
const KNOBS: [(&str, f32, f32, &str, &str, &str, f64, &str); 7] = [
    ("repeat", 292.0, ROW_A, "REPEAT RATE", "40 MS", "600 MS", 5.0, "ms"),
    ("intensity", 376.0, ROW_A, "INTENSITY", "0", "10", 0.1, ""),
    ("record", 454.0, ROW_A, "RECORD LEVEL", "-12", "+24", 0.5, "dB"),
    ("level", 520.0, ROW_A, "ECHO LEVEL", "-60", "+6", 0.5, "dB"),
    ("wow", 292.0, ROW_B, "WOW", "0", "10", 0.01, ""),
    ("flutter", 346.0, ROW_B, "FLUTTER", "0", "10", 0.01, ""),
    ("tone", 400.0, ROW_B, "TONE", "DARK", "BRIGHT", 0.1, ""),
];
const SYNC: (f32, f32) = (470.0, ROW_B);
const SYNC_KEYS: [&str; 8] =
    ["free", "half", "quarter", "quarter_triplet", "dotted_eighth", "eighth", "eighth_triplet", "sixteenth"];
const SYNC_LEGENDS: [&str; 8] = ["FREE", "1/2", "1/4", "1/4T", "1/8.", "1/8", "1/8T", "1/16"];
const ECHO_ONLY: (f32, f32) = (540.0, ROW_B);
const HEADS: (f32, f32) = (656.0, 84.0);
const HEAD_KEYS: [&str; 7] = ["h1", "h2", "h3", "h12", "h13", "h23", "h123"];
const HEAD_LEGENDS: [&str; 7] = ["1", "2", "3", "1+2", "1+3", "2+3", "1+2+3"];
/// The deck window (its glass), the two ladders
const DECK: (f32, f32, f32, f32) = (20.0, 40.0, 224.0, 88.0);
const BARS: (f32, f32, f32, f32) = (628.0, 9.0, 116.0, 17.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    // the maker and the model
    kit::text_bold(c, 18.0, 7.0, "ELSTRAND", 13.0, INK, Align::Left);
    kit::text(c, 18.0, 25.0, "TE-3  TAPELOOP ECHO", 4.8, AMBER, Align::Left);
    kit::rule(c, (122.0, 13.0), (244.0, 13.0), 0.8, DIM);
    kit::text(c, 244.0, 17.0, "ONE RECORD HEAD  THREE PLAYBACK HEADS", 3.5, DIM, Align::Right);
    // the deck's frame
    kit::window(c, DECK.0, DECK.1, DECK.2, DECK.3, 3.0, 0x0b1311);
    // the knobs' scales and names
    for (_, x, y, name, low, high, _, _) in KNOBS {
        let d = match name {
            "REPEAT RATE" => 44.0,
            "INTENSITY" => 38.0,
            "RECORD LEVEL" | "ECHO LEVEL" => 32.0,
            _ => 26.0,
        };
        let r = d / 2.0 + 5.0;
        kit::scale(c, (x, y), r, 11, 2.2, INK);
        let top = if y < 80.0 { 3.0 } else { y - r - 11.0 };
        kit::text(c, x, top, name, 4.6, INK, Align::Center);
        let low_x = x - r * 0.72;
        let high_x = x + r * 0.72;
        kit::text(c, low_x, y + r * 0.78 + 1.0, low, 3.5, DIM, Align::Center);
        kit::text(c, high_x, y + r * 0.78 + 1.0, high, 3.5, DIM, Align::Center);
    }
    // the tempo-sync selector
    kit::scale(c, SYNC, 20.5, 8, 2.0, INK);
    for (k, label) in SYNC_LEGENDS.iter().enumerate() {
        let p = kit::polar(SYNC, -135.0 + 270.0 / 7.0 * k as f32, 28.5);
        kit::text(c, p.0, p.1 - 1.8, label, 3.5, if k == 0 { INK } else { DIM }, Align::Center);
    }
    kit::text(c, SYNC.0, SYNC.1 + 26.5, "TEMPO SYNC", 3.8, INK, Align::Center);
    // the output rocker
    kit::text(c, ECHO_ONLY.0, ROW_B - 26.0, "OUTPUT", 4.6, INK, Align::Center);
    kit::text(c, ECHO_ONLY.0 + 21.0, ROW_B - 12.0, "ECHO", 3.5, DIM, Align::Left);
    kit::text(c, ECHO_ONLY.0 + 21.0, ROW_B + 8.0, "MIX", 3.5, DIM, Align::Left);
    // the head selector
    kit::scale(c, HEADS, 28.0, 7, 2.4, INK);
    for (k, label) in HEAD_LEGENDS.iter().enumerate() {
        let p = kit::polar(HEADS, -135.0 + 45.0 * k as f32, 39.0 + if k == 6 || k == 0 { 3.0 } else { 0.0 });
        kit::text(c, p.0, p.1 - 2.1, label, 4.2, INK, Align::Center);
    }
    kit::text(c, HEADS.0, HEADS.1 + 37.0, "PLAYBACK HEADS", 4.4, INK, Align::Center);
    // the ladders' legends
    for (y, name) in [(BARS.1, "RECORD"), (BARS.1 + 11.0, "ECHO")] {
        kit::text(c, BARS.0 - 6.0, y - 0.3, name, 3.8, INK, Align::Right);
    }
    for (k, label) in ["-40", "-30", "-20", "-10", "0"].into_iter().enumerate() {
        kit::text(c, BARS.0 + 4.0 + (BARS.2 - 8.0) * k as f32 / 4.0, BARS.1 + 20.0, label, 3.5, DIM, Align::Center);
    }
    // a divider between the controls and the heads' section, and the plaque
    kit::rule(c, (580.0, 8.0), (580.0, 132.0), 0.6, DIM);
    kit::rule(c, (258.0, 8.0), (258.0, 132.0), 0.6, DIM);
    kit::round_rect(c, 706.0, 114.0, 44.0, 18.0, 2.0, Rgba::rgb(160, 164, 158));
    kit::round_rect(c, 706.8, 114.8, 42.4, 16.4, 1.6, Rgba::rgb(196, 199, 192));
    kit::text(c, 729.0, 117.0, "SER. NO.", 3.5, 0x2a2e2a, Align::Center);
    kit::text(c, 729.0, 123.0, "74-0312", 4.2, 0x2a2e2a, Align::Center);
    kit::screw(c, 710.0, 118.0, 1.4, 35.0);
    kit::screw(c, 745.0, 128.0, 1.4, 110.0);
}

// ---- the deck --------------------------------------------------------------------------------------------------

/// The loop's geometry: its corners' radius, the box (x, y of the top-left, width, height); the perimeter is 420,
/// four times the 105 the tape's marks are apart (a turn of the frame's reels is half a second of tape, 105 of them)
const R: f32 = 14.0;
const LOOP: (f32, f32, f32, f32) = (22.0, 28.0, 176.0, 46.0);
const PERIMETER: f32 = 420.0;
const HEAD_X: [f32; 4] = [52.0, 94.0, 136.0, 178.0];
const HEAD_NAMES: [&str; 4] = ["REC", "1", "2", "3"];

/// The point on the tape's path `s` along it from the start of the top edge (going clockwise), and the direction
fn along(s: f32) -> (f32, f32) {
    let (x0, y0, w, h) = LOOP;
    let top = w - 2.0 * R;
    let side = h - 2.0 * R;
    let arc = std::f32::consts::FRAC_PI_2 * R;
    let mut s = s.rem_euclid(PERIMETER);
    let corner = |s: f32, cx: f32, cy: f32, start: f32| {
        let a = (start + s / R).to_degrees();
        (cx + R * a.to_radians().cos(), cy + R * a.to_radians().sin())
    };
    if s < top {
        return (x0 + R + s, y0);
    }
    s -= top;
    if s < arc {
        return corner(s, x0 + w - R, y0 + R, -std::f32::consts::FRAC_PI_2);
    }
    s -= arc;
    if s < side {
        return (x0 + w, y0 + R + s);
    }
    s -= side;
    if s < arc {
        return corner(s, x0 + w - R, y0 + h - R, 0.0);
    }
    s -= arc;
    if s < top {
        return (x0 + w - R - s, y0 + h);
    }
    s -= top;
    if s < arc {
        return corner(s, x0 + R, y0 + h - R, std::f32::consts::FRAC_PI_2);
    }
    s -= arc;
    if s < side {
        return (x0, y0 + h - R - s);
    }
    s -= side;
    corner(s, x0 + R, y0 + R, std::f32::consts::PI)
}

/// The deck: the tape loop with its marks moving at the tape's speed, the flywheel turning, the heads with their
/// lamps (the record head's follows the level going to the tape, a playback head's is lit when the select has it
/// on), the guide pins and the lamp for the tempo lock
fn draw_deck(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let turns = cx.live(2, 0.0).rem_euclid(1.0);
    let bits = cx.live(4, 0.0) as u32;
    let locked = cx.live(5, 0.0) > 0.5;
    let record = kit::meter_level(cx.live(0, 0.0), 40.0);
    // the glass: a faint reflection across its upper left
    kit::gradient_rect(c, 0.0, 0.0, cx.w, cx.h, Rgba::alpha(255, 255, 255, 10), Rgba::alpha(255, 255, 255, 0));
    let (x0, y0, w, h) = LOOP;
    // the flywheel: a disc with three cut-outs turning with the tape
    let hub = (x0 + w / 2.0 - 2.0, y0 + h / 2.0);
    c.fill_circle(hub.0 + 0.6, hub.1 + 1.0, 17.5, &Paint::Solid(Rgba::alpha(0, 0, 0, 120)));
    c.fill_circle(
        hub.0,
        hub.1,
        17.0,
        &Paint::Radial {
            cx: hub.0 - 6.0,
            cy: hub.1 - 7.0,
            radius: 28.0,
            stops: vec![(0.0, Rgba::rgb(222, 224, 226)), (0.5, Rgba::rgb(142, 146, 150)), (1.0, Rgba::rgb(58, 60, 64))],
        },
    );
    for k in 0..3 {
        let a = turns * 360.0 + 120.0 * k as f32;
        let p = kit::polar(hub, a, 10.0);
        c.fill_circle(p.0, p.1, 4.4, &Paint::Solid(Rgba::rgb(14, 22, 20)));
    }
    c.fill_circle(hub.0, hub.1, 3.0, &Paint::Solid(Rgba::rgb(40, 42, 46)));
    c.line(hub, kit::polar(hub, turns * 360.0, 15.5), 0.9, Cap::Round, &Paint::Solid(Rgba::alpha(255, 255, 255, 110)));
    // the guide pins at the loop's corners
    for (px, py) in [(x0 + R, y0 + R), (x0 + w - R, y0 + R), (x0 + w - R, y0 + h - R), (x0 + R, y0 + h - R)] {
        c.fill_circle(px, py, 5.5, &Paint::Solid(Rgba::rgb(46, 52, 52)));
        c.fill_circle(px - 0.8, py - 0.9, 3.8, &Paint::Solid(Rgba::rgb(150, 154, 156)));
    }
    // the tape: oxide brown with a bright edge, and its marks (splices) moving along it
    let steps = 140;
    let points: Vec<(f32, f32)> = (0..=steps).map(|k| along(PERIMETER * k as f32 / steps as f32)).collect();
    for (width, color, cap) in [
        (3.2, Rgba::rgb(58, 36, 20), Cap::Round),
        (1.9, Rgba::rgb(128, 84, 46), Cap::Round),
        (0.5, Rgba::alpha(255, 226, 180, 90), Cap::Flat),
    ] {
        for pair in points.windows(2) {
            c.line(pair[0], pair[1], width, cap, &Paint::Solid(color));
        }
    }
    for k in 0..4 {
        let s = turns * 105.0 + 105.0 * k as f32;
        let (a, b) = (along(s - 1.5), along(s + 1.5));
        let mid = (0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let n = (dx.hypot(dy)).max(1e-3);
        let (nx, ny) = (-dy / n * 3.0, dx / n * 3.0);
        c.line(
            (mid.0 - nx, mid.1 - ny),
            (mid.0 + nx, mid.1 + ny),
            1.6,
            Cap::Flat,
            &Paint::Solid(Rgba::rgb(232, 224, 200)),
        );
    }
    // the heads, above the tape at the top edge
    for (k, x) in HEAD_X.iter().enumerate() {
        let (top, lit) = (
            y0 - 17.0,
            if k == 0 {
                record
            } else if bits & (1 << (k - 1)) != 0 {
                1.0
            } else {
                0.0
            },
        );
        c.fill_rect(*x - 6.5 + 0.8, top + 0.8, 13.0, 14.0, Rgba::alpha(0, 0, 0, 120));
        kit::gradient_rect(c, *x - 6.5, top, 13.0, 14.0, Rgba::rgb(188, 192, 196), Rgba::rgb(84, 88, 92));
        c.fill_rect(*x - 6.5, top, 13.0, 1.0, Rgba::alpha(255, 255, 255, 120));
        // (the gap: a dark strip where it touches the tape)
        c.fill_rect(*x - 1.3, top + 14.0, 2.6, 3.0, Rgba::rgb(16, 18, 18));
        let color = if k == 0 { 0xff4a38 } else { AMBER };
        kit::led(c, *x, top + 6.0, 2.3, color, lit);
        kit::text(c, *x, top - 8.5, HEAD_NAMES[k], 3.8, if k == 0 { 0xff8070 } else { INK }, Align::Center);
    }
    // the lamp for the tempo lock
    kit::led(c, cx.w - 14.0, cx.h - 11.0, 2.4, 0x40e070, if locked { 1.0 } else { 0.0 });
    kit::text(c, cx.w - 20.0, cx.h - 13.5, "SYNC", 3.6, if locked { INK } else { DIM }, Align::Right);
}

/// The two ladders: what goes onto the tape, and the echo that leaves, in dBFS from -40 to 0
fn draw_bars(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let record = kit::meter_level(kit::held(cx, 0, 0.6), 40.0);
    let echo = kit::meter_level(kit::held(cx, 1, 0.6), 40.0);
    kit::led_bar(c, 0.0, 0.0, cx.w, 6.0, 18, record, 0.7, 0.9);
    kit::led_bar(c, 0.0, 11.0, cx.w, 6.0, 18, echo, 0.75, 0.95);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("deck", DECK.0, DECK.1, DECK.2, DECK.3, &[], draw_deck),
        kit::live("bars", BARS.0, BARS.1, BARS.2, BARS.3, &[], draw_bars),
    ];
    for (key, x, y, name, _, _, step, unit) in KNOBS {
        let knob = match key {
            "repeat" => DIAL,
            "intensity" => BIG,
            "record" | "level" => MID,
            _ => SMALL,
        };
        let control = kit::knob(key, x, y, knob, step, name, unit);
        controls.push(if key == "repeat" { control.log() } else { control });
    }
    controls.push(kit::knob("sync", SYNC.0, SYNC.1, SYNC_KNOB, 1.0, "Sync", "").choices(&SYNC_KEYS));
    controls.push(kit::switch("echoonly", ECHO_ONLY.0, ECHO_ONLY.1, SwitchKind::Rocker, 0xffb020, "Echo only"));
    controls.push(kit::knob("heads", HEADS.0, HEADS.1, HEADS_KNOB, 1.0, "Heads", "").choices(&HEAD_KEYS));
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
