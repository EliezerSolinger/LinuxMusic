//! SSL 4000 G series stereo bus compressor (lm-plugins-analog `ssl-bus-comp`): a 2U rack panel as the maker's G series
//! compressor (the artwork: `assets-src/ssl-bus-comp/faceplate.py`, measured from the maker's product photograph).
//! THRESHOLD, ATTACK, RATIO, RELEASE (with AUTO) and MAKE-UP in blue-capped knobs, the COMPRESSION meter, the COMPRESSOR
//! key (IN), and what the plugin adds: a STEREO LINK key and the Bus+'s SIDE-CHAIN high-pass knob, in the place of the
//! real unit's EXTERNAL SIDE-CHAIN key and AUTO FADE section.
//!
//! The meter reads the live frame (the gain reduction of the louder channel, 0 to 20 dB, at a VU's movement).

use std::sync::LazyLock;

use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx, SurfaceHandle, SurfaceSpec, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "ssl-bus-comp";

static FRONT: Asset = asset!("ssl-bus-comp/front.svg");
pub static ASSETS: &[&Asset] = &[&FRONT];

/// The places (faceplate.py's output)
const THRESHOLD: (f32, f32) = (195.9, 91.0);
const ATTACK: (f32, f32) = (255.0, 91.0);
const RATIO: (f32, f32) = (309.1, 91.0);
const RELEASE: (f32, f32) = (376.6, 91.0);
const MAKEUP: (f32, f32) = (436.6, 91.0);
const HIGH_PASS: (f32, f32) = (640.0, 91.0);
/// The keys: parameter, name, place
const KEYS: [(&str, &str, (f32, f32)); 2] =
    [("in", "Compressor in", (499.9, 90.0)), ("link", "Stereo link", (554.0, 90.0))];
static KEY_PARAMS: [&str; 2] = [KEYS[0].0, KEYS[1].0];
const KEY: f32 = 20.0;
/// The meter's window (top-left, size), the needle's pivot below its bottom edge, the arc's radius and half sweep
const WINDOW: (f32, f32) = (81.0, 28.0);
const WINDOW_SIZE: (f32, f32) = (74.4, 52.0);
const PIVOT_BELOW: f32 = 12.0;
const RADIUS: f32 = 36.0;
const SWEEP: f32 = 42.0;
/// The scale's top (dB of compression)
const SCALE_DB: f32 = 20.0;

const RATIOS: [&str; 3] = ["2:1", "4:1", "10:1"];
const ATTACKS_MS: [f64; 6] = [0.1, 0.3, 1.0, 3.0, 10.0, 30.0];
const RELEASES: [f64; 4] = [0.1, 0.3, 0.6, 1.2];

fn at_step(v: f64, len: usize) -> usize {
    (v.round().max(0.0) as usize).min(len - 1)
}

fn ratio_text(v: f64) -> String {
    format!(" ({})", RATIOS[at_step(v, 3)])
}

fn attack_text(v: f64) -> String {
    format!(" ({} ms)", ATTACKS_MS[at_step(v, 6)])
}

fn release_text(v: f64) -> String {
    match RELEASES.get(v.round().max(0.0) as usize) {
        Some(t) => format!(" ({t} s)"),
        None => " (AUTO)".into(),
    }
}

fn hp_text(v: f64) -> String {
    if v < 10.0 { " (OFF)".into() } else { format!(" ({} Hz)", v.round()) }
}

fn bounds_of(at: (f32, f32)) -> (f32, f32) {
    (at.0 - KEY / 2.0 - 2.0, at.1 - KEY / 2.0 - 2.0)
}

/// The key's lens, amber and lit when the parameter is on (a dull cream when off)
fn draw_key(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (key, _, _) = KEYS[cx.tag as usize];
    let on = (cx.param)(key) >= 0.5;
    let (x, y) = (cx.w / 2.0, cx.h / 2.0);
    let half = KEY / 2.0;
    // (the plate's frame and cap are in the artwork; here the lens over them)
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
    let (key, _, _) = KEYS[cx.tag as usize];
    vec![(key, if (cx.base)(key) >= 0.5 { 0.0 } else { 1.0 })]
}

