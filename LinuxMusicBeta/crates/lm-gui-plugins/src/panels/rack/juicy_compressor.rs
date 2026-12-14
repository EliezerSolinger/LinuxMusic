//! Juicy Compressor's rack face: a compact unit, 2U of half width. A graphite plate with a VU needle that reads the gain
//! reduction in the program's own dynamics style (0 VU with none, moving to the left as the reduction grows), five
//! knobs in a row (threshold, ratio, gain, attack, release) and the eight types as segmented buttons: four curves
//! (hard, medium, vintage, soft), each normal or with the release held (`/R`, the TCR law).
//!
//! The needle reads the live frame: the compressor's and the limiter's largest reductions (dB, the two values after
//! the peaks). The unit has no sidechain select of its own: the sidechain is a routed input of the track, not a
//! parameter of the plugin.

use std::sync::LazyLock;

use crate::analogwidgets;
use crate::i18n::tr;
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{Bind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "juicy-compressor";

const PLATE: u32 = 0x2a2e35;
const INK: u32 = 0xe4e8ee;
const DIM: u32 = 0x8e98a6;
const ON: u32 = 0x3fd0c8;
const KNOB: RackKnob = RackKnob::new(KnobKind::Skirted, 28, 0x17191d, 0xf2f2ee);

/// The true peak's pills: their size, and their places (left, top)
const PILL: (f32, f32) = (52.0, 14.0);
const PILL_AT: [(f32, f32); 2] = [(268.0, 3.0), (322.0, 3.0)];

/// The meter's window (the bezel's inside), in the face
const METER: (f32, f32, f32, f32) = (12.0, 26.0, 148.0, 84.0);
/// The knobs' centres (a row), and their names' height under them
const KNOBS: [(f32, &str, &str, &str); 5] = [
    (190.0, "thresh", "Threshold", "dB"),
    (230.0, "ratio", "Ratio", ""),
    (270.0, "gain", "Gain", "dB"),
    (310.0, "attack", "Attack", "ms"),
    (350.0, "release", "Release", "ms"),
];
const KNOB_Y: f32 = 46.0;
/// The type's grid: its first cell's left and top, the cell's size and the gap
const GRID: (f32, f32) = (176.0, 90.0);
const CELL: (f32, f32) = (48.0, 17.0);
const GAP: f32 = 4.0;

/// The needle: 0 VU with no reduction, to the left as the reduction grows (20 dB at the scale's start), with the VU's
/// movement over the recent frames
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let deflection = |frame: &[f32]| {
        let red = |i: usize| frame.get(i).copied().filter(|g| g.is_finite() && *g > 0.0).unwrap_or(0.0);
        let reduction = red(4).max(red(5));
        0.71 * (1.0 - (reduction / 20.0).clamp(0.0, 1.0))
    };
    let history: Vec<(f32, f32)> =
        cx.history.iter().map(|(age, frame)| (*age, deflection(frame))).chain([(0.0, deflection(cx.frame))]).collect();
    let at = if cx.history.is_empty() { deflection(cx.frame) } else { analogwidgets::vu_ballistics(&history) };
    kit::vu(c, 0.0, 0.0, cx.w, cx.h, at, 0xe9dfb6, "dB", 1.0);
}

/// The face's plate, its name and the legends of the meter and of the type
fn draw_face(c: &mut Canvas, _: &SurfaceCx<'_>) {
    kit::plate(c, 380.0, 140.0, Plate { color: PLATE, finish: Finish::Brushed });
    kit::text_bold(c, 12.0, 9.0, "JUICY COMPRESSOR", 8.0, INK, Align::Left);
    kit::text(c, 262.0, 9.0, tr("True peak"), 4.4, INK, Align::Right);
    kit::rule(c, (12.0, 19.0), (368.0, 19.0), 0.6, 0x434a54);
    // the meter in its bezel, and its name under it
    let (x, y, w, h) = METER;
    kit::window(c, x - 4.0, y - 4.0, w + 8.0, h + 8.0, 2.0, 0x030405);
    kit::text(c, x + w / 2.0, y + h + 12.0, tr("Gain reduction"), 4.6, INK, Align::Center);
    // the knobs' names, under them
    for (kx, _, name, _) in KNOBS {
        kit::scale(c, (kx, KNOB_Y), 19.0, 11, 2.4, INK);
        kit::text(c, kx, KNOB_Y + 26.0, tr(name), 4.0, INK, Align::Center);
    }
    kit::text(c, GRID.0, GRID.1 - 8.0, tr("Type"), 4.6, DIM, Align::Left);
}

/// Each type's button: a lamp of its curve, and its name (lit while it is the type)
fn cell(c: &mut Canvas, on: bool, label: &str) {
    let (w, h) = CELL;
    let fill = if on { ON } else { 0x1d2126 };
    c.fill_rrect(0.0, 0.0, w, h, 3.0, &Paint::Solid(Rgba::hex(fill)));
    c.stroke_rrect(
        0.5,
        0.5,
        w - 1.0,
        h - 1.0,
        3.0,
        1.0,
        &Paint::Solid(Rgba::hex(if on { 0x9ff2ea } else { 0x4a525c })),
    );
    let ink = if on { 0x0c1a1c } else { INK };
    kit::text_bold(c, w / 2.0, 5.0, label, 5.6, ink, Align::Center);
}

