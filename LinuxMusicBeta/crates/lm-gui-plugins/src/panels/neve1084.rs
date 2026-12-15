//! Neve 1084 (lm-plugins-analog `neve1084`): the 1073's sibling as AMS Neve draws it on its recall sheet (the artwork:
//! `assets-src/neve1073/faceplate.py`, the same module on its side, Half-width 1U): the high shelf with its 10, 12 and
//! 16 kHz ring, the Hi-Q button over the mid, and the one filter knob, the high-pass's steps at its left (45, 70, 160,
//! 360 Hz) and the low-pass's at its right (18, 14, 10, 8, 6 kHz) round the OFF at the bottom. One knob chooses
//! one filter, as on the unit; the plugin's two filters are independent, so a high-pass and a low-pass set together
//! (automation, a preset) show the high-pass. The mid range (±18 or ±12 dB) is a switch inside the unit: it is on
//! the back with the impedance, the output level and the reference unit.

use std::sync::LazyLock;

use super::neve1073::{CY, LOW_LAT, LOW_LAT_X_84, LOW_LAT_Y, band, hiq_button, low_latency_lever, rear, rear_labels, strip};
use crate::analogwidgets::AnalogKnob;
use crate::asset;
use crate::assets::Asset;
use crate::neve73;
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx, SurfaceHandle, SurfaceSpec, surface};
use crate::{RackWidth, rack_size};

pub const ID: &str = "neve1084";

static FRONT: Asset = asset!("neve1084/front.svg");
static BACK: Asset = asset!("neve1084/back.svg");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

const HIGH: f32 = 120.0;
const MID: f32 = 182.0;
const LOW: f32 = 237.0;
const FILTER: f32 = 295.0;
const GAIN: f32 = 60.0;
const HIQ: f32 = 151.5;
const STRIP: f32 = 334.0;
const FLIP: f32 = 353.0;

/// The filter knob's stops: (angle, high-pass step, low-pass step); the OFF at the bottom, the high-pass's four to its
/// left, the low-pass's five to its right
const FILTER_STOPS: [(f32, u8, u8); 10] = [
    (30.0, 0, 5),
    (60.0, 0, 4),
    (90.0, 0, 3),
    (120.0, 0, 2),
    (150.0, 0, 1),
    (180.0, 0, 0),
    (210.0, 1, 0),
    (240.0, 2, 0),
    (270.0, 3, 0),
    (300.0, 4, 0),
];
const FILTER_BOX: f32 = 40.0;

fn filter_angle(cx: &SurfaceCx<'_>) -> f32 {
    let (hp, lp) = ((cx.param)("highPass").round().max(0.0) as u8, (cx.param)("lowPass").round().max(0.0) as u8);
    FILTER_STOPS.iter().find(|s| if hp > 0 { s.1 == hp } else { s.2 == lp && s.1 == 0 }).map_or(180.0, |s| s.0)
}

fn draw_filter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let a = filter_angle(cx);
    neve73::draw_ring(c, (FILTER_BOX / 2.0, FILTER_BOX / 2.0), 17.0, neve73::BLUE, Some(a), true);
    neve73::draw_cap_tinted(c, (FILTER_BOX / 2.0, FILTER_BOX / 2.0), 12.0, a, true, Some(neve73::CAP_BLUE));
}

fn filter_handles(cx: &SurfaceCx<'_>) -> Vec<SurfaceHandle> {
    let a = filter_angle(cx).to_radians();
    vec![SurfaceHandle { x: FILTER_BOX / 2.0 + 14.0 * a.sin(), y: FILTER_BOX / 2.0 - 14.0 * a.cos() }]
}

fn filter_params(stop: (f32, u8, u8)) -> Vec<(&'static str, f64)> {
    vec![("highPass", f64::from(stop.1)), ("lowPass", f64::from(stop.2))]
}

fn filter_drag(_: &SurfaceCx<'_>, _: usize, x: f32, y: f32) -> Vec<(&'static str, f64)> {
    let a = (x - FILTER_BOX / 2.0).atan2(FILTER_BOX / 2.0 - y).to_degrees().rem_euclid(360.0);
    let best = FILTER_STOPS
        .iter()
        .copied()
        .min_by(|p, q| {
            let d = |s: f32| (s - a).abs().min(360.0 - (s - a).abs());
            d(p.0).total_cmp(&d(q.0))
        })
        .unwrap();
    filter_params(best)
}

fn filter_wheel(cx: &SurfaceCx<'_>, _: f32, notches: f64, _: bool) -> Vec<(&'static str, f64)> {
    let now = filter_angle(cx);
    let at = FILTER_STOPS.iter().position(|s| s.0 == now).unwrap_or(5) as i64;
    let to = (at + notches.round() as i64).clamp(0, FILTER_STOPS.len() as i64 - 1) as usize;
    filter_params(FILTER_STOPS[to])
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![super::neve1073::gain_surface_at(GAIN)];
    band(&mut controls, HIGH, Some(("highFrequency", AnalogKnob::Neve73RingHigh, "High frequency")), "highGain", "High gain");
    band(&mut controls, MID, Some(("midFrequency", AnalogKnob::Neve73RingMid, "Mid frequency")), "midGain", "Mid gain");
    band(&mut controls, LOW, Some(("lowFrequency", AnalogKnob::Neve73RingLow, "Low frequency")), "lowGain", "Low gain");
    controls.push(
        surface(
            SurfaceSpec {
                w: FILTER_BOX,
                h: FILTER_BOX,
                primary: "highPass",
                reads: &["highPass", "lowPass"],
                field_reads: &[],
                draw: draw_filter,
                texts: None,
                handles: Some(filter_handles),
                drag: Some(filter_drag),
                grab: f32::INFINITY,
                set_on_press: true,
                live: false,
                wheel: false,
                wheel_edit: None,
                wheel_at: Some(filter_wheel),
                peaks: None,
                markers: None,
                tag: 0,
            },
            "filters",
            FILTER - FILTER_BOX / 2.0,
            CY - FILTER_BOX / 2.0,
            "Filters",
        )
        .in_view_n(0),
    );
    hiq_button(&mut controls, HIQ);
    strip(&mut controls, STRIP, FLIP);
    low_latency_lever(&mut controls, LOW_LAT_X_84 - LOW_LAT.0 / 2.0, LOW_LAT_Y, Some(0));
    rear(&mut controls, Some(("midRange", "Mid range")));
    PanelSpec {
        plugin: ID,
        size: rack_size(1, RackWidth::Half),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x2a2c2f,
        controls,
        labels: rear_labels(Some(("MID RANGE", "±12 dB", "±18 dB"))),
        file_drop: None,
    }
});
