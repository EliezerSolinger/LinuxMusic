//! Graphic equalizer's rack face: "TARNOW GQ-31", a 31-band third-octave graphic equalizer of the late seventies,
//! 2U. Silver anodized plate, a black recessed field with the 31 faders (real draggable sliders of the kit:
//! `kit::slider_surface`), ribbed black knobs, lit push buttons, and a small LED ladder for the level in and out (the
//! plugin's live frame: the peak of each side at the input and at the output). All its controls are on the face:
//! the 62 faders (the left channel's and the right's: the face shows the one the EDIT button names, or both when LINK
//! is on), INPUT, HPF, RANGE (the scale's legend follows it) and EQ IN.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SliderCap, SwitchKind};
use crate::raster::Canvas;
use crate::spec::{Control, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "graphiceq";

const INK: u32 = 0x1c1d20;
const DIM: u32 = 0x4a4d52;
const RED: u32 = 0xc4322b;
/// Legends on the black field
const PALE: u32 = 0xc9ccd0;
const FAINT: u32 = 0x6d7176;
const PLATE: u32 = 0xaeb2b5;
const CAP: u32 = 0x8d9196;

const NAMES: [&str; 31] = [
    "20", "25", "31", "40", "50", "63", "80", "100", "125", "160", "200", "250", "315", "400", "500", "630", "800",
    "1K", "1K25", "1K6", "2K", "2K5", "3K15", "4K", "5K", "6K3", "8K", "10K", "12K5", "16K", "20K",
];
const LEFT: [&str; 31] = [
    "l20", "l25", "l31", "l40", "l50", "l63", "l80", "l100", "l125", "l160", "l200", "l250", "l315", "l400", "l500",
    "l630", "l800", "l1000", "l1250", "l1600", "l2000", "l2500", "l3150", "l4000", "l5000", "l6300", "l8000", "l10000",
    "l12500", "l16000", "l20000",
];
const RIGHT: [&str; 31] = [
    "r20", "r25", "r31", "r40", "r50", "r63", "r80", "r100", "r125", "r160", "r200", "r250", "r315", "r400", "r500",
    "r630", "r800", "r1000", "r1250", "r1600", "r2000", "r2500", "r3150", "r4000", "r5000", "r6300", "r8000", "r10000",
    "r12500", "r16000", "r20000",
];

/// The black field's window
const FIELD: (f32, f32, f32, f32) = (196.0, 14.0, 556.0, 104.0);
/// The sliders' boxes: the first one's left edge, the pitch, the box (width, top, height)
const FIRST_X: f32 = 216.0;
const PITCH: f32 = 16.67;
const BOX: (f32, f32, f32) = (15.0, 19.0, 94.0);
/// The cap's centre travels from the top of the box over this to as far over its bottom
const PAD: f32 = 8.0;
const KNOB_Y: f32 = 80.0;
const BUTTON_Y: f32 = 114.0;
const BUTTONS: [(f32, &str); 5] =
    [(24.0, "EQ IN"), (62.0, "HPF"), (100.0, "+-6 DB"), (138.0, "LINK"), (176.0, "EDIT R")];
const METER: (f32, f32, f32, f32) = (142.0, 58.0, 42.0, 38.0);

/// The height of a slider position (-12 to +12 dB on the plate's scale, over the plate) in the plate's pixels
fn level_y(position: f32) -> f32 {
    BOX.1 + PAD + (1.0 - (position + 12.0) / 24.0) * (BOX.2 - 2.0 * PAD)
}

fn band_x(k: usize) -> f32 {
    FIRST_X + k as f32 * PITCH + BOX.0 / 2.0
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Anodized });
    // the maker, with a red stripe
    kit::text_bold(c, 14.0, 10.0, "TARNOW", 13.0, INK, Align::Left);
    kit::rule(c, (14.0, 28.0), (150.0, 28.0), 1.4, RED);
    kit::text(c, 14.0, 34.0, "GRAPHIC EQUALIZER", 4.8, INK, Align::Left);
    kit::text(c, 14.0, 43.0, "MODEL GQ-31  31 BANDS", 3.8, DIM, Align::Left);
    // the knobs' scales and legends
    for (x, d, name, low, high) in [(40.0, 34.0, "INPUT DB", "-12", "+12"), (104.0, 28.0, "HIGH PASS HZ", "20", "200")]
    {
        kit::scale(c, (x, KNOB_Y), d / 2.0 + 5.0, 11, 2.4, INK);
        kit::text(c, x, 52.0, name, 4.6, INK, Align::Center);
        kit::text(c, x - d / 2.0 - 3.0, KNOB_Y + d / 2.0 + 1.0, low, 3.6, DIM, Align::Center);
        kit::text(c, x + d / 2.0 + 3.0, KNOB_Y + d / 2.0 + 1.0, high, 3.6, DIM, Align::Center);
    }
    // the meters' window and legends
    kit::window(c, METER.0 - 4.0, METER.1 - 4.0, METER.2 + 8.0, METER.3 + 8.0, 2.0, 0x0b0c0d);
    kit::text(c, METER.0 + 10.0, 47.0, "IN", 3.8, INK, Align::Center);
    kit::text(c, METER.0 + 32.0, 47.0, "OUT", 3.8, INK, Align::Center);
    for (x, name) in BUTTONS {
        kit::text(c, x, BUTTON_Y + 12.5, name, 3.8, INK, Align::Center);
    }
    // the field: its window, its grid, the legends of the bands
    kit::window(c, FIELD.0, FIELD.1, FIELD.2, FIELD.3, 3.0, 0x0e0f11);
    let (left, right) = (FIRST_X - 2.0, FIRST_X + 30.0 * PITCH + BOX.0 + 2.0);
    for step in -4..=4 {
        let position = step as f32 * 3.0;
        let y = level_y(position);
        let (color, width) = if step == 0 {
            (0x8a8e93, 1.0)
        } else if step % 2 == 0 {
            (0x383b3f, 0.6)
        } else {
            (0x25272a, 0.5)
        };
        kit::rule(c, (left, y), (right, y), width, color);
    }
    // a faint vertical line behind each slot, and the legend of its band under the field in two staggered rows
    for k in 0..31 {
        let x = band_x(k);
        let y = if k % 2 == 0 { 121.0 } else { 127.0 };
        kit::text(c, x, y, NAMES[k], 3.6, INK, Align::Center);
    }
    kit::text(c, 204.0, 124.0, "HZ", 3.6, DIM, Align::Center);
    kit::text(c, 744.0, 124.0, "HZ", 3.6, DIM, Align::Center);
    kit::text(c, 474.0, 3.0, "31-BAND THIRD-OCTAVE", 4.0, DIM, Align::Center);
    // a little engraved plate
    kit::screw(c, 188.0, 8.0, 2.4, 0.4);
    kit::screw(c, 188.0, 132.0, 2.4, 1.9);
    kit::screw(c, 758.0, 8.0, 2.4, 1.2);
    kit::screw(c, 758.0, 132.0, 2.4, 0.1);
}

