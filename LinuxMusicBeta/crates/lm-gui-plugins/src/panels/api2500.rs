//! API 2500+ stereo bus compressor (lm-plugins-analog `api2500`): the unit as it is, a 2U rack panel (the artwork:
//! `assets-src/api2500/faceplate.py`, from the front-panel drawing in API's 2500+ manual). COMPRESSOR: THRESH (and
//! its red over-threshold light), ATTACK, RATIO, RELEASE and its VARIABLE knob; TONE: the KNEE, THRUST and TYPE
//! buttons, each with its lights; LINK: L/R LINK and SHAPE; OUTPUT: MANUAL make-up GAIN, GAIN, IN, BYP, BLEND and MIX;
//! the two VU meters and the METER button (GR, OUT, IN). The stepped knobs sit at the real unit's seven positions.
//! Its back (the button at the lower right): what the program adds, the output TRANSFORMER and the reference unit.
//!
//! The meters read the live frame (each channel: gain reduction in dB, input and output in dBu, the threshold light)
//! with a VU's movement: 0 VU is +4 dBu; in GR the needle falls from 0 VU by the dB of reduction.
//! TYPE has a third position the real unit does not (COMBO: both lights); the real one is a toggle.

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{
    Bind, PanelSpec, StaticText, SurfaceCx, SurfaceHandle, SurfaceSpec, Text, button, knob, led, surface,
};
use crate::widgets::{KnobStyle, LedColor};
use crate::{RackWidth, rack_size};

pub const ID: &str = "api2500";

