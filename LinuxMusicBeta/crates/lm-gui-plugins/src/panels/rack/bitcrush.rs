//! Bitcrush's rack face: a sampler's rate and bit-depth reducer of the eighties, 1U. Computer-beige enamel plate,
//! brown silk screen, capped knobs on printed scales in three groups (crush, input, output), two push buttons that
//! light when the rate or the depth reduction is on, and a red LED display with the sample rate and the number of
//! levels (with the bits they make). All its nine controls are on the face. The unit has no live frame, so no meter.

use std::sync::LazyLock;

use crate::raster::{Canvas, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "bitcrush";

const INK: u32 = 0x3a3028;
const RED: u32 = 0xc03a28;
const CRUSH: RackKnob = RackKnob::new(KnobKind::Capped, 28, 0xb8402c, 0xf4ecd8);
const PLAIN: RackKnob = RackKnob::new(KnobKind::Capped, 28, 0x5a534c, 0xf4ecd8);
const KNOB_Y: f32 = 35.0;
/// Knobs: centre, legend, the numbers at the scale's two ends
const KNOBS: [(f32, &str, &str, &str); 7] = [
    (370.0, "RATE", "20", "44K"),
    (428.0, "LEVELS", "1", "256"),
    (486.0, "ST DIFF", "-50", "+50"),
    (552.0, "GAIN", "-20", "+20"),
    (608.0, "NOISE", "0", "100"),
    (668.0, "GAIN", "-20", "+20"),
    (724.0, "CLIP", "-20", "+20"),
];
const BUTTONS: [(f32, &str); 2] = [(298.0, "RATE"), (330.0, "DEPTH")];
const GLASS: (f32, f32, f32, f32) = (146.0, 15.0, 126.0, 40.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0xd6ccb0, finish: Finish::Enamel });
    // the maker's mark: a red block, the name and the model
    c.fill_rect(18.0, 13.0, 5.0, 12.0, Rgba::hex(RED));
    kit::text_bold(c, 29.0, 13.0, "NEXAR", 12.0, INK, Align::Left);
    kit::rule(c, (18.0, 31.0), (118.0, 31.0), 0.8, INK);
    kit::text_bold(c, 18.0, 36.0, "SR-12", 7.0, INK, Align::Left);
    kit::text(c, 18.0, 47.0, "SAMPLE DEGRADER", 4.0, INK, Align::Left);
    kit::text(c, 18.0, 55.0, "12 BIT  VARIABLE RATE", 3.6, 0x6a5e50, Align::Left);
    kit::window(c, GLASS.0 - 4.0, GLASS.1 - 4.0, GLASS.2 + 8.0, GLASS.3 + 8.0, 2.0, 0x120404);
    // the groups, each under a line with its name
    for (from, to, name) in [(282.0, 346.0, "ACTIVE"), (346.0, 502.0, "CRUSH"), (534.0, 626.0, "INPUT"), (648.0, 748.0, "OUTPUT")] {
        let (from, to) = (from + 4.0, to - 4.0);
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.0) / 2.0 + 5.0;
        kit::rule(c, (from, 7.0), (mid - half, 7.0), 0.8, INK);
        kit::rule(c, (mid + half, 7.0), (to, 7.0), 0.8, INK);
        kit::text(c, mid, 4.5, name, 4.0, INK, Align::Center);
    }
    for (x, name, lo, hi) in KNOBS {
        kit::scale(c, (x, KNOB_Y), 19.0, 11, 2.4, INK);
        kit::text(c, x - 21.0, KNOB_Y + 12.0, lo, 3.6, INK, Align::Center);
        kit::text(c, x + 21.0, KNOB_Y + 12.0, hi, 3.6, INK, Align::Center);
        kit::text(c, x, KNOB_Y + 25.0, name, 4.4, INK, Align::Center);
    }
    for (x, name) in BUTTONS {
        kit::text(c, x, 54.0, name, 4.0, INK, Align::Center);
    }
}

/// The display: the sample rate in hertz, the number of levels and the bits they make; dashes where a side is off
fn draw_display(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::LedRed);
    let rate_on = (cx.param)("rateEnabled") >= 0.5;
    let depth_on = (cx.param)("depthEnabled") >= 0.5;
    let rate = if rate_on { kit::number((cx.param)("sampleRate").round(), 0, 5) } else { "-----".to_string() };
    kit::lcd_text(c, 6.0, 8.0, "RATE", 4.0, Glass::LedRed, Align::Left);
    kit::seg7(c, 100.0, 5.0, &rate, 17.0, Glass::LedRed);
    kit::lcd_text(c, 104.0, 17.0, "HZ", 4.5, Glass::LedRed, Align::Left);
    let levels = (cx.param)("levels").round().clamp(1.0, 256.0);
    let (steps, bits) = if depth_on { (kit::number(levels, 0, 3), format!("{}B", kit::number(levels.log2(), 1, 3))) } else { ("---".to_string(), "--B".to_string()) };
    kit::lcd_text(c, 6.0, 28.0, "LEVELS", 4.0, Glass::LedRed, Align::Left);
    kit::seg7(c, 100.0, 25.0, &steps, 12.0, Glass::LedRed);
    kit::lcd_text(c, 104.0, 27.0, &bits, 4.5, Glass::LedRed, Align::Left);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0xd6ccb0,
    controls: vec![
        kit::backdrop(760.0, 70.0, draw_face),
        kit::readout("display", GLASS.0, GLASS.1, GLASS.2, GLASS.3, &["sampleRate", "levels", "rateEnabled", "depthEnabled"], draw_display),
        kit::knob("sampleRate", KNOBS[0].0, KNOB_Y, CRUSH, 200.0, "Sample rate", "Hz").log(),
        kit::knob("levels", KNOBS[1].0, KNOB_Y, CRUSH, 1.0, "Levels", "").log(),
        kit::knob("stereoDifference", KNOBS[2].0, KNOB_Y, CRUSH, 0.5, "Stereo difference", "%"),
        kit::knob("inputGain", KNOBS[3].0, KNOB_Y, PLAIN, 0.5, "Input gain", "dB"),
        kit::knob("inputNoise", KNOBS[4].0, KNOB_Y, PLAIN, 1.0, "Input noise", "%"),
        kit::knob("outputGain", KNOBS[5].0, KNOB_Y, PLAIN, 0.5, "Output gain", "dB"),
        kit::knob("outputClip", KNOBS[6].0, KNOB_Y, PLAIN, 0.5, "Output clip", "dB"),
        kit::switch("rateEnabled", BUTTONS[0].0, 36.0, SwitchKind::LitButton, 0xff4a2a, "Rate reduction"),
        kit::switch("depthEnabled", BUTTONS[1].0, 36.0, SwitchKind::LitButton, 0xff4a2a, "Depth reduction"),
    ],
    labels: vec![],
    file_drop: None,
});