/// The scale's numbers in the gutters of the field: +-12 DB or, with RANGE, +-6 DB
fn draw_scale(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let six = (cx.param)("range") >= 0.5;
    for step in -2..=2 {
        let position = step as f32 * 6.0;
        let shown = if six { position / 2.0 } else { position };
        let text = if shown > 0.0 { format!("+{shown:.0}") } else { format!("{shown:.0}") };
        let y = level_y(position) - FIELD.1 - 1.8;
        kit::text(c, 10.0, y, &text, 3.6, PALE, Align::Center);
        kit::text(c, cx.w - 10.0, y, &text, 3.6, PALE, Align::Center);
    }
    kit::text(c, 10.0, 6.0, "DB", 3.5, FAINT, Align::Center);
    kit::text(c, cx.w - 10.0, 6.0, "DB", 3.5, FAINT, Align::Center);
}

/// Which side the faders show and edit: LEFT, RIGHT, or both (LINK)
fn draw_channel(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let linked = (cx.param)("link") >= 0.5;
    let right = (cx.param)("ch") >= 0.5 && !linked;
    kit::led(c, 8.0, 6.0, 2.6, 0xff4030, if linked || !right { 1.0 } else { 0.0 });
    kit::text(c, 14.0, 3.5, if linked { "LEFT + RIGHT" } else { "LEFT" }, 3.8, DIM, Align::Left);
    kit::led(c, 96.0, 6.0, 2.6, 0xff4030, if right { 1.0 } else { 0.0 });
    kit::text(c, 102.0, 3.5, "RIGHT", 3.8, DIM, Align::Left);
}

