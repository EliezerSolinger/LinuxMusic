//! Granular Pitch Shifter's rack face: a digital harmonizer of the nineties, 2U. Light grey enamel plate, a blue LCD
//! on the left with the pitch in big digits, a pitch bar and the main grain figures, flat black encoders on printed
//! dots in four groups (pitch, grain, scatter, tail), and a prefilter button with its LED. All fourteen parameters are on the face; the
//! ring-length choice field is left to the full panel (the bench cannot draw a knob on a field). The unit has no live frame, so
//! its only moving picture is the display, drawn from the parameters.

use std::sync::LazyLock;

use crate::raster::{Canvas, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "granularpitchshifter";

const INK: u32 = 0x24262a;
const SOFT: u32 = 0x5c6066;
const ACCENT: u32 = 0x2a52c0;
const KNOB: RackKnob = RackKnob::new(KnobKind::Encoder, 26, 0x2a2c30, 0xf0f2f4);
const BIG: RackKnob = RackKnob::new(KnobKind::Encoder, 34, 0x2a2c30, 0xf0f2f4);
/// The display's window
const GLASS: (f32, f32, f32, f32) = (18.0, 52.0, 208.0, 74.0);
/// The columns of the control grid and its two rows
const COL: [f32; 8] = [260.0, 324.0, 388.0, 452.0, 516.0, 580.0, 644.0, 708.0];
const ROW1: f32 = 40.0;
const ROW2: f32 = 108.0;
const PREFILTER_X: f32 = 676.0;

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0xc6c8c6, finish: Finish::Enamel });
    // the maker and the model, with a blue stripe
    c.fill_rect(18.0, 13.0, 4.0, 30.0, Rgba::hex(ACCENT));
    kit::text_bold(c, 30.0, 12.0, "KORTEX", 13.0, INK, Align::Left);
    kit::text_bold(c, 226.0, 12.0, "PH-90", 13.0, INK, Align::Right);
    kit::text(c, 30.0, 32.0, "GRANULAR HARMONIZER", 5.0, ACCENT, Align::Left);
    kit::text(c, 30.0, 40.0, "24 BIT DIGITAL", 3.6, SOFT, Align::Left);
    kit::window(c, GLASS.0, GLASS.1, GLASS.2, GLASS.3, 2.0, 0x0a0c20);
    // groups of the first row and of the second, each under a broken line
    let group = |c: &mut Canvas, from: f32, to: f32, y: f32, name: &str| {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.0) / 2.0 + 5.0;
        kit::rule(c, (from, y), (mid - half, y), 0.8, INK);
        kit::rule(c, (mid + half, y), (to, y), 0.8, INK);
        kit::text(c, mid, y - 2.5, name, 4.0, INK, Align::Center);
    };
    group(c, COL[0] - 24.0, COL[2] + 20.0, 7.0, "PITCH");
    group(c, COL[3] - 20.0, COL[6] + 20.0, 7.0, "GRAIN");
    group(c, COL[0] - 20.0, COL[3] + 20.0, 76.0, "SCATTER");
    group(c, COL[4] - 20.0, COL[5] + 20.0, 76.0, "TAIL");
    group(c, PREFILTER_X - 26.0, PREFILTER_X + 26.0, 76.0, "INPUT");
    let dots = |c: &mut Canvas, x: f32, y: f32, r: f32| kit::scale(c, (x, y), r, 11, 1.6, SOFT);
    // first row
    dots(c, COL[0], ROW1, 24.0);
    for (x, name) in [
        (COL[0], "SEMITONES"),
        (COL[1], "SPREAD"),
        (COL[2], "GLIDE"),
        (COL[3], "SIZE"),
        (COL[4], "DENSITY"),
        (COL[5], "SHAPE"),
        (COL[6], "FADE"),
    ] {
        if x != COL[0] {
            dots(c, x, ROW1, 18.0);
        }
        kit::text(c, x, 66.0, name, 4.2, INK, Align::Center);
    }
    // second row
    for (x, name) in [
        (COL[0], "SPRAY"),
        (COL[1], "JITTER"),
        (COL[2], "TWITCH"),
        (COL[3], "WIDTH"),
        (COL[4], "FEEDBACK"),
        (COL[5], "LATENCY"),
    ] {
        dots(c, x, ROW2, 18.0);
        kit::text(c, x, 129.0, name, 4.2, INK, Align::Center);
    }
    kit::text(c, PREFILTER_X, 129.0, "PREFILTER", 4.2, INK, Align::Center);
    // a vent where the first row has no control, and a serial plate
    kit::vent(c, COL[7] - 26.0, 18.0, 52.0, 34.0, 10);
    kit::text(c, COL[7], 58.0, "SER 90-4417", 3.6, SOFT, Align::Center);
    kit::screw(c, 744.0, 10.0, 1.6, 40.0);
    kit::screw(c, 744.0, 130.0, 1.6, 115.0);
    // the display's captions under the window
    kit::text(c, GLASS.0 + GLASS.2 / 2.0, GLASS.1 + GLASS.3 + 6.0, "PITCH / GRAIN", 3.6, SOFT, Align::Center);
}

