//! Black Box Analog Design HG-2, the plugin version (lm-plugins-analog `bad-hg2-plugin`): a 3U full-width panel (the picture
//! of the plugin's window is a 3U plate's aspect; the artwork: `assets-src/bad-hg2-plugin/faceplate.py`). PENTODE, TRIODE and
//! OUTPUT dials, the SATURATION and SAT. FREQ pointer knobs (the latter's three stops), the AIR AMOUNT knob, the ON/OFF toggle
//! (the plugin's power, the inverse of BYPASS), the blue IN/OUT, ALT TUBE and AIR lamp buttons, the BYPASS button, the VU/PPM
//! toggle and the two vertical bar meters between the tubes. The plugin's toolbar (INPUT GAIN, DENSITY, MIX knobs, the CAL
//! selector) is a thin strip above the tubes (not on the picture: ours).
//!
//! The twin meters are live (the frame's two levels, 40 segments each, -36 to 0 dBFS as the HG-2 MS manual's range).

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx, SurfaceHandle, SurfaceSpec, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "bad-hg2-plugin";

static FRONT: Asset = asset!("bad-hg2-plugin/front.svg");
pub static ASSETS: &[&Asset] = &[&FRONT];

/// The places (faceplate.py's output)
const SAT_FREQ: (f32, f32) = (139.0, 58.0);
const PENTODE: (f32, f32) = (210.0, 96.0);
const SATURATION: (f32, f32) = (136.0, 146.0);
const TRIODE: (f32, f32) = (550.0, 96.0);
const OUTPUT: (f32, f32) = (669.0, 96.0);
const AIR_AMOUNT: (f32, f32) = (613.0, 167.0);
const INPUT_GAIN: (f32, f32) = (258.0, 17.0);
const DENSITY: (f32, f32) = (330.0, 17.0);
const MIX: (f32, f32) = (408.0, 17.0);

/// What a key is
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// A blue lamp button toggling the parameter
    Lamp,
    /// The BYPASS button: grey, lit white-blue when bypassed
    Bypass,
    /// The ON/OFF toggle: ON (lever up) is BYPASS off
    Power,
    /// The VU/PPM toggle
    Meter,
    /// The CAL selector: a button cycling DARK, NORMAL, BRIGHT, its three lamps
    Cal,
}

/// The keys: parameter, kind, place
const KEYS: [(&str, Kind, (f32, f32)); 7] = [
    ("sat_on", Kind::Lamp, (85.0, 172.0)),
    ("alt", Kind::Lamp, (190.0, 172.0)),
    ("air", Kind::Lamp, (552.0, 172.0)),
    ("bypass", Kind::Bypass, (668.0, 172.0)),
    ("bypass", Kind::Power, (67.0, 98.0)),
    ("meter", Kind::Meter, (380.0, 165.0)),
    ("cal", Kind::Cal, (480.0, 17.0)),
];
const KEY: f32 = 20.0;
/// The meters (top-left, size): two bars side by side; the segments' count
const WINDOW: (f32, f32) = (366.0, 30.0);
const WINDOW_SIZE: (f32, f32) = (26.0, 122.0);
const SEGMENTS: usize = 40;
/// The level the bar's ends read (dBFS): the bottom segment at -36, the top at 0
const BOTTOM_DB: f32 = -36.0;
const SPAN_DB: f32 = 36.0;

const SAT_FREQ_NAMES: [&str; 3] = ["(LOW)", "(FLAT)", "(HIGH)"];

fn sat_freq_text(v: f64) -> String {
    let i = v.round().clamp(0.0, 2.0) as usize;
    format!(" {}", SAT_FREQ_NAMES[i])
}

fn bounds_of(at: (f32, f32), w: f32, h: f32) -> (f32, f32) {
    (at.0 - w / 2.0, at.1 - h / 2.0)
}

