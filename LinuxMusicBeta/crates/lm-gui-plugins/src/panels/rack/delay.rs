//! Delay's rack face: a digital delay of the eighties, 1U. Black anodized plate, a fluorescent display with the
//! delay time in milliseconds and the feedback, flat encoder knobs, LED output meters fed by the plugin's live frame
//! (the output's peak of each side). All its five controls are on the face.

use std::sync::LazyLock;

use crate::raster::Canvas;
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "delay";

const INK: u32 = 0xd8dcde;
const ACCENT: u32 = 0x38c8e8;
const KNOB: RackKnob = RackKnob::new(KnobKind::Encoder, 26, 0x2c2d30, 0xe8ecee);
const KNOBS: [(f32, &str); 5] = [(330.0, "TIME"), (400.0, "FEEDBACK"), (486.0, "RATE"), (556.0, "DEPTH"), (642.0, "LEVEL")];
const KNOB_Y: f32 = 41.0;
/// The display's glass
const GLASS: (f32, f32, f32, f32) = (150.0, 16.0, 132.0, 38.0);
/// The meters' place
const METER: (f32, f32, f32, f32) = (690.0, 22.0, 46.0, 26.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x1b1c1f, finish: Finish::Anodized });
    // the maker's stripe and the model
    c.fill_rect(18.0, 14.0, 4.0, 42.0, crate::raster::Rgba::hex(ACCENT));
    kit::text_bold(c, 30.0, 16.0, "DDL-500", 12.0, INK, Align::Left);
    kit::text(c, 30.0, 36.0, "DIGITAL DELAY LINE", 4.5, ACCENT, Align::Left);
    kit::text(c, 30.0, 47.0, "16 BIT  5000 MS", 4.0, 0x7c8084, Align::Left);
    kit::window(c, GLASS.0, GLASS.1, GLASS.2, GLASS.3, 2.0, 0x050a0a);
    // the two groups of knobs, each under its line
    for (from, to, name) in [(308.0, 422.0, "DELAY"), (464.0, 578.0, "MODULATION"), (620.0, 664.0, "OUT")] {
        kit::rule(c, (from, 9.0), (to, 9.0), 0.8, 0x6c7074);
        kit::text(c, (from + to) / 2.0, 12.0, name, 3.6, 0x9ca0a4, Align::Center);
    }
    for (x, name) in KNOBS {
        for k in 0..11 {
            let p = kit::polar((x, KNOB_Y), -135.0 + 27.0 * k as f32, 17.5);
            c.fill_circle(p.0, p.1, 0.7, &crate::raster::Paint::Solid(crate::raster::Rgba::hex(0x8c9094)));
        }
        kit::text(c, x, 61.0, name, 4.0, INK, Align::Center);
    }
    kit::window(c, METER.0 - 4.0, METER.1 - 4.0, METER.2 + 8.0, METER.3 + 8.0, 2.0, 0x08090a);
    kit::text(c, METER.0 - 9.0, METER.1 + 2.0, "L", 4.0, INK, Align::Center);
    kit::text(c, METER.0 - 9.0, METER.1 + 17.0, "R", 4.0, INK, Align::Center);
    kit::text(c, METER.0 + METER.2 / 2.0, 61.0, "OUTPUT", 4.0, INK, Align::Center);
}

/// The display: the delay time in milliseconds in seven-segment digits, the feedback in percent beside it
fn draw_display(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Vfd);
    let ms = (cx.param)("delayTime") * 1000.0;
    kit::seg7(c, 84.0, 6.0, &kit::number(ms, 0, 4), 20.0, Glass::Vfd);
    kit::lcd_text(c, 88.0, 21.0, "MS", 5.0, Glass::Vfd, Align::Left);
    kit::lcd_text(c, 128.0, 6.0, "FBK", 4.0, Glass::Vfd, Align::Right);
    let feedback = (cx.param)("feedback") * 100.0;
    kit::lcd_text(c, 128.0, 14.0, &kit::number(feedback, 0, 3), 6.0, Glass::Vfd, Align::Right);
    kit::lcd_text(c, 6.0, 31.0, "DELAY TIME", 3.6, Glass::Vfd, Align::Left);
}

/// The output's peaks of the two sides, on LED rows that fall slowly
fn draw_meters(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for side in 0..2 {
        let level = kit::meter_level(kit::held(cx, side, 1.2), 48.0);
        kit::led_bar(c, 0.0, side as f32 * 15.0, cx.w, 9.0, 12, level, 0.66, 0.9);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0x1b1c1f,
    controls: vec![
        kit::backdrop(760.0, 70.0, draw_face),
        kit::readout("display", GLASS.0, GLASS.1, GLASS.2, GLASS.3, &["delayTime", "feedback"], draw_display),
        kit::live("meters", METER.0, METER.1, METER.2, METER.3, &[], draw_meters),
        kit::knob("delayTime", KNOBS[0].0, KNOB_Y, KNOB, 0.01, "Delay time", "s"),
        kit::knob("feedback", KNOBS[1].0, KNOB_Y, KNOB, 0.01, "Feedback", ""),
        kit::knob("lfoTime", KNOBS[2].0, KNOB_Y, KNOB, 0.01, "LFO time", "s"),
        kit::knob("lfoAmount", KNOBS[3].0, KNOB_Y, KNOB, 0.005, "LFO amount", "s"),
        kit::knob("outGain", KNOBS[4].0, KNOB_Y, KNOB, 0.5, "Output gain", "dB"),
    ],
    labels: vec![],
    file_drop: None,
});