static FRONT: Asset = asset!("api2500/front.svg");
static BACK: Asset = asset!("api2500/back.svg");
static FLIP: Asset = asset!("api2500/flip.png");
static FLIP_LIT: Asset = asset!("api2500/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places (faceplate.py's output)
const THRESH: (f32, f32) = (28.0, 91.2);
const ATTACK: (f32, f32) = (74.7, 90.1);
const RATIO: (f32, f32) = (123.0, 91.2);
const RELEASE: (f32, f32) = (171.3, 90.1);
const VARIABLE: (f32, f32) = (219.6, 91.2);
const LINK: (f32, f32) = (358.1, 88.5);
const GAIN: (f32, f32) = (453.1, 92.2);
const MIX: (f32, f32) = (514.2, 92.2);
const THRESHOLD_LED: (f32, f32) = (27.0, 40.8);
const VU_FACES: [(f32, f32); 2] = [(544.8, 11.7), (637.2, 11.7)];
const VU_FACE: (f32, f32) = (80.0, 64.0);
/// The needle's pivot below the face's middle, and the arc's radius
const PIVOT_BELOW: f32 = 18.0;
const RADIUS: f32 = 56.0;
const BUTTON: f32 = 13.0;

#[derive(Clone, Copy)]
enum Light {
    Red,
    Orange,
    Green,
}

/// One button with its lights: the parameter, its positions, the button's centre, the lights (centre, colour) and
/// which of them each position lights (a bit mask by light)
struct Switch {
    key: &'static str,
    name: &'static str,
    positions: u8,
    at: (f32, f32),
    lights: &'static [((f32, f32), Light)],
    /// The lights lit at each position (bits by light index), the button itself tinted when `tint` is set
    lit: &'static [u8],
    tint: Option<Light>,
}

static SWITCHES: [Switch; 9] = [
    Switch {
        key: "knee",
        name: "Knee",
        positions: 3,
        at: (264.7, 95.4),
        lights: &[((260.5, 41.3), Light::Red), ((260.5, 57.8), Light::Orange), ((260.5, 74.2), Light::Green)],
        lit: &[0b001, 0b010, 0b100],
        tint: None,
    },
    Switch {
        key: "thrust",
        name: "Thrust",
        positions: 3,
        at: (290.4, 95.4),
        lights: &[((287.9, 41.3), Light::Red), ((287.9, 57.8), Light::Orange), ((287.9, 74.2), Light::Green)],
        // NORM (0) the green, MED the orange, LOUD the red
        lit: &[0b100, 0b010, 0b001],
        tint: None,
    },
    Switch {
        key: "type",
        name: "Type",
        positions: 3,
        at: (317.8, 95.4),
        lights: &[((315.6, 57.8), Light::Orange), ((315.6, 74.2), Light::Green)],
        // NEW the orange, OLD the green, COMBO both
        lit: &[0b01, 0b10, 0b11],
        tint: None,
    },
    Switch {
        key: "linkShape",
        name: "Shape",
        positions: 3,
        at: (396.7, 95.4),
        lights: &[((393.7, 56.7), Light::Green), ((393.7, 73.7), Light::Green)],
        // FAST the first, SLOW the second, BOTH both
        lit: &[0b01, 0b10, 0b11],
        tint: None,
    },
    Switch { key: "manualGain", name: "Manual make-up gain", positions: 2, at: (424.1, 95.4), lights: &[], lit: &[0, 0], tint: Some(Light::Red) },
    Switch { key: "in", name: "In", positions: 2, at: (485.3, 30.2), lights: &[], lit: &[0, 0], tint: Some(Light::Green) },
    Switch { key: "bypass", name: "Bypass", positions: 2, at: (511.0, 30.2), lights: &[], lit: &[0, 0], tint: Some(Light::Red) },
    Switch {
        key: "blend",
        name: "Blend",
        positions: 3,
        at: (485.3, 95.4),
        lights: &[((483.7, 56.7), Light::Green), ((483.7, 73.7), Light::Green)],
        // off, X (crossfade), || (parallel)
        lit: &[0b00, 0b01, 0b10],
        tint: None,
    },
    Switch {
        key: "meter",
        name: "Meter",
        positions: 3,
        at: (738.7, 95.4),
        lights: &[((736.5, 41.3), Light::Red), ((736.5, 57.2), Light::Orange), ((736.5, 73.7), Light::Green)],
        // GR, OUT, IN
        lit: &[0b001, 0b010, 0b100],
        tint: None,
    },
];

fn light_color(l: Light, on: bool) -> Rgba {
    let (r, g, b) = match l {
        Light::Red => (240, 50, 36),
        Light::Orange => (255, 160, 30),
        Light::Green => (70, 220, 80),
    };
    if on { Rgba::rgb(r, g, b) } else { Rgba::rgb(r / 7 + 8, g / 7 + 8, b / 7 + 8) }
}

fn draw_light(c: &mut Canvas, at: (f32, f32), l: Light, on: bool) {
    if on {
        c.fill_circle(at.0, at.1, 4.2, &Paint::Solid(Rgba { a: 0.22, ..light_color(l, true) }));
    }
    c.fill_circle(at.0, at.1, 2.5, &Paint::Solid(Rgba::rgb(10, 10, 10)));
    c.fill_circle(at.0, at.1, 2.0, &Paint::Solid(light_color(l, on)));
    if on {
        c.fill_circle(at.0 - 0.6, at.1 - 0.7, 0.7, &Paint::Solid(Rgba::alpha(255, 255, 255, 170)));
    }
}

/// The surface's rectangle in the panel: the button and the lights with their margin
fn bounds(s: &Switch) -> (f32, f32, f32, f32) {
    let (mut x0, mut y0) = (s.at.0 - BUTTON / 2.0 - 1.0, s.at.1 - BUTTON / 2.0 - 1.0);
    let (mut x1, mut y1) = (s.at.0 + BUTTON / 2.0 + 1.0, s.at.1 + BUTTON / 2.0 + 1.0);
    for ((x, y), _) in s.lights {
        x0 = x0.min(x - 5.0);
        y0 = y0.min(y - 5.0);
        x1 = x1.max(x + 5.0);
        y1 = y1.max(y + 5.0);
    }
    (x0.floor(), y0.floor(), (x1 - x0.floor()).ceil(), (y1 - y0.floor()).ceil())
}

fn position(s: &Switch, v: f64) -> usize {
    (v.round().max(0.0) as usize).min(s.positions as usize - 1)
}

fn draw_switch(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let s = &SWITCHES[cx.tag as usize];
    let (ox, oy, _, _) = bounds(s);
    let p = position(s, (cx.param)(s.key));
    for (i, (at, l)) in s.lights.iter().enumerate() {
        draw_light(c, (at.0 - ox, at.1 - oy), *l, s.lit[p] >> i & 1 == 1);
    }
    // The button: a light grey square, tinted when it is lit
    let (x, y) = (s.at.0 - ox, s.at.1 - oy);
    let half = BUTTON / 2.0;
    c.fill_rect(x - half - 0.8, y - half - 0.8, BUTTON + 1.6, BUTTON + 1.6, Rgba::rgb(60, 60, 62));
    let face = match s.tint {
        Some(l) if p == 1 => light_color(l, true),
        _ => Rgba::rgb(196, 196, 194),
    };
    c.fill_rect(x - half, y - half, BUTTON, BUTTON, face);
    c.fill_rect(x - half, y - half, BUTTON, 1.2, Rgba::alpha(255, 255, 255, 110));
    c.fill_rect(x - half, y + half - 1.2, BUTTON, 1.2, Rgba::alpha(0, 0, 0, 60));
}

fn switch_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    let s = &SWITCHES[cx.tag as usize];
    let (ox, oy, _, _) = bounds(s);
    vec![SurfaceHandle { x: s.at.0 - ox, y: s.at.1 - oy }]
}

