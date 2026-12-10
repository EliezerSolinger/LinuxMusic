//! Harmonic Generator's rack face: "ORTHEN HS-10 HARMONIC SYNTHESIZER", a bench harmonic synthesizer of the seventies,
//! 2U full width. A slate-blue enamel plate with cream silk screen; the ten harmonic levels are ten console faders
//! with printed scales and amber inserts (the fundamental's is red), one under each number; to the right, the mode
//! selector (a stepped knob between HARM and CHEB) and the distortion of the Chebyshev mode on a red collet cap. A
//! neon lamp at the top right. The face has no live frame: the curve is a set of levels, not a meter.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SliderCap, SliderSlot};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "harmonicgen";

const PLATE: u32 = 0x6f7f8a;
const INK: u32 = 0xf2efe6;
const AMBER: u32 = 0xe8a33d;
const RED_INSERT: u32 = 0xd9432f;
const CAP_RED: u32 = 0xb8322a;
const KNOB_DARK: u32 = 0x1e1e1e;

/// The faders: the first one's centre, the spacing between centres, the slot's box and its top
const FADER_X0: f32 = 52.0;
const FADER_DX: f32 = 50.0;
const FADER_W: f32 = 30.0;
const FADER_TOP: f32 = 26.0;
const FADER_H: f32 = 94.0;
/// The legend under each fader (the harmonic's number)
const NUMBER_Y: f32 = 124.0;

/// The mode selector and the distortion: their centres, on one line
const SELECTOR: (f32, f32) = (590.0, 72.0);
const DISTORTION: (f32, f32) = (690.0, 72.0);
const SELECTOR_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 40, KNOB_DARK, INK).steps(2);
const COLLET: RackKnob = RackKnob::new(KnobKind::Collet, 30, CAP_RED, INK);

/// The faders in order: the parameter, and the number printed under it
const FADERS: [(&str, &str); 10] = [
    ("fundamental", "1"),
    ("h2", "2"),
    ("h3", "3"),
    ("h4", "4"),
    ("h5", "5"),
    ("h6", "6"),
    ("h7", "7"),
    ("h8", "8"),
    ("h9", "9"),
    ("h10", "10"),
];

fn fader_x(i: usize) -> f32 {
    FADER_X0 + FADER_DX * i as f32
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    for (x, y) in [(10.0, 10.0), (750.0, 10.0), (10.0, 130.0), (750.0, 130.0)] {
        kit::screw(c, x, y, 2.4, 40.0);
    }
    // the faders' header, over a rule that runs the width of the bank
    let left = fader_x(0) - FADER_W / 2.0;
    let right = fader_x(FADER_DATA_LAST) + FADER_W / 2.0;
    let mid = (left + right) / 2.0;
    let half = kit::text_width("HARMONIC LEVELS", 4.2) / 2.0 + 6.0;
    kit::rule(c, (left, 9.0), (mid - half, 9.0), 0.8, INK);
    kit::rule(c, (mid + half, 9.0), (right, 9.0), 0.8, INK);
    kit::text(c, mid, 5.5, "HARMONIC LEVELS", 4.2, INK, Align::Center);
    for (i, (_, number)) in FADERS.iter().enumerate() {
        kit::text(c, fader_x(i), NUMBER_Y, number, 4.0, INK, Align::Center);
    }
    // the mode selector: its header and its two names at the ends of its arc
    header(c, SELECTOR.0, "MODE");
    let r = f32::from(SELECTOR_KNOB.d) / 2.0 + 5.0;
    let off = std::f32::consts::FRAC_1_SQRT_2 * (r + 1.5);
    kit::text(c, SELECTOR.0 - off, SELECTOR.1 + off + 1.0, "HARM", 3.6, INK, Align::Right);
    kit::text(c, SELECTOR.0 + off, SELECTOR.1 + off + 1.0, "CHEB", 3.6, INK, Align::Left);
    // the distortion: its header, its scale and the two ends
    header(c, DISTORTION.0, "DISTORTION");
    let radius = f32::from(COLLET.d) / 2.0 + 5.0;
    kit::scale(c, DISTORTION, radius, 7, 2.2, INK);
    let off = std::f32::consts::FRAC_1_SQRT_2 * (radius + 1.5);
    kit::text(c, DISTORTION.0 - off - 3.0, DISTORTION.1 + off + 3.0, "0", 3.6, INK, Align::Right);
    kit::text(c, DISTORTION.0 + off + 3.0, DISTORTION.1 + off + 3.0, "3", 3.6, INK, Align::Left);
    // the bank's end, a rule down to the bottom, between the faders and the controls
    kit::rule(c, (530.0, 20.0), (530.0, 122.0), 0.8, INK);
    // the maker and the model, bottom right, and the unit's serial
    kit::text_bold(c, 560.0, 106.0, "ORTHEN", 9.0, INK, Align::Left);
    kit::rule(c, (560.0, 116.0), (640.0, 116.0), 0.8, INK);
    kit::text(c, 560.0, 119.0, "HS-10 HARMONIC SYNTHESIZER", 3.4, INK, Align::Left);
    kit::text(c, 738.0, 119.0, "NO. 0412", 3.2, INK, Align::Right);
    // the power: a neon lamp, lit while the rack is on
    kit::neon(c, 728.0, 26.0, 5.0, 1.0);
    kit::text(c, 728.0, 35.0, "POWER", 3.4, INK, Align::Center);
}

/// A section's header over a rule that stops short of it
fn header(c: &mut Canvas, x: f32, name: &str) {
    let half = kit::text_width(name, 4.0) / 2.0 + 4.0;
    kit::rule(c, (x - 40.0, 9.0), (x - half, 9.0), 0.8, INK);
    kit::rule(c, (x + half, 9.0), (x + 40.0, 9.0), 0.8, INK);
    kit::text(c, x, 5.5, name, 4.0, INK, Align::Center);
}

const FADER_DATA_LAST: usize = 9;

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![kit::backdrop(760.0, 140.0, draw_face)];
    for (i, (param, _)) in FADERS.iter().enumerate() {
        let color = if i == 0 { RED_INSERT } else { AMBER };
        controls.push(kit::slider_styled(
            param,
            fader_x(i) - FADER_W / 2.0,
            FADER_TOP,
            FADER_W,
            FADER_H,
            SliderCap::Console,
            SliderSlot::Scaled,
            color,
            param_name(param),
        ));
    }
    controls.push(
        kit::knob("mode", SELECTOR.0, SELECTOR.1, SELECTOR_KNOB, 1.0, "Mode", "").choices(&["harmonics", "chebyshev"]),
    );
    controls.push(kit::knob("distortion", DISTORTION.0, DISTORTION.1, COLLET, 0.03, "Distortion", ""));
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

/// The name of a fader, as the control's own label (the harmonic it sets)
fn param_name(param: &str) -> &'static str {
    match param {
        "fundamental" => "Fundamental",
        "h2" => "2nd harmonic",
        "h3" => "3rd harmonic",
        "h4" => "4th harmonic",
        "h5" => "5th harmonic",
        "h6" => "6th harmonic",
        "h7" => "7th harmonic",
        "h8" => "8th harmonic",
        "h9" => "9th harmonic",
        _ => "10th harmonic",
    }
}
