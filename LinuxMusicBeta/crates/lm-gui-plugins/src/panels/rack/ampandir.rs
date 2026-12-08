//! Amp & IR's rack face: a guitar preamp of the late seventies, 2U. Black wrinkle-paint plate, cream pointer
//! knobs, a red pilot lamp. Its brand is an invented one, CORVANE, its model the GP-2.
//!
//! Amp & IR has two parameters, the input and the output gain, and both are on the face as the two big knobs; the
//! amp model and the impulse response are files chosen in the full panel. Between the knobs two jewel lamps tell
//! what the signal path holds: the amp model's and the cabinet's, lit when a file is loaded. The unit has no live
//! frame, so no meter. The power lamp and the jack are only drawn (a rack effect has no switch of its own).

use std::sync::LazyLock;

use crate::raster::{Canvas, Paint, Rgba};
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "ampandir";

const INK: u32 = 0xe9e3d0;
const DIM: u32 = 0x9a968a;
const RED: u32 = 0xe42a1c;
const CREAM: u32 = 0xeadfbf;
const BIG: f32 = 50.0;
const KNOB_Y: f32 = 68.0;
const IN_X: f32 = 226.0;
const OUT_X: f32 = 534.0;
/// The lamps' surface: x, y, width, height
const LAMPS: (f32, f32, f32, f32) = (290.0, 44.0, 180.0, 36.0);

fn knob_of() -> RackKnob {
    RackKnob::new(KnobKind::Pointer, BIG as u8, CREAM, 0x1a1a18)
}

/// A knob's printed ring (-24 to +24 dB, the zero at the top) and its legends
fn dial(c: &mut Canvas, x: f32, name: &str) {
    let r = BIG / 2.0 + 7.0;
    kit::scale(c, (x, KNOB_Y), r, 11, 3.4, INK);
    kit::text(c, x - r * 0.72 - 4.0, KNOB_Y + r * 0.72 + 6.0, "-24", 4.0, DIM, Align::Center);
    kit::text(c, x + r * 0.72 + 4.0, KNOB_Y + r * 0.72 + 6.0, "+24", 4.0, DIM, Align::Center);
    kit::text(c, x, KNOB_Y - r - 8.0, "0", 4.0, DIM, Align::Center);
    kit::text_bold(c, x, KNOB_Y + r + 9.0, name, 6.0, INK, Align::Center);
    kit::text(c, x, KNOB_Y + r + 19.0, "DB", 3.6, DIM, Align::Center);
}

