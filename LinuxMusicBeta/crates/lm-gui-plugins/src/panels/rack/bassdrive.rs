//! Bass Drive's rack face: "GRAVELTON BD-3 Tri-Band Bass Drive", the rack version of a bass-pedal maker's overdrive,
//! of the late nineties or the early two-thousands, 4U. Diamond plate (the raised-lozenge aluminium of bus floors and
//! road cases) with the legends on dark screen-printed panels held by rivets, as road-case gear does it; knurled
//! aluminium and black rubber knobs, rotary type selectors printed round, square lit push buttons, a bat toggle.
//! Three rows, one per band (an activity ladder from the live frame: each band's level after its shaper, then
//! drive, type, tone, level, solo, mute), the crossover and output knobs, the blend, and the low tight switch and
//! amount with a gain reduction ladder of its own (the frame's fourth value). Every control of the unit is on it.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "bassdrive";

const PLATE: u32 = 0xb7bbc0;
const PANEL: u32 = 0x1c1e21;
/// The screen-printed legends: warm white, and a dimmer one for the small print
const INK: u32 = 0xf1ead2;
const DIM: u32 = 0xa9a48f;
const AMBER: u32 = 0xffb21c;
const RED: u32 = 0xe03a2a;

const ALU: RackKnob = RackKnob::new(KnobKind::Knurled, 38, 0xc9ccd0, 0x14161a);
const ALU_BIG: RackKnob = RackKnob::new(KnobKind::Knurled, 44, 0xc9ccd0, 0x14161a);
const ALU_SMALL: RackKnob = RackKnob::new(KnobKind::Knurled, 32, 0xc9ccd0, 0x14161a);
const RUBBER: RackKnob = RackKnob::new(KnobKind::SoftTouch, 30, 0x232427, 0xffb21c);
const TYPE: RackKnob = RackKnob::new(KnobKind::Stepped, 26, 0xd2d4d6, 0xf1ead2).steps(4);

/// The band rows: top of the panel, name, the range's legend, the four legends of the type selector
const ROW_TOP: [f32; 3] = [16.0, 98.0, 180.0];
const ROW_H: f32 = 76.0;
const ROW_X: f32 = 158.0;
const ROW_W: f32 = 402.0;
const NAMES: [(&str, &str); 3] = [("LOW", "BAND 1"), ("MID", "BAND 2"), ("HIGH", "BAND 3")];
const DRIVE_X: f32 = 270.0;
const TYPE_X: f32 = 336.0;
const TONE_X: f32 = 398.0;
const LEVEL_X: f32 = 460.0;
const SOLO_X: f32 = 508.0;
const MUTE_X: f32 = 540.0;
const TYPE_PARAMS: [&str; 3] = ["type1", "type2", "type3"];
const TYPE_KEYS: [&str; 4] = ["clean", "tube", "transistor", "fuzz"];
const DRIVE_PARAMS: [&str; 3] = ["drive1", "drive2", "drive3"];
const TONE_PARAMS: [&str; 3] = ["tone1", "tone2", "tone3"];
const LEVEL_PARAMS: [&str; 3] = ["level1", "level2", "level3"];
const SOLO_PARAMS: [&str; 3] = ["solo1", "solo2", "solo3"];
const MUTE_PARAMS: [&str; 3] = ["mute1", "mute2", "mute3"];

const SIDE_X: f32 = 570.0;
const SIDE_W: f32 = 176.0;
/// The globals' knobs: crossover low and high, output; blend; low tight amount
const XO: [(f32, &str, &str); 3] =
    [(602.0, "LOW", "lowSplit"), (660.0, "HIGH", "highSplit"), (718.0, "OUTPUT", "output")];
