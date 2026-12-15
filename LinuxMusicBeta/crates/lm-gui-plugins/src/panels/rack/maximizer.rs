//! Maximiser's rack face: a mastering-chain brickwall limiter of the late eighties, 3U. A dark enamel plate in slate blue,
//! cream silk screen, black soft-touch knobs with white dots, a stepped MODE selector of the four algorithms at the
//! left, a row of the shared controls (CEILING, GAIN, RELEASE), the hard clip's pair (WET, RESIDUE) and the
//! maximiser's pair (DECAY, KNEE), and four square lit buttons (TRUE PEAK, DITHER, AUTO REL, LISTEN). Two LED bars at the
//! left show the gain reduction (green, amber, red) and the output's peak. Every control is on the face; the bars read
//! the live frame (the largest reduction since the last frame, in dB, and the output's peak).

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::Canvas;
use crate::spec::{Control, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "maximizer";

const PLATE: u32 = 0x1d2a3c;
const SILK: u32 = 0xeae3cf;
const KNOB_BODY: u32 = 0x111111;
const KNOB_MARK: u32 = 0xf4f4f0;
const BUTTON: u32 = 0xe8d9a0;
const KNOB_Y: f32 = 92.0;
const SWITCH_Y: f32 = 160.0;

/// The four algorithms, in the selector's order, and their names around it
const MODES: [&str; 4] = ["hard", "scaling", "lookahead", "maximiser"];
const MODE_LEGENDS: [&str; 4] = ["HARD", "SCAL", "LOOK", "MAX"];

const MODE_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 44, 0x1e1e1e, 0xeee4c4).steps(4);
const BIG: RackKnob = RackKnob::new(KnobKind::SoftTouch, 40, KNOB_BODY, KNOB_MARK);
const MID: RackKnob = RackKnob::new(KnobKind::SoftTouch, 34, KNOB_BODY, KNOB_MARK);

/// The knobs: the parameter, its centre, its knob, the wheel's step, the legend
struct Dial {
    param: &'static str,
    x: f32,
    knob: RackKnob,
    step: f64,
    legend: &'static str,
}

const DIALS: [Dial; 7] = [
    Dial { param: "ceiling", x: 206.0, knob: BIG, step: 0.1, legend: "CEILING" },
    Dial { param: "gain", x: 268.0, knob: MID, step: 0.5, legend: "GAIN" },
    Dial { param: "release", x: 330.0, knob: MID, step: 0.02, legend: "RELEASE" },
    Dial { param: "wet", x: 420.0, knob: MID, step: 0.02, legend: "WET" },
    Dial { param: "residue", x: 482.0, knob: MID, step: 0.02, legend: "RESIDUE" },
    Dial { param: "decay", x: 566.0, knob: MID, step: 1.0, legend: "DECAY" },
    Dial { param: "knee", x: 628.0, knob: MID, step: 0.5, legend: "KNEE" },
];

/// The lit buttons: the parameter, its centre, its name under it
const BUTTONS: [(&str, f32, &str); 4] = [
    ("truePeak", 206.0, "TRUE PEAK"),
    ("dither", 276.0, "DITHER 16"),
    ("autoRelease", 346.0, "AUTO REL"),
    ("listen", 416.0, "LISTEN"),
];

/// The group headers: the name, the span it is over
const GROUPS: [(&str, f32, f32); 3] =
    [("LIMITER", 180.0, 356.0), ("HARD CLIP", 392.0, 508.0), ("MAXIMISER", 540.0, 656.0)];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    for (x, y) in [(10.0, 10.0), (750.0, 10.0), (10.0, 200.0), (750.0, 200.0)] {
        kit::screw(c, x, y, 2.4, 30.0);
    }
    // the maker and the model, top left
    kit::text_bold(c, 18.0, 14.0, "KALDRA", 11.0, SILK, Align::Left);
    kit::text(c, 18.0, 28.0, "ML-80 MASTERING LIMITER", 3.4, SILK, Align::Left);
    kit::rule(c, (18.0, 36.0), (120.0, 36.0), 0.6, SILK);
    // the meters' legends
    kit::text(c, 28.5, 187.0, "GR", 3.6, SILK, Align::Center);
    kit::text(c, 46.5, 187.0, "OUT", 3.6, SILK, Align::Center);
    // the group headers, each over a rule with its name
    for (name, from, to) in GROUPS {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.0) / 2.0 + 4.0;
        kit::rule(c, (from, 10.0), (mid - half, 10.0), 0.8, SILK);
        kit::rule(c, (mid + half, 10.0), (to, 10.0), 0.8, SILK);
        kit::text(c, mid, 5.5, name, 4.0, SILK, Align::Center);
    }
    // the mode selector and its four names around it
    kit::text(c, 120.0, 5.5, "MODE", 4.0, SILK, Align::Center);
    kit::rule(c, (98.0, 10.0), (110.0, 10.0), 0.8, SILK);
    kit::rule(c, (130.0, 10.0), (142.0, 10.0), 0.8, SILK);
    for (k, legend) in MODE_LEGENDS.iter().enumerate() {
        let angle = -135.0 + 90.0 * k as f32;
        let (x, y) = kit::polar((120.0, KNOB_Y), angle, 36.0);
        kit::text(c, x, y - 2.0, legend, 3.6, SILK, Align::Center);
    }
    // the knobs' scales and legends
    kit::scale(c, (120.0, KNOB_Y), 27.0, 11, 2.2, SILK);
    for d in &DIALS {
        let radius = f32::from(d.knob.d) / 2.0 + 5.0;
        kit::scale(c, (d.x, KNOB_Y), radius, 11, 2.2, SILK);
        kit::text(c, d.x, 126.0, d.legend, 4.0, SILK, Align::Center);
    }
    // the buttons' legends
    for (_, x, name) in BUTTONS {
        kit::text(c, x, 174.0, name, 3.6, SILK, Align::Center);
    }
    // the power: a neon lamp, always lit while the rack is on
    kit::neon(c, 718.0, 80.0, 5.0, 1.0);
    kit::text(c, 718.0, 90.0, "POWER", 3.6, SILK, Align::Center);
    kit::text(c, 718.0, 98.0, "ON", 3.6, SILK, Align::Center);
}

/// The two LED bars: the gain reduction (the frame's first value, dB) on the left, the output's peak on the right
fn draw_bars(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let reduction = cx.live(0, 0.0).max(0.0);
    let peak = cx.live(1, 0.0).max(0.0);
    kit::led_bar(c, 24.0, 52.0, 9.0, 130.0, 20, (reduction / 24.0).clamp(0.0, 1.0), 0.5, 0.85);
    kit::led_bar(c, 42.0, 52.0, 9.0, 130.0, 20, kit::meter_level(peak, 48.0), 0.7, 0.9);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls: Vec<Control> = vec![kit::backdrop(760.0, 210.0, draw_face)];
    controls.push(kit::live("bars", 20.0, 50.0, 32.0, 134.0, &[], draw_bars));
    controls.push(kit::knob("mode", 120.0, KNOB_Y, MODE_KNOB, 1.0, "Mode", "").choices(&MODES));
    for d in &DIALS {
        controls.push(kit::knob(d.param, d.x, KNOB_Y, d.knob, d.step, d.legend, ""));
    }
    for (param, x, name) in BUTTONS {
        controls.push(kit::switch(param, x, SWITCH_Y, SwitchKind::SquareButton, BUTTON, name));
    }
    controls.extend(kit::low_latency(734.0, 26.0, kit::SwitchKind::MiniToggle, SILK, false));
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
