//! Neve 1073 (lm-plugins-analog `neve1073`): the module as AMS Neve draws it on its recall sheets, laid on its side as the
//! horizontal module is: a Half-width 1U rack panel (the artwork: `assets-src/neve1073/faceplate.py`). The mic/line gain
//! wing knob (one knob over the mic's 13 steps and the line's 7, as on the unit: `source` follows the position), the
//! high shelf (a gain knob; its 12 kHz is fixed), the mid and low bands (a coloured ring selects the frequency, the grey
//! knob in it is the gain), the high-pass wing knob and the EQL and PHASE buttons. The impedance switch, the output
//! level and the reference unit are on its back, the button at the lower right turning it around (the unit's
//! impedance switch is at the back too, and its level is the console fader's). The 1084 ([`super::neve1084`]) shares
//! this module's pieces.

use std::sync::LazyLock;

use crate::analogwidgets::{AnalogKnob, draw_toggle};
use crate::asset;
use crate::assets::Asset;
use crate::neve73;
use crate::raster::Canvas;
use crate::spec::{
    Bind, Control, PanelSpec, StaticText, SurfaceCx, SurfaceHandle, SurfaceSpec, Text, button, knob, led, surface,
    toggle,
};
use crate::widgets::{KnobStyle, LedColor};
use crate::{RackWidth, rack_size};

pub const ID: &str = "neve1073";

static FRONT: Asset = asset!("neve1073/front.svg");
static BACK: Asset = asset!("neve1073/back.svg");
static FLIP: Asset = asset!("neve1073/flip.png");
static FLIP_LIT: Asset = asset!("neve1073/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The centre line of the knobs (faceplate.py's CY)
pub(crate) const CY: f32 = 35.0;
/// The places along the module of a model's parts (faceplate.py's X73 / X84)
pub(crate) struct Places {
    pub gain: f32,
    pub high: f32,
    pub mid: f32,
    pub low: f32,
    pub filter: f32,
    pub strip: f32,
    pub flip: f32,
}

/// The LOW LATENCY lever's place: the free corner between the EQL/PHASE strip and the right mounting screw, above the
/// flip button (its x centre per model; the 1084's strip sits a little further right), top edge of the lever's box
pub(crate) const LOW_LAT_X_73: f32 = 346.0;
pub(crate) const LOW_LAT_X_84: f32 = 349.0;
pub(crate) const LOW_LAT_Y: f32 = 3.0;

const PLACES: Places = Places { gain: 59.5, high: 118.7, mid: 175.3, low: 232.7, filter: 290.7, strip: 331.0, flip: 361.0 };

// -- the gain knob: the mic's 13 steps and the line's 7 on one wing knob -------------------------------------------

/// The stops of the gain knob clockwise: the line's (from +20 dB at 45 degrees to -10 at 135) then the mic's (from +20 dB
/// at 165 to +80 at the top, the OFF at 270 not a stop): (angle, line?, step)
fn gain_stops() -> [(f32, bool, u8); 20] {
    let mut s = [(0.0, false, 0u8); 20];
    for j in 0..7u8 {
        s[j as usize] = (45.0 + 15.0 * f32::from(j), true, 6 - j);
    }
    for i in 0..13u8 {
        let a = if i <= 6 { 165.0 + 15.0 * f32::from(i) } else { 180.0 + 15.0 * f32::from(i) };
        s[7 + i as usize] = (a, false, i);
    }
    s
}

fn gain_angle(cx: &SurfaceCx<'_>) -> f32 {
    let line = (cx.param)("source") >= 0.5;
    let step = if line { (cx.param)("lineGain") } else { (cx.param)("micGain") }.round().max(0.0) as u8;
    gain_stops().iter().find(|s| s.1 == line && s.2 == step).map_or(105.0, |s| s.0)
}

const GAIN_BOX: f32 = 44.0;

fn draw_gain(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    neve73::draw_wing(c, (GAIN_BOX / 2.0, GAIN_BOX / 2.0), 17.5, neve73::RED, gain_angle(cx), true);
}

fn gain_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    let (x, y) = polar_at(gain_angle(cx), 14.0);
    vec![SurfaceHandle { x, y }]
}

fn polar_at(angle: f32, r: f32) -> (f32, f32) {
    let a = angle.to_radians();
    (GAIN_BOX / 2.0 + r * a.sin(), GAIN_BOX / 2.0 - r * a.cos())
}

fn angle_of(x: f32, y: f32, half: f32) -> f32 {
    let a = (x - half).atan2(half - y).to_degrees();
    if a < 0.0 { a + 360.0 } else { a }
}

