//! Slew Distortion's rack face: a two-band distortion unit of the seventies, a boutique maker's, 2U. Orange baked
//! enamel with black silk screen, black bakelite pointer knobs, chrome lever, a jewel pilot lamp and a lit
//! moving-coil meter.
//!
//! The quick controls only (the unit has 56 parameters: its whole panel opens from the rack). Each band has its
//! shape selector (an amber window names the shape), drive, slew up, slew down, output and mix; then the multiband
//! and DC switches, the split frequency and the oversampling. Bias, warp, crush, the envelope and the slew link stay
//! in the whole panel. The meter reads the output's peaks of the live frame (the highest of the four), 0 VU being
//! the desk's (a peak of 0.126, -18 dBFS), with a VU's movement; the jewel lamp glows with the input's peaks.

use std::sync::LazyLock;

use crate::analogwidgets;
use crate::raster::{Canvas, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "slewdistortion";

const PLATE: u32 = 0xd9692a;
const INK: u32 = 0x1c120b;
const BODY: u32 = 0x1a1411;
const MARK: u32 = 0xf2e8cc;

/// The shapes' keys (the order of the plugin's list) and the names in the window
const SHAPES: [(&str, &str); 10] = [
    ("hard-clip", "HARD CLIP"),
    ("tanh", "TANH"),
    ("fast-soft-clip-1", "FAST SOFT CLIP 1"),
    ("fast-soft-clip-2", "FAST SOFT CLIP 2"),
    ("sinusoidal", "SINUSOIDAL"),
    ("foldback", "FOLDBACK"),
    ("full-rectify", "FULL RECTIFY"),
    ("half-rectify", "HALF RECTIFY"),
    ("smooth-rectify", "SMOOTH RECTIFY"),
    ("bitcrush", "BITCRUSH"),
];
const SHAPE_KEYS: [&str; 10] = [
    "hard-clip",
    "tanh",
    "fast-soft-clip-1",
    "fast-soft-clip-2",
    "sinusoidal",
    "foldback",
    "full-rectify",
    "half-rectify",
    "smooth-rectify",
    "bitcrush",
];

/// One band's row: its y, its keys and its name
struct Row {
    y: f32,
    name: &'static str,
    shape: &'static str,
    drive: &'static str,
    up: &'static str,
    down: &'static str,
    out: &'static str,
    mix: &'static str,
}

const ROWS: [Row; 2] = [
    Row { y: 36.0, name: "BAND 1", shape: "type1", drive: "drive1", up: "slewUp1", down: "slewDown1", out: "outVol1", mix: "mix1" },
    Row { y: 98.0, name: "BAND 2", shape: "type2", drive: "drive2", up: "slewUp2", down: "slewDown2", out: "outVol2", mix: "mix2" },
];
/// The knobs' columns: shape, drive, slew up, slew down, output, mix
const COLS: [f32; 6] = [236.0, 296.0, 354.0, 410.0, 466.0, 522.0];
const WINDOW: (f32, f32) = (120.0, 92.0);
const VU: (f32, f32, f32, f32) = (574.0, 14.0, 116.0, 50.0);
const LAMP: (f32, f32) = (722.0, 32.0);
const GLOBAL_Y: f32 = 110.0;

fn knob_of(d: u8) -> RackKnob {
    RackKnob::new(KnobKind::Pointer, d, BODY, MARK)
}

/// A knob's ring, its two end legends and its name under it
fn dial(c: &mut Canvas, x: f32, y: f32, d: f32, ticks: u32, ends: Option<(&str, &str)>, name: &str) {
    let r = d / 2.0 + 4.0;
    kit::scale(c, (x, y), r, ticks, 2.4, INK);
    if let Some((lo, hi)) = ends {
        kit::text(c, x - r * 0.72 - 3.0, y + r * 0.72 + 2.0, lo, 3.6, INK, Align::Center);
        kit::text(c, x + r * 0.72 + 3.0, y + r * 0.72 + 2.0, hi, 3.6, INK, Align::Center);
    }
    kit::text(c, x, y + r + 4.0, name, 4.5, INK, Align::Center);
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    // the maker's block at the left
    kit::text_bold(c, 18.0, 14.0, "PYRAL", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 34.0), (92.0, 34.0), 1.0, INK);
    kit::text_bold(c, 18.0, 44.0, "SLEW-2", 10.0, INK, Align::Left);
    kit::text(c, 18.0, 60.0, "SLEW", 4.6, INK, Align::Left);
    kit::text(c, 18.0, 68.0, "DISTORTION", 4.6, INK, Align::Left);
    kit::text(c, 18.0, 78.0, "TWO BAND", 4.0, INK, Align::Left);
    kit::vent(c, 18.0, 104.0, 74.0, 14.0, 6);
    kit::rule(c, (106.0, 12.0), (106.0, 128.0), 0.7, INK);
    // the bands' rows: a name over the shape window, a "SHAPE" legend over its knob
    for row in &ROWS {
        kit::text_bold(c, WINDOW.0, row.y - 20.0, row.name, 5.0, INK, Align::Left);
        kit::window(c, WINDOW.0, row.y - 9.0, WINDOW.1, 18.0, 2.0, 0x120a04);
        dial(c, COLS[0], row.y, 28.0, 10, None, "SHAPE");
        dial(c, COLS[1], row.y, 36.0, 11, Some(("-24", "+24")), "DRIVE");
        dial(c, COLS[2], row.y, 28.0, 11, Some(("-96", "+6")), "SLEW UP");
        dial(c, COLS[3], row.y, 28.0, 11, Some(("-96", "+6")), "SLEW DOWN");
        dial(c, COLS[4], row.y, 28.0, 11, Some(("-24", "+24")), "OUTPUT");
        dial(c, COLS[5], row.y, 28.0, 11, Some(("0", "100")), "MIX");
    }
    kit::rule(c, (122.0, 67.0), (544.0, 67.0), 0.5, 0xa5481a);
    kit::rule(c, (552.0, 12.0), (552.0, 128.0), 0.7, INK);
    // the meter in its bezel, the lamp
    kit::round_rect(c, VU.0 - 6.0, VU.1 - 6.0, VU.2 + 12.0, VU.3 + 12.0, 3.0, Rgba::hex(0x14100d));
    kit::window(c, VU.0, VU.1, VU.2, VU.3, 1.5, 0x000000);
    kit::text(c, VU.0 + VU.2 / 2.0, VU.1 + VU.3 + 9.0, "OUTPUT LEVEL", 4.2, INK, Align::Center);
    kit::text(c, LAMP.0, LAMP.1 + 15.0, "SIGNAL", 4.2, INK, Align::Center);
    // the global section
    kit::rule(c, (562.0, 84.0), (744.0, 84.0), 0.5, 0xa5481a);
    kit::text(c, 580.0, GLOBAL_Y + 21.0, "MULTIBAND", 4.0, INK, Align::Center);
    kit::text(c, 624.0, GLOBAL_Y + 21.0, "DC BLOCK", 4.0, INK, Align::Center);
    dial(c, 668.0, GLOBAL_Y, 24.0, 11, Some(("100", "20K")), "SPLIT");
    dial(c, 716.0, GLOBAL_Y, 24.0, 6, Some(("1X", "32X")), "OVERSAMPLE");
    kit::screw(c, 753.0, 9.0, 1.7, 30.0);
    kit::screw(c, 753.0, 131.0, 1.7, 115.0);
}

