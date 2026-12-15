//! Black Box Analog Design HG-2 (lm-plugins-analog `bad-hg2`): a 3U full-width panel (the real unit is 3U, 19 inch; the
//! artwork: `assets-src/bad-hg2/faceplate.py`, drawn from the maker's own front photograph, looked at only). PENTODE,
//! TRIODE and OUTPUT dials, the SATURATION and SAT. FREQ pointer knobs (the latter's three stops), the L and R
//! TRIM (the unit has one TRIM knob; the plugin has the two sides' trims, so two small knobs under TRIODE/OUTPUT), the blue IN/OUT, ALT TUBE
//! and AIR lamp buttons, and the two vertical segment meters with the round METER button under them (it cycles VU,
//! VU/PEAK and CENTER, as the manual's button does).
//!
//! The twin meters are live (the frame's two VU values, 40 segments each, no scale as the manual says). POWER and BYPASS
//! are in the artwork only: the plugin is always on and the host does the bypass.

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
const SAT_FREQ: (f32, f32) = (136.0, 68.0);
const PENTODE: (f32, f32) = (208.0, 104.0);
const TRIODE: (f32, f32) = (552.0, 102.0);
const OUTPUT: (f32, f32) = (671.0, 102.0);
const SATURATION: (f32, f32) = (136.0, 152.0);
/// The TRIM knob's place (the unit's one knob balances L and R: here the two trims are two small knobs under it)
const TRIM_L: (f32, f32) = (596.0, 160.0);
const TRIM_R: (f32, f32) = (624.0, 160.0);
/// The keys: parameter, place (IN/OUT, ALT TUBE, AIR: blue lamp buttons toggling; METER: the round button cycling)
const KEYS: [(&str, (f32, f32)); 4] =
    [("sat_on", (86.0, 175.0)), ("alt", (190.0, 175.0)), ("air", (552.0, 175.0)), ("meter", (380.0, 166.0))];
const KEY: f32 = 20.0;
/// The meters (top-left, size): two bars side by side; the segments' count
const WINDOW: (f32, f32) = (366.0, 32.0);
const WINDOW_SIZE: (f32, f32) = (26.0, 122.0);
const SEGMENTS: usize = 40;
/// The level the bar's ends read (dBFS): the bottom segment at -36, the top at +6
const BOTTOM_DB: f32 = -36.0;
const SPAN_DB: f32 = 42.0;

const SAT_FREQ_NAMES: [&str; 3] = ["(LOW)", "(FLAT)", "(HIGH)"];

fn sat_freq_text(v: f64) -> String {
    let i = v.round().clamp(0.0, 2.0) as usize;
    format!(" {}", SAT_FREQ_NAMES[i])
}

fn bounds_of(at: (f32, f32), size: f32) -> (f32, f32) {
    (at.0 - size / 2.0, at.1 - size / 2.0)
}

/// The key's lens: a blue lamp, bright when the parameter is on and a dull dark blue when off; the METER's is a plain
/// round button with a small lamp lit in the mode's step
fn draw_key(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (key, _) = KEYS[cx.tag as usize];
    let (x, y) = (cx.w / 2.0, cx.h / 2.0);
    if key == "meter" {
        c.fill_circle(x, y, 6.5, &Paint::Solid(Rgba::rgb(8, 8, 10)));
        c.fill_circle(x, y, 5.0, &Paint::Solid(Rgba::rgb(30, 30, 34)));
        let mode = (cx.param)("meter").round().clamp(0.0, 2.0) as usize;
        for m in 0..3 {
            let lit = if m == mode { Rgba::rgb(90, 140, 255) } else { Rgba::rgb(20, 22, 40) };
            c.fill_circle(x - 6.0 + 6.0 * m as f32, y + 9.5, 1.3, &Paint::Solid(lit));
        }
        return;
    }
    let on = (cx.param)(key) >= 0.5;
    let r = KEY / 2.0 - 1.5;
    if on {
        c.fill_circle(x, y, r + 3.0, &Paint::Solid(Rgba::alpha(60, 110, 255, 50)));
        c.fill_circle(x, y, r, &Paint::Solid(Rgba::rgb(47, 86, 238)));
        c.fill_circle(x, y - 1.5, r * 0.55, &Paint::Solid(Rgba::rgb(159, 192, 255)));
    } else {
        c.fill_circle(x, y, r, &Paint::Solid(Rgba::rgb(18, 24, 60)));
        c.fill_circle(x, y - 1.5, r * 0.45, &Paint::Solid(Rgba::rgb(34, 46, 110)));
    }
}

fn key_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

/// A press toggles the key
fn key_press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    let (key, _) = KEYS[cx.tag as usize];
    if key == "meter" {
        // the button cycles the three modes
        return vec![(key, ((cx.base)(key).round() + 1.0) % 3.0)];
    }
    vec![(key, if (cx.base)(key) >= 0.5 { 0.0 } else { 1.0 })]
}

fn key_surface(i: usize) -> SurfaceSpec {
    let (key, _) = KEYS[i];
    SurfaceSpec {
        w: KEY + 6.0,
        h: KEY + 6.0,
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

/// A side's level (dBFS: the frame's VU of that side), the segments it lights (0 to SEGMENTS)
fn lit(frame: &[f32], side: usize) -> usize {
    let level = frame.get(side).copied().filter(|v| v.is_finite()).unwrap_or(BOTTOM_DB).max(BOTTOM_DB);
    (((level - BOTTOM_DB) / SPAN_DB) * SEGMENTS as f32).round().clamp(0.0, SEGMENTS as f32) as usize
}

/// The segments' colour: blue as on the unit, the top ones brighter
fn segment_colour(db: f32) -> Rgba {
    if db < -6.0 {
        Rgba::rgb(48, 96, 255)
    } else if db < 0.0 {
        Rgba::rgb(110, 160, 255)
    } else {
        Rgba::rgb(210, 230, 255)
    }
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let mode = (cx.param)("meter").round().clamp(0.0, 2.0) as usize;
    let bar_w = 9.0;
    let pitch = cx.h / SEGMENTS as f32;
    for side in 0..2 {
        let n = lit(cx.frame, side);
        let x = side as f32 * (cx.w - bar_w);
        for i in 0..SEGMENTS {
            // segment 0 is the bottom. VU/PEAK also lights the segment above the level; CENTER lights outward from
            // the middle
            let on = match mode {
                2 => {
                    let half = SEGMENTS / 2;
                    let dist = if i < half { half - 1 - i } else { i - half };
                    n > 0 && dist < n / 2 + 1
                }
                1 => i < n || (n > 0 && i == n + 1),
                _ => i < n,
            };
            let y = cx.h - (i as f32 + 1.0) * pitch + 0.45;
            let db = BOTTOM_DB + SPAN_DB * (i as f32 + 0.5) / SEGMENTS as f32;
            let colour = if on { segment_colour(db) } else { Rgba::alpha(40, 70, 190, 40) };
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
    add("trim_l", AnalogKnob::Urei1176Small, TRIM_L, 0.01, "Left trim", "Left trim:", "dB", None);
    add("trim_r", AnalogKnob::Urei1176Small, TRIM_R, 0.01, "Right trim", "Right trim:", "dB", None);
    for (i, (key, at)) in KEYS.iter().enumerate() {
        let (x, y) = bounds_of(*at, KEY + 6.0);
        let name = match *key {
            "sat_on" => "In/out",
            "alt" => "Alt tube",
            "meter" => "Meter mode",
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
        fill: 0x1a1a1c,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
