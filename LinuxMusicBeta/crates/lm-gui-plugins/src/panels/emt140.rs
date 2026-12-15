//! EMT 140 plate reverberator (lm-plugins-analog `emt140`): its controls as the unit has them (the artwork:
//! `assets-src/emt140/faceplate.py`): the driver amplifier's and the pickups' preamplifier's levels on their module
//! plates, the remote control's reverberation-time meter (where the damper's motor has it now) and the damper's
//! knob. Its back: the program's MIX.

use std::sync::LazyLock;

use crate::analogwidgets::{self, AnalogKnob};
use crate::asset;
use crate::assets::Asset;
use crate::raster::Canvas;
use crate::spec::{Bind, PanelSpec, StaticText, SurfaceCx, SurfaceSpec, Text, button, knob, surface};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID: &str = "emt140";

static FRONT: Asset = asset!("emt140/front.svg");
static BACK: Asset = asset!("emt140/back.svg");
static FLIP: Asset = asset!("emt140/flip.png");
static FLIP_LIT: Asset = asset!("emt140/flip_lit.png");
pub static ASSETS: &[&Asset] = &[&FRONT, &BACK, &FLIP, &FLIP_LIT];
static VIEWS: [&Asset; 2] = [&FRONT, &BACK];

/// The places (faceplate.py's)
const DRIVE: (f32, f32) = (150.0, 78.0);
const LEVEL: (f32, f32) = (610.0, 78.0);
const DAMPER: (f32, f32) = (520.0, 78.0);
const METER: (f32, f32, f32, f32) = (300.0, 30.0, 460.0, 120.0);

/// The meter's needle at the damper's reverberation time now (1 to 5 s over -40 to +40 degrees)
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let t = cx.frame.first().copied().unwrap_or_else(|| (cx.param)("decay") as f32).clamp(1.0, 5.0);
    let angle = -40.0 + 80.0 * (t - 1.0) / 4.0;
    analogwidgets::draw_needle(c, (cx.w / 2.0, cx.h + 22.0), angle, 44.0, 84.0);
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = Vec::new();
    for (key, (x, y), style, step, name, label) in [
        ("drive", DRIVE, AnalogKnob::Urei1176Small, 0.5, "Driver level", "Driver level:"),
        ("level", LEVEL, AnalogKnob::Urei1176Small, 0.5, "Pickup level", "Pickup level:"),
        ("decay", DAMPER, AnalogKnob::La2aLarge, 0.05, "Reverberation time", "Reverberation time:"),
    ] {
        let (w, h) = style.size();
        controls
            .push(knob(key, x - w / 2.0, y - h / 2.0, KnobStyle::Analog(style), step, name, label, "").in_view_n(0));
    }
    controls.push(
        surface(
            SurfaceSpec {
                w: METER.2 - METER.0,
                h: METER.3 - METER.1,
                primary: "decay",
                reads: &["decay"],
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
            },
            "meter",
            METER.0,
            METER.1,
            "Reverberation time meter",
        )
        .in_view_n(0),
    );
    let (w, h) = AnalogKnob::La2aLarge.size();
    controls.push(
        knob("mix", 300.0 - w / 2.0, 70.0 - h / 2.0, KnobStyle::Analog(AnalogKnob::La2aLarge), 0.01, "Mix", "Mix:", "")
            .in_view_n(1),
    );
    // LOW LAT: the unit's low-latency mode, on the front
    controls.extend(
        crate::rackkit::low_latency(481.0, 62.0, crate::rackkit::SwitchKind::MiniToggle, 0xd4d8da, false)
            .into_iter()
            .map(|c| c.in_view_n(0)),
    );
    controls.push(button(Bind::View(1), "rear", 728.0, 122.0, &FLIP_LIT, &FLIP, "Rear panel").in_view_n(0));
    controls.push(button(Bind::View(0), "front", 728.0, 122.0, &FLIP_LIT, &FLIP, "Front panel").in_view_n(1));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: Some(&FRONT),
        view_backgrounds: &VIEWS,
        fill: 0x928e85,
        controls,
        labels: vec![StaticText {
            x: 340.0,
            y: 66.0,
            px: 9.0,
            text: Text::new("Mix (the plate alone: as the unit gives it)"),
            color: 0xd4d8da,
            view: Some(1),
        }],
        file_drop: None,
    }
});