/// The display: the pitch in big digits, a bar of the pitch over its four octaves each way, and four figures
fn draw_display(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let g = Glass::LcdBlue;
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, g);
    let p = cx.param;
    kit::lcd_text(c, 8.0, 6.0, "PITCH", 4.2, g, Align::Left);
    kit::lcd_text(c, cx.w - 8.0, 6.0, "ST", 4.2, g, Align::Right);
    let pitch = p("pitch");
    let shown = format!("{}{}", if pitch < -0.005 { "-" } else { " " }, kit::number(pitch.abs(), 2, 4));
    kit::seg7(c, cx.w - 18.0, 14.0, &shown, 24.0, g);
    kit::lcd_text(c, 10.0, 40.0, "-48", 3.6, g, Align::Left);
    kit::lcd_text(c, cx.w - 10.0, 40.0, "+48", 3.6, g, Align::Right);
    // the pitch bar: an octave tick every 12 semitones, the centre tall, a marker at the pitch
    let (x0, x1, y) = (10.0, cx.w - 10.0, 49.0);
    kit::rule(c, (x0, y + 4.0), (x1, y + 4.0), 0.8, 0x6e8ae0);
    for k in 0..9 {
        let x = x0 + (x1 - x0) * k as f32 / 8.0;
        let h = if k == 4 { 5.0 } else { 2.5 };
        kit::rule(c, (x, y + 4.0), (x, y + 4.0 - h), 0.8, 0xa8bcf4);
    }
    let x = x0 + (x1 - x0) * cx.unit("pitch") as f32;
    c.fill_polygon(
        &[(x - 3.0, y - 1.5), (x + 3.0, y - 1.5), (x, y + 3.5)],
        &crate::raster::Paint::Solid(Rgba::hex(0xeaf2ff)),
    );
    // the grain's figures in two columns
    let rows = [
        ("SIZE", format!("{} HZ", kit::number(p("grainSize"), 0, 4)), "DENS", format!("{}X", kit::number(p("density"), 1, 3))),
        ("SPRAY", format!("{} S", kit::number(p("spray"), 2, 4)), "FBK", format!("{} %", kit::number(p("feedback") * 100.0, 0, 3))),
    ];
    for (k, (a, av, b, bv)) in rows.iter().enumerate() {
        let y = 58.0 + 8.5 * k as f32;
        kit::lcd_text(c, 8.0, y, a, 3.8, g, Align::Left);
        kit::lcd_text(c, 100.0, y, av, 3.8, g, Align::Right);
        kit::lcd_text(c, 112.0, y, b, 3.8, g, Align::Left);
        kit::lcd_text(c, cx.w - 8.0, y, bv, 3.8, g, Align::Right);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0xc6c8c6,
    controls: vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::readout(
            "display",
            GLASS.0,
            GLASS.1,
            GLASS.2,
            GLASS.3,
            &["pitch", "grainSize", "density", "spray", "feedback"],
            draw_display,
        ),
        kit::knob("pitch", COL[0], ROW1, BIG, 1.0, "Pitch", "st"),
        kit::knob("pitchStereoSpread", COL[1], ROW1, KNOB, 0.5, "Pitch stereo spread", "st"),
        kit::knob("glide", COL[2], ROW1, KNOB, 0.01, "Glide", "s"),
        kit::knob("grainSize", COL[3], ROW1, KNOB, 0.01, "Grain size", "Hz").log(),
        kit::knob("density", COL[4], ROW1, KNOB, 0.01, "Density", "x").log(),
        kit::knob("shape", COL[5], ROW1, KNOB, 0.01, "Shape", ""),
        kit::knob("fadeLength", COL[6], ROW1, KNOB, 0.01, "Fade length", "").log(),
        kit::knob("spray", COL[0], ROW2, KNOB, 0.01, "Spray", "s"),
        kit::knob("jitter", COL[1], ROW2, KNOB, 0.01, "Jitter", "oct"),
        kit::knob("twitch", COL[2], ROW2, KNOB, 0.01, "Twitch", "oct"),
        kit::knob("sprayStereo", COL[3], ROW2, KNOB, 0.01, "Spray stereo spread", ""),
        kit::knob("feedback", COL[4], ROW2, KNOB, 0.01, "Feedback", ""),
        kit::knob("minimumAllowedLatency", COL[5], ROW2, KNOB, 0.01, "Minimum allowed latency", "s"),
        kit::switch("prefilter", PREFILTER_X, ROW2 - 2.0, SwitchKind::LedButton, 0x4a8cff, "Prefilter"),
    ],
    labels: vec![],
    file_drop: None,
});
