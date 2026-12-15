//! Black Box Analog Design HG-2 MS (lm-plugins-analog `bad-hg2ms`): a 6U full-width panel (the HG-2 MS is a plugin; its
//! GUI is 1.72 : 1 and 6U full is 1.81 : 1, the nearest of the rack grid; the artwork: `assets-src/bad-hg2ms/faceplate.py`,
//! drawn from the plugin GUI picture, looked at only, and the manual's legends). Two strips, Mid on top and Side below:
//! SATURATION, SAT. FREQ, Q and the five-position filter-shape selector, PENTODE, TRIODE, AIR AMOUNT, OUTPUT, and the lamp
//! buttons IN/OUT, SOLO, ALT TUBE, AIR and BYPASS. Between them the meter band (INPUT and OUTPUT, two segment bars each,
//! live from the plugin's frame: input L, R, output L, R in dBFS) and the VU/PPM button. Below, the global section:
//! STEREO MODE, the TMT channel numbers (two, adjacent in analog mode) with the arrows and RANDOM CHANNEL, PARAMETER
//! LINK, M/S, DENSITY, the CALIBRATION selector, MONO MAKER, STEREO WIDTH, PARALLEL MIX and OUTPUT.
//!
//! The channel letters M and S are artwork (with M/S off the channels are L and R); the Brainworx and Black Box names are
//! engraved text, not their logos. The toolbar's SOLO M / SOLO S monitoring has no control on this face (the picture shows
//! none): the plugin's `monitor` parameter is reached by its generic editor.

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx, SurfaceHandle, SurfaceSpec, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "bad-hg2ms";

static FRONT: Asset = asset!("bad-hg2ms/front.svg");
pub static ASSETS: &[&Asset] = &[&FRONT];

/// The picture's pixels (1500 x 872) to the panel's (760 x 420)
const SX: f32 = 760.0 / 1500.0;
const SY: f32 = 420.0 / 872.0;
/// The Side strip's offset in the picture's pixels
const DY: f32 = 416.0;

fn at(p: (f32, f32)) -> (f32, f32) {
    (p.0 * SX, p.1 * SY)
}

/// The strip's knobs: the suffix of the key, the picture's place, the style, the step, name, hint, unit
type KnobRow = (&'static str, (f32, f32), AnalogKnob, f64, &'static str, &'static str, &'static str);
const STRIP_KNOBS: [KnobRow; 8] = [
    ("sat_freq", (350.0, 75.0), AnalogKnob::Urei1176Small, 1.0, "Sat. freq.", "Sat. freq.:", "Hz"),
    ("qs", (448.0, 72.0), AnalogKnob::Urei1176Small, 0.01, "Q / slope", "Q / slope:", ""),
    ("sat", (230.0, 155.0), AnalogKnob::PultecBar, 0.1, "Saturation", "Saturation:", ""),
    ("type", (402.0, 225.0), AnalogKnob::PultecBar, 1.0, "Filter type", "Filter type:", ""),
    ("pentode", (583.0, 150.0), AnalogKnob::Altec436Volume, 0.1, "Pentode", "Pentode:", ""),
    ("triode", (920.0, 152.0), AnalogKnob::Altec436Volume, 0.1, "Triode", "Triode:", ""),
    ("air_amount", (1092.0, 150.0), AnalogKnob::Urei1176Small, 0.1, "Air amount", "Air amount:", ""),
    ("output", (1266.0, 150.0), AnalogKnob::Altec436Volume, 0.1, "Output", "Output:", ""),
];
/// The M/S keys of the strips' knobs, by suffix (a literal each: the knobs' keys are `&'static str`)
const M_KEYS: [&str; 8] = ["m_freq", "m_qs", "m_sat", "m_type", "m_pentode", "m_triode", "m_air_amount", "m_output"];
const S_KEYS: [&str; 8] = ["s_freq", "s_qs", "s_sat", "s_type", "s_pentode", "s_triode", "s_air_amount", "s_output"];

