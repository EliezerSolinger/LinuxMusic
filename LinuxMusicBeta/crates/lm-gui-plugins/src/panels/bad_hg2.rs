//! Black Box Analog Design HG-2 (lm-plugins-analog `bad-hg2`): a 3U full-width panel (the artwork:
//! `assets-src/bad-hg2/faceplate.py`; the layout from the maker's manual, the plate's colour and the knobs not measured
//! from a photograph). PENTODE, TRIODE, OUTPUT and SATURATION dials, SAT. FREQ (a three-position bar), the L and R TRIM,
//! the IN/OUT, ALT TUBE and AIR keys, and the METER selector (its three modes, as the manual's METER button cycles them:
//! a three-position selector here, since a press that cycles cannot be one gesture, one change).
//!
//! The meter is a live bar of 30 segments with no scale, as the manual says the unit's meter has (the sound does not
//! change with its mode: VU, VU/PEAK or CENTER only moves the lit segments). The POWER switch and BYPASS are not
//! drawn: the plugin is always on and the host does the bypass.

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx, SurfaceHandle, SurfaceSpec, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "bad-hg2";

static FRONT: Asset = asset!("bad-hg2/front.svg");
pub static ASSETS: &[&Asset] = &[&FRONT];

/// The places (faceplate.py's output)
const SAT_FREQ: (f32, f32) = (112.0, 98.0);
const PENTODE: (f32, f32) = (236.0, 98.0);
const TRIODE: (f32, f32) = (556.0, 98.0);
const OUTPUT: (f32, f32) = (650.0, 98.0);
const SATURATION: (f32, f32) = (214.0, 170.0);
const TRIM_L: (f32, f32) = (510.0, 170.0);
const TRIM_R: (f32, f32) = (580.0, 170.0);
const METER_SEL: (f32, f32) = (480.0, 98.0);
/// The keys: parameter, legend, place (IN/OUT, ALT TUBE, AIR: toggles)
const KEYS: [(&str, (f32, f32)); 3] = [("sat_on", (112.0, 170.0)), ("alt", (316.0, 170.0)), ("air", (410.0, 170.0))];
const KEY: f32 = 18.0;
/// The meter's window (top-left, size); the segments' count
const WINDOW: (f32, f32) = (300.0, 36.0);
const WINDOW_SIZE: (f32, f32) = (152.0, 70.0);
const SEGMENTS: usize = 30;
/// The level the bar's ends read (dBFS): the bottom segment at -36, the top at +6
const BOTTOM_DB: f32 = -36.0;
const SPAN_DB: f32 = 42.0;

const SAT_FREQ_NAMES: [&str; 3] = ["(LOW)", "(FLAT)", "(HIGH)"];
const METER_MODES: [&str; 3] = ["VU", "VU/PEAK", "CENTER"];

fn sat_freq_text(v: f64) -> String {
    let i = v.round().clamp(0.0, 2.0) as usize;
    format!(" {}", SAT_FREQ_NAMES[i])
}

fn meter_text(v: f64) -> String {
    let i = v.round().clamp(0.0, 2.0) as usize;
    format!(" ({})", METER_MODES[i])
}

fn bounds_of(at: (f32, f32), size: f32) -> (f32, f32) {
    (at.0 - size / 2.0, at.1 - size / 2.0)
}

/// The key's lens: amber and lit when the parameter is on, a dull cream when off (the cap in the artwork)
fn draw_key(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (key, _) = KEYS[cx.tag as usize];
    let on = (cx.param)(key) >= 0.5;
    let (x, y) = (cx.w / 2.0, cx.h / 2.0);
    let half = KEY / 2.0;
    let lens = half - 2.4;
    if on {
        c.fill_rrect(x - lens - 1.2, y - lens - 1.2, 2.0 * lens + 2.4, 2.0 * lens + 2.4, 2.0, &Paint::Solid(Rgba::alpha(255, 170, 40, 70)));
        c.fill_rrect(x - lens, y - lens, 2.0 * lens, 2.0 * lens, 1.2, &Paint::Solid(Rgba::rgb(255, 196, 92)));
        c.fill_rrect(x - lens + 1.4, y - lens + 1.4, 2.0 * lens - 2.8, 2.0 * lens - 2.8, 1.0, &Paint::Solid(Rgba::rgb(255, 232, 170)));
    } else {
        c.fill_rrect(x - lens, y - lens, 2.0 * lens, 2.0 * lens, 1.2, &Paint::Solid(Rgba::rgb(196, 180, 150)));
    }
    c.fill_rect(x - half + 1.0, y - half + 0.6, KEY - 2.0, 1.0, Rgba::alpha(255, 255, 255, 120));
}

fn key_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

/// A press toggles the key
fn key_press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    let (key, _) = KEYS[cx.tag as usize];
    vec![(key, if (cx.base)(key) >= 0.5 { 0.0 } else { 1.0 })]
}

