//! Scatter Delay's rack face: "STRATAVOX SD-90 SCATTER DELAY", a nineties digital multi-effect rack for the ambient page,
//! 3U full width. A deep teal anodised front with white silk screen: the Delayorama's section (its eleven knobs in two
//! rows: seed, input gain, feedback, taps, first delay and range; the delay and amplitude change and their random
//! spreads, and the wet), the Granular's section (density, scatter, grain length and attack, in a 2 x 2 block), and the
//! mode selector (a stepped knob, delayorama or granular). Grey plastic encoder caps (the rack's RackCap) on the knobs,
//! as the era's digital gear. The LCD on the left is the live frame: the output's two peaks as bars, and the grains alive
//! (its most since the last frame) in seven segments. Every parameter and field of the plugin is on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "scatterdelay";

const PLATE: u32 = 0x24474f;
const INK: u32 = 0xe9f2f1;
const SOFT: u32 = 0x9fbcbd;
const LCD: Glass = Glass::LcdGreen;

/// The grey encoder caps of the nineties rack, a thin line on the collar's ring
const CAP: RackKnob = RackKnob::new(KnobKind::RackCap, 28, 0xd9e2e3, 0x1c3338);
/// The mode selector: a dark stepped handle with its two detents in white
const MODE: RackKnob = RackKnob::new(KnobKind::Stepped, 34, 0x1c3338, 0xe9f2f1).steps(2);

/// The section centres: the Delayorama's columns, its second row's, the Granular's and the mode's
const ROW1: f32 = 92.0;
const ROW2: f32 = 152.0;
const DELAY_COLS: [f32; 6] = [196.0, 254.0, 312.0, 370.0, 428.0, 486.0];
const DELAY_COLS2: [f32; 5] = [225.0, 283.0, 341.0, 399.0, 457.0];
const GRAIN_COLS: [f32; 2] = [560.0, 616.0];
const MODE_X: f32 = 700.0;
/// The LCD's window: left, top, width, height
const LCD_AT: (f32, f32, f32, f32) = (14.0, 52.0, 136.0, 112.0);

fn screws(c: &mut Canvas, w: f32, h: f32) {
    for (x, y) in [(7.0, 7.0), (w - 7.0, 7.0), (7.0, h - 7.0), (w - 7.0, h - 7.0)] {
        kit::screw(c, x, y, 2.8, 35.0);
    }
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Anodized });
    screws(c, cx.w, cx.h);

    // the maker and the model, top left; the unit's names, top right
    kit::text_bold(c, 16.0, 12.0, "STRATAVOX", 12.0, INK, Align::Left);
    kit::rule(c, (16.0, 25.0), (124.0, 25.0), 0.9, SOFT);
    kit::text(c, 16.0, 29.0, "SD-90 SCATTER DELAY", 4.0, INK, Align::Left);
    kit::text(c, 16.0, 37.0, "DIGITAL MULTI-EFFECT", 3.2, SOFT, Align::Left);
    kit::text(c, 744.0, 12.0, "TEXTURE DELAY  /  AMBIENT PAGE", 4.2, INK, Align::Right);
    kit::text(c, 744.0, 19.0, "S/N 4471", 3.2, SOFT, Align::Right);

    // the sections: titles, the rules between them, the rule under the front
    kit::text_bold(c, 341.0, 48.0, "DELAYORAMA", 5.0, INK, Align::Center);
    kit::text_bold(c, 588.0, 48.0, "GRANULAR", 5.0, INK, Align::Center);
    kit::text_bold(c, 699.0, 48.0, "MODE", 5.0, INK, Align::Center);
    kit::rule(c, (160.0, 44.0), (160.0, 190.0), 0.8, SOFT);
    kit::rule(c, (526.0, 44.0), (526.0, 190.0), 0.8, SOFT);
    kit::rule(c, (652.0, 44.0), (652.0, 190.0), 0.8, SOFT);
    kit::rule(c, (14.0, 194.0), (746.0, 194.0), 0.8, SOFT);

    // the Delayorama's legends, under each knob of its two rows
    let row1 = ["SEED", "IN GAIN", "FEEDBACK", "TAPS", "FIRST DLY", "RANGE"];
    for (x, name) in DELAY_COLS.iter().zip(row1) {
        kit::text(c, *x, 110.0, name, 3.4, SOFT, Align::Center);
    }
    let row2 = ["DELAY CHG", "DELAY RND", "AMP CHG", "AMP RND", "WET"];
    for (x, name) in DELAY_COLS2.iter().zip(row2) {
        kit::text(c, *x, 170.0, name, 3.4, SOFT, Align::Center);
    }
    // the Granular's legends
    for (x, name) in GRAIN_COLS.iter().zip(["DENSITY", "SCATTER"]) {
        kit::text(c, *x, 110.0, name, 3.4, SOFT, Align::Center);
    }
    for (x, name) in GRAIN_COLS.iter().zip(["GRAIN LEN", "ATTACK"]) {
        kit::text(c, *x, 170.0, name, 3.4, SOFT, Align::Center);
    }
    // the mode's two ends
    kit::text(c, 678.0, 116.0, "DELAY", 3.4, INK, Align::Right);
    kit::text(c, 722.0, 116.0, "GRAIN", 3.4, INK, Align::Left);

    kit::vent(c, 664.0, 200.0, 74.0, 6.0, 5);
    kit::text(c, 16.0, 200.0, "GRANULAR MODE: THE GRAINS ARE THE SOUND", 3.2, SOFT, Align::Left);
}

