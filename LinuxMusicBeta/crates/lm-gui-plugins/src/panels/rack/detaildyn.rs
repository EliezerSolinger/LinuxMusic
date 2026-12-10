//! Detail Dynamics' rack face: an eighties vocal-chain box, 2U full width. Teal enamel, cream silk screen, soft-touch
//! black knobs with a light dot (the eighties rubber), lit push buttons for the side chain filter and the listen, a
//! three-step MODE selector (de-esser, transient, bands), and a row of LED segments for the de-esser's gain reduction
//! (the live frame). Every control of the unit is on the face: the mode, the de-esser's threshold, frequency, side chain
//! filter and listen; the transient's attack and sustain; the split frequencies and the attack and sustain of the low,
//! mid and high bands.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "detaildyn";

const INK: u32 = 0xe9e3cf;
const DIM: u32 = 0x9dbcbc;
const PLATE: u32 = 0x1d4a52;
const SOFT: RackKnob = RackKnob::new(KnobKind::SoftTouch, 30, 0x1f2124, 0xf4f1e6);
const SMALL: RackKnob = RackKnob::new(KnobKind::SoftTouch, 26, 0x1f2124, 0xf4f1e6);
const MODE: RackKnob = RackKnob::new(KnobKind::Stepped, 30, 0xd9d2bd, 0x1d2b2f).steps(3);
const MODE_KEYS: [&str; 3] = ["deesser", "transient", "bands"];

/// The two rows of the face: the unit's main controls, the split and the bands
const ROW1: f32 = 56.0;
const ROW2: f32 = 112.0;
/// The columns of the first row (mode, threshold, frequency, side chain filter, listen, attack, sustain)
const COL: [f32; 7] = [150.0, 226.0, 302.0, 378.0, 454.0, 530.0, 606.0];
/// The columns of the second row (split low, split high, then the attack and sustain of the low, mid and high bands)
const COL2: [f32; 8] = [150.0, 226.0, 302.0, 378.0, 454.0, 530.0, 606.0, 682.0];
/// The live meter: x, y, width, height (the de-esser's gain reduction, dB, over 10)
const METER: (f32, f32, f32, f32) = (640.0, 40.0, 98.0, 26.0);
const METER_RANGE: f32 = 10.0;

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    for (x, y) in [(8.0, 8.0), (752.0, 8.0), (8.0, 132.0), (752.0, 132.0)] {
        kit::screw(c, x, y, 2.2, 35.0);
    }
    // the title block, at the left of the first row
    kit::text_bold(c, 18.0, 12.0, "ZELVANE", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 30.0), (126.0, 30.0), 0.8, DIM);
    kit::text(c, 18.0, 36.0, "DETAIL DYNAMICS", 4.6, INK, Align::Left);
    kit::text(c, 18.0, 44.0, "MODEL DD-2", 4.2, INK, Align::Left);
    kit::text(c, 18.0, 53.0, "VOCAL CHAIN DE-ESSER", 3.6, DIM, Align::Left);
    kit::text(c, 18.0, 61.0, "AND ATTACK SHAPER", 3.6, DIM, Align::Left);
    kit::rule(c, (132.0, 26.0), (132.0, 130.0), 0.6, DIM);

    // the first row's names
    let names = ["MODE", "THRESHOLD", "FREQUENCY", "SC FILTER", "LISTEN", "ATTACK", "SUSTAIN"];
    for (x, name) in COL.iter().zip(names) {
        kit::text(c, *x, 34.0, name, 4.4, INK, Align::Center);
    }
    for (k, word) in ["DESS", "TRANS", "BANDS"].into_iter().enumerate() {
        kit::text(c, COL[0] + 20.0, 44.0 + 8.0 * k as f32, word, 3.4, DIM, Align::Left);
    }
    kit::text(c, COL[1] - 24.0, ROW1 + 19.0, "-50", 3.4, DIM, Align::Center);
    kit::text(c, COL[1] + 24.0, ROW1 + 19.0, "+10", 3.4, DIM, Align::Center);
    kit::text(c, COL[2] - 24.0, ROW1 + 19.0, "2K", 3.4, DIM, Align::Center);
    kit::text(c, COL[2] + 24.0, ROW1 + 19.0, "16K", 3.4, DIM, Align::Center);
    for x in [COL[5], COL[6]] {
        kit::text(c, x - 24.0, ROW1 + 19.0, "-1", 3.4, DIM, Align::Center);
        kit::text(c, x + 24.0, ROW1 + 19.0, "+1", 3.4, DIM, Align::Center);
    }

    // the second row: the groups over their knobs
    kit::text(c, (COL2[0] + COL2[1]) / 2.0, 86.0, "SPLIT", 4.2, INK, Align::Center);
    kit::rule(c, (COL2[0] - 12.0, 91.0), (COL2[1] + 12.0, 91.0), 0.5, DIM);
    let groups = [("LOW BAND", COL2[2], COL2[3]), ("MID BAND", COL2[4], COL2[5]), ("HIGH BAND", COL2[6], COL2[7])];
    for (name, a, b) in groups {
        let mid = (a + b) / 2.0;
        kit::text(c, mid, 86.0, name, 4.2, INK, Align::Center);
        kit::rule(c, (a - 12.0, 91.0), (b + 12.0, 91.0), 0.5, DIM);
    }
    kit::text(c, COL2[0], ROW2 + 19.0, "LO", 3.4, DIM, Align::Center);
    kit::text(c, COL2[1], ROW2 + 19.0, "HI", 3.4, DIM, Align::Center);
    for x in &COL2[2..] {
        kit::text(c, x - 24.0, ROW2 + 19.0, "-1", 3.4, DIM, Align::Center);
        kit::text(c, x + 24.0, ROW2 + 19.0, "+1", 3.4, DIM, Align::Center);
    }

    // the meter: its window, its scale, its name
    kit::window(c, METER.0 - 4.0, METER.1 - 4.0, METER.2 + 8.0, METER.3 + 8.0, 2.0, 0x07171a);
    for k in 0..6 {
        let x = METER.0 + METER.2 * k as f32 / 5.0;
        kit::text(c, x, 33.0, &format!("{}", 2 * k), 3.4, DIM, Align::Center);
    }
    kit::text(c, METER.0 + METER.2 / 2.0, 74.0, "GAIN REDUCTION DB", 3.8, INK, Align::Center);
}