const KNOB_Y: f32 = 70.0;
const BLEND: (f32, f32) = (606.0, 148.0);
const TIGHT_SWITCH: (f32, f32) = (668.0, 148.0);
const TIGHT_AMOUNT: (f32, f32) = (718.0, 148.0);
const TIGHT_METER: (f32, f32, f32, f32) = (592.0, 214.0, 132.0, 9.0);
/// The ladder's full length: the dB the low tight takes down
const TIGHT_RANGE: f32 = 12.0;
const ACTIVITY: [(f32, f32, f32, f32); 3] = [
    (166.0, ROW_TOP[0] + 48.0, 64.0, 7.0),
    (166.0, ROW_TOP[1] + 48.0, 64.0, 7.0),
    (166.0, ROW_TOP[2] + 48.0, 64.0, 7.0),
];

fn ink(a: u8) -> Rgba {
    Rgba::alpha(0xf1, 0xea, 0xd2, a)
}

/// A rivet: a domed head with a bright spot, its shadow under it
fn rivet(c: &mut Canvas, x: f32, y: f32) {
    c.fill_circle(x + 0.5, y + 0.8, 2.4, &Paint::Solid(Rgba::alpha(0, 0, 0, 110)));
    c.fill_circle(
        x,
        y,
        2.1,
        &Paint::Radial {
            cx: x - 0.7,
            cy: y - 0.8,
            radius: 3.4,
            stops: vec![
                (0.0, Rgba::rgb(238, 240, 242)),
                (0.55, Rgba::rgb(150, 154, 160)),
                (1.0, Rgba::rgb(64, 67, 72)),
            ],
        },
    );
}

/// A screen-printed panel riveted to the diamond plate: a dark enamel plate with a bevel and a rivet in each corner
fn panel(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    // the shadow it throws on the raised pattern
    kit::round_rect(c, x + 1.5, y + 2.5, w, h, 4.0, Rgba::alpha(0, 0, 0, 120));
    kit::round_rect(c, x, y, w, h, 4.0, Rgba::rgb(0x6b, 0x6e, 0x73));
    kit::round_rect(c, x + 1.0, y + 1.0, w - 2.0, h - 2.0, 3.2, Rgba::hex(PANEL));
    kit::gradient_rect(
        c,
        x + 2.0,
        y + 2.0,
        w - 4.0,
        h * 0.35,
        Rgba::alpha(255, 255, 255, 12),
        Rgba::alpha(255, 255, 255, 0),
    );
    for (rx, ry) in [(x + 6.0, y + 6.0), (x + w - 6.0, y + 6.0), (x + 6.0, y + h - 6.0), (x + w - 6.0, y + h - 6.0)] {
        rivet(c, rx, ry);
    }
}