fn circular(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

fn gain_params(stop: (f32, bool, u8)) -> Vec<(&'static str, f64)> {
    vec![("source", if stop.1 { 1.0 } else { 0.0 }), (if stop.1 { "lineGain" } else { "micGain" }, f64::from(stop.2))]
}

fn gain_drag(_: &SurfaceCx<'_>, _: usize, x: f32, y: f32) -> Vec<(&'static str, f64)> {
    let a = angle_of(x, y, GAIN_BOX / 2.0);
    let stops = gain_stops();
    let best = stops.iter().copied().min_by(|p, q| circular(p.0, a).total_cmp(&circular(q.0, a))).unwrap();
    gain_params(best)
}

fn gain_wheel(cx: &SurfaceCx<'_>, _: f32, notches: f64, _: bool) -> Vec<(&'static str, f64)> {
    let stops = gain_stops();
    let now = gain_angle(cx);
    let at = stops.iter().position(|s| s.0 == now).unwrap_or(0) as i64;
    let to = (at + notches.round() as i64).clamp(0, stops.len() as i64 - 1) as usize;
    gain_params(stops[to])
}

pub(crate) fn gain_surface_at(x: f32) -> Control {
    gain_surface(x).in_view_n(0)
}

fn gain_surface(x: f32) -> Control {
    surface(
        SurfaceSpec {
            w: GAIN_BOX,
            h: GAIN_BOX,
            primary: "micGain",
            reads: &["source", "micGain", "lineGain"],
            field_reads: &[],
            draw: draw_gain,
            texts: None,
            handles: Some(gain_handles),
            drag: Some(gain_drag),
            grab: f32::INFINITY,
            set_on_press: true,
            live: false,
            wheel: false,
            wheel_edit: None,
            wheel_at: Some(gain_wheel),
            peaks: None,
            markers: None,
            tag: 0,
        },
        "gain",
        x - GAIN_BOX / 2.0,
        CY - GAIN_BOX / 2.0,
        "Input gain",
    )
}

// -- the buttons and the back's levers ---------------------------------------------------------------------------

pub(crate) const STRIP: (f32, f32) = (13.0, 21.0);
pub(crate) const HIQ: (f32, f32) = (6.0, 9.0);
/// The Hi-Q button's centre height (left of the mid ring, as on the unit; the HF ring's OFF legend needs the room, so a little above the 30 mm of the photo)
pub(crate) const HIQ_Y: f32 = 27.0;
const LEVER: (f32, f32) = (24.0, 30.0);

fn draw_strip_button(c: &mut Canvas, on: bool) {
    neve73::draw_button(c, STRIP.0, STRIP.1, on);
}

fn draw_hiq_button(c: &mut Canvas, on: bool) {
    neve73::draw_button(c, HIQ.0, HIQ.1, on);
}

fn draw_lever(c: &mut Canvas, on: bool) {
    draw_toggle(c, (LEVER.0 / 2.0, LEVER.1 / 2.0), on);
}

pub(crate) fn back_label(x: f32, y: f32, text: &'static str) -> StaticText {
    StaticText { x, y, px: 7.5, text: Text::new(text), color: 0xd4d8da, view: Some(1) }
}

/// A gain knob on its ring (`ring`: its frequency parameter and style; the 1073's high shelf has no ring) at `x`
pub(crate) fn band(
    controls: &mut Vec<Control>,
    x: f32,
    ring: Option<(&'static str, AnalogKnob, &'static str)>,
    gain: &'static str,
    gain_name: &'static str,
) {
    if let Some((key, style, name)) = ring {
        let (_, h) = style.size();
        controls.push(
            knob(key, x - 19.0, CY - h / 2.0, KnobStyle::Analog(style), 1.0, name, "", "").in_view_n(0),
        );
    }
    // the ringless high shelf (the 1073's) is the bigger knob on its black skirt
    let cap = if ring.is_none() { AnalogKnob::Neve73Hf } else { AnalogKnob::Neve73Cap };
    let (w, h) = cap.size();
    controls.push(
        knob(gain, x - w / 2.0, CY - h / 2.0, KnobStyle::Analog(cap), 0.1, gain_name, "", "dB")
            .in_view_n(0),
    );
}

/// The EQL and PHASE buttons and the flip buttons
pub(crate) fn strip(controls: &mut Vec<Control>, x: f32, flip: f32) {
    controls.push(
        toggle(
            Bind::Switch { param: "eqIn" },
            "eqIn",
            x - STRIP.0 / 2.0,
            CY + 10.5 - STRIP.1 / 2.0,
            STRIP.0,
            STRIP.1,
            draw_strip_button,
            "Equalizer in",
        )
        .in_view_n(0),
    );
    controls.push(
        toggle(
            Bind::Switch { param: "phase" },
            "phase",
            x - STRIP.0 / 2.0,
            CY - 10.5 - STRIP.1 / 2.0,
            STRIP.0,
            STRIP.1,
            draw_strip_button,
            "Phase",
        )
        .in_view_n(0),
    );
    controls.push(button(Bind::View(1), "rear", flip - 11.0, CY - 7.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", flip - 11.0, CY - 7.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
}

pub(crate) fn hiq_button(controls: &mut Vec<Control>, x: f32) {
    controls.push(
        toggle(
            Bind::Switch { param: "midQ" },
            "midQ",
            x - HIQ.0 / 2.0,
            HIQ_Y - HIQ.1 / 2.0,
            HIQ.0,
            HIQ.1,
            draw_hiq_button,
            "High Q",
        )
        .in_view_n(0),
    );
}

/// The LOW LATENCY lever's box (its legend is engraved in the artwork under it)
pub(crate) const LOW_LAT: (f32, f32) = (12.0, 14.0);

fn draw_low_latency(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let up = (cx.field)("lowLatency").as_text() == Some("on");
    neve73::draw_mini_lever(c, cx.w, cx.h, up);
}

/// The LOW LATENCY lever of the plugin's choice field `lowLatency` (up is `on`, as the lever's legend says), its box's
/// top-left corner at `(x, y)` on the front: a drawn lever with a button over each half (the upper picks `on`, the lower
/// `off`), as the Amplifikation's switches are made
pub(crate) fn low_latency_lever(controls: &mut Vec<Control>, x: f32, y: f32, view: Option<u8>) {
    let (w, h) = LOW_LAT;
    let mut lever = surface(
        SurfaceSpec {
            w,
            h,
            primary: "",
            reads: &[],
            field_reads: &["lowLatency"],
            draw: draw_low_latency,
            texts: None,
            handles: None,
            drag: None,
            grab: 0.0,
            set_on_press: false,
            live: false,
            wheel: false,
            wheel_edit: None,
            wheel_at: None,
            peaks: None,
            markers: None,
            field_drag: None,
            tag: 0,
        },
        "lowLatency",
        x,
        y,
        "Low latency",
    );
    lever.view = view;
    controls.push(lever);
    for (key, top, id) in [("on", 0.0, "lowLatency-on"), ("off", h / 2.0, "lowLatency-off")] {
        let mut half = toggle(
            Bind::Choice { field: "lowLatency", key },
            id,
            x,
            y + top,
            w,
            h / 2.0,
            |_: &mut Canvas, _: bool| {},
            "Low latency",
        )
        .tip("Low latency: lower latency and CPU, a slight loss of fidelity");
        half.view = view;
        controls.push(half);
    }
}

/// The back: the impedance lever (up is 1200 ohms), the output level, optionally another lever, the reference unit
pub(crate) fn rear(controls: &mut Vec<Control>, extra_lever: Option<(&'static str, &'static str)>) {
    controls.push(
        toggle(
            Bind::Switch { param: "micImpedance" },
            "micImpedance",
            34.0,
            CY - LEVER.1 / 2.0 + 4.0,
            LEVER.0,
            LEVER.1,
            draw_lever,
            "Mic impedance",
        )
        .in_view_n(1),
    );
    let (w, h) = AnalogKnob::Trim.size();
    controls.push(
        knob("output", 168.0 - w / 2.0, CY + 4.0 - h / 2.0, KnobStyle::Analog(AnalogKnob::Trim), 0.5, "Output level", "Output level:", "dB")
            .in_view_n(1),
    );
    if let Some((param, name)) = extra_lever {
        controls.push(
            toggle(Bind::Switch { param }, param, 236.0, CY - LEVER.1 / 2.0 + 4.0, LEVER.0, LEVER.1, draw_lever, name)
                .in_view_n(1),
        );
    }
    controls.push(
        led(Bind::Flag { field: "reference" }, "reference", 300.0, CY + 1.0, LedColor::Yellow, "", "Reference unit")
            .in_view_n(1),
    );
}

pub(crate) fn rear_labels(extra: Option<(&'static str, &'static str, &'static str)>) -> Vec<StaticText> {
    let mut v = vec![
        back_label(14.0, 5.0, "MIC I/P Z"),
        back_label(64.0, 20.0, "1200"),
        back_label(64.0, 47.0, "300"),
        back_label(120.0, 5.0, "Output level (the fader's)"),
        back_label(312.0, CY - 4.0, "Reference unit"),
    ];
    if let Some((title, up, down)) = extra {
        v.push(back_label(200.0, 5.0, title));
        v.push(back_label(266.0, 20.0, up));
        v.push(back_label(266.0, 47.0, down));
    }
    v
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let p = &PLACES;
    let mut controls = vec![gain_surface(p.gain).in_view_n(0)];
    band(&mut controls, p.high, None, "highGain", "High gain");
    band(&mut controls, p.mid, Some(("midFrequency", AnalogKnob::Neve73RingMid, "Mid frequency")), "midGain", "Mid gain");
    band(&mut controls, p.low, Some(("lowFrequency", AnalogKnob::Neve73RingLow, "Low frequency")), "lowGain", "Low gain");
    let (w, h) = AnalogKnob::Neve73Wing.size();
    controls.push(
        knob(
            "highPass",
            p.filter - w / 2.0,
            CY - h / 2.0,
            KnobStyle::Analog(AnalogKnob::Neve73Wing),
            1.0,
            "High-pass filter",
            "",
            "",
        )
        .in_view_n(0),
    );
    strip(&mut controls, p.strip, p.flip);
    low_latency_lever(&mut controls, LOW_LAT_X_73 - LOW_LAT.0 / 2.0, LOW_LAT_Y, Some(0));
    rear(&mut controls, None);
    PanelSpec {
        plugin: ID,
        size: rack_size(1, RackWidth::Half),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x2a2c2f,
        controls,
        labels: rear_labels(None),
        file_drop: None,
    }
});
