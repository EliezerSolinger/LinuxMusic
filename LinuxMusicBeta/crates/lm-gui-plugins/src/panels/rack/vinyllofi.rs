//! Vinyl and Lo-Fi's rack face: a 1970s broadcast record-ageing box, 3U. The inverse of a restoration unit: where a
//! restorer takes the dirt out, this puts it back in, for a turntable's sound. A brushed aluminium plate with black
//! silk screen, in six groups, one per mode (VINYL, LO-FI, GSM, ALIAS, DECIMATOR, SMOOTH), and the mode selector at the
//! top left, its legends round it. A pilot lamp in each group lights when its mode is selected. The rpm dial carries
//! the two platter speeds at its ends (33 and 78). The decimator's sync selector and division are its own tempo
//! selectors. Every parameter and field is on the face; the unit has no live frame, so no meter.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{Control, Kind, PanelSpec, SurfDrawFn, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "vinyllofi";

const PLATE: u32 = 0xb9bdbf;
const INK: u32 = 0x161616;
const LAMP: u32 = 0xe2452e;
const SELECTOR_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 40, 0x1e1e1e, 0xeee4c4).steps(6);
const KNURLED: RackKnob = RackKnob::new(KnobKind::Knurled, 30, 0x1c1c1c, 0xeeeeee);
const SKIRTED: RackKnob = RackKnob::new(KnobKind::Skirted, 30, 0x101010, 0xf4f1e6);
const CAPPED: RackKnob = RackKnob::new(KnobKind::Capped, 30, 0x222222, 0xf0ead6);
const BAKELITE: RackKnob = RackKnob::new(KnobKind::Bakelite, 30, 0x6d3b24, 0xf3e5c0);
const FLUTED: RackKnob = RackKnob::new(KnobKind::Fluted, 30, 0x2a2a2a, 0xf0ead6);
const SYNC_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 28, 0x1e1e1e, 0xeee4c4).steps(2);
const DIVISION_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 28, 0x1e1e1e, 0xeee4c4).steps(4);

/// The modes, in the selector's order (the state's keys), and their legends round the selector
const MODES: [&str; 6] = ["vinyl", "lofi", "gsm", "alias", "decimator", "smoothDecimate"];
const MODE_LEGENDS: [&str; 6] = ["VINYL", "LO-FI", "GSM", "ALIAS", "DECIM", "SMOOTH"];
/// The mode a new unit starts in (the program's default)
const DEFAULT_MODE: &str = "vinyl";
const SYNC: [&str; 2] = ["free", "host"];
const DIVISION: [&str; 4] = ["quarter", "eighth", "sixteenth", "thirtysecond"];
const DIVISION_LEGENDS: [&str; 4] = ["1/4", "1/8", "1/16", "1/32"];

const MODE_AT: (f32, f32) = (58.0, 56.0);
const ROW1_Y: f32 = 56.0;
const ROW2_Y: f32 = 146.0;
const HEAD1_Y: f32 = 9.0;
const HEAD2_Y: f32 = 96.0;

/// A group's header: its name, its span along the plate, its row, and its pilot lamp's place (the header's end)
struct Group {
    name: &'static str,
    from: f32,
    to: f32,
    head_y: f32,
}

const GROUPS: [Group; 6] = [
    Group { name: "VINYL", from: 110.0, to: 410.0, head_y: HEAD1_Y },
    Group { name: "LO-FI", from: 440.0, to: 590.0, head_y: HEAD1_Y },
    Group { name: "GSM", from: 40.0, to: 200.0, head_y: HEAD2_Y },
    Group { name: "ALIAS", from: 620.0, to: 745.0, head_y: HEAD1_Y },
    Group { name: "DECIMATOR", from: 230.0, to: 540.0, head_y: HEAD2_Y },
    Group { name: "SMOOTH", from: 580.0, to: 745.0, head_y: HEAD2_Y },
];

/// A knob: the parameter, its centre, its kit knob, its wheel step, its legend (above it) and its kind
struct Dial {
    param: &'static str,
    x: f32,
    y: f32,
    knob: RackKnob,
    step: f64,
    legend: &'static str,
}

