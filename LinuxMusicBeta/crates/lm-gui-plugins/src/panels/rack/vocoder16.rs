//! Vocoder 16's rack face: a seventies studio vocoder box, 2U, full width. Dark green wrinkle paint, cream silk screen,
//! knurled aluminium knobs for BANDS and PAN at the left, and sixteen cream-capped faders across the box, one per
//! band, each with a number under it. Above the faders a row of sixteen amber LEDs shows each band's envelope (the
//! plugin's live frame, in dB), so the box reads as the band levels it is following. All eighteen controls are on the
//! face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SliderCap, SliderSlot};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "vocoder16";

const PLATE: u32 = 0x2f4a3a;
const INK: u32 = 0xeee6cf;
const DIM: u32 = 0xa9b3a6;
const AMBER: u32 = 0xffb23a;
const CAP: u32 = 0xf2ead2;
const KNOB: RackKnob = RackKnob::new(KnobKind::Knurled, 36, 0xc9ccd0, 0x1c1f22);

/// Fader geometry: the first band's centre, the pitch, the cap's box
const FIRST_X: f32 = 232.0;
const PITCH: f32 = 33.0;
const FADER_Y: f32 = 50.0;
const FADER_H: f32 = 74.0;
const FADER_W: f32 = 15.0;
/// The LED strip: its left edge, its top and its width
const LEDS: (f32, f32, f32) = (222.0, 24.0, 530.0);
/// The knobs sit on one row (their centres are in `draw_face` and in the controls)
const KNOB_Y: f32 = 88.0;

const LEVEL_KEYS: [&str; 16] = [
    "level1", "level2", "level3", "level4", "level5", "level6", "level7", "level8", "level9", "level10", "level11",
    "level12", "level13", "level14", "level15", "level16",
];
const LEVEL_NAMES: [&str; 16] = [
    "Band 1 level",
    "Band 2 level",
    "Band 3 level",
    "Band 4 level",
    "Band 5 level",
    "Band 6 level",
    "Band 7 level",
    "Band 8 level",
    "Band 9 level",
    "Band 10 level",
    "Band 11 level",
    "Band 12 level",
    "Band 13 level",
    "Band 14 level",
    "Band 15 level",
    "Band 16 level",
];

fn fader_x(band: usize) -> f32 {
    FIRST_X + PITCH * band as f32
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Wrinkle });
    // the maker and the model
    kit::text_bold(c, 18.0, 12.0, "STRATHEN", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 29.0), (196.0, 29.0), 1.0, AMBER);
    kit::text(c, 18.0, 35.0, "VOCODER VX-16", 4.8, INK, Align::Left);
    kit::text(c, 18.0, 43.0, "SIXTEEN BAND  STUDIO", 3.8, DIM, Align::Left);
    kit::vent(c, 18.0, 112.0, 60.0, 5.0, 8);
    kit::text(c, 18.0, 124.0, "SER 6-1107", 3.6, DIM, Align::Left);
    // the knobs and their scales
    for (x, legend, low, high) in [(70.0, "BANDS", "1", "16"), (150.0, "PAN", "L", "R")] {
        let r = KNOB.size().0 / 2.0 + 4.5;
        kit::scale(c, (x, KNOB_Y), r, 11, 2.4, INK);
        kit::text(c, x, KNOB_Y - r - 10.0, legend, 4.6, INK, Align::Center);
        kit::text(c, x - r - 4.0, KNOB_Y + 14.0, low, 3.8, DIM, Align::Center);
        kit::text(c, x + r + 4.0, KNOB_Y + 14.0, high, 3.8, DIM, Align::Center);
    }
    // the group over the faders, and the numbers under them
    let (x0, x1) = (fader_x(0) - 12.0, fader_x(15) + 12.0);
    kit::rule(c, (x0, 8.0), (x1, 8.0), 0.6, DIM);
    kit::text(c, (x0 + x1) / 2.0, 2.0, "BAND LEVEL", 3.8, AMBER, Align::Center);
    for band in 0..16 {
        let x = fader_x(band);
        kit::text(c, x, FADER_Y + FADER_H + 6.0, &format!("{}", band + 1), 3.6, INK, Align::Center);
    }
}

/// The band envelopes (the live frame, linear) as sixteen amber LEDs, from -48 dB to 0 dB
fn draw_leds(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for band in 0..16 {
        let env = cx.live(band, 0.0).max(1e-6);
        let db = 20.0 * env.log10();
        let level = ((db + 48.0) / 48.0).clamp(0.0, 1.0);
        let x = fader_x(band) - LEDS.0;
        kit::led(c, x, 6.0, 2.6, AMBER, level);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("leds", LEDS.0, LEDS.1, LEDS.2, 12.0, &[], draw_leds),
        kit::knob("bands", 70.0, KNOB_Y, KNOB, 1.0, "Bands", ""),
        kit::knob("pan", 150.0, KNOB_Y, KNOB, 2.0, "Pan", ""),
    ];
    for band in 0..16 {
        controls.push(kit::slider_styled(
            LEVEL_KEYS[band],
            fader_x(band) - FADER_W / 2.0,
            FADER_Y,
            FADER_W,
            FADER_H,
            SliderCap::Console,
            SliderSlot::Plain,
            CAP,
            LEVEL_NAMES[band],
        ));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