/// The de-esser's largest gain reduction since the last frame, as LED segments (the live frame's value, dB)
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let down = cx.live(0, 0.0).clamp(0.0, METER_RANGE);
    kit::led_bar(c, 0.0, 0.0, cx.w, cx.h, 12, down / METER_RANGE, 0.5, 0.8);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: PLATE,
    controls: vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("meter", METER.0, METER.1, METER.2, METER.3, &[], draw_meter),
        kit::knob("mode", COL[0], ROW1, MODE, 1.0, "Mode", "").choices(&MODE_KEYS),
        kit::knob("threshold", COL[1], ROW1, SOFT, 0.5, "Threshold", "dB"),
        kit::knob("freq", COL[2], ROW1, SOFT, 140.0, "Frequency", "Hz").log(),
        kit::switch("sidechain", COL[3], ROW1, SwitchKind::LitButton, 0xffb020, "Sidechain Filter"),
        kit::switch("monitor", COL[4], ROW1, SwitchKind::LitButton, 0xff7a2a, "Listen"),
        kit::knob("attack", COL[5], ROW1, SOFT, 0.02, "Attack", ""),
        kit::knob("sustain", COL[6], ROW1, SOFT, 0.02, "Sustain", ""),
        kit::knob("splitLow", COL2[0], ROW2, SMALL, 10.0, "Split Low", "Hz").log(),
        kit::knob("splitHigh", COL2[1], ROW2, SMALL, 100.0, "Split High", "Hz").log(),
        kit::knob("attackLow", COL2[2], ROW2, SMALL, 0.02, "Attack Low", ""),
        kit::knob("sustainLow", COL2[3], ROW2, SMALL, 0.02, "Sustain Low", ""),
        kit::knob("attackMid", COL2[4], ROW2, SMALL, 0.02, "Attack Mid", ""),
        kit::knob("sustainMid", COL2[5], ROW2, SMALL, 0.02, "Sustain Mid", ""),
        kit::knob("attackHigh", COL2[6], ROW2, SMALL, 0.02, "Attack High", ""),
        kit::knob("sustainHigh", COL2[7], ROW2, SMALL, 0.02, "Sustain High", ""),
    ],
    labels: vec![],
    file_drop: None,
});