fn key_surface(i: usize) -> SurfaceSpec {
    let (key, _) = KEYS[i];
    SurfaceSpec {
        w: KEY + 4.0,
        h: KEY + 4.0,
        primary: key,
        reads: std::slice::from_ref(&KEYS[i].0),
        field_reads: &[],
        draw: draw_key,
        texts: None,
        handles: Some(key_handles),
        drag: Some(key_press),
        grab: KEY,
        set_on_press: true,
        live: false,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        markers: None,
        tag: i as u32,
    }
}

/// The louder side's level (dBFS: the frame's VU of each side), the segments it lights (0 to 30)
fn lit(frame: &[f32]) -> usize {
    let level = frame.iter().copied().filter(|v| v.is_finite()).fold(BOTTOM_DB, f32::max);
    (((level - BOTTOM_DB) / SPAN_DB) * SEGMENTS as f32).round().clamp(0.0, SEGMENTS as f32) as usize
}

/// The segments' colour: green up to -6 dBFS, amber to 0, red above
fn segment_colour(db: f32) -> Rgba {
    if db < -6.0 {
        Rgba::rgb(70, 210, 100)
    } else if db < 0.0 {
        Rgba::rgb(240, 180, 50)
    } else {
        Rgba::rgb(235, 70, 60)
    }
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let n = lit(cx.frame);
    let mode = (cx.param)("meter").round().clamp(0.0, 2.0) as usize;
    let pad = 8.0;
    let gap = 1.2;
    let width = (cx.w - 2.0 * pad - gap * (SEGMENTS as f32 - 1.0)) / SEGMENTS as f32;
    let (top, height) = (10.0, cx.h - 26.0);
    for i in 0..SEGMENTS {
        // CENTER lights outward from the middle; the others from the left
        let on = if mode == 2 {
            let half = SEGMENTS / 2;
            let dist = if i < half { half - 1 - i } else { i - half };
            dist < n / 2 + 1 && n > 0
        } else {
            i < n
        };
        let x = pad + i as f32 * (width + gap);
        let db = BOTTOM_DB + SPAN_DB * (i as f32 + 0.5) / SEGMENTS as f32;
        let colour = if on { segment_colour(db) } else { Rgba::alpha(255, 255, 255, 18) };
        c.fill_rect(x, top, width, height, colour);
    }
    // the mode's lamps, under the bar, lit for the mode in use
    for (m, _) in METER_MODES.iter().enumerate() {
        let x = pad + m as f32 * 36.0;
        let lamp = if m == mode { Rgba::rgb(255, 196, 92) } else { Rgba::alpha(255, 255, 255, 30) };
        c.fill_rrect(x, cx.h - 8.0, 6.0, 3.0, 1.0, &Paint::Solid(lamp));
    }
}

fn meter() -> SurfaceSpec {
    SurfaceSpec {
        w: WINDOW_SIZE.0,
        h: WINDOW_SIZE.1,
        primary: "meter",
        reads: &["meter"],
        field_reads: &[],
        draw: draw_meter,
        texts: None,
        handles: None,
        drag: None,
        grab: 0.0,
        set_on_press: false,
        live: true,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        markers: None,
        tag: 0,
    }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    let mut add = |param: &'static str,
                   kind: AnalogKnob,
                   c: (f32, f32),
                   step: f64,
                   name: &'static str,
                   hint: &'static str,
                   unit: &'static str,
                   f: Option<fn(f64) -> String>| {
        let (w, h) = kind.size();
        let mut k = knob(param, c.0 - w / 2.0, c.1 - h / 2.0, KnobStyle::Analog(kind), step, name, hint, unit);
        if let Some(f) = f {
            k = k.unit_of(f);
        }
        controls.push(k);
    };
    add("sat_freq", AnalogKnob::PultecBar, SAT_FREQ, 1.0, "Sat. freq.", "Sat. freq.:", "", Some(sat_freq_text));
    add("pentode", AnalogKnob::Urei1176Large, PENTODE, 0.1, "Pentode", "Pentode:", "", None);
    add("triode", AnalogKnob::Urei1176Large, TRIODE, 0.1, "Triode", "Triode:", "", None);
    add("output", AnalogKnob::Urei1176Large, OUTPUT, 0.1, "Output", "Output:", "", None);
    add("saturation", AnalogKnob::Urei1176Large, SATURATION, 0.1, "Saturation", "Saturation:", "", None);
    add("meter", AnalogKnob::Urei1176Small, METER_SEL, 1.0, "Meter mode", "Meter mode:", "", Some(meter_text));
    add("trim_l", AnalogKnob::Urei1176Small, TRIM_L, 0.01, "Left trim", "Left trim:", "dB", None);
    add("trim_r", AnalogKnob::Urei1176Small, TRIM_R, 0.01, "Right trim", "Right trim:", "dB", None);
    for (i, (key, at)) in KEYS.iter().enumerate() {
        let (x, y) = bounds_of(*at, KEY);
        let name = match *key {
            "sat_on" => "In/out",
            "alt" => "Alt tube",
            _ => "Air",
        };
        controls.push(surface(key_surface(i), key, x, y, name));
    }
    controls.push(surface(meter(), "level", WINDOW.0, WINDOW.1, "Level meter"));
    PanelSpec {
        plugin: ID,
        size: rack_size(3, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &[],
        fill: 0x2b2c2f,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