/// The key's lens
fn draw_key(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (key, kind, _) = KEYS[cx.tag as usize];
    let (x, y) = (cx.w / 2.0, cx.h / 2.0);
    let v = (cx.param)(key);
    match kind {
        Kind::Lamp | Kind::Bypass => {
            let on = v >= 0.5;
            let r = KEY / 2.0 - 1.5;
            if kind == Kind::Bypass {
                // a grey button; lit when bypassed
                if on {
                    c.fill_circle(x, y, r + 3.0, &Paint::Solid(Rgba::alpha(200, 210, 255, 45)));
                    c.fill_circle(x, y, r, &Paint::Solid(Rgba::rgb(150, 160, 190)));
                    c.fill_circle(x, y - 1.5, r * 0.55, &Paint::Solid(Rgba::rgb(235, 240, 255)));
                } else {
                    c.fill_circle(x, y, r, &Paint::Solid(Rgba::rgb(58, 58, 64)));
                    c.fill_circle(x, y - 1.5, r * 0.45, &Paint::Solid(Rgba::rgb(96, 96, 104)));
                }
            } else if on {
                c.fill_circle(x, y, r + 3.0, &Paint::Solid(Rgba::alpha(60, 110, 255, 50)));
                c.fill_circle(x, y, r, &Paint::Solid(Rgba::rgb(47, 86, 238)));
                c.fill_circle(x, y - 1.5, r * 0.55, &Paint::Solid(Rgba::rgb(159, 192, 255)));
            } else {
                c.fill_circle(x, y, r, &Paint::Solid(Rgba::rgb(18, 24, 60)));
                c.fill_circle(x, y - 1.5, r * 0.45, &Paint::Solid(Rgba::rgb(34, 46, 110)));
            }
        }
        Kind::Power => {
            // ON (bypass 0) has the lever up
            let up = v < 0.5;
            let dir = if up { -1.0 } else { 1.0 };
            c.fill_circle(x, y, 13.0, &Paint::Solid(Rgba::rgb(11, 11, 12)));
            c.fill_circle(x, y, 9.5, &Paint::Solid(Rgba::rgb(34, 34, 38)));
            for (w, col) in [(7.5, Rgba::rgb(12, 12, 13)), (5.0, Rgba::rgb(38, 38, 42))] {
                c.line((x, y), (x + 1.5, y + dir * 13.0), w, Cap::Round, &Paint::Solid(col));
            }
            c.fill_circle(x + 1.5, y + dir * 13.0, 4.0, &Paint::Solid(Rgba::rgb(46, 46, 51)));
        }
        Kind::Meter => {
            // the VU/PPM toggle: a bat to the left (VU) or the right (PPM)
            let dir = if v >= 0.5 { 1.0 } else { -1.0 };
            c.fill_circle(x, y, 7.0, &Paint::Solid(Rgba::rgb(11, 11, 12)));
            c.fill_circle(x, y, 4.6, &Paint::Solid(Rgba::rgb(34, 34, 38)));
            c.line((x, y), (x + dir * 6.5, y - 1.0), 3.4, Cap::Round, &Paint::Solid(Rgba::rgb(60, 60, 66)));
            c.fill_circle(x + dir * 6.5, y - 1.0, 2.0, &Paint::Solid(Rgba::rgb(110, 110, 120)));
        }
        Kind::Cal => {
            c.fill_circle(x - 14.0, y, 6.0, &Paint::Solid(Rgba::rgb(8, 8, 10)));
            c.fill_circle(x - 14.0, y, 4.6, &Paint::Solid(Rgba::rgb(30, 30, 34)));
            let mode = v.round().clamp(0.0, 2.0) as usize;
            for m in 0..3 {
                let lit = if m == mode { Rgba::rgb(90, 140, 255) } else { Rgba::rgb(20, 22, 40) };
                c.fill_circle(x + 2.0 + 8.0 * m as f32, y, 2.1, &Paint::Solid(lit));
            }
        }
    }
}

fn key_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

/// A press toggles the key (the CAL button cycles its three stops)
fn key_press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    let (key, kind, _) = KEYS[cx.tag as usize];
    if kind == Kind::Cal {
        return vec![(key, ((cx.base)(key).round() + 1.0) % 3.0)];
    }
    vec![(key, if (cx.base)(key) >= 0.5 { 0.0 } else { 1.0 })]
}

