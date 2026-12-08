//! Crossover EQ's rack face: an electronic crossover of a PA rack, the eighties, 1U. Black wrinkle plate, white silk
//! screen, three small aluminium knobs for the crossover points (logarithmic, in hertz), and four capped knobs, one
//! per band, each cap and each lit button in the colour of its band (red, amber, green, blue). A lit button is lit
//! while its band plays. All its eleven controls are on the face. The unit has no live frame, so no meter.

use std::sync::LazyLock;

use crate::raster::{Canvas, Paint, Rgba};
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "crossovereq";

const INK: u32 = 0xe4e6e2;
const DIM: u32 = 0x8e9290;
const KNOB_Y: f32 = 36.0;
/// Crossover points: centre, legend, the two ends of the scale
const POINTS: [(f32, &str, &str, &str); 3] = [(196.0, "1-2", "50", "10K"), (266.0, "2-3", "50", "20K"), (336.0, "3-4", "50", "20K")];
/// Bands: knob centre, legend, colour, the key of the gain and of the switch
const BANDS: [(f32, &str, u32); 4] = [(414.0, "LOW", 0xe2453a), (500.0, "LOW MID", 0xf0a22c), (586.0, "HIGH MID", 0x44cc6a), (672.0, "HIGH", 0x4a96f2)];
const BUTTON_DX: f32 = 38.0;
const POINT: RackKnob = RackKnob::new(KnobKind::Fluted, 28, 0xb9bcbe, 0x17181a);

fn band_knob(color: u32) -> RackKnob {
    RackKnob::new(KnobKind::Capped, 30, color, 0xf6f6f0)
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x1d1e20, finish: Finish::Wrinkle });
    // the maker, the model, the kind of unit
    kit::text_bold(c, 18.0, 12.0, "HALDEN", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 31.0), (150.0, 31.0), 0.8, DIM);
    kit::text(c, 18.0, 36.0, "ELECTRONIC CROSSOVER", 4.2, INK, Align::Left);
    kit::text_bold(c, 18.0, 46.0, "XO-4", 8.0, 0xf0a22c, Align::Left);
    kit::text(c, 62.0, 47.0, "4-WAY STEREO", 4.0, DIM, Align::Left);
    kit::text(c, 62.0, 54.0, "24 DB/OCT L-R", 3.6, DIM, Align::Left);
    // the groups, each under a line with its name
    for (from, to, name) in [(172.0, 360.0, "CROSSOVER POINTS HZ"), (386.0, 736.0, "BAND LEVEL DB / ACTIVE")] {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.0) / 2.0 + 5.0;
        kit::rule(c, (from, 7.0), (mid - half, 7.0), 0.8, DIM);
        kit::rule(c, (mid + half, 7.0), (to, 7.0), 0.8, DIM);
        kit::text(c, mid, 4.5, name, 4.0, INK, Align::Center);
    }
    for (x, name, lo, hi) in POINTS {
        kit::scale(c, (x, KNOB_Y), 18.0, 11, 2.4, INK);
        kit::text(c, x - 23.0, KNOB_Y + 13.0, lo, 3.6, DIM, Align::Center);
        kit::text(c, x + 23.0, KNOB_Y + 13.0, hi, 3.6, DIM, Align::Center);
        kit::text(c, x, KNOB_Y + 24.0, name, 4.4, INK, Align::Center);
    }
    for (x, name, color) in BANDS {
        let center = (x, KNOB_Y);
        kit::scale(c, center, 19.0, 13, 2.2, INK);
        // the unity mark: 0 dB sits two thirds along the travel (-60 to +30)
        let unity = kit::polar(center, -135.0 + 270.0 * 60.0 / 90.0, 19.0);
        let top = kit::polar(center, -135.0 + 270.0 * 60.0 / 90.0, 25.5);
        c.line(unity, top, 1.4, crate::raster::Cap::Flat, &Paint::Solid(Rgba::hex(color)));
        let at = kit::polar(center, 45.0, 29.0);
        kit::text(c, at.0, at.1 - 2.5, "0", 3.6, INK, Align::Center);
        kit::text(c, x - 24.0, KNOB_Y + 13.0, "-60", 3.6, DIM, Align::Center);
        kit::text(c, x + 25.0, KNOB_Y + 13.0, "+30", 3.6, DIM, Align::Center);
        // the band's name, centred between its knob and its button
        kit::text(c, x + BUTTON_DX / 2.0, KNOB_Y + 24.0, name, 4.4, INK, Align::Center);
        kit::text(c, x + BUTTON_DX, KNOB_Y + 18.0, "ON", 3.6, DIM, Align::Center);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![kit::backdrop(760.0, 70.0, draw_face)];
    let points = ["crossover12", "crossover23", "crossover34"];
    for (i, key) in points.iter().enumerate() {
        controls.push(kit::knob(key, POINTS[i].0, KNOB_Y, POINT, 1.0, ["Crossover 1-2", "Crossover 2-3", "Crossover 3-4"][i], "Hz").log());
    }
    let gains = ["gain1", "gain2", "gain3", "gain4"];
    let actives = ["band1Active", "band2Active", "band3Active", "band4Active"];
    let names = ["Band 1 gain", "Band 2 gain", "Band 3 gain", "Band 4 gain"];
    let on = ["Band 1 on", "Band 2 on", "Band 3 on", "Band 4 on"];
    for (i, (x, _, color)) in BANDS.iter().enumerate() {
        controls.push(kit::knob(gains[i], *x, KNOB_Y, band_knob(*color), 0.5, names[i], "dB"));
        controls.push(kit::switch(actives[i], x + BUTTON_DX, KNOB_Y, SwitchKind::LedButton, *color, on[i]));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(1, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: 0x1d1e20,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