/// The global knobs: key, place, step, name, hint, unit
const GLOBAL_KNOBS: [(&str, (f32, f32), f64, &str, &str, &str); 5] = [
    ("density", (860.0, 810.0), 1.0, "Density", "Density:", "%"),
    ("mono", (1073.0, 810.0), 1.0, "Mono maker", "Mono maker:", "Hz"),
    ("width", (1175.0, 810.0), 1.0, "Stereo width", "Stereo width:", "%"),
    ("mix", (1275.0, 810.0), 1.0, "Parallel mix", "Parallel mix:", "%"),
    ("out", (1370.0, 810.0), 0.1, "Output gain", "Output gain:", "dB"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// A round lamp button toggling a 0/1 key (blue when on)
    Lamp,
    /// A square button toggling a 0/1 key, grey (blue when on)
    Square,
    /// STEREO MODE: a red square showing A (analog) or d (digital)
    Mode,
    /// The TMT arrows and RANDOM CHANNEL
    Prev,
    Next,
    Random,
    /// The VU/PPM button
    MeterButton,
    /// The three-position CALIBRATION selector
    Calibration,
    /// The TMT channel numbers
    Digits,
}

struct Button {
    key: &'static str,
    kind: Kind,
    /// The centre in the picture's pixels, and the size on the panel
    at: (f32, f32),
    size: (f32, f32),
}

macro_rules! strip_buttons {
    ($p:literal, $dy:expr) => {
        [
            Button { key: concat!($p, "_in"), kind: Kind::Lamp, at: (150.0, 250.0 + $dy), size: (20.0, 20.0) },
            Button { key: concat!($p, "_solo"), kind: Kind::Lamp, at: (308.0, 250.0 + $dy), size: (20.0, 20.0) },
            Button { key: concat!($p, "_alt"), kind: Kind::Lamp, at: (494.0, 250.0 + $dy), size: (20.0, 20.0) },
            Button { key: concat!($p, "_air"), kind: Kind::Lamp, at: (1092.0, 250.0 + $dy), size: (20.0, 20.0) },
            Button { key: concat!($p, "_bypass"), kind: Kind::Lamp, at: (1353.0, 250.0 + $dy), size: (20.0, 20.0) },
        ]
    };
}

static MID_BUTTONS: [Button; 5] = strip_buttons!("m", 0.0);
static SIDE_BUTTONS: [Button; 5] = strip_buttons!("s", 416.0);
static GLOBAL_BUTTONS: [Button; 9] = [
    Button { key: "analog", kind: Kind::Mode, at: (120.0, 805.0), size: (20.0, 20.0) },
    Button { key: "tmt", kind: Kind::Prev, at: (178.0, 805.0), size: (20.0, 20.0) },
    Button { key: "tmt", kind: Kind::Next, at: (384.0, 805.0), size: (20.0, 20.0) },
    Button { key: "tmt", kind: Kind::Digits, at: (282.0, 805.0), size: (76.0, 26.0) },
    Button { key: "tmt", kind: Kind::Random, at: (444.0, 805.0), size: (20.0, 20.0) },
    Button { key: "link", kind: Kind::Square, at: (526.0, 805.0), size: (20.0, 20.0) },
    Button { key: "ms", kind: Kind::Square, at: (584.0, 805.0), size: (20.0, 20.0) },
    Button { key: "meter", kind: Kind::MeterButton, at: (520.0, 365.0), size: (14.0, 14.0) },
    Button { key: "calibration", kind: Kind::Calibration, at: (950.0, 810.0), size: (16.0, 34.0) },
];

/// The keys the digits read
static DIGIT_READS: [&str; 2] = ["tmt", "analog"];

fn button(tag: u32) -> &'static Button {
    let i = tag as usize;
    if i < 5 {
        &MID_BUTTONS[i]
    } else if i < 10 {
        &SIDE_BUTTONS[i - 5]
    } else {
        &GLOBAL_BUTTONS[i - 10]
    }
}

/// The two TMT channel numbers: the first, and the second (the next in analog mode, the same in digital)
fn tmt_numbers(tmt: f64, analog: bool) -> (u32, u32) {
    let a = tmt.round().clamp(1.0, 20.0) as u32;
    (a, if analog { a % 20 + 1 } else { a })
}

/// Seven segments (a to g, as bits) of a digit or of A and d
fn segments(ch: char) -> u8 {
    //      a  b  c  d  e  f  g
    match ch {
        '0' => 0b0111111,
        '1' => 0b0000110,
        '2' => 0b1011011,
        '3' => 0b1001111,
        '4' => 0b1100110,
        '5' => 0b1101101,
        '6' => 0b1111101,
        '7' => 0b0000111,
        '8' => 0b1111111,
        '9' => 0b1101111,
        'A' => 0b1110111,
        'd' => 0b1011110,
        _ => 0,
    }
}

