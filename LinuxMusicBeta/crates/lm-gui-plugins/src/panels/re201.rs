//! Roland RE-201 Space Echo (lm-plugins-analog `re201`): its face as it is (the artwork: `assets-src/re201/faceplate.py`,
//! from a public domain photograph), drawn the size of a 4U panel. The VU and PEAK LEVEL read the input; MODE
//! SELECTOR, REPEAT RATE, INTENSITY, ECHO and REVERB VOLUME, BASS, TREBLE and INSTRUMENT VOLUME turn; the two MIC
//! VOLUMEs are there but still (the plugin has one input: INSTRUMENT's).

use std::sync::LazyLock;

use crate::analogwidgets::{self, AnalogKnob};
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{Bind, PanelSpec, SurfaceCx, SurfaceSpec, button, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "re201";

static FRONT: Asset = asset!("re201/front.svg");
static BACK: Asset = asset!("re201/back.svg");
static FLIP: Asset = asset!("re201/flip.png");
static FLIP_LIT: Asset = asset!("re201/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// A knob: its parameter, centre, style, step, name, label
type KnobAt = (&'static str, (f32, f32), AnalogKnob, f64, &'static str, &'static str);

/// The places (faceplate.py's)
const KNOBS: [KnobAt; 8] = [
    ("bass", (436.0, 110.0), AnalogKnob::Re201, 0.01, "Bass", "Bass:"),
    ("treble", (508.0, 110.0), AnalogKnob::Re201, 0.01, "Treble", "Treble:"),
    ("reverb", (590.0, 110.0), AnalogKnob::Re201, 0.01, "Reverb volume", "Reverb volume:"),
    ("repeatRate", (436.0, 188.0), AnalogKnob::Re201, 0.01, "Repeat rate", "Repeat rate:"),
    ("intensity", (508.0, 188.0), AnalogKnob::Re201, 0.01, "Intensity", "Intensity:"),
    ("echo", (590.0, 188.0), AnalogKnob::Re201, 0.01, "Echo volume", "Echo volume:"),
    ("volume", (219.0, 188.0), AnalogKnob::Re201, 0.01, "Instrument volume", "Instrument volume:"),
    ("mode", (321.0, 142.0), AnalogKnob::Re201Mode, 1.0, "Mode selector", "Mode:"),
];
const MICS: [(f32, f32); 2] = [(50.0, 188.0), (135.0, 188.0)];
/// The VU's window, its needle's pivot below it, and PEAK LEVEL
const VU: (f32, f32, f32, f32) = (81.0, 59.0, 186.0, 117.0);
const PEAK: (f32, f32) = (50.0, 76.0);

/// The needle's deflection (0 to 1) at a VU reading: linear in voltage, +3 VU at full; 0 VU is +4 dBu at the input
fn deflection(dbu: f64) -> f32 {
    let vu = dbu - 4.0;
    (10f64.powf(vu / 20.0) / 10f64.powf(3.0 / 20.0)) as f32
}

fn reading(frame: &[f32]) -> f32 {
    deflection(f64::from(frame.first().copied().unwrap_or(-100.0)))
}

fn draw_vu(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let history: Vec<(f32, f32)> =
        cx.history.iter().map(|(age, frame)| (*age, reading(frame))).chain([(0.0, reading(cx.frame))]).collect();
    let f = analogwidgets::vu_ballistics(&history);
    // The scale: cream, the red past 0 VU
    c.fill_rect(2.0, 2.0, cx.w - 4.0, cx.h - 4.0, Rgba::rgb(222, 214, 186));
    let pivot = (cx.w / 2.0, cx.h + 22.0);
    for k in 0..=20 {
        let a = -42.0 + 84.0 * k as f32 / 20.0;
        let red = k >= 15;
        let (s, cs) = a.to_radians().sin_cos();
        let (r0, r1) = (54.0, if k % 5 == 0 { 62.0 } else { 58.0 });
        let p0 = (pivot.0 + r0 * s, pivot.1 - r0 * cs);
        let p1 = (pivot.0 + r1 * s, pivot.1 - r1 * cs);
        let color = if red { Rgba::rgb(190, 40, 30) } else { Rgba::rgb(40, 120, 70) };
        c.line(p0, p1, 1.2, crate::raster::Cap::Flat, &Paint::Solid(color));
    }
    let angle = -42.0 + 84.0 * f;
    analogwidgets::draw_needle(c, pivot, angle, 24.0, 66.0);
}

/// PEAK LEVEL and the still MIC VOLUMEs (the tag: 0 the LED, 1 and 2 the knobs)
fn draw_peak(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let lit = cx.frame.get(1).copied().unwrap_or(0.0) >= 0.5;
    let color = if lit { Rgba::rgb(255, 60, 40) } else { Rgba::rgb(70, 16, 12) };
    c.fill_circle(cx.w / 2.0, cx.h / 2.0, 5.0, &Paint::Solid(Rgba::rgb(20, 20, 20)));
    c.fill_circle(cx.w / 2.0, cx.h / 2.0, 3.8, &Paint::Solid(color));
}

fn draw_mic(c: &mut Canvas, _: &SurfaceCx<'_>) {
    analogwidgets::draw_knob(c, AnalogKnob::Re201, -135, true);
}

fn live(w: f32, h: f32, draw: fn(&mut Canvas, &SurfaceCx<'_>), live: bool, tag: u32) -> SurfaceSpec {
    SurfaceSpec {
        w,
        h,
        primary: "volume",
        reads: &[],
        field_reads: &[],
        draw,
        texts: None,
        handles: None,
        drag: None,
        grab: 0.0,
        set_on_press: false,
        live,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        markers: None,
        tag,
    }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    for (key, (x, y), style, step, name, label) in KNOBS {
        let (w, h) = style.size();
        controls
            .push(knob(key, x - w / 2.0, y - h / 2.0, KnobStyle::Analog(style), step, name, label, "").in_view_n(0));
    }
    let (w, h) = AnalogKnob::Re201.size();
    for (i, (x, y)) in MICS.into_iter().enumerate() {
        let id = if i == 0 { "mic1" } else { "mic2" };
        controls.push(
            surface(live(w, h, draw_mic, false, 1 + i as u32), id, x - w / 2.0, y - h / 2.0, "Mic volume").in_view_n(0),
        );
    }
    controls.push(surface(live(VU.2 - VU.0, VU.3 - VU.1, draw_vu, true, 0), "vu", VU.0, VU.1, "VU").in_view_n(0));
    controls.push(
        surface(live(12.0, 12.0, draw_peak, true, 0), "peak", PEAK.0 - 6.0, PEAK.1 - 6.0, "Peak level").in_view_n(0),
    );
    // LOW LAT: the unit's low-latency mode, on the front
    controls.extend(
        crate::rackkit::low_latency(225.0, 85.0, crate::rackkit::SwitchKind::MiniToggle, 0xd6d6d0, false)
            .into_iter()
            .map(|c| c.in_view_n(0)),
    );
    controls.push(button(Bind::View(1), "rear", 728.0, 66.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 728.0, 66.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(4, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x1a1c1b,
        controls,
        labels: Vec::new(),
        file_drop: None,
    }
});
