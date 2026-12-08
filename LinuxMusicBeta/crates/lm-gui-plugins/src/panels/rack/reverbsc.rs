//! ReverbSC's rack face: a digital reverb of the eighties, 1U. Brushed champagne-gold plate, dark brown silk
//! screen, round capped knobs on printed scales in three groups (input, reverb, output), and a red LED display with
//! the room size and the tone filter's frequency. The unit has no live frame, so no meter: the display reads the
//! knobs. All its four controls are on the face.

use std::sync::LazyLock;

use crate::raster::{Canvas, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "reverbsc";

const INK: u32 = 0x2a1c0a;
const SOFT: u32 = 0x5a4720;
const BODY: u32 = 0x1c1a18;
const KNOB_Y: f32 = 36.0;
/// Knobs: centre, legend, the words at the scale's two ends, the cap's color
const KNOBS: [(f32, &str, &str, &str, u32); 4] = [
    (424.0, "INPUT", "-60", "+15", 0xb8b2a4),
    (506.0, "SIZE", "MIN", "MAX", 0xc23a24),
    (588.0, "TONE", "LO", "HI", 0xc23a24),
    (684.0, "OUTPUT", "-60", "+15", 0xb8b2a4),
];
/// The display's glass
const GLASS: (f32, f32, f32, f32) = (196.0, 14.0, 170.0, 42.0);

fn knob_style(cap: u32) -> RackKnob {
    RackKnob::new(KnobKind::Capped, 30, BODY, cap)
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0xc8aa62, finish: Finish::Brushed });
    // the maker's name and the model, at the left
    kit::text_bold(c, 18.0, 12.0, "AUREON", 12.0, INK, Align::Left);
    kit::rule(c, (18.0, 30.0), (160.0, 30.0), 0.8, INK);
    kit::text(c, 18.0, 36.0, "DIGITAL REVERB", 5.0, INK, Align::Left);
    kit::text(c, 18.0, 46.0, "MODEL DR-80", 4.0, INK, Align::Left);
    kit::text(c, 18.0, 55.0, "8 LINE FEEDBACK NETWORK", 3.6, SOFT, Align::Left);
    // the display's recess and the names of its two readings
    kit::window(c, GLASS.0 - 4.0, GLASS.1 - 4.0, GLASS.2 + 8.0, GLASS.3 + 8.0, 2.5, 0x0e0202);
    kit::text(c, GLASS.0 + 40.0, 62.0, "ROOM SIZE", 3.8, INK, Align::Center);
    kit::text(c, GLASS.0 + 120.0, 62.0, "TONE FILTER", 3.8, INK, Align::Center);
    // the groups, each under a line with its name
    for (from, to, name) in [(398.0, 450.0, "IN"), (480.0, 614.0, "REVERB"), (658.0, 710.0, "OUT")] {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.0) / 2.0 + 5.0;
        kit::rule(c, (from, 7.0), (mid - half, 7.0), 0.8, INK);
        kit::rule(c, (mid + half, 7.0), (to, 7.0), 0.8, INK);
        kit::text(c, mid, 4.5, name, 4.0, INK, Align::Center);
    }
    for (x, name, lo, hi, _) in KNOBS {
        kit::scale(c, (x, KNOB_Y), 19.0, 11, 2.4, INK);
        kit::text(c, x - 25.0, KNOB_Y + 14.0, lo, 3.6, INK, Align::Center);
        kit::text(c, x + 25.0, KNOB_Y + 14.0, hi, 3.6, INK, Align::Center);
        kit::text(c, x, KNOB_Y + 25.0, name, 4.4, INK, Align::Center);
    }
    // units under the group names' scale ends are in the legends; a serial plate at the right
    kit::round_rect(c, 724.0, 20.0, 24.0, 30.0, 2.0, Rgba::hex(0x2a1c0a));
    kit::text(c, 736.0, 25.0, "SER", 3.6, 0xe0cf9c, Align::Center);
    kit::text(c, 736.0, 33.0, "1187", 4.4, 0xe0cf9c, Align::Center);
    kit::screw(c, 730.0, 44.0, 1.3, 20.0);
    kit::screw(c, 742.0, 44.0, 1.3, 100.0);
}

/// The display: the room size as 00 to 99 and the tone filter's frequency in hertz, red seven-segment digits
fn draw_display(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::LedRed);
    let size = (cx.param)("size") * 99.0;
    kit::seg7(c, 62.0, 8.0, &kit::number(size, 0, 2), 26.0, Glass::LedRed);
    let hz = (cx.param)("color");
    kit::seg7(c, 150.0, 7.0, &kit::number(hz, 0, 5), 24.0, Glass::LedRed);
    kit::lcd_text(c, 164.0, 22.0, "HZ", 4.0, Glass::LedRed, Align::Right);
    kit::rule(c, (76.0, 6.0), (76.0, 36.0), 0.6, 0x4a0c08);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0xc8aa62,
    controls: vec![
        kit::backdrop(760.0, 70.0, draw_face),
        kit::readout("display", GLASS.0, GLASS.1, GLASS.2, GLASS.3, &["size", "color"], draw_display),
        kit::knob("inputGain", KNOBS[0].0, KNOB_Y, knob_style(KNOBS[0].4), 0.5, "Input gain", "dB"),
        kit::knob("size", KNOBS[1].0, KNOB_Y, knob_style(KNOBS[1].4), 0.01, "Size", ""),
        kit::knob("color", KNOBS[2].0, KNOB_Y, knob_style(KNOBS[2].4), 50.0, "Tone", "Hz").log(),
        kit::knob("outputGain", KNOBS[3].0, KNOB_Y, knob_style(KNOBS[3].4), 0.5, "Output gain", "dB"),
    ],
    labels: vec![],
    file_drop: None,
});