/// The true peak's buttons (`off`, `on`) in the header: a small pill each
fn pill(c: &mut Canvas, on: bool, label: &str) {
    let (w, h) = PILL;
    let fill = if on { ON } else { 0x1d2126 };
    c.fill_rrect(0.0, 0.0, w, h, 3.0, &Paint::Solid(Rgba::hex(fill)));
    c.stroke_rrect(
        0.5,
        0.5,
        w - 1.0,
        h - 1.0,
        3.0,
        1.0,
        &Paint::Solid(Rgba::hex(if on { 0x9ff2ea } else { 0x4a525c })),
    );
    let ink = if on { 0x0c1a1c } else { INK };
    kit::text_bold(c, w / 2.0, 4.0, label, 4.8, ink, Align::Center);
}

fn pill_off(c: &mut Canvas, on: bool) {
    pill(c, on, tr("Off"));
}
fn pill_on(c: &mut Canvas, on: bool) {
    pill(c, on, tr("On"));
}

/// The eight types' buttons: the family's name, with ` /R` for the release held (the plugin's keys are `hard`,
/// `hardr`, ...)
macro_rules! type_cells {
    ($( $fn:ident : $family:literal , $held:literal ; )*) => {
        $(
            fn $fn(c: &mut Canvas, on: bool) {
                let name = tr($family);
                if $held { cell(c, on, &format!("{name} /R")) } else { cell(c, on, name) }
            }
        )*
    };
}
type_cells! {
    cell_hard: "Hard", false;
    cell_hardr: "Hard", true;
    cell_medium: "Medium", false;
    cell_mediumr: "Medium", true;
    cell_vintage: "Vintage", false;
    cell_vintager: "Vintage", true;
    cell_soft: "Soft", false;
    cell_softr: "Soft", true;
}

/// The eight types in the grid: (key, the button's drawing, the column, the row)
const TYPE_CELLS: [(&str, fn(&mut Canvas, bool), usize, usize); 8] = [
    ("hard", cell_hard, 0, 0),
    ("medium", cell_medium, 1, 0),
    ("vintage", cell_vintage, 2, 0),
    ("soft", cell_soft, 3, 0),
    ("hardr", cell_hardr, 0, 1),
    ("mediumr", cell_mediumr, 1, 1),
    ("vintager", cell_vintager, 2, 1),
    ("softr", cell_softr, 3, 1),
];

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(380.0, 140.0, draw_face),
        kit::live("meter", METER.0, METER.1, METER.2, METER.3, &[], draw_meter),
    ];
    for (x, key, name, unit) in KNOBS {
        let step = match key {
            "ratio" => 0.1,
            "thresh" | "gain" => 0.5,
            _ => 1.0,
        };
        let knob = kit::knob(key, x, KNOB_Y, KNOB, step, name, unit);
        controls.push(if key == "ratio" { knob.log() } else { knob });
    }
    for (key, draw, at) in [("off", pill_off as fn(&mut Canvas, bool), PILL_AT[0]), ("on", pill_on, PILL_AT[1])] {
        let id: &'static str = lm_port::intern(&format!("juicy-true-peak-{key}"));
        controls.push(crate::spec::toggle(
            Bind::Choice { field: "truePeak", key },
            id,
            at.0,
            at.1,
            PILL.0,
            PILL.1,
            draw,
            "True peak",
        ));
    }
    for (key, draw, col, row) in TYPE_CELLS {
        let (w, h) = CELL;
        let x = GRID.0 + col as f32 * (w + GAP);
        let y = GRID.1 + row as f32 * (h + GAP);
        let id: &'static str = lm_port::intern(&format!("juicy-type-{key}"));
        controls.push(crate::spec::toggle(Bind::Choice { field: "type", key }, id, x, y, w, h, draw, "Type"));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Half),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rackkit::{Shown, check, preview_shown};

    /// The plugin's parameters: (key, default, min, max)
    fn params() -> Vec<(&'static str, f64, f64, f64)> {
        lm_plugins_effects::juicy_compressor::DESCRIPTOR
            .schema()
            .params
            .iter()
            .map(|p| (p.key, p.def, p.min, p.max))
            .collect()
    }

    /// The face passes the kit's checks with the plugin's parameters, and every one of them is on the face
    #[test]
    fn the_face_is_sound_and_binds_every_parameter() {
        let notes = check(&FACE, ID, &params()).expect("the face's checks");
        assert!(notes.is_empty(), "every parameter on the face: {notes:?}");
    }

    /// The meter reads the reduction of the frame: a picture with a reducing frame differs from one at rest
    #[test]
    fn the_meter_reads_the_reduction() {
        let params = params();
        let of = |key: &str| {
            let p = params.iter().find(|p| p.0 == key).expect("a parameter");
            (p.1, p.2, p.3)
        };
        let frame = [0.9f32, 0.9, 0.8, 0.8, 9.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let rest = preview_shown(&FACE, &of, &Shown::default(), 1.0);
        let reducing = preview_shown(&FACE, &of, &Shown { frame: &frame, ..Shown::default() }, 1.0);
        let differ = (20..120)
            .flat_map(|y| (8..170).map(move |x| (x, y)))
            .filter(|&(x, y)| rest.pixel(x, y) != reducing.pixel(x, y))
            .count();
        assert!(differ > 500, "the needle moves with the reduction: {differ} pixels differ");
    }
}