/// A press moves the switch to its next position (a toggle of two, a cycle of three)
fn switch_press(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    let s = &SWITCHES[cx.tag as usize];
    let p = position(s, (cx.base)(s.key));
    vec![(s.key, ((p + 1) % s.positions as usize) as f64)]
}

fn switch_surface(i: usize) -> SurfaceSpec {
    let s = &SWITCHES[i];
    let (_, _, w, h) = bounds(s);
    SurfaceSpec {
        w,
        h,
        primary: s.key,
        reads: std::slice::from_ref(&s.key),
        field_reads: &[],
        draw: draw_switch,
        texts: None,
        handles: Some(switch_handles),
        drag: Some(switch_press),
        grab: BUTTON,
        set_on_press: true,
        live: false,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        markers: None,
        field_drag: None,
        tag: i as u32,
    }
}

/// The over-threshold light: red when either channel is over
fn draw_threshold(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let over = |i: usize| cx.frame.get(i).copied().unwrap_or(0.0) >= 0.5;
    draw_light(c, (cx.w / 2.0, cx.h / 2.0), Light::Red, over(3) || over(7));
}

/// The needle's deflection (0 to 1 of the scale) at a VU reading: linear in voltage, +3 VU at full
fn deflection(vu: f64) -> f32 {
    ((10f64.powf(vu / 20.0) / 10f64.powf(3.0 / 20.0)) as f32).clamp(0.0, 1.05)
}

/// What a meter reads from a frame: the gain reduction below 0 VU (GR), or the level against +4 dBu (OUT, IN)
fn reading(frame: &[f32], channel: usize, meter: f64) -> f32 {
    let value = |i: usize| frame.get(4 * channel + i).copied().filter(|v| v.is_finite());
    let Some(gr) = value(0) else { return 0.0 };
    match meter.round() as i64 {
        0 => deflection(-f64::from(gr.max(0.0))),
        m => {
            let dbu = value(if m == 1 { 2 } else { 1 }).map_or(-120.0, f64::from);
            deflection(dbu - 4.0)
        }
    }
}