const DIALS: [Dial; 17] = [
    Dial { param: "year", x: 150.0, y: ROW1_Y, knob: KNURLED, step: 1.0, legend: "YEAR" },
    Dial { param: "rpm", x: 210.0, y: ROW1_Y, knob: KNURLED, step: 1.0, legend: "RPM" },
    Dial { param: "warp", x: 270.0, y: ROW1_Y, knob: KNURLED, step: 0.02, legend: "WARP" },
    Dial { param: "crackle", x: 330.0, y: ROW1_Y, knob: KNURLED, step: 0.02, legend: "CRACKLE" },
    Dial { param: "wear", x: 390.0, y: ROW1_Y, knob: KNURLED, step: 0.02, legend: "WEAR" },
    Dial { param: "crackling", x: 470.0, y: ROW1_Y, knob: SKIRTED, step: 1.0, legend: "CRACKLING" },
    Dial { param: "overload", x: 520.0, y: ROW1_Y, knob: SKIRTED, step: 1.0, legend: "OVERLOAD" },
    Dial { param: "bandwidth", x: 570.0, y: ROW1_Y, knob: SKIRTED, step: 100.0, legend: "BANDWIDTH" },
    Dial { param: "level", x: 682.0, y: ROW1_Y, knob: CAPPED, step: 0.02, legend: "LEVEL" },
    Dial { param: "drywet", x: 80.0, y: ROW2_Y, knob: CAPPED, step: 0.02, legend: "DRY/WET" },
    Dial { param: "passes", x: 130.0, y: ROW2_Y, knob: CAPPED, step: 1.0, legend: "PASSES" },
    Dial { param: "error", x: 180.0, y: ROW2_Y, knob: CAPPED, step: 1.0, legend: "ERROR" },
    Dial { param: "bits", x: 262.0, y: ROW2_Y, knob: BAKELITE, step: 1.0, legend: "BITS" },
    Dial { param: "decimRate", x: 312.0, y: ROW2_Y, knob: BAKELITE, step: 0.01, legend: "RATE" },
    Dial { param: "mix", x: 362.0, y: ROW2_Y, knob: BAKELITE, step: 0.02, legend: "MIX" },
    Dial { param: "smoothRate", x: 620.0, y: ROW2_Y, knob: FLUTED, step: 0.01, legend: "RATE" },
    Dial { param: "smoothing", x: 695.0, y: ROW2_Y, knob: FLUTED, step: 0.02, legend: "SMOOTH" },
];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Brushed });
    for (x, y) in [(10.0, 10.0), (750.0, 10.0), (10.0, 200.0), (750.0, 200.0)] {
        kit::screw(c, x, y, 2.4, 40.0);
    }
    // the maker and the model, at the bottom left
    kit::text_bold(c, 18.0, 186.0, "SABLEMOOR", 10.0, INK, Align::Left);
    kit::rule(c, (18.0, 199.0), (96.0, 199.0), 0.8, INK);
    kit::text(c, 18.0, 202.0, "PA-74 RECORD AGER", 3.2, INK, Align::Left);
    // the group headers: a rule each side of the name
    for g in &GROUPS {
        let mid = (g.from + g.to) / 2.0;
        let half = kit::text_width(g.name, 4.0) / 2.0 + 4.0;
        kit::rule(c, (g.from, g.head_y), (mid - half, g.head_y), 0.8, INK);
        kit::rule(c, (mid + half, g.head_y), (g.to, g.head_y), 0.8, INK);
        kit::text(c, mid, g.head_y - 3.5, g.name, 4.0, INK, Align::Center);
    }
    // the mode selector's header
    kit::text(c, MODE_AT.0, HEAD1_Y - 3.5, "MODE", 4.0, INK, Align::Center);
    for (k, legend) in MODE_LEGENDS.iter().enumerate() {
        let angle = -135.0 + 54.0 * k as f32;
        let (x, y) = kit::polar(MODE_AT, angle, 36.0);
        kit::text(c, x, y - 2.0, legend, 3.2, INK, Align::Center);
    }
    // the knobs' scales and legends above them
    for d in &DIALS {
        let radius = f32::from(d.knob.d) / 2.0 + 5.0;
        kit::scale(c, (d.x, d.y), radius, 11, 2.2, INK);
        kit::text(c, d.x, d.y - radius - 7.0, d.legend, 3.6, INK, Align::Center);
    }
    // the platter speeds at the rpm dial's ends
    kit::text(c, 210.0 - 22.0, ROW1_Y + 13.0, "33", 3.6, INK, Align::Right);
    kit::text(c, 210.0 + 22.0, ROW1_Y + 13.0, "78", 3.6, INK, Align::Left);
    // the tempo selectors of the decimator
    kit::text(c, 420.0, ROW2_Y - 27.0, "SYNC", 3.6, INK, Align::Center);
    kit::text(c, 490.0, ROW2_Y - 27.0, "STEPS", 3.6, INK, Align::Center);
    for (k, legend) in ["FREE", "HOST"].iter().enumerate() {
        let angle = -135.0 + 270.0 * k as f32;
        let (x, y) = kit::polar((420.0, ROW2_Y), angle, 22.0);
        kit::text(c, x, y, legend, 3.0, INK, Align::Center);
    }
    for (k, legend) in DIVISION_LEGENDS.iter().enumerate() {
        let angle = -135.0 + 90.0 * k as f32;
        let (x, y) = kit::polar((490.0, ROW2_Y), angle, 22.0);
        kit::text(c, x, y, legend, 3.0, INK, Align::Center);
    }
    // the power: a neon lamp, always lit while the rack is on
    kit::neon(c, 728.0, 170.0, 5.0, 1.0);
    kit::text(c, 728.0, 181.0, "POWER", 3.6, INK, Align::Center);
}

