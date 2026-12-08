//! Frequency Shifter's rack face: a single-sideband shifter of the eighties built as a laboratory instrument, 2U, a
//! hybrid. Navy anodized plate, machined aluminium knobs on printed scales, and a vacuum fluorescent display with the
//! shift in hertz (and a position strip from -20 kHz to +20 kHz) beside the knobs. The knobs are in three groups:
//! the shifter, the LFO on the shift, and the feedback loop with the mix.
//!
//! The most used controls are on the face: shift, spread, ring, phase, glide, tone, harmonics, the LFO's amount, rate
//! and stereo phase, the delay's feedback, length and damping, the mix and the anti-reflect button. The fine delay,
//! the delay's glide, the two reset buttons and the route mode stay in the whole panel. The unit has no live frame,
//! so no meter: the display shows what the parameters say.

use std::sync::LazyLock;

use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "frequencyshifter";

const PLATE: u32 = 0x1c2a45;
const INK: u32 = 0xe6eaf0;
const DIM: u32 = 0x8f9bb4;
const ACCENT: u32 = 0x7fd6e6;
const SMALL: RackKnob = RackKnob::new(KnobKind::Fluted, 28, 0xbcc1c8, 0x14161a);
const BIG: RackKnob = RackKnob::new(KnobKind::Fluted, 44, 0xbcc1c8, 0x14161a);
const ROW_A: f32 = 42.0;
const ROW_B: f32 = 98.0;
const BIG_AT: (f32, f32) = (296.0, 72.0);
const DISPLAY: (f32, f32, f32, f32) = (20.0, 36.0, 232.0, 60.0);

/// A knob of the small grid: centre x, row y, legend
const GRID: [(f32, f32, &str); 11] = [
    (366.0, ROW_A, "SPREAD"),
    (420.0, ROW_A, "RING"),
    (474.0, ROW_A, "PHASE"),
    (366.0, ROW_B, "GLIDE"),
    (420.0, ROW_B, "TONE"),
    (474.0, ROW_B, "HARMONICS"),
    (546.0, ROW_A, "AMOUNT"),
    (600.0, ROW_A, "RATE"),
    (546.0, ROW_B, "STEREO"),
    (672.0, ROW_A, "FEEDBACK"),
    (726.0, ROW_A, "LENGTH"),
];
/// The loop's second row and the mix
const GRID_B: [(f32, f32, &str); 2] = [(672.0, ROW_B, "DAMPING"), (726.0, ROW_B, "MIX")];
const BUTTON: (f32, f32) = (40.0, 119.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Anodized });
    // the maker, the model, and a serial plaque
    kit::text_bold(c, 20.0, 11.0, "KESTREL", 12.0, INK, Align::Left);
    kit::text(c, 104.0, 11.0, "LABORATORY SYSTEMS", 4.0, DIM, Align::Left);
    kit::text(c, 104.0, 18.5, "MODEL FS-2  SINGLE SIDEBAND", 3.6, ACCENT, Align::Left);
    kit::rule(c, (20.0, 29.0), (252.0, 29.0), 0.8, DIM);
    kit::window(c, DISPLAY.0, DISPLAY.1, DISPLAY.2, DISPLAY.3, 2.0, 0x050a0a);
    kit::text(c, 70.0, 117.0, "ANTI-REFLECT", 4.0, INK, Align::Left);
    kit::round_rect(c, 168.0, 112.0, 84.0, 16.0, 1.5, Rgba::hex(0x9ea4ad));
    kit::text(c, 210.0, 117.0, "SN 0412-86", 4.0, 0x1c2a45, Align::Center);
    kit::screw(c, 174.0, 120.0, 1.7, 20.0);
    kit::screw(c, 246.0, 120.0, 1.7, 100.0);
    // the shifter's big knob, its scale and its legends
    kit::scale(c, BIG_AT, 27.0, 11, 3.2, INK);
    kit::text(c, BIG_AT.0, BIG_AT.1 - 36.0, "0", 4.0, INK, Align::Center);
    kit::text(c, BIG_AT.0 - 27.0, BIG_AT.1 + 31.0, "-20K", 3.6, INK, Align::Center);
    kit::text(c, BIG_AT.0 + 27.0, BIG_AT.1 + 31.0, "+20K", 3.6, INK, Align::Center);
    kit::text_bold(c, BIG_AT.0, 108.0, "SHIFT", 5.5, INK, Align::Center);
    kit::text(c, BIG_AT.0, 118.0, "HZ", 4.0, DIM, Align::Center);
    // the small knobs: a scale of 9 marks, a legend under each
    for (x, y, name) in GRID.iter().chain(GRID_B.iter()) {
        kit::scale(c, (*x, *y), 19.0, 9, 2.4, INK);
        kit::text(c, *x, y + 20.0, name, 4.0, INK, Align::Center);
    }
    // the groups, each under a line with its name
    for (from, to, name) in [(342.0, 498.0, "SHIFTER"), (522.0, 624.0, "LFO"), (648.0, 750.0, "FEEDBACK")] {
        kit::rule(c, (from, 9.0), (to, 9.0), 0.8, DIM);
        kit::text(c, (from + to) / 2.0, 12.0, name, 3.6, DIM, Align::Center);
    }
    // vertical dividers between the groups
    for x in [510.0, 636.0] {
        kit::rule(c, (x, 16.0), (x, 126.0), 0.6, 0x3a4b70);
    }
    // a grille in the LFO group's empty place
    kit::vent(c, 576.0, 82.0, 48.0, 32.0, 10);
}