/// The size of a key's surface
fn key_size(kind: Kind) -> (f32, f32) {
    match kind {
        Kind::Lamp | Kind::Bypass => (KEY + 6.0, KEY + 6.0),
        Kind::Power => (30.0, 40.0),
        Kind::Meter => (18.0, 18.0),
        Kind::Cal => (60.0, 16.0),
    }
}

fn key_surface(i: usize) -> SurfaceSpec {
    let (w, h) = key_size(KEYS[i].1);
    SurfaceSpec {
        w,
        h,
        primary: KEYS[i].0,
        reads: std::slice::from_ref(&KEYS[i].0),
        field_reads: &[],
        draw: draw_key,
        texts: None,
        handles: Some(key_handles),
        drag: Some(key_press),
        grab: w.max(h) * 0.7,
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

/// A side's level (dBFS: the frame's), the segments it lights (0 to SEGMENTS)
fn lit(frame: &[f32], side: usize) -> usize {
    let level = frame.get(side).copied().filter(|v| v.is_finite()).unwrap_or(BOTTOM_DB).max(BOTTOM_DB);
    (((level - BOTTOM_DB) / SPAN_DB) * SEGMENTS as f32).round().clamp(0.0, SEGMENTS as f32) as usize
}

/// The segments' colour: blue as on the plugin, the top ones brighter
fn segment_colour(db: f32) -> Rgba {
    if db < -6.0 {
        Rgba::rgb(48, 120, 255)
    } else if db < -1.0 {
        Rgba::rgb(110, 170, 255)
    } else {
        Rgba::rgb(220, 236, 255)
    }
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let bar_w = 9.0;
    let pitch = cx.h / SEGMENTS as f32;
    for side in 0..2 {
        let n = lit(cx.frame, side);
        let x = side as f32 * (cx.w - bar_w);
        for i in 0..SEGMENTS {
            let y = cx.h - (i as f32 + 1.0) * pitch + 0.45;
            let db = BOTTOM_DB + SPAN_DB * (i as f32 + 0.5) / SEGMENTS as f32;
            let colour = if i < n { segment_colour(db) } else { Rgba::alpha(40, 70, 190, 40) };
            c.fill_rect(x, y, bar_w, pitch - 0.9, colour);
        }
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
    add("pentode", AnalogKnob::Altec436Volume, PENTODE, 0.1, "Pentode", "Pentode:", "", None);
    add("triode", AnalogKnob::Altec436Volume, TRIODE, 0.1, "Triode", "Triode:", "", None);
    add("output", AnalogKnob::Altec436Volume, OUTPUT, 0.1, "Output", "Output:", "", None);
    add("saturation", AnalogKnob::PultecBar, SATURATION, 0.1, "Saturation", "Saturation:", "", None);
    add("air_amount", AnalogKnob::Urei1176Small, AIR_AMOUNT, 0.1, "Air amount", "Air amount:", "", None);
    add("input_gain", AnalogKnob::DbxXl, INPUT_GAIN, 0.1, "Input gain", "Input gain:", "dB", None);
    add("density", AnalogKnob::DbxXl, DENSITY, 1.0, "Density", "Density:", "%", None);
    add("mix", AnalogKnob::DbxXl, MIX, 1.0, "Mix", "Mix:", "%", None);
    for (i, (key, kind, at)) in KEYS.iter().enumerate() {
        let (w, h) = key_size(*kind);
        let (x, y) = bounds_of(*at, w, h);
        let name = match (*key, *kind) {
            ("sat_on", _) => "In/out",
            ("alt", _) => "Alt tube",
            ("air", _) => "Air",
            ("meter", _) => "Meter mode",
            ("cal", _) => "Calibration",
            (_, Kind::Power) => "Power",
            _ => "Bypass",
        };
        let id = if *kind == Kind::Power { "power" } else { key };
        controls.push(surface(key_surface(i), id, x, y, name));
    }
    controls.push(surface(meter(), "level", WINDOW.0, WINDOW.1, "Level meter"));
    PanelSpec {
        plugin: ID,
        size: rack_size(3, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &[],
        fill: 0x1a1a1c,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