/// The pilot lamp of one group: lit when the `mode` field is its mode
fn draw_lamp(c: &mut Canvas, cx: &SurfaceCx<'_>, mode: &str) {
    // (a field with no value in the bench lights the default mode's lamp, as the unit starts in it)
    let value = (cx.field)("mode");
    let current = value.as_text().filter(|v| !v.is_empty()).unwrap_or(DEFAULT_MODE);
    let on = current == mode;
    kit::panel_lamp(c, cx.w / 2.0, cx.h / 2.0, 3.2, LAMP, if on { 1.0 } else { 0.1 });
}

fn lamp_vinyl(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_lamp(c, cx, MODES[0]);
}

fn lamp_lofi(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_lamp(c, cx, MODES[1]);
}

fn lamp_gsm(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_lamp(c, cx, MODES[2]);
}

fn lamp_alias(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_lamp(c, cx, MODES[3]);
}

fn lamp_decimator(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_lamp(c, cx, MODES[4]);
}

fn lamp_smooth(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_lamp(c, cx, MODES[5]);
}

/// The lamps, one per group, each redrawn when the `mode` field changes
const LAMP_DRAWS: [SurfDrawFn; 6] = [lamp_vinyl, lamp_lofi, lamp_gsm, lamp_alias, lamp_decimator, lamp_smooth];

fn lamp(index: usize) -> Control {
    let g = &GROUPS[index];
    let x = g.to - 6.0;
    let y = g.head_y + 9.0;
    let mut control = kit::readout("lamp", x - 8.0, y - 8.0, 16.0, 16.0, &[], LAMP_DRAWS[index]);
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = &["mode"];
    }
    control
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![kit::backdrop(760.0, 210.0, draw_face)];
    for index in 0..GROUPS.len() {
        controls.push(lamp(index));
    }
    controls.push(kit::knob("mode", MODE_AT.0, MODE_AT.1, SELECTOR_KNOB, 1.0, "Mode", "").choices(&MODES));
    for d in &DIALS {
        controls.push(kit::knob(d.param, d.x, d.y, d.knob, d.step, d.legend, ""));
    }
    controls.push(kit::knob("sync", 420.0, ROW2_Y, SYNC_KNOB, 1.0, "Sync", "").choices(&SYNC));
    controls.push(kit::knob("division", 490.0, ROW2_Y, DIVISION_KNOB, 1.0, "Division", "").choices(&DIVISION));
    PanelSpec {
        plugin: ID,
        size: rack_size(3, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
