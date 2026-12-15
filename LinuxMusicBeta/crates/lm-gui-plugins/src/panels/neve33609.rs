//! Neve 33609/J (lm-plugins-analog `neve33609`): the unit as it is, a 2U rack panel laid out from the maker's own
//! front panel diagram (the artwork, `assets-src/neve33609/faceplate.py`). Each channel is a row: LIMIT (threshold
//! dBu in 12 positions, recovery ms in 6, the LIMIT IN and attack fast/slow rockers) and COMPRESS (threshold dBu in 16
//! positions, recovery ms in 6, gain, ratio in 5 positions, the COMPRESS IN rocker); then the lit BY PASS/IN and
//! MONO/STEREO switches, the two gain reduction meters (0 to 20 db) and the EXT/INT and POWER switches (the last two
//! have no parameter: drawn as the unit at rest, INT and POWER lit).
//!
//! The meters read the live frame's gain reductions (each channel's, in dB; a mono instance's one channel on both),
//! with a moving-coil movement's ballistics. The frame's mean squares are not shown: the unit has no level meter.

use std::sync::LazyLock;

use crate::analogwidgets::{self, AnalogKnob};
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Cap, Canvas, Paint, Rgba};
use super::neve1073::low_latency_lever;
use crate::spec::{PanelSpec, SurfText, SurfTextsFn, SurfaceCx, SurfaceHandle, SurfaceSpec, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "neve33609";

static FRONT: Asset = asset!("neve33609/front.svg");
pub static ASSETS: &[&Asset] = &[&FRONT];

/// The places on the artwork (faceplate.py's)
const ROWS: [f32; 2] = [42.0, 99.0];
const LIMIT_THRESHOLD_X: f32 = 83.0;
const LIMIT_RECOVERY_X: f32 = 131.0;
const LIMIT_IN_X: f32 = 174.0;
const ATTACK_X: f32 = 198.0;
const THRESHOLD_X: f32 = 244.0;
const RECOVERY_X: f32 = 292.0;
const GAIN_X: f32 = 337.0;
const RATIO_X: f32 = 384.0;
const COMPRESS_IN_X: f32 = 423.0;
/// BY PASS/IN and MONO/STEREO: (x0, y0, x1, y1)
const SWITCHES: [(f32, f32, f32, f32); 2] = [(447.0, 23.0, 482.0, 57.0), (447.0, 79.0, 482.0, 117.0)];
/// The meters' faces (x0, y0, x1, y1) and needle pivots
const METERS: [((f32, f32, f32, f32), (f32, f32)); 2] =
    [((499.0, 20.0, 566.0, 68.0), (532.5, 70.0)), ((581.0, 60.0, 648.0, 108.0), (614.5, 110.0))];
/// The LOW LATENCY lever's box's top-left corner (faceplate.py's LOW_LAT: the legend is under it)
const LOW_LAT_AT: (f32, f32) = (24.0, 53.0);
/// The scale's tick angles for 0, 4, 8, 12, 16 and 20 dB (degrees from upright), and its tick radii
const GR_ANGLES: [f32; 6] = [-57.0, -28.0, 0.0, 20.0, 36.0, 49.0];
const NEEDLE_TO: f32 = 34.0;

/// A channel's parameter keys: (limit threshold, limit recovery, limit in, attack, threshold, recovery, gain, ratio,
/// compress in)
type Keys = [&'static str; 9];
const KEYS: [Keys; 2] = [
    ["l_threshold", "l_recovery", "l_in", "l_attack", "c_threshold", "c_recovery", "c_gain", "c_ratio", "c_in"],
    ["l_threshold2", "l_recovery2", "l_in2", "l_attack2", "c_threshold2", "c_recovery2", "c_gain2", "c_ratio2", "c_in2"],
];

/// The needle's angle at @p db of gain reduction: the diagram's scale, linear between its ticks
fn angle(db: f32) -> f32 {
    let at = (db / 4.0).clamp(0.0, 5.2);
    let k = (at.floor() as usize).min(4);
    let f = at - k as f32;
    GR_ANGLES[k] + (GR_ANGLES[k + 1] - GR_ANGLES[k]) * f
}

fn reduction(frame: &[f32], channel: usize) -> f32 {
    frame.get(channel).copied().unwrap_or(0.0).max(0.0)
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let index = cx.tag as usize;
    let (face, pivot) = METERS[index];
    let history: Vec<(f32, f32)> = cx
        .history
        .iter()
        .map(|(age, frame)| (*age, reduction(frame, index) / 20.0))
        .chain([(0.0, reduction(cx.frame, index) / 20.0)])
        .collect();
    let db = analogwidgets::vu_ballistics(&history) * 20.0;
    let pivot = (pivot.0 - face.0, pivot.1 - face.1);
    let a = angle(db);
    // The needle comes out from under the face's lower edge
    let from = (pivot.1 - cx.h + 0.5) / a.to_radians().cos().max(0.2);
    analogwidgets::draw_needle_white(c, pivot, a, from, NEEDLE_TO);
    let band = [(0.0, 0.0), (cx.w * 0.42, 0.0), (cx.w * 0.18, cx.h), (0.0, cx.h)];
    c.fill_polygon(&band, &Paint::Solid(Rgba::alpha(255, 255, 255, 10)));
}

/// A small toggle lever (an in/out or fast/slow switch) as the photo shows it: a dark bushing and a pale rocker lever
/// with a bright tip, up (1) or down (0)
fn draw_rocker(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let up = (cx.param)(cx.primary) >= 0.5;
    let (w, h) = (cx.w, cx.h);
    let mid = (w / 2.0, h / 2.0);
    // The bushing and its slot in the plate
    c.fill_rect(mid.0 - 4.0, mid.1 - 3.0, 8.0, 6.0, Rgba::rgb(24, 26, 30));
    c.fill_circle(mid.0, mid.1, 3.2, &Paint::Solid(Rgba::rgb(70, 74, 80)));
    let tip = (mid.0, if up { 2.0 } else { h - 2.0 });
    c.line((mid.0 + 1.0, mid.1 + 1.2), (tip.0 + 1.0, tip.1 + 1.2), 4.4, Cap::Round, &Paint::Solid(Rgba::alpha(0, 0, 0, 80)));
    c.line(mid, tip, 4.4, Cap::Round, &Paint::Solid(Rgba::rgb(150, 152, 152)));
    c.line(mid, tip, 3.4, Cap::Round, &Paint::Solid(Rgba::rgb(226, 226, 220)));
    c.line((mid.0 - 0.8, mid.1), (tip.0 - 0.8, tip.1), 1.0, Cap::Round, &Paint::Solid(Rgba::alpha(255, 255, 255, 200)));
    c.fill_circle(tip.0, tip.1, 2.2, &Paint::Solid(Rgba::rgb(246, 246, 242)));
}

/// A lit two-window switch's windows (BY PASS/IN, MONO/STEREO): (top lit, y, height of each)
fn windows(cx: &SurfaceCx<'_>) -> ([bool; 2], f32) {
    let on = (cx.param)(cx.primary) >= 0.5;
    // BY PASS (the parameter on) is the top window; STEREO (on) is the bottom one
    let top_lit = if cx.primary == "bypass" { on } else { !on };
    ([top_lit, !top_lit], (cx.h - 6.0) / 2.0)
}

/// The window the parameter picks is lit (its legend, over it, is painted dark by [`lit_texts`])
fn draw_lit(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (lit, half) = windows(cx);
    for (k, lit) in lit.into_iter().enumerate() {
        if lit {
            let y = 3.0 + k as f32 * half + if k == 1 { 0.5 } else { 0.0 };
            c.fill_rect(3.0, y, cx.w - 6.0, half - 0.5, Rgba::rgb(255, 253, 236));
        }
    }
}

fn lit_texts(cx: &SurfaceCx<'_>) -> Vec<SurfText> {
    let (lit, half) = windows(cx);
    let legends = if cx.primary == "bypass" { ["BY PASS", "IN"] } else { ["MONO", "STEREO"] };
    let mut out = Vec::new();
    for k in 0..2 {
        if lit[k] {
            let y = 3.0 + k as f32 * half;
            out.push(SurfText {
                x: cx.w / 2.0,
                y: y + half / 2.0 + 1.7,
                px: 4.8,
                text: legends[k].to_string(),
                color: 0x111111,
                centered: true,
            });
        }
    }
    out
}

fn handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    vec![SurfaceHandle { x: cx.w / 2.0, y: cx.h / 2.0 }]
}

/// A press flips the switch
fn flip(cx: &SurfaceCx<'_>, _: usize, _: f32, _: f32) -> Vec<(&'static str, f64)> {
    let before = (cx.base)(cx.primary) >= 0.5;
    vec![(cx.primary, if before { 0.0 } else { 1.0 })]
}

fn switch(
    w: f32,
    h: f32,
    primary: &'static str,
    draw: crate::spec::SurfDrawFn,
    texts: Option<SurfTextsFn>,
) -> SurfaceSpec {
    SurfaceSpec {
        w,
        h,
        primary,
        reads: match primary {
            "bypass" => &["bypass"],
            "stereo" => &["stereo"],
            "l_in" => &["l_in"],
            "l_in2" => &["l_in2"],
            "c_in" => &["c_in"],
            "c_in2" => &["c_in2"],
            "l_attack" => &["l_attack"],
            _ => &["l_attack2"],
        },
        field_reads: &[],
        draw,
        texts,
        handles: Some(handles),
        drag: Some(flip),
        grab: f32::INFINITY,
        set_on_press: true,
        live: false,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        markers: None,
        tag: 0,
    }
}

fn meter_spec(index: usize) -> SurfaceSpec {
    let (face, _) = METERS[index];
    SurfaceSpec {
        w: face.2 - face.0,
        h: face.3 - face.1,
        primary: "bypass",
        reads: &["bypass"],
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
        tag: index as u32,
    }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    for (row, keys) in KEYS.iter().enumerate() {
        let y = ROWS[row];
        for (key, style, x, step, name, label) in [
            (keys[0], AnalogKnob::NeveLimitThreshold, LIMIT_THRESHOLD_X, 1.0, "Limit threshold", "Limit threshold:"),
            (keys[1], AnalogKnob::NeveRecovery, LIMIT_RECOVERY_X, 1.0, "Limit recovery", "Limit recovery:"),
            (keys[4], AnalogKnob::NeveThreshold, THRESHOLD_X, 1.0, "Compress threshold", "Compress threshold:"),
            (keys[5], AnalogKnob::NeveRecovery, RECOVERY_X, 1.0, "Compress recovery", "Compress recovery:"),
            (keys[6], AnalogKnob::NeveGain, GAIN_X, 0.5, "Compress gain", "Compress gain:"),
            (keys[7], AnalogKnob::NeveRatio, RATIO_X, 1.0, "Compress ratio", "Compress ratio:"),
        ] {
            let (w, h) = style.size();
            controls.push(knob(key, x - w / 2.0, y - h / 2.0, KnobStyle::Analog(style), step, name, label, ""));
        }
        for (key, x, name) in [
            (keys[2], LIMIT_IN_X, "Limit in"),
            (keys[3], ATTACK_X, "Limit attack (up fast, down slow)"),
            (keys[8], COMPRESS_IN_X, "Compress in"),
        ] {
            controls.push(surface(switch(14.0, 20.0, key, draw_rocker, None), key, x - 7.0, y - 10.0, name));
        }
    }
    // LOW LATENCY: the free strip of plate between the ear screws, left of the first LIMIT section (legend in the artwork)
    low_latency_lever(&mut controls, LOW_LAT_AT.0, LOW_LAT_AT.1, None);
    for (k, (key, name)) in [("bypass", "By-pass"), ("stereo", "Mono / stereo")].into_iter().enumerate() {
        let (x0, y0, x1, y1) = SWITCHES[k];
        controls.push(surface(switch(x1 - x0, y1 - y0, key, draw_lit, Some(lit_texts)), key, x0, y0, name));
    }
    for (i, name) in ["Gain reduction 1", "Gain reduction 2"].into_iter().enumerate() {
        let (face, _) = METERS[i];
        controls.push(surface(meter_spec(i), ["gr1", "gr2"][i], face.0, face.1, name));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &[],
        fill: 0x2a2c2f,
        controls,
        labels: Vec::new(),
        file_drop: None,
    }
});