/// A seven-segment character with its top-left at (x, y), w x h
fn seg7(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, ch: char, on: Rgba, off: Rgba) {
    let t = (w * 0.2).max(1.2);
    let bits = segments(ch);
    let rects = [
        (x + t, y, w - 2.0 * t, t),
        (x + w - t, y + t, t, h / 2.0 - t),
        (x + w - t, y + h / 2.0, t, h / 2.0 - t),
        (x + t, y + h - t, w - 2.0 * t, t),
        (x, y + h / 2.0, t, h / 2.0 - t),
        (x, y + t, t, h / 2.0 - t),
        (x + t, y + h / 2.0 - t / 2.0, w - 2.0 * t, t),
    ];
    for (i, (rx, ry, rw, rh)) in rects.into_iter().enumerate() {
        c.fill_rect(rx, ry, rw, rh, if bits >> i & 1 == 1 { on } else { off });
    }
}

fn blue_on() -> Rgba {
    Rgba::rgb(47, 86, 238)
}

fn draw_button(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let b = button(cx.tag);
    let (x, y) = (cx.w / 2.0, cx.h / 2.0);
    match b.kind {
        Kind::Lamp => {
            let on = (cx.param)(b.key) >= 0.5;
            let r = 7.0;
            if on {
                c.fill_circle(x, y, r + 3.0, &Paint::Solid(Rgba::alpha(60, 110, 255, 50)));
                c.fill_circle(x, y, r, &Paint::Solid(blue_on()));
                c.fill_circle(x, y - 1.5, r * 0.55, &Paint::Solid(Rgba::rgb(159, 192, 255)));
            } else {
                c.fill_circle(x, y, r, &Paint::Solid(Rgba::rgb(30, 31, 36)));
                c.fill_circle(x, y - 1.5, r * 0.45, &Paint::Solid(Rgba::rgb(52, 54, 62)));
            }
        }
        Kind::Square => {
            let on = (cx.param)(b.key) >= 0.5;
            let (fill, hi) = if on { (blue_on(), Rgba::rgb(159, 192, 255)) } else { (Rgba::rgb(48, 49, 54), Rgba::rgb(74, 76, 84)) };
            c.fill_rrect(x - 8.0, y - 8.0, 16.0, 16.0, 2.0, &Paint::Solid(fill));
            c.fill_rect(x - 6.0, y - 6.5, 12.0, 3.0, hi);
        }
        Kind::Mode => {
            let analog = (cx.param)(b.key) >= 0.5;
            c.fill_rrect(x - 8.0, y - 8.0, 16.0, 16.0, 2.0, &Paint::Solid(Rgba::rgb(150, 24, 24)));
            seg7(c, x - 4.0, y - 5.5, 8.0, 11.0, if analog { 'A' } else { 'd' }, Rgba::rgb(255, 205, 205), Rgba::rgb(120, 20, 20));
        }
        Kind::Prev | Kind::Next => {
            let s = if b.kind == Kind::Prev { -1.0 } else { 1.0 };
            c.fill_rrect(x - 8.0, y - 8.0, 16.0, 16.0, 2.0, &Paint::Solid(Rgba::rgb(48, 49, 54)));
            c.fill_polygon(&[(x - 3.0 * s, y - 4.5), (x - 3.0 * s, y + 4.5), (x + 3.5 * s, y)], &Paint::Solid(Rgba::rgb(190, 192, 200)));
        }
        Kind::Random => {
            c.fill_rrect(x - 8.0, y - 8.0, 16.0, 16.0, 2.0, &Paint::Solid(Rgba::rgb(48, 49, 54)));
            c.fill_rect(x - 6.0, y - 6.5, 12.0, 3.0, Rgba::rgb(74, 76, 84));
        }
        Kind::MeterButton => {
            let ppm = (cx.param)(b.key) >= 0.5;
            c.fill_rrect(x - 6.0, y - 6.0, 12.0, 12.0, 2.0, &Paint::Solid(Rgba::rgb(48, 49, 54)));
            // the two little lamps at its right: VU above, PPM below
            for (i, lit) in [!ppm, ppm].into_iter().enumerate() {
                let col = if lit { Rgba::rgb(110, 160, 255) } else { Rgba::rgb(24, 28, 52) };
                c.fill_circle(x + 15.0, y - 5.0 + 10.0 * i as f32, 2.2, &Paint::Solid(col));
            }
        }
        Kind::Calibration => {
            let v = (cx.param)(b.key).round().clamp(0.0, 2.0) as usize;
            for i in 0..3 {
                let top = y - 16.0 + 11.0 * i as f32;
                let col = if i == v { Rgba::rgb(110, 160, 255) } else { Rgba::rgb(38, 40, 48) };
                c.fill_rrect(x - 6.0, top, 12.0, 8.0, 1.5, &Paint::Solid(col));
            }
        }
        Kind::Digits => {
            let (a, b2) = tmt_numbers((cx.param)("tmt"), (cx.param)("analog") >= 0.5);
            let on = Rgba::rgb(60, 110, 255);
            let off = Rgba::rgb(10, 14, 36);
            for (n, x0) in [(a, 5.0), (b2, 42.0)] {
                let s = format!("{n:02}");
                for (i, ch) in s.chars().enumerate() {
                    seg7(c, x0 + 14.0 * i as f32, 4.0, 11.0, 18.0, ch, on, off);
                }
            }
        }
    }
}