fn draw_vu(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let meter = (cx.param)("meter");
    let ch = cx.tag as usize;
    let history: Vec<(f32, f32)> = cx
        .history
        .iter()
        .map(|(age, frame)| (*age, reading(frame, ch, meter)))
        .chain([(0.0, reading(cx.frame, ch, meter))])
        .collect();
    let f = crate::analogwidgets::vu_ballistics(&history);
    let angle = (-42.0 + 84.0 * f).to_radians();
    let pivot = (cx.w / 2.0, cx.h + PIVOT_BELOW);
    let at = |r: f32| (pivot.0 + r * angle.sin(), pivot.1 - r * angle.cos());
    let from = PIVOT_BELOW / angle.cos().max(0.2) - 1.0;
    let (p, q) = (at(from), at(RADIUS + 1.0));
    c.line((p.0 + 1.0, p.1 + 1.4), (q.0 + 1.0, q.1 + 1.4), 0.9, Cap::Round, &Paint::Solid(Rgba::alpha(60, 45, 20, 70)));
    c.line(p, q, 0.8, Cap::Round, &Paint::Solid(Rgba::rgb(206, 40, 28)));
    c.fill_polygon(
        &[(0.0, 0.0), (cx.w * 0.42, 0.0), (cx.w * 0.18, cx.h), (0.0, cx.h)],
        &Paint::Solid(Rgba::alpha(255, 255, 255, 18)),
    );
}

fn vu(ch: u32) -> SurfaceSpec {
    SurfaceSpec {
        w: VU_FACE.0,
        h: VU_FACE.1,
        primary: "meter",
        reads: &["meter"],
        field_reads: &[],
        draw: draw_vu,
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
        field_drag: None,
        tag: ch,
    }
}

fn threshold_light() -> SurfaceSpec {
    SurfaceSpec { draw: draw_threshold, w: 10.0, h: 10.0, ..vu(0) }
}

// The knobs' texts: what each position of a stepped knob is (the plugin's switches: `api2500::RATIO_MARKS` and the
// others; the face does not depend on the plugin crate, a test checks the two agree)
const RATIOS: [&str; 7] = ["1.5:1", "2:1", "3:1", "4:1", "6:1", "10:1", "\u{221e}:1"];
const ATTACKS_MS: [f64; 7] = [0.03, 0.1, 0.3, 1.0, 3.0, 10.0, 30.0];
const RELEASES: [f64; 6] = [0.05, 0.1, 0.2, 0.5, 1.0, 2.0];
const LINKS: [f64; 7] = [0.0, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0];

fn at_step(v: f64, len: usize) -> usize {
    (v.round().max(0.0) as usize).min(len - 1)
}

fn ratio_text(v: f64) -> String {
    format!(" ({})", RATIOS[at_step(v, 7)])
}

fn attack_text(v: f64) -> String {
    format!(" ({} ms)", ATTACKS_MS[at_step(v, 7)])
}

fn release_text(v: f64) -> String {
    match RELEASES.get(v.round().max(0.0) as usize) {
        Some(t) => format!(" ({t} s)"),
        None => " (VARIABLE)".into(),
    }
}

fn link_text(v: f64) -> String {
    match LINKS[at_step(v, 7)] {
        x if x <= 0.0 => " (IND)".into(),
        x => format!(" ({} %)", (x * 100.0).round()),
    }
}

/// The variable release: 50 ms to 3 s, logarithmic
fn variable_text(v: f64) -> String {
    format!(" ({:.2} s)", 0.05 * 60f64.powf(v.clamp(0.0, 1.0)))
}