/// The LCD: the output's peaks as bars (left and right), the grains alive in seven segments
fn draw_display(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (w, h) = (LCD_AT.2, LCD_AT.3);
    kit::glass(c, 0.0, 0.0, w, h, LCD);
    let (_, lit, _) = LCD.colors();
    let ink = Rgba::hex(lit);
    kit::lcd_text(c, 8.0, 8.0, "OUTPUT", 4.2, LCD, Align::Left);
    for (k, name) in ["L", "R"].into_iter().enumerate() {
        let y = 24.0 + 14.0 * k as f32;
        kit::lcd_text(c, 8.0, y, name, 4.2, LCD, Align::Left);
        let level = kit::meter_level(cx.live(k, 0.0), 40.0);
        c.fill_rect(24.0, y + 1.0, (w - 36.0) * level, 6.0, ink);
    }
    kit::lcd_text(c, 8.0, 60.0, "GRAINS", 4.2, LCD, Align::Left);
    let grains = cx.live(2, 0.0).round().max(0.0) as f64;
    kit::seg7(c, w - 8.0, 72.0, &kit::number(grains, 0, 3), 22.0, LCD);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let controls = vec![
        kit::backdrop(760.0, 210.0, draw_face),
        kit::live("display", LCD_AT.0, LCD_AT.1, LCD_AT.2, LCD_AT.3, &[], draw_display),
        kit::knob("mode", MODE_X, ROW1, MODE, 1.0, "Mode", "").choices(&["delayorama", "granular"]),
        // the Delayorama
        kit::knob("seed", DELAY_COLS[0], ROW1, CAP, 1.0, "Random seed", ""),
        kit::knob("inGain", DELAY_COLS[1], ROW1, CAP, 0.5, "Input gain", "dB"),
        kit::knob("feedback", DELAY_COLS[2], ROW1, CAP, 1.0, "Feedback", "%"),
        kit::knob("taps", DELAY_COLS[3], ROW1, CAP, 1.0, "Number of taps", ""),
        kit::knob("firstDelay", DELAY_COLS[4], ROW1, CAP, 0.01, "First delay", "s"),
        kit::knob("delayRange", DELAY_COLS[5], ROW1, CAP, 0.05, "Delay range", "s").log(),
        kit::knob("delayChange", DELAY_COLS2[0], ROW2, CAP, 0.05, "Delay change", ""),
        kit::knob("delayRandom", DELAY_COLS2[1], ROW2, CAP, 1.0, "Delay random", "%"),
        kit::knob("ampChange", DELAY_COLS2[2], ROW2, CAP, 0.05, "Amplitude change", ""),
        kit::knob("ampRandom", DELAY_COLS2[3], ROW2, CAP, 1.0, "Amplitude random", "%"),
        kit::knob("wet", DELAY_COLS2[4], ROW2, CAP, 0.01, "Dry/wet mix", ""),
        // the Granular
        kit::knob("density", GRAIN_COLS[0], ROW1, CAP, 0.1, "Density", "gr/s"),
        kit::knob("scatter", GRAIN_COLS[1], ROW1, CAP, 0.05, "Scatter", "s"),
        kit::knob("grainLength", GRAIN_COLS[0], ROW2, CAP, 0.002, "Grain length", "s"),
        kit::knob("grainAttack", GRAIN_COLS[1], ROW2, CAP, 0.001, "Grain attack", "s"),
    ];
    PanelSpec {
        plugin: ID,
        size: rack_size(3, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