fn button_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

/// A pseudo-random channel number from the clock (the interface's: the engine only stores the number)
fn random_channel(current: f64) -> f64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.subsec_nanos());
    let mut n = f64::from(nanos % 20) + 1.0;
    if n == current.round() {
        n = n % 20.0 + 1.0;
    }
    n
}

fn button_press(cx: &SurfaceCx<'_>, _: usize, _: f32, y: f32) -> Vec<(&'static str, f64)> {
    let b = button(cx.tag);
    let now = (cx.base)(b.key);
    match b.kind {
        Kind::Lamp | Kind::Square | Kind::Mode | Kind::MeterButton => vec![(b.key, if now >= 0.5 { 0.0 } else { 1.0 })],
        Kind::Prev => vec![(b.key, if now.round() <= 1.0 { 20.0 } else { now.round() - 1.0 })],
        Kind::Next => vec![(b.key, if now.round() >= 20.0 { 1.0 } else { now.round() + 1.0 })],
        Kind::Random => vec![(b.key, random_channel(now))],
        Kind::Calibration => {
            let i = ((y - (cx.h / 2.0 - 16.0)) / 11.0).floor().clamp(0.0, 2.0);
            vec![(b.key, f64::from(i))]
        }
        Kind::Digits => Vec::new(),
    }
}

fn button_surface(tag: u32) -> SurfaceSpec {
    let b = button(tag);
    SurfaceSpec {
        w: b.size.0 + 6.0,
        h: b.size.1 + 6.0,
        primary: b.key,
        reads: if b.kind == Kind::Digits { &DIGIT_READS } else { std::slice::from_ref(&b.key) },
        field_reads: &[],
        draw: draw_button,
        texts: None,
        handles: if b.kind == Kind::Digits { None } else { Some(button_handles) },
        drag: if b.kind == Kind::Digits { None } else { Some(button_press) },
        grab: b.size.0.max(b.size.1),
        set_on_press: true,
        live: false,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        markers: None,
        tag,
    }
}

/// The meters: 40 segments from -36 to 0 dBFS
const SEGMENTS: usize = 40;
const BOTTOM_DB: f32 = -36.0;
const SPAN_DB: f32 = 36.0;
/// The bars' box on the panel, and where each pair sits (picture's pixels: left edge, top of the first bar)
const METER_SIZE: (f32, f32) = (119.0, 22.0);
const METERS: [(f32, f32); 2] = [(248.0, 345.0), (1012.0, 345.0)];

fn segment_colour(db: f32) -> Rgba {
    if db < -6.0 {
        Rgba::rgb(48, 96, 255)
    } else if db < 0.0 {
        Rgba::rgb(110, 160, 255)
    } else {
        Rgba::rgb(210, 230, 255)
    }
}

fn lit(level: f32) -> usize {
    let l = if level.is_finite() { level.max(BOTTOM_DB) } else { BOTTOM_DB };
    (((l - BOTTOM_DB) / SPAN_DB) * SEGMENTS as f32).round().clamp(0.0, SEGMENTS as f32) as usize
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let pitch = cx.w / SEGMENTS as f32;
    for row in 0..2 {
        let n = lit(cx.live(cx.tag as usize * 2 + row, BOTTOM_DB));
        let y = row as f32 * 14.0;
        for i in 0..SEGMENTS {
            let db = BOTTOM_DB + SPAN_DB * (i as f32 + 0.5) / SEGMENTS as f32;
            let colour = if i < n { segment_colour(db) } else { Rgba::alpha(40, 70, 190, 40) };
            c.fill_rect(i as f32 * pitch + 0.3, y, pitch - 0.6, 8.0, colour);
        }
    }
}

fn meter(tag: u32) -> SurfaceSpec {
    SurfaceSpec {
        w: METER_SIZE.0,
        h: METER_SIZE.1,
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
        tag,
    }
}

fn freq_text(v: f64) -> String {
    if v >= 1000.0 { format!(" {:.1} kHz", v / 1000.0) } else { format!(" {v:.0} Hz") }
}

