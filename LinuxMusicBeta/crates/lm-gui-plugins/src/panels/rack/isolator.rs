//! Isolator's rack face: a three-band DJ isolator of the nineties, the rotary section of a club mixer. Half width, 2U.
//! Black enamel, off-white silk screen, three large soft-touch knobs (LOW, MID, HIGH) with their scales marked KILL,
//! -40, 0 and +6, a signal-red lamp under each band that brightens as the band is cut (the readout of the gains), and
//! the maker's plate. All three controls are on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "isolator";

const PLATE: u32 = 0x1b1d21;
const INK: u32 = 0xe9e6dc;
const DIM: u32 = 0x8e939a;
const RED: u32 = 0xff3a2c;
const KNOB: RackKnob = RackKnob::new(KnobKind::SoftTouch, 44, 0x0e0f11, 0xf2efe6);
/// The knobs' centre line, and the three knobs' centres
const ROW: f32 = 84.0;
const BANDS: [(f32, &str, &str, &str); 3] =
    [(92.0, "lowGain", "LOW", "100 HZ"), (190.0, "midGain", "MID", "1 KHZ"), (288.0, "highGain", "HIGH", "10 KHZ")];
/// The scale's radius (the knob's radius plus the marks), and where its legends sit
const SCALE_R: f32 = 27.0;
const LEGEND_R: f32 = 38.0;
/// The range of the gains (dB) and the lamps' window (local to its surface)
const LOW_DB: f32 = -70.0;
const SPAN_DB: f32 = 76.0;
const LAMP_Y: f32 = 118.0;
const LAMPS: (f32, f32, f32, f32) = (70.0, LAMP_Y - 8.0, 240.0, 12.0);

/// The angle (degrees, 0 at the top, clockwise) of a gain on its knob's scale
fn angle(db: f32) -> f32 {
    -135.0 + 270.0 * (db - LOW_DB) / SPAN_DB
}

/// The point at `r` from `(cx, cy)` at `deg` (0 at the top, clockwise)
fn at(cx: f32, cy: f32, r: f32, deg: f32) -> (f32, f32) {
    let a = deg.to_radians();
    (cx + r * a.sin(), cy - r * a.cos())
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    // the maker and the model
    kit::text_bold(c, 16.0, 7.0, "TREVANT", 12.0, INK, Align::Left);
    kit::rule(c, (16.0, 21.0), (100.0, 21.0), 1.0, RED);
    kit::text(c, 16.0, 25.0, "CLUB ISOLATOR", 4.4, INK, Align::Left);
    kit::text_bold(c, 16.0, 34.0, "MODEL ISO-3B", 5.0, RED, Align::Left);
    // the serial plate
    kit::round_rect(c, 314.0, 12.0, 56.0, 10.0, 1.5, crate::raster::Rgba::rgb(190, 194, 198));
    kit::text(c, 342.0, 15.0, "SER 90-1182", 3.5, 0x23262a, Align::Center);
    // the section: one rule and its name over the three knobs
    kit::text(c, 190.0, 21.0, "THREE-BAND ISOLATOR", 3.8, DIM, Align::Center);
    kit::rule(c, (112.0, 29.0), (318.0, 29.0), 0.6, DIM);
    for (x, _, name, freq) in BANDS {
        kit::scale(c, (x, ROW), SCALE_R, 11, 2.4, INK);
        for (db, label) in [(-70.0, "KILL"), (-40.0, "-40"), (0.0, "0"), (6.0, "+6")] {
            let (lx, ly) = at(x, ROW, LEGEND_R, angle(db));
            kit::text(c, lx, ly - 2.2, label, 3.6, DIM, Align::Center);
        }
        kit::text(c, x, 125.0, name, 4.8, INK, Align::Center);
        kit::text(c, x, 132.5, freq, 3.6, DIM, Align::Center);
    }
}

/// The lamps: each band's red lamp brightens as the band is cut, from its half-way point down to the kill
fn draw_kills(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for (x, key, _, _) in BANDS {
        let gain = (cx.param)(key) as f32;
        let level = ((-gain - 10.0) / 50.0).clamp(0.0, 1.0);
        kit::led(c, x - LAMPS.0, 6.0, 3.2, RED, level);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(380.0, 140.0, draw_face),
        kit::readout("kills", LAMPS.0, LAMPS.1, LAMPS.2, LAMPS.3, &["lowGain", "midGain", "highGain"], draw_kills),
    ];
    for (x, key, name, _) in BANDS {
        let knob = kit::knob(key, x, ROW, KNOB, 0.5, name_of(name), "dB");
        controls.push(knob);
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Half),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});

/// The name a knob shows when it is turned
fn name_of(legend: &'static str) -> &'static str {
    match legend {
        "LOW" => "Low gain",
        "MID" => "Mid gain",
        _ => "High gain",
    }
}
