//! Dual Filter's rack face: a synthesizer filter module of the seventies, 2U. Black plate with white silk screen,
//! round knobs with colored caps (orange for the first filter, blue for the second, a white one for the blend between
//! them) and rockers for each filter's switch. The two filters mirror each other around the blend knob.
//!
//! Each filter has its rocker, its type selector, cutoff, resonance and gain: all nine parameters and both type
//! fields are on the face. The type's name shows in a small amber window above the selector. The unit has no live
//! frame, so no meter.

use std::sync::LazyLock;

use crate::raster::{Canvas, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "dualfilter";

const INK: u32 = 0xe8e6de;
const DIM: u32 = 0x8e918f;
const ORANGE: u32 = 0xe8782c;
const BLUE: u32 = 0x4a96d0;
const CREAM: u32 = 0xe9e5d6;
const BIG: f32 = 44.0;
const ROW: f32 = 88.0;
/// The blend knob's centre; the filters mirror each other around it
const MIDDLE: f32 = 406.0;

/// The filter types' keys and the names on the display
const TYPES: [(&str, &str); 22] = [
    ("low-pass", "LOW-PASS"),
    ("high-pass", "HIGH-PASS"),
    ("band-pass-csg", "BAND-PASS CSG"),
    ("band-pass-czpg", "BAND-PASS CZPG"),
    ("notch", "NOTCH"),
    ("all-pass", "ALL-PASS"),
    ("moog", "MOOG"),
    ("double-low-pass", "DOUBLE LOW-PASS"),
    ("rc-low-pass-12", "RC LOW-PASS 12"),
    ("rc-band-pass-12", "RC BAND-PASS 12"),
    ("rc-high-pass-12", "RC HIGH-PASS 12"),
    ("rc-low-pass-24", "RC LOW-PASS 24"),
    ("rc-band-pass-24", "RC BAND-PASS 24"),
    ("rc-high-pass-24", "RC HIGH-PASS 24"),
    ("formant", "FORMANT"),
    ("double-moog", "DOUBLE MOOG"),
    ("sv-low-pass", "SV LOW-PASS"),
    ("sv-band-pass", "SV BAND-PASS"),
    ("sv-high-pass", "SV HIGH-PASS"),
    ("sv-notch", "SV NOTCH"),
    ("fast-formant", "FAST FORMANT"),
    ("tripole", "TRIPOLE"),
];
const KEYS: [&str; 22] = [
    "low-pass", "high-pass", "band-pass-csg", "band-pass-czpg", "notch", "all-pass", "moog", "double-low-pass",
    "rc-low-pass-12", "rc-band-pass-12", "rc-high-pass-12", "rc-low-pass-24", "rc-band-pass-24", "rc-high-pass-24",
    "formant", "double-moog", "sv-low-pass", "sv-band-pass", "sv-high-pass", "sv-notch", "fast-formant", "tripole",
];

/// One filter's section: the x of its rocker, selector, cutoff, resonance and gain, and its keys
struct Section {
    name: &'static str,
    color: u32,
    switch: &'static str,
    kind: &'static str,
    cutoff: &'static str,
    resonance: &'static str,
    gain: &'static str,
    rocker: f32,
    selector: f32,
    cut: f32,
    res: f32,
    gn: f32,
}

const A: Section = Section {
    name: "FILTER 1",
    color: ORANGE,
    switch: "filter1Enabled",
    kind: "filter1Type",
    cutoff: "cutoff1",
    resonance: "resonance1",
    gain: "gain1",
    rocker: 128.0,
    selector: 164.0,
    cut: 225.0,
    res: 286.0,
    gn: 342.0,
};
const B: Section = Section {
    name: "FILTER 2",
    color: BLUE,
    switch: "filter2Enabled",
    kind: "filter2Type",
    cutoff: "cutoff2",
    resonance: "resonance2",
    gain: "gain2",
    rocker: 2.0 * MIDDLE - A.rocker,
    selector: 2.0 * MIDDLE - A.selector,
    cut: 2.0 * MIDDLE - A.cut,
    res: 2.0 * MIDDLE - A.res,
    gn: 2.0 * MIDDLE - A.gn,
};

fn knob_of(d: u8, color: u32) -> RackKnob {
    RackKnob::new(KnobKind::Capped, d, color, 0x141414)
}

/// A knob's printed ring, its end legends and its name under it
fn dial(c: &mut Canvas, x: f32, d: f32, ticks: u32, lo: &str, hi: &str, name: &str) {
    let r = d / 2.0 + 5.0;
    kit::scale(c, (x, ROW), r, ticks, 2.6, INK);
    kit::text(c, x - r * 0.72 - 3.0, ROW + r * 0.72 + 5.0, lo, 3.8, DIM, Align::Center);
    kit::text(c, x + r * 0.72 + 3.0, ROW + r * 0.72 + 5.0, hi, 3.8, DIM, Align::Center);
    kit::text(c, x, ROW + r + 7.0, name, 4.6, INK, Align::Center);
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x161617, finish: Finish::Wrinkle });
    // the maker's block at the left
    kit::text_bold(c, 18.0, 16.0, "HALDEN", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 36.0), (98.0, 36.0), 0.8, ORANGE);
    kit::text(c, 18.0, 42.0, "SYSTEMS", 4.6, INK, Align::Left);
    kit::text_bold(c, 18.0, 66.0, "DUAL", 8.0, INK, Align::Left);
    kit::text_bold(c, 18.0, 78.0, "FILTER", 8.0, INK, Align::Left);
    kit::text(c, 18.0, 94.0, "MODULE 412", 4.2, DIM, Align::Left);
    kit::vent(c, 18.0, 108.0, 80.0, 14.0, 6);
    kit::rule(c, (112.0, 14.0), (112.0, 126.0), 0.6, 0x3c3d3e);
    // the filters' sections, each under a line with its name
    for (from, to, name, color) in [
        (A.rocker - 12.0, A.gn + 14.0, A.name, A.color),
        (B.gn - 14.0, B.rocker + 12.0, B.name, B.color),
        (MIDDLE - 30.0, MIDDLE + 30.0, "BLEND", CREAM),
    ] {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.6) / 2.0 + 6.0;
        kit::rule(c, (from, 9.0), (mid - half, 9.0), 1.0, color);
        kit::rule(c, (mid + half, 9.0), (to, 9.0), 1.0, color);
        kit::text(c, mid, 6.5, name, 4.6, INK, Align::Center);
    }
    for s in [&A, &B] {
        // the type window: recessed, its selector below it
        let (wx, wy, ww, wh) = window_of(s);
        kit::window(c, wx - 3.0, wy - 3.0, ww + 6.0, wh + 6.0, 2.5, 0x050505);
        kit::text(c, wx + ww / 2.0, wy + wh + 8.0, "FILTER TYPE", 3.8, DIM, Align::Center);
        dial(c, s.cut, BIG, 11, "1", "20K", "CUTOFF");
        dial(c, s.res, 30.0, 11, "0", "10", "RESONANCE");
        dial(c, s.gn, 30.0, 11, "0", "200", "GAIN");
        // the selector's twenty-two stops
        kit::scale(c, (s.selector, ROW), 20.0, 22, 2.0, INK);
        kit::text(c, s.selector, ROW + 27.0, "TYPE", 4.6, INK, Align::Center);
        kit::text(c, s.rocker, ROW - 25.0, "ON", 4.0, INK, Align::Center);
        kit::text(c, s.rocker, ROW + 20.0, "OFF", 4.0, INK, Align::Center);
    }
    // the blend's ring: all the first filter at the left, all the second at the right
    kit::scale(c, (MIDDLE, ROW), BIG / 2.0 + 6.0, 11, 3.0, INK);
    kit::text(c, MIDDLE - 33.0, ROW + 21.0, "1", 5.0, ORANGE, Align::Center);
    kit::text(c, MIDDLE + 33.0, ROW + 21.0, "2", 5.0, BLUE, Align::Center);
    kit::text(c, MIDDLE, ROW - 38.0, "0", 4.0, DIM, Align::Center);
    kit::text(c, MIDDLE, ROW + 33.0, "MIX", 5.0, INK, Align::Center);
    // a serial plate at the right
    kit::round_rect(c, 714.0, 106.0, 32.0, 20.0, 2.0, Rgba::hex(0x9c9a92));
    kit::text(c, 730.0, 110.0, "S/N", 3.6, 0x1a1a1a, Align::Center);
    kit::text(c, 730.0, 117.0, "04127", 4.2, 0x1a1a1a, Align::Center);
    kit::screw(c, 718.0, 122.0, 1.3, 40.0);
    kit::screw(c, 742.0, 122.0, 1.3, 110.0);
}

