//! Altec Lansing 436C compressor amplifier (lm-plugins-analog `altec436`): the unit as it is, a 2U rack panel in dark
//! green (the artwork: `assets-src/altec436/faceplate.py`, measured from the maker's product sheet). The VOLUME knob
//! (the input gain, over its ring of dots), the large dB COMPRESSION meter, the RELEASE TIME and THRESHOLD screwdriver
//! controls under it (flush with the panel, the shaft locks inside), the fuse, the pilot jewel and the POWER switch
//! (on: the insert's bypass is the host's, the artwork's).
//!
//! The meter reads the compression of the live frame (dB, 0 at the right to 30 at the left), with a moving coil's
//! movement; on a stereo pair, the channel that compresses more.

use std::sync::LazyLock;

use crate::analogwidgets::{self, AnalogKnob};
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx, SurfaceSpec, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "altec436";

static FRONT: Asset = asset!("altec436/front.svg");
pub static ASSETS: &[&Asset] = &[&FRONT];

/// The places on the artwork (faceplate.py's)
const VOLUME: (f32, f32) = (198.0, 76.0);
const RELEASE: (f32, f32) = (334.0, 106.0);
const THRESHOLD: (f32, f32) = (481.0, 106.0);
pub const POWER_SWITCH: (f32, f32) = (618.0, 76.0);
const FACE: (f32, f32, f32, f32) = (343.0, 20.0, 463.0, 86.0);
const PIVOT: (f32, f32) = (403.0, 84.0);
const RADIUS: f32 = 50.0;
/// The meter's scale: 0 dB at this angle (degrees from upright), 30 dB at the other
const A0: f32 = 46.0;
const A30: f32 = -50.0;
/// The scale's top (dB of compression)
const SCALE_DB: f32 = 30.0;

/// What the meter reads from a live frame (two f32: the compression of the first and of the last channel, dB): the
/// larger, as a deflection of the 30 dB scale
fn reading(frame: &[f32]) -> f32 {
    let value = |i: usize| frame.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0);
    (value(0).max(value(1)) / SCALE_DB).min(1.1)
}

fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let history: Vec<(f32, f32)> = cx
        .history
        .iter()
        .map(|(age, frame)| (*age, reading(frame)))
        .chain([(0.0, reading(cx.frame))])
        .collect();
    let f = analogwidgets::vu_ballistics(&history).max(0.0);
    let angle = A0 + (A30 - A0) * f;
    let pivot = (PIVOT.0 - FACE.0, PIVOT.1 - FACE.1);
    // The needle comes out from under the movement's cover
    analogwidgets::draw_needle(c, pivot, angle, 9.0, RADIUS + 1.5);
    // The glass's reflection, a faint band from the upper left
    let band = [(0.0, 0.0), (cx.w * 0.42, 0.0), (cx.w * 0.16, cx.h), (0.0, cx.h)];
    c.fill_polygon(&band, &Paint::Solid(Rgba::alpha(255, 255, 255, 16)));
}

fn meter() -> SurfaceSpec {
    SurfaceSpec {
        w: FACE.2 - FACE.0,
        h: FACE.3 - FACE.1,
        primary: "gain",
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
    let (vw, vh) = AnalogKnob::Altec436Volume.size();
    let (tw, th) = AnalogKnob::Trim.size();
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &[],
        fill: 0x26392d,
        controls: vec![
            knob(
                "gain",
                VOLUME.0 - vw / 2.0,
                VOLUME.1 - vh / 2.0,
                KnobStyle::Analog(AnalogKnob::Altec436Volume),
                0.1,
                "Input gain",
                "Input gain:",
                "",
            ),
            knob(
                "release",
                RELEASE.0 - tw / 2.0,
                RELEASE.1 - th / 2.0,
                KnobStyle::Analog(AnalogKnob::Trim),
                0.1,
                "Release time",
                "Release time:",
                "",
            ),
            knob(
                "threshold",
                THRESHOLD.0 - tw / 2.0,
                THRESHOLD.1 - th / 2.0,
                KnobStyle::Analog(AnalogKnob::Trim),
                0.1,
                "Threshold",
                "Threshold:",
                "",
            ),
            surface(meter(), "compression", FACE.0, FACE.1, "Compression meter"),
        ],
        labels: vec![],
        file_drop: None,
    }
});
