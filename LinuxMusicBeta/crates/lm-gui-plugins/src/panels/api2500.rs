//! API 2500+ stereo bus compressor (lm-plugins-analog `api2500`): the unit as it is, a 1U rack panel (the artwork:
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
const THRESH: (f32, f32) = (53.9, 43.0);
const ATTACK: (f32, f32) = (93.2, 42.5);
const RATIO: (f32, f32) = (132.5, 42.5);
const RELEASE: (f32, f32) = (172.6, 42.5);
const VARIABLE: (f32, f32) = (211.9, 43.7);
const LINK: (f32, f32) = (330.2, 40.4);
const GAIN: (f32, f32) = (407.0, 45.1);
const MIX: (f32, f32) = (458.9, 45.1);
const THRESHOLD_LED: (f32, f32) = (60.4, 20.0);
const VU_FACES: [(f32, f32); 2] = [(483.3, 4.5), (561.3, 4.5)];
const VU_FACE: (f32, f32) = (68.8, 32.0);
/// The needle's pivot below the face's bottom edge, the arc's radius and half sweep (degrees)
const PIVOT_BELOW: f32 = 14.0;
const RADIUS: f32 = 38.0;
const SWEEP: f32 = 42.0;
const BUTTON: f32 = 12.0;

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
        at: (252.3, 47.4),
        lights: &[((250.3, 20.0), Light::Red), ((250.3, 28.2), Light::Orange), ((250.3, 36.1), Light::Green)],
        lit: &[0b001, 0b010, 0b100],
        tint: None,
    },
    Switch {
        key: "thrust",
        name: "Thrust",
        positions: 3,
        at: (275.0, 47.4),
        lights: &[((272.5, 20.0), Light::Red), ((272.5, 28.2), Light::Orange), ((272.5, 36.1), Light::Green)],
        // NORM (0) the green, MED the orange, LOUD the red
        lit: &[0b100, 0b010, 0b001],
        tint: None,
    },
    Switch {
        key: "type",
        name: "Type",
        positions: 3,
        at: (297.2, 47.4),
        lights: &[((295.0, 28.2), Light::Orange), ((295.0, 36.1), Light::Green)],
        // NEW the orange, OLD the green, COMBO both
        lit: &[0b01, 0b10, 0b11],
        tint: None,
    },
    Switch {
        key: "linkShape",
        name: "Shape",
        positions: 3,
        at: (360.4, 47.4),
        lights: &[((358.1, 28.2), Light::Green), ((358.1, 35.6), Light::Green)],
        // FAST the first, SLOW the second, BOTH both
        lit: &[0b01, 0b10, 0b11],
        tint: None,
    },
    Switch { key: "manualGain", name: "Manual make-up gain", positions: 2, at: (383.4, 47.4), lights: &[], lit: &[0, 0], tint: Some(Light::Red) },
    Switch { key: "in", name: "In", positions: 2, at: (433.3, 13.0), lights: &[], lit: &[0, 0], tint: Some(Light::Green) },
    Switch { key: "bypass", name: "Bypass", positions: 2, at: (453.7, 13.0), lights: &[], lit: &[0, 0], tint: Some(Light::Red) },
    Switch {
        key: "blend",
        name: "Blend",
        positions: 3,
        at: (432.9, 47.4),
        lights: &[((430.9, 28.2), Light::Green), ((430.9, 36.1), Light::Green)],
        // off, X (crossfade), || (parallel)
        lit: &[0b00, 0b01, 0b10],
        tint: None,
    },
    Switch {
        key: "meter",
        name: "Meter",
        positions: 3,
        at: (642.9, 47.7),
        lights: &[((639.8, 19.7), Light::Red), ((639.8, 27.8), Light::Orange), ((639.8, 36.0), Light::Green)],
        // GR, OUT, IN
        lit: &[0b001, 0b010, 0b100],
        tint: None,
    },
];

fn light_color(l: Light, on: bool) -> Rgba {
    let (r, g, b) = match l {
        Light::Red => (240, 50, 36),
        Light::Orange => (255, 176, 30),
        Light::Green => (70, 224, 80),
    };
    if on { Rgba::rgb(r, g, b) } else { Rgba::rgb(r / 6 + 14, g / 6 + 14, b / 6 + 14) }
}