fn key_surface(i: usize) -> SurfaceSpec {
    let (key, _, _) = KEYS[i];
    SurfaceSpec {
        w: KEY + 4.0,
        h: KEY + 4.0,
        primary: key,
        reads: std::slice::from_ref(&KEY_PARAMS[i]),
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

/// The compression the louder channel shows (dB, 0 or more)
fn reading(frame: &[f32]) -> f32 {
    let gr = |i: usize| frame.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
    (gr(0).max(gr(4)).max(0.0) / SCALE_DB).clamp(0.0, 1.05)
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let history: Vec<(f32, f32)> = cx
        .history
        .iter()
        .map(|(age, frame)| (*age, reading(frame)))
        .chain([(0.0, reading(cx.frame))])
        .collect();
    let f = crate::analogwidgets::vu_ballistics(&history);
    let angle = (-SWEEP + 2.0 * SWEEP * f).to_radians();
    let pivot = (cx.w / 2.0, cx.h + PIVOT_BELOW);
    let at = |r: f32| (pivot.0 + r * angle.sin(), pivot.1 - r * angle.cos());
    let from = PIVOT_BELOW / angle.cos().max(0.2) - 1.0;
    let (p, q) = (at(from), at(RADIUS + 1.5));
    c.line((p.0 + 0.5, p.1 + 0.7), (q.0 + 0.5, q.1 + 0.7), 0.9, Cap::Round, &Paint::Solid(Rgba::alpha(0, 0, 0, 120)));
    c.line(p, q, 0.75, Cap::Round, &Paint::Solid(Rgba::rgb(244, 246, 250)));
    // the glass's reflection
    c.fill_polygon(
        &[(0.0, 0.0), (cx.w * 0.45, 0.0), (cx.w * 0.2, cx.h), (0.0, cx.h)],
        &Paint::Solid(Rgba::alpha(255, 255, 255, 10)),
    );
}

fn meter() -> SurfaceSpec {
    SurfaceSpec {
        w: WINDOW_SIZE.0,
        h: WINDOW_SIZE.1,
        primary: "in",
        reads: &[],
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
    let style = |s: AnalogKnob| KnobStyle::Analog(s);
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
        let mut k = knob(param, c.0 - w / 2.0, c.1 - h / 2.0, style(kind), step, name, hint, unit);
        if let Some(f) = f {
            k = k.unit_of(f);
        }
        controls.push(k);
    };
    add("threshold", AnalogKnob::SslBlue, THRESHOLD, 0.1, "Threshold", "Threshold:", "dBu", None);
    add("attack", AnalogKnob::SslBlue, ATTACK, 1.0, "Attack", "Attack:", "", Some(attack_text));
    add("ratio", AnalogKnob::SslBlueRatio, RATIO, 1.0, "Ratio", "Ratio:", "", Some(ratio_text));
    add("release", AnalogKnob::SslBlue, RELEASE, 1.0, "Release", "Release:", "", Some(release_text));
    add("makeup", AnalogKnob::SslBlue, MAKEUP, 0.1, "Make-up", "Make-up:", "dB", None);
    add("sidechainHp", AnalogKnob::SslBlue, HIGH_PASS, 10.0, "Side-chain high-pass", "Side-chain high-pass:", "", Some(hp_text));
    for (i, (key, name, at)) in KEYS.iter().enumerate() {
        let (x, y) = bounds_of(*at);
        controls.push(surface(key_surface(i), key, x, y, name));
    }
    controls.push(surface(meter(), "compression", WINDOW.0, WINDOW.1, "Compression meter"));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &[],
        fill: 0xb9babe,
        controls,
        labels: vec![],
        file_drop: None,
    }
});

#[cfg(test)]
mod tests {
    use super::*;

    /// The face's marks are the plugin's
    #[test]
    fn marks_agree_with_the_plugin() {
        use lm_plugins_analog::ssl_bus_comp as p;
        for (i, r) in p::RATIO_MARKS.iter().enumerate() {
            assert_eq!(ratio_text(i as f64).trim(), format!("({}:1)", r));
        }
        for (i, a) in p::ATTACK_MARKS.iter().enumerate() {
            assert!((a * 1000.0 - ATTACKS_MS[i]).abs() < 1e-9);
        }
        assert_eq!(p::RELEASE_MARKS, RELEASES);
        assert_eq!(p::RELEASE_AUTO, RELEASES.len());
    }
}