/// A quarter-inch jack seen from the front: nut, hole and ring
fn jack(c: &mut Canvas, x: f32, y: f32) {
    c.fill_circle(x, y, 10.5, &Paint::Solid(Rgba::alpha(0, 0, 0, 150)));
    c.fill_circle(
        x,
        y,
        9.0,
        &Paint::Radial {
            cx: x - 3.0,
            cy: y - 4.0,
            radius: 16.0,
            stops: vec![(0.0, Rgba::rgb(222, 224, 226)), (0.6, Rgba::rgb(138, 141, 146)), (1.0, Rgba::rgb(60, 62, 66))],
        },
    );
    c.fill_circle(x, y, 5.2, &Paint::Solid(Rgba::rgb(14, 14, 15)));
    c.fill_circle(x, y, 3.0, &Paint::Solid(Rgba::rgb(46, 47, 50)));
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x151515, finish: Finish::Wrinkle });
    // the maker's block
    kit::text_bold(c, 18.0, 16.0, "CORVANE", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 36.0), (106.0, 36.0), 1.0, RED);
    kit::text(c, 18.0, 41.0, "ELECTRONICS", 4.4, DIM, Align::Left);
    kit::text_bold(c, 18.0, 62.0, "GP-2", 11.0, INK, Align::Left);
    kit::text(c, 18.0, 79.0, "GUITAR PREAMP", 5.0, INK, Align::Left);
    kit::text(c, 18.0, 87.0, "AMP MODEL + CAB IR", 3.8, DIM, Align::Left);
    jack(c, 36.0, 116.0);
    kit::text(c, 54.0, 111.0, "HI-Z", 4.0, INK, Align::Left);
    kit::text(c, 54.0, 118.0, "INPUT", 4.0, DIM, Align::Left);
    kit::rule(c, (156.0, 14.0), (156.0, 126.0), 0.6, 0x3a3a38);
    // the two gain knobs
    dial(c, IN_X, "INPUT");
    dial(c, OUT_X, "OUTPUT");
    // the signal path between them: a framed group with its two lamps
    let (lx, ly, lw, _) = LAMPS;
    kit::rule(c, (lx, 12.0), (lx + lw / 2.0 - 36.0, 12.0), 0.9, DIM);
    kit::rule(c, (lx + lw / 2.0 + 36.0, 12.0), (lx + lw, 12.0), 0.9, DIM);
    kit::text(c, lx + lw / 2.0, 9.5, "SIGNAL PATH", 4.6, INK, Align::Center);
    for (x, name, sub) in [(lx + 36.0, "AMP MODEL", "NAM"), (lx + lw - 36.0, "CABINET", "IR")] {
        kit::text(c, x, ly + 29.0, name, 4.6, INK, Align::Center);
        kit::text(c, x, ly + 36.0, sub, 3.8, DIM, Align::Center);
    }
    // an arrow from the amp to the cabinet, with a legend
    let y = ly + 14.0;
    kit::rule(c, (lx + 56.0, y), (lx + lw - 58.0, y), 0.9, DIM);
    c.fill_polygon(
        &[(lx + lw - 56.0, y), (lx + lw - 63.0, y - 3.0), (lx + lw - 63.0, y + 3.0)],
        &Paint::Solid(Rgba::hex(DIM)),
    );
    kit::text(c, lx + lw / 2.0, y - 8.0, "SIGNAL", 3.6, DIM, Align::Center);
    kit::rule(c, (lx, 120.0), (lx + lw, 120.0), 0.6, 0x3a3a38);
    kit::text(c, lx + lw / 2.0, 124.0, "NEURAL AMP MODEL  /  CABINET IMPULSE", 3.8, DIM, Align::Center);
    // the right: power lamp, vents and a serial plate
    kit::rule(c, (588.0, 14.0), (588.0, 126.0), 0.6, 0x3a3a38);
    kit::jewel(c, 628.0, 38.0, 6.0, RED, 1.0);
    kit::text(c, 628.0, 52.0, "POWER", 4.4, INK, Align::Center);
    kit::vent(c, 606.0, 70.0, 104.0, 16.0, 11);
    kit::vent(c, 606.0, 92.0, 104.0, 16.0, 11);
    kit::round_rect(c, 700.0, 14.0, 44.0, 24.0, 2.0, Rgba::hex(0x9c9a92));
    kit::text(c, 722.0, 18.0, "MODEL GP-2", 3.6, 0x1a1a1a, Align::Center);
    kit::text(c, 722.0, 25.0, "S/N 02931", 4.0, 0x1a1a1a, Align::Center);
    kit::screw(c, 705.0, 33.0, 1.3, 50.0);
    kit::screw(c, 739.0, 33.0, 1.3, 120.0);
    kit::text(c, 728.0, 122.0, "MADE IN U.S.A.", 3.6, DIM, Align::Center);
}

/// The two lamps: the amp model's and the cabinet's, lit when its field holds a file
fn draw_lamps(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for (x, field) in [(36.0, "nam"), (cx.w - 36.0, "ir")] {
        let on = !(cx.field)(field).is_null();
        kit::jewel(c, x, 14.0, 7.5, RED, if on { 1.0 } else { 0.0 });
    }
}

/// A readout that also redraws when the fields change
fn reading(mut control: Control, fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = fields;
    }
    control
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![kit::backdrop(760.0, 140.0, draw_face)];
    controls.push(reading(kit::readout("lamps", LAMPS.0, LAMPS.1, LAMPS.2, 28.0, &[], draw_lamps), &["nam", "ir"]));
    controls.push(kit::knob("input", IN_X, KNOB_Y, knob_of(), 0.5, "Input", "dB"));
    controls.push(kit::knob("output", OUT_X, KNOB_Y, knob_of(), 0.5, "Output", "dB"));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: 0x151515,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