/// A lamp as the real unit's: a dark well with a ring of its colour, the lens lit from the parameter
fn draw_light(c: &mut Canvas, at: (f32, f32), l: Light, on: bool) {
    let ring = light_color(l, true);
    if on {
        c.fill_circle(at.0, at.1, 4.4, &Paint::Solid(Rgba { a: 0.20, ..ring }));
    }
    c.fill_circle(at.0, at.1, 2.7, &Paint::Solid(Rgba { a: if on { 0.95 } else { 0.55 }, ..ring }));
    c.fill_circle(at.0, at.1, 2.2, &Paint::Solid(Rgba::rgb(8, 8, 9)));
    c.fill_circle(at.0, at.1, 1.8, &Paint::Solid(light_color(l, on)));
    if on {
        c.fill_circle(at.0 - 0.5, at.1 - 0.6, 0.6, &Paint::Solid(Rgba::alpha(255, 255, 255, 170)));
    }
}

/// The surface's rectangle in the panel: the button and the lights with their margin
fn bounds(s: &Switch) -> (f32, f32, f32, f32) {
    let (mut x0, mut y0) = (s.at.0 - BUTTON / 2.0 - 1.0, s.at.1 - BUTTON / 2.0 - 1.0);
    let (mut x1, mut y1) = (s.at.0 + BUTTON / 2.0 + 1.0, s.at.1 + BUTTON / 2.0 + 1.0);
    for ((x, y), _) in s.lights {
        x0 = x0.min(x - 5.0);
        y0 = y0.min(y - 5.0).max(0.0);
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
    // The button: a square rounded translucent cap in a dark socket. The tone buttons are cream with an orange
    // underglow; MANUAL is red-pink, IN green (lit when engaged), BYP red (lit when in bypass)
    let (x, y) = (s.at.0 - ox, s.at.1 - oy);
    let half = BUTTON / 2.0;
    c.fill_rrect(x - half - 0.9, y - half - 0.9, BUTTON + 1.8, BUTTON + 1.8, 2.0, &Paint::Solid(Rgba::rgb(8, 8, 9)));
    let (face, glow) = match (s.tint, s.key) {
        (Some(Light::Green), _) => {
            (if p == 1 { Rgba::rgb(120, 244, 150) } else { Rgba::rgb(70, 150, 90) }, Rgba::rgb(60, 220, 90))
        }
        (Some(Light::Red), "manualGain") => {
            (if p == 1 { Rgba::rgb(255, 130, 140) } else { Rgba::rgb(226, 112, 122) }, Rgba::rgb(255, 80, 90))
        }
        (Some(_), _) => (if p == 1 { Rgba::rgb(255, 90, 96) } else { Rgba::rgb(160, 60, 66) }, Rgba::rgb(255, 50, 50)),
        _ => (Rgba::rgb(0xe6, 0xd8, 0xc4), Rgba::rgb(255, 150, 40)),
    };
    c.fill_rrect(x - half, y - half, BUTTON, BUTTON, 1.8, &Paint::Solid(face));
    let lit = s.tint.is_none() || p == 1;
    c.fill_rect(x - half + 1.2, y + half - 2.0, BUTTON - 2.4, 1.6, Rgba { a: if lit { 0.85 } else { 0.4 }, ..glow });
    c.fill_rect(x - half + 1.0, y - half + 0.6, BUTTON - 2.0, 1.1, Rgba::alpha(255, 255, 255, 120));
    c.fill_rect(x - half, y - half, BUTTON, 0.6, Rgba::alpha(255, 255, 255, 60));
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
    let angle = (-SWEEP + 2.0 * SWEEP * f).to_radians();
    let pivot = (cx.w / 2.0, cx.h + PIVOT_BELOW);
    let at = |r: f32| (pivot.0 + r * angle.sin(), pivot.1 - r * angle.cos());
    let from = PIVOT_BELOW / angle.cos().max(0.2) - 1.0;
    let (p, q) = (at(from), at(RADIUS + 1.0));
    c.line((p.0 + 0.8, p.1 + 1.0), (q.0 + 0.8, q.1 + 1.0), 0.8, Cap::Round, &Paint::Solid(Rgba::alpha(60, 45, 20, 70)));
    c.line(p, q, 0.6, Cap::Round, &Paint::Solid(Rgba::rgb(14, 14, 14)));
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
        led(Bind::Switch { param: "transformer" }, "transformer", 160.0, 30.0, LedColor::Green, "", "Output transformer")
            .in_view_n(1),
    );
    controls.push(
        led(Bind::Flag { field: "reference" }, "reference", 420.0, 46.0, LedColor::Yellow, "", "Reference unit")
            .in_view_n(1),
    );
    controls.push(button(Bind::View(1), "rear", 722.0, 2.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 722.0, 2.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(1, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x0e0e0f,
        controls,
        labels: vec![
            back_label(180.0, 29.0, "Output transformer (the 2500+'s)"),
            back_label(440.0, 45.0, "Reference unit (every part at its value)"),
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