const TYPE_NAMES: [&str; 5] = ["(HIGH PASS)", "(BANDPASS)", "(FLAT)", "(BANDSTOP)", "(LOW PASS)"];

fn type_text(v: f64) -> String {
    format!(" {}", TYPE_NAMES[v.round().clamp(0.0, 4.0) as usize])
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
        let c = at(c);
        let mut k = knob(param, c.0 - w / 2.0, c.1 - h / 2.0, KnobStyle::Analog(kind), step, name, hint, unit);
        if let Some(f) = f {
            k = k.unit_of(f);
        }
        controls.push(k);
    };
    for (keys, dy) in [(&M_KEYS, 0.0), (&S_KEYS, DY)] {
        for (i, (suffix, c, kind, step, name, hint, unit)) in STRIP_KNOBS.iter().enumerate() {
            let _ = suffix;
            let f: Option<fn(f64) -> String> = match i {
                0 => Some(freq_text),
                3 => Some(type_text),
                _ => None,
            };
            add(keys[i], *kind, (c.0, c.1 + dy), *step, name, hint, if f.is_some() { "" } else { unit }, f);
        }
    }
    for (key, c, step, name, hint, unit) in GLOBAL_KNOBS {
        add(key, AnalogKnob::Urei1176Small, c, step, name, hint, unit, None);
    }
    for tag in 0..(10 + GLOBAL_BUTTONS.len()) as u32 {
        let b = button(tag);
        let c = at(b.at);
        let (w, h) = (b.size.0 + 6.0, b.size.1 + 6.0);
        let name = match (b.kind, b.key) {
            (_, k) if k.ends_with("_in") => "In/out",
            (_, k) if k.ends_with("_solo") => "Solo saturation",
            (_, k) if k.ends_with("_alt") => "Alt tube",
            (_, k) if k.ends_with("_air") => "Air",
            (_, k) if k.ends_with("_bypass") => "Bypass channel",
            (Kind::Mode, _) => "Stereo mode",
            (Kind::Prev, _) => "Previous TMT channel",
            (Kind::Next, _) => "Next TMT channel",
            (Kind::Digits, _) => "TMT channels",
            (Kind::Random, _) => "Random channel",
            (Kind::Square, "link") => "Parameter link",
            (Kind::Square, _) => "M/S",
            (Kind::MeterButton, _) => "Meter mode",
            _ => "Calibration",
        };
        controls.push(surface(button_surface(tag), b.key, c.0 - w / 2.0, c.1 - h / 2.0, name));
    }
    for (i, (mx, my)) in METERS.into_iter().enumerate() {
        let c = at((mx, my));
        controls.push(surface(meter(i as u32), "level", c.0, c.1, if i == 0 { "Input meter" } else { "Output meter" }));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(6, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &[],
        fill: 0x1a1a1c,
        controls,
        labels: vec![],
        file_drop: None,
    }
});

#[cfg(test)]
mod tests {
    use super::*;

    /// Every control's parameter is in the plugin's schema, and the face is saved as a picture (`LM_RACK_FACES=<dir>`,
    /// else the temporary directory's `lm-rack-faces/`) with a few controls moved and the meters lit
    #[test]
    fn face_matches_the_plugin_and_is_pictured() {
        let d = &lm_plugins_analog::bad_hg2ms::DESCRIPTOR;
        let schema = (d.schemas)().remove(0);
        for c in &PANEL.controls {
            let id = match &c.kind {
                crate::spec::Kind::Knob(k) => k.param,
                crate::spec::Kind::Surface(s) => s.primary,
                _ => continue,
            };
            if id != "level" {
                assert!(schema.find_param(id).is_some(), "{id}");
            }
        }
        let lit = ["m_in", "m_air", "s_alt", "s_solo", "ms", "analog", "link", "meter"];
        let of = |k: &str| {
            let p = schema.find_param(k).unwrap();
            let v = match k {
                "tmt" => 19.0,
                "m_type" => 1.0,
                "s_type" => 3.0,
                "analog" => 1.0,
                k if lit.contains(&k) => 1.0,
                _ => p.def,
            };
            (v, p.min, p.max)
        };
        let frame = [-14.0f32, -18.0, -9.0, -3.0];
        let dir = std::env::var("LM_RACK_FACES")
            .map_or_else(|_| std::env::temp_dir().join("lm-rack-faces"), std::path::PathBuf::from);
        std::fs::create_dir_all(&dir).unwrap();
        crate::rackkit::preview(&PANEL, &of, &frame, 2.0).save_png(&dir.join("bad-hg2ms.png").to_string_lossy());
    }
}