fn back_label(x: f32, y: f32, text: &'static str) -> StaticText {
    StaticText { x, y, px: 9.0, text: Text::new(text), color: 0xd4d8da, view: Some(1) }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let style = |s: AnalogKnob| KnobStyle::Analog(s);
    let at = |k: AnalogKnob, c: (f32, f32)| {
        let (w, h) = k.size();
        (c.0 - w / 2.0, c.1 - h / 2.0)
    };
    let big = AnalogKnob::Api2500Big;
    let small = AnalogKnob::Api2500Small;
    let mut controls = Vec::new();
    let mut add = |param: &'static str, kind: AnalogKnob, c: (f32, f32), step: f64, name: &'static str, hint: &'static str, unit: &'static str, f: Option<fn(f64) -> String>| {
        let (x, y) = at(kind, c);
        let mut k = knob(param, x, y, style(kind), step, name, hint, unit).in_view_n(0);
        if let Some(f) = f {
            k = k.unit_of(f);
        }
        controls.push(k);
    };
    add("threshold", AnalogKnob::Api2500Thresh, THRESH, 0.1, "Threshold", "Threshold:", "dBu", None);
    add("attack", big, ATTACK, 1.0, "Attack", "Attack:", "", Some(attack_text));
    add("ratio", big, RATIO, 1.0, "Ratio", "Ratio:", "", Some(ratio_text));
    add("release", big, RELEASE, 1.0, "Release", "Release:", "", Some(release_text));
    add("releaseVar", small, VARIABLE, 0.01, "Variable release", "Variable release:", "", Some(variable_text));
    add("link", big, LINK, 1.0, "L/R link", "L/R link:", "", Some(link_text));
    add("gain", AnalogKnob::Api2500Red, GAIN, 0.1, "Make-up gain", "Make-up gain:", "dB", None);
    add("mix", AnalogKnob::Api2500Blue, MIX, 0.01, "Mix", "Mix:", "", None);
    for i in 0..SWITCHES.len() {
        let s = &SWITCHES[i];
        let (x, y, _, _) = bounds(s);
        controls.push(surface(switch_surface(i), s.key, x, y, s.name).in_view_n(0));
    }
    controls.push(
        surface(
            threshold_light(),
            "overThreshold",
            THRESHOLD_LED.0 - 5.0,
            THRESHOLD_LED.1 - 5.0,
            "Over threshold",
        )
        .in_view_n(0),
    );
    for (i, (x, y)) in VU_FACES.iter().enumerate() {
        controls.push(surface(vu(i as u32), if i == 0 { "vuLeft" } else { "vuRight" }, *x, *y, "VU meter").in_view_n(0));
    }
    // The back
    controls.push(
        led(Bind::Switch { param: "transformer" }, "transformer", 160.0, 104.0, LedColor::Green, "", "Output transformer")
            .in_view_n(1),
    );
    controls.push(
        led(Bind::Flag { field: "reference" }, "reference", 420.0, 122.0, LedColor::Yellow, "", "Reference unit")
            .in_view_n(1),
    );
    controls.push(button(Bind::View(1), "rear", 733.0, 2.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 733.0, 2.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x0e0e0f,
        controls,
        labels: vec![
            back_label(180.0, 103.0, "Output transformer (the 2500+'s)"),
            back_label(440.0, 121.0, "Reference unit (every part at its value)"),
        ],
        file_drop: None,
    }
});

#[cfg(test)]
mod tests {
    use super::*;

    /// The face's marks are the plugin's
    #[test]
    fn marks_agree_with_the_plugin() {
        use lm_plugins_analog::api2500 as p;
        for (i, (_, ratio)) in p::RATIO_MARKS.iter().enumerate() {
            assert_eq!(ratio_text(i as f64).trim(), format!("({})", RATIOS[i]));
            assert!(*ratio >= 1.5);
        }
        for (i, a) in p::ATTACK_MARKS.iter().enumerate() {
            assert!((a * 1000.0 - ATTACKS_MS[i]).abs() < 1e-9);
        }
        assert_eq!(p::RELEASE_MARKS, RELEASES);
        assert_eq!(p::LINK_MARKS, LINKS);
        assert!((p::release_seconds(6.0, 0.37) - 0.05 * 60f64.powf(0.37)).abs() < 1e-12);
    }
}