/// The type window of a section: x, y, width, height (the glass, inside its frame)
fn window_of(s: &Section) -> (f32, f32, f32, f32) {
    let mid = (s.selector + s.cut) / 2.0;
    (mid - 54.0, 22.0, 108.0, 22.0)
}

fn type_name(key: &str) -> &'static str {
    TYPES.iter().find(|(k, _)| *k == key).map_or("LOW-PASS", |(_, n)| n)
}

fn draw_type_a(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_type(c, cx, A.kind);
}

fn draw_type_b(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    draw_type(c, cx, B.kind);
}

/// The selected filter's name, dimmed when the filter is off
fn draw_type(c: &mut Canvas, cx: &SurfaceCx<'_>, field: &str) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Amber);
    let value = (cx.field)(field);
    let name = type_name(value.as_text().unwrap_or("low-pass"));
    kit::lcd_text(c, cx.w / 2.0, cx.h / 2.0 - 3.5, name, 7.0, Glass::Amber, Align::Center);
}

/// A readout that also redraws when the choice fields change
fn reading(mut control: Control, fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = fields;
    }
    control
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![kit::backdrop(760.0, 140.0, draw_face)];
    let (wa, wb) = (window_of(&A), window_of(&B));
    controls.push(reading(kit::readout("type1", wa.0, wa.1, wa.2, wa.3, &[], draw_type_a), &["filter1Type"]));
    controls.push(reading(kit::readout("type2", wb.0, wb.1, wb.2, wb.3, &[], draw_type_b), &["filter2Type"]));
    for s in [&A, &B] {
        controls.extend([
            kit::switch(s.switch, s.rocker, ROW, SwitchKind::Rocker, s.color, "Enabled"),
            kit::knob(s.kind, s.selector, ROW, knob_of(30, s.color), 1.0, "Type", "").choices(&KEYS),
            kit::knob(s.cutoff, s.cut, ROW, knob_of(44, s.color), 20.0, "Cutoff", "Hz").log(),
            kit::knob(s.resonance, s.res, ROW, knob_of(30, s.color), 0.05, "Resonance", ""),
            kit::knob(s.gain, s.gn, ROW, knob_of(30, s.color), 1.0, "Gain", "%"),
        ]);
    }
    controls.push(kit::knob("mix", MIDDLE, ROW, knob_of(44, CREAM), 0.02, "Mix", ""));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: 0x161617,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