/// The display: the shift in hertz, a strip showing where it lies in the range, and the small readings
fn draw_display(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Vfd);
    let (_, lit, _) = Glass::Vfd.colors();
    let p = |k: &str| (cx.param)(k);
    let shift = p("frequencyShift");
    kit::lcd_text(c, 8.0, 5.0, "SHIFT", 3.6, Glass::Vfd, Align::Left);
    let way = if shift > 0.4 { "UP" } else if shift < -0.4 { "DOWN" } else { "OFF" };
    kit::lcd_text(c, 224.0, 5.0, way, 3.6, Glass::Vfd, Align::Right);
    kit::seg7(c, 150.0, 13.0, &format!("{:>6}", kit::number(shift, 0, 6)), 22.0, Glass::Vfd);
    kit::lcd_text(c, 158.0, 28.0, "HZ", 5.0, Glass::Vfd, Align::Left);
    // the position strip: ticks every 5 kHz, a bar up to the cursor from the centre
    let (x0, x1, y) = (8.0, 224.0, 44.0);
    let at = |t: f32| x0 + (x1 - x0) * t;
    let faint = Rgba { a: 0.4, ..Rgba::hex(lit) };
    let u = cx.unit("frequencyShift").clamp(0.0, 1.0) as f32;
    for k in 0..=8 {
        let tall = k % 4 == 0;
        let x = at(k as f32 / 8.0);
        c.line((x, y - if tall { 3.0 } else { 1.8 }), (x, y + if tall { 3.0 } else { 1.8 }), 0.7, Cap::Flat, &Paint::Solid(faint));
    }
    c.line((x0, y), (x1, y), 0.7, Cap::Flat, &Paint::Solid(faint));
    let (a, b) = (at(0.5).min(at(u)), at(0.5).max(at(u)));
    c.fill_rect(a, y - 1.0, (b - a).max(0.5), 2.0, Rgba::hex(lit));
    c.fill_rect(at(u) - 1.0, y - 4.0, 2.0, 8.0, Rgba::hex(lit));
    // the readings of the side parameters
    let row = |c: &mut Canvas, x: f32, name: &str, value: String| {
        kit::lcd_text(c, x, 50.0, name, 3.6, Glass::Vfd, Align::Left);
        kit::lcd_text(c, x + 22.0, 49.5, &value, 4.4, Glass::Vfd, Align::Left);
    };
    let spread = p("spreadShift");
    let sign = if spread > 0.0 { "+" } else { "" };
    row(c, 8.0, "SPR", format!("{sign}{}", kit::number(spread, 1, 5)));
    row(c, 80.0, "LFO", kit::number(p("lfoAmount"), 0, 4));
    row(c, 152.0, "MIX", format!("{}%", kit::number(p("mix") * 100.0, 0, 3)));
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: PLATE,
    controls: vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::readout(
            "display",
            DISPLAY.0,
            DISPLAY.1,
            DISPLAY.2,
            DISPLAY.3,
            &["frequencyShift", "spreadShift", "lfoAmount", "mix"],
            draw_display,
        ),
        kit::knob("frequencyShift", BIG_AT.0, BIG_AT.1, BIG, 10.0, "Shift", "Hz"),
        kit::knob("spreadShift", GRID[0].0, GRID[0].1, SMALL, 0.5, "Spread", "Hz"),
        kit::knob("ring", GRID[1].0, GRID[1].1, SMALL, 0.01, "Ring", ""),
        kit::knob("phase", GRID[2].0, GRID[2].1, SMALL, 0.02, "Phase", ""),
        kit::knob("glide", GRID[3].0, GRID[3].1, SMALL, 0.01, "Glide", "s"),
        kit::knob("tone", GRID[4].0, GRID[4].1, SMALL, 100.0, "Tone", "Hz").log(),
        kit::knob("harmonics", GRID[5].0, GRID[5].1, SMALL, 0.01, "Harmonics", ""),
        kit::knob("lfoAmount", GRID[6].0, GRID[6].1, SMALL, 10.0, "LFO amount", "Hz"),
        kit::knob("lfoRate", GRID[7].0, GRID[7].1, SMALL, 0.2, "LFO rate", "Hz"),
        kit::knob("lfoStereoPhase", GRID[8].0, GRID[8].1, SMALL, 0.01, "LFO stereo phase", ""),
        kit::knob("feedback", GRID[9].0, GRID[9].1, SMALL, 0.01, "Feedback", ""),
        kit::knob("delayLength", GRID[10].0, GRID[10].1, SMALL, 10.0, "Delay length", "ms"),
        kit::knob("delayDamping", GRID_B[0].0, GRID_B[0].1, SMALL, 100.0, "Delay damping", "Hz").log(),
        kit::knob("mix", GRID_B[1].0, GRID_B[1].1, SMALL, 0.01, "Mix", ""),
        kit::switch("antireflect", BUTTON.0, BUTTON.1, SwitchKind::LitButton, ACCENT, "Anti-reflect"),
    ],
    labels: vec![],
    file_drop: None,
});