/// The level in and out on four ladders of LEDs: left and right at the input, left and right at the output; 0 VU is
/// -18 dBFS, 48 dB of range
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for (k, x) in [0.0, 9.0, 24.0, 33.0].into_iter().enumerate() {
        let level = kit::meter_level(kit::held(cx, k, 0.8), 48.0);
        kit::led_bar(c, x, 0.0, 6.0, cx.h, 10, level, 0.7, 0.95);
    }
}

/// The key a fader of band `band` is on now: the left channel's, or the right's when the faders are on it
fn key_of(cx: &SurfaceCx<'_>, band: usize) -> &'static str {
    if (cx.param)("ch") >= 0.5 && (cx.param)("link") < 0.5 { RIGHT[band] } else { LEFT[band] }
}

fn fader_draw(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let band = cx.tag as usize;
    kit::draw_slider(c, cx.w, cx.h, cx.unit(key_of(cx, band)) as f32, SliderCap::Bar, CAP);
}

/// A drag moves the fader's key (and with LINK on, both channels' keys: the sound reads the left's, the right's stay
/// in step for when LINK is turned off)
fn fader_drag(cx: &SurfaceCx<'_>, _: usize, _: f32, y: f32) -> Vec<(&'static str, f64)> {
    let band = cx.tag as usize;
    let key = key_of(cx, band);
    let v = kit::slider_value_at(cx, key, y);
    if (cx.param)("link") >= 0.5 { vec![(LEFT[band], v), (RIGHT[band], v)] } else { vec![(key, v)] }
}

fn faders() -> Vec<Control> {
    (0..31)
        .map(|k| {
            let reads: &'static [&'static str] = Box::leak(vec![LEFT[k], RIGHT[k], "link", "ch"].into_boxed_slice());
            kit::slider_surface(
                LEFT[k],
                reads,
                FIRST_X + k as f32 * PITCH,
                BOX.1,
                BOX.0,
                BOX.2,
                k as u32,
                fader_draw,
                fader_drag,
                "Band",
            )
        })
        .collect()
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::readout("scale", FIELD.0 + 2.0, FIELD.1 + 2.0, FIELD.2 - 4.0, FIELD.3 - 4.0, &["range"], draw_scale),
        kit::readout("channel", FIELD.0, 2.0, 300.0, 10.0, &["link", "ch"], draw_channel),
        kit::live("meter", METER.0, METER.1, METER.2, METER.3, &[], draw_meter),
        kit::knob("input", 40.0, KNOB_Y, RackKnob::new(KnobKind::Ribbed, 34, 0x1a1b1d, 0xe8e8e2), 0.5, "Input", "dB"),
        kit::knob(
            "hpf",
            104.0,
            KNOB_Y,
            RackKnob::new(KnobKind::Ribbed, 28, 0x1a1b1d, 0xe8e8e2),
            1.0,
            "High pass",
            "Hz",
        )
        .log(),
    ];
    controls.extend(faders());
    controls.extend([
        kit::switch("eq_in", BUTTONS[0].0, BUTTON_Y, SwitchKind::LitButton, 0x40d060, "EQ in"),
        kit::switch("hpf_on", BUTTONS[1].0, BUTTON_Y, SwitchKind::LitButton, 0xffb020, "High pass"),
        kit::switch("range", BUTTONS[2].0, BUTTON_Y, SwitchKind::LitButton, 0xffb020, "Range"),
        kit::switch("link", BUTTONS[3].0, BUTTON_Y, SwitchKind::LitButton, 0x40a0ff, "Link"),
        kit::switch("ch", BUTTONS[4].0, BUTTON_Y, SwitchKind::LitButton, 0xff5040, "Edit right"),
    ]);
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