/// The four types round a selector at `(x, y)`: the legends sit between the detents' ticks and the neighbours
fn type_legends(c: &mut Canvas, x: f32, y: f32) {
    for (a, word) in [(-135.0f32, "CLEAN"), (-45.0, "TUBE"), (45.0, "TRANS"), (135.0, "FUZZ")] {
        let (px, py) = kit::polar((x, y), a, 22.0);
        let align = if a < 0.0 { Align::Right } else { Align::Left };
        let dx = if a < 0.0 { 2.0 } else { -2.0 };
        kit::text(c, px + dx, py - 2.0, word, 4.2, INK, align);
    }
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::DiamondPlate });

    // the name panel
    panel(c, 14.0, 16.0, 136.0, 240.0);
    kit::text_bold(c, 82.0, 32.0, "GRAVELTON", 12.0, INK, Align::Center);
    kit::rule(c, (28.0, 52.0), (136.0, 52.0), 0.8, AMBER);
    kit::text_bold(c, 82.0, 62.0, "BD-3", 24.0, AMBER, Align::Center);
    kit::text(c, 82.0, 94.0, "TRI-BAND", 5.0, INK, Align::Center);
    kit::text(c, 82.0, 103.0, "BASS DRIVE", 5.0, INK, Align::Center);
    kit::text(c, 82.0, 120.0, "CLEAN LOW END", 4.2, DIM, Align::Center);
    kit::text(c, 82.0, 128.0, "DIRTY MIDS AND TOP", 4.2, DIM, Align::Center);
    kit::rule(c, (28.0, 142.0), (136.0, 142.0), 0.6, DIM);
    // the signal path, as a sketch: three bands out of the splitter into the mixer
    for (i, (name, _)) in NAMES.iter().enumerate() {
        let y = 156.0 + i as f32 * 16.0;
        kit::text(c, 30.0, y, name, 4.2, INK, Align::Left);
        c.line((52.0, y + 2.5), (96.0, y + 2.5), 0.9, crate::raster::Cap::Flat, &Paint::Solid(ink(150)));
        c.fill_polygon(&[(96.0, y), (104.0, y + 2.5), (96.0, y + 5.0)], &Paint::Solid(ink(150)));
        c.line((104.0, y + 2.5), (110.0, y + 2.5), 0.9, crate::raster::Cap::Flat, &Paint::Solid(ink(150)));
    }
    c.line((110.0, 158.5), (110.0, 190.5), 0.9, crate::raster::Cap::Flat, &Paint::Solid(ink(150)));
    c.line((110.0, 174.5), (126.0, 174.5), 0.9, crate::raster::Cap::Flat, &Paint::Solid(ink(150)));
    kit::text(c, 82.0, 202.0, "24 DB/OCT SPLIT", 4.2, DIM, Align::Center);
    kit::text(c, 82.0, 210.0, "8X OVERSAMPLED", 4.2, DIM, Align::Center);
    kit::vent(c, 30.0, 226.0, 104.0, 16.0, 7);
    kit::text(c, 82.0, 246.0, "SER. 9714-0326", 4.2, DIM, Align::Center);

    // the three band rows
    for (b, top) in ROW_TOP.into_iter().enumerate() {
        panel(c, ROW_X, top, ROW_W, ROW_H);
        let cy = top + 38.0;
        kit::text_bold(c, 166.0, top + 12.0, NAMES[b].0, 11.0, AMBER, Align::Left);
        kit::text(c, 166.0, top + 29.0, NAMES[b].1, 4.2, INK, Align::Left);
        kit::text(c, 166.0, top + 38.0, "ACTIVITY", 4.2, DIM, Align::Left);
        // the activity ladder's window
        kit::window(c, 163.0, top + 45.0, 70.0, 13.0, 2.0, 0x07080a);
        // drive
        kit::scale(c, (DRIVE_X, cy), 24.0, 11, 2.4, INK);
        kit::text(c, DRIVE_X, top + 3.0, "DRIVE", 4.6, INK, Align::Center);
        kit::text(c, DRIVE_X - 24.0, cy + 17.0, "0", 4.2, DIM, Align::Center);
        kit::text(c, DRIVE_X + 24.0, cy + 17.0, "40", 4.2, DIM, Align::Center);
        // type
        kit::text(c, TYPE_X, top + 3.0, "TYPE", 4.6, INK, Align::Center);
        type_legends(c, TYPE_X, cy);
        // tone
        kit::scale(c, (TONE_X, cy), 19.5, 9, 2.2, INK);
        kit::text(c, TONE_X, top + 7.0, "TONE", 4.6, INK, Align::Center);
        kit::text(c, TONE_X - 19.0, cy + 17.0, "DARK", 4.2, DIM, Align::Center);
        kit::text(c, TONE_X + 19.0, cy + 17.0, "BRIGHT", 4.2, DIM, Align::Center);
        // level
        kit::scale(c, (LEVEL_X, cy), 19.5, 9, 2.2, INK);
        kit::text(c, LEVEL_X, top + 7.0, "LEVEL", 4.6, INK, Align::Center);
        kit::text(c, LEVEL_X - 19.0, cy + 17.0, "-24", 4.2, DIM, Align::Center);
        kit::text(c, LEVEL_X + 19.0, cy + 17.0, "+12", 4.2, DIM, Align::Center);
        // solo and mute
        kit::text(c, SOLO_X, top + 7.0, "SOLO", 4.2, INK, Align::Center);
        kit::text(c, MUTE_X, top + 7.0, "MUTE", 4.2, INK, Align::Center);
        kit::rule(c, (SOLO_X - 14.0, top + 62.0), (MUTE_X + 14.0, top + 62.0), 0.6, DIM);
        kit::text(c, (SOLO_X + MUTE_X) / 2.0, top + 64.0, "MONITOR", 4.2, DIM, Align::Center);
    }

    // the side panel
    panel(c, SIDE_X, 16.0, SIDE_W, 240.0);
    kit::text(c, SIDE_X + 88.0, 24.0, "CROSSOVER", 4.6, AMBER, Align::Center);
    kit::rule(c, (582.0, 34.0), (680.0, 34.0), 0.7, AMBER);
    kit::text(c, 718.0, 24.0, "MASTER", 4.6, AMBER, Align::Center);
    kit::rule(c, (700.0, 34.0), (736.0, 34.0), 0.7, AMBER);
    for (x, name, _) in XO {
        kit::scale(c, (x, KNOB_Y), 20.5, 9, 2.2, INK);
        kit::text(c, x, 40.0, name, 4.2, INK, Align::Center);
    }
    kit::text(c, XO[0].0 - 14.0, KNOB_Y + 19.0, "50", 4.2, DIM, Align::Center);
    kit::text(c, XO[0].0 + 14.0, KNOB_Y + 19.0, "400", 4.2, DIM, Align::Center);
    kit::text(c, XO[1].0 - 14.0, KNOB_Y + 19.0, "0.5K", 4.2, DIM, Align::Center);
    kit::text(c, XO[1].0 + 14.0, KNOB_Y + 19.0, "5K", 4.2, DIM, Align::Center);
    kit::text(c, XO[2].0 - 14.0, KNOB_Y + 19.0, "-24", 4.2, DIM, Align::Center);
    kit::text(c, XO[2].0 + 14.0, KNOB_Y + 19.0, "+12", 4.2, DIM, Align::Center);
    kit::text(c, 631.0, KNOB_Y + 27.0, "SPLIT HZ", 4.2, DIM, Align::Center);
    kit::rule(c, (578.0, 106.0), (738.0, 106.0), 0.5, DIM);
    // blend
    kit::scale(c, BLEND, 26.0, 11, 2.6, INK);
    kit::text(c, BLEND.0, 110.0, "BLEND", 4.6, INK, Align::Center);
    kit::text(c, BLEND.0 - 20.0, BLEND.1 + 24.0, "DRY", 4.2, DIM, Align::Center);
    kit::text(c, BLEND.0 + 20.0, BLEND.1 + 24.0, "WET", 4.2, DIM, Align::Center);
    // low tight
    kit::text(c, 693.0, 110.0, "LOW TIGHT", 4.6, INK, Align::Center);
    kit::text(c, TIGHT_SWITCH.0, TIGHT_SWITCH.1 - 28.0, "", 4.2, DIM, Align::Center);
    kit::text(c, TIGHT_SWITCH.0, TIGHT_SWITCH.1 + 24.0, "MONO + COMP", 4.2, DIM, Align::Center);
    kit::scale(c, TIGHT_AMOUNT, 19.5, 9, 2.2, INK);
    kit::text(c, TIGHT_AMOUNT.0, TIGHT_AMOUNT.1 + 24.0, "AMOUNT", 4.2, DIM, Align::Center);
    kit::rule(c, (578.0, 190.0), (738.0, 190.0), 0.5, DIM);
    // the ladder of what low tight takes down
    kit::text(c, SIDE_X + 88.0, 196.0, "LOW TIGHT GAIN REDUCTION  DB", 4.2, INK, Align::Center);
    kit::window(c, TIGHT_METER.0 - 4.0, TIGHT_METER.1 - 4.0, TIGHT_METER.2 + 8.0, TIGHT_METER.3 + 8.0, 2.0, 0x07080a);
    for (k, label) in ["0", "3", "6", "9", "12"].into_iter().enumerate() {
        let x = TIGHT_METER.0 + TIGHT_METER.2 * k as f32 / 4.0;
        kit::text(c, x, TIGHT_METER.1 + 16.0, label, 4.2, DIM, Align::Center);
    }
    kit::text(c, SIDE_X + 88.0, 244.0, "ROAD-READY", 4.2, DIM, Align::Center);
}