/// The shape selected, as the window names it
fn shape_name(key: &str) -> &'static str {
    SHAPES.iter().find(|(k, _)| *k == key).map_or("HARD CLIP", |(_, n)| n)
}

fn draw_shape(c: &mut Canvas, cx: &SurfaceCx<'_>, field: &str) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Amber);
    let value = (cx.field)(field);
    kit::lcd_text(c, cx.w / 2.0, cx.h / 2.0 - 2.5, shape_name(value.as_text().unwrap_or("hard-clip")), 5.0, Glass::Amber, Align::Center);
}

fn draw_shape_1(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_shape(c, cx, "type1");
}

fn draw_shape_2(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_shape(c, cx, "type2");
}

/// A readout that also redraws when the choice fields change
fn reading(mut control: Control, fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = fields;
    }
    control
}

/// The loudest of the four output peaks (frame 4 to 7) as a meter's deflection: 0 VU at the desk's level, a peak of 0.126
fn deflection(frame: &[f32]) -> f32 {
    let peak = (4..8).map(|i| frame.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0)).fold(0.0, f32::max);
    (0.71 * peak / 0.126).clamp(0.0, 1.05)
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let history: Vec<(f32, f32)> =
        cx.history.iter().map(|(age, frame)| (*age, deflection(frame))).chain([(0.0, deflection(cx.frame))]).collect();
    let at = if cx.history.is_empty() { deflection(cx.frame) } else { analogwidgets::vu_ballistics(&history) };
    kit::vu(c, 0.0, 0.0, cx.w, cx.h, at, 0xeadcaa, "PEAK", 1.0);
}

/// The lamp: it glows with the input's four peaks (frame 0 to 3), the drive included
fn draw_lamp(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let peak = (0..4).map(|i| kit::held(cx, i, 1.5)).fold(0.0, f32::max);
    kit::jewel(c, cx.w / 2.0, cx.h / 2.0, 8.0, 0xff3a1c, kit::meter_level(peak, 40.0));
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        reading(kit::readout("shape1", WINDOW.0, ROWS[0].y - 9.0, WINDOW.1, 18.0, &[], draw_shape_1), &["type1"]),
        reading(kit::readout("shape2", WINDOW.0, ROWS[1].y - 9.0, WINDOW.1, 18.0, &[], draw_shape_2), &["type2"]),
        kit::live("meter", VU.0, VU.1, VU.2, VU.3, &[], draw_meter),
        kit::live("lamp", LAMP.0 - 14.0, LAMP.1 - 14.0, 28.0, 28.0, &[], draw_lamp),
    ];
    for (n, row) in ROWS.iter().enumerate() {
        let shape = if n == 0 { "Shape 1" } else { "Shape 2" };
        controls.extend([
            kit::knob(row.shape, COLS[0], row.y, knob_of(28), 1.0, shape, "").choices(&SHAPE_KEYS),
            kit::knob(row.drive, COLS[1], row.y, knob_of(36), 0.5, "Drive", "dB"),
            kit::knob(row.up, COLS[2], row.y, knob_of(28), 1.0, "Slew up", "dB"),
            kit::knob(row.down, COLS[3], row.y, knob_of(28), 1.0, "Slew down", "dB"),
            kit::knob(row.out, COLS[4], row.y, knob_of(28), 0.5, "Output", "dB"),
            kit::knob(row.mix, COLS[5], row.y, knob_of(28), 0.01, "Mix", ""),
        ]);
    }
    controls.extend([
        kit::switch("multiband", 580.0, GLOBAL_Y, SwitchKind::Lever, 0xffb020, "Multiband"),
        kit::switch("dcRemove", 624.0, GLOBAL_Y, SwitchKind::Rocker, 0xff4030, "DC removal"),
        kit::knob("split", 668.0, GLOBAL_Y, knob_of(24), 20.0, "Split", "Hz").log(),
        kit::knob("oversample", 716.0, GLOBAL_Y, knob_of(24), 1.0, "Oversample", ""),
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