/// A band's activity: its level after its shaper, on a ladder of LEDs over 40 dB
fn ladder(c: &mut Canvas, cx: &SurfaceCx<'_>, band: usize) {
    let level = kit::meter_level(cx.live(band, 0.0), 40.0);
    kit::led_bar(c, 0.0, 0.0, cx.w, cx.h, 10, level, 0.7, 0.95);
}

fn activity_low(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    ladder(c, cx, 0);
}

fn activity_mid(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    ladder(c, cx, 1);
}

fn activity_high(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    ladder(c, cx, 2);
}

/// What the low tight is taking down now, in decibels over [`TIGHT_RANGE`]
fn draw_tight(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let gain = cx.live(3, 1.0).clamp(1e-4, 1.0);
    let down = -20.0 * gain.log10();
    kit::led_bar(c, 0.0, 0.0, cx.w, cx.h, 16, (down / TIGHT_RANGE).clamp(0.0, 1.0), 0.0, 0.0);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![kit::backdrop(760.0, 280.0, draw_face)];
    let draws: [crate::spec::SurfDrawFn; 3] = [activity_low, activity_mid, activity_high];
    for (b, draw) in draws.into_iter().enumerate() {
        let (x, y, w, h) = ACTIVITY[b];
        controls.push(kit::live(["activity1", "activity2", "activity3"][b], x, y, w, h, &[], draw));
    }
    let (x, y, w, h) = TIGHT_METER;
    controls.push(kit::live("tightmeter", x, y, w, h, &[], draw_tight));
    for (b, top) in ROW_TOP.into_iter().enumerate() {
        let cy = top + 38.0;
        controls.push(kit::knob(DRIVE_PARAMS[b], DRIVE_X, cy, ALU, 0.5, "Drive", "dB"));
        controls.push(kit::knob(TYPE_PARAMS[b], TYPE_X, cy, TYPE, 1.0, "Type", "").choices(&TYPE_KEYS));
        controls.push(kit::knob(TONE_PARAMS[b], TONE_X, cy, RUBBER, 2.0, "Tone", "%"));
        controls.push(kit::knob(LEVEL_PARAMS[b], LEVEL_X, cy, RUBBER, 0.5, "Level", "dB"));
        controls.push(kit::switch(SOLO_PARAMS[b], SOLO_X, cy - 2.0, SwitchKind::SquareButton, AMBER, "Solo"));
        controls.push(kit::switch(MUTE_PARAMS[b], MUTE_X, cy - 2.0, SwitchKind::SquareButton, RED, "Mute"));
    }
    controls.push(kit::knob("lowSplit", XO[0].0, KNOB_Y, ALU_SMALL, 2.0, "Low split", "Hz").log());
    controls.push(kit::knob("highSplit", XO[1].0, KNOB_Y, ALU_SMALL, 20.0, "High split", "Hz").log());
    controls.push(kit::knob("output", XO[2].0, KNOB_Y, ALU_SMALL, 0.5, "Output", "dB"));
    controls.push(kit::knob("blend", BLEND.0, BLEND.1, ALU_BIG, 1.0, "Blend", "%"));
    controls.push(kit::switch("lowTight", TIGHT_SWITCH.0, TIGHT_SWITCH.1, SwitchKind::BatToggle, AMBER, "Low tight"));
    controls.push(kit::knob("tightAmount", TIGHT_AMOUNT.0, TIGHT_AMOUNT.1, RUBBER, 1.0, "Tight amount", "%"));
    controls.extend(kit::low_latency(132.0, 104.0, kit::SwitchKind::MiniToggle, INK, false));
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
