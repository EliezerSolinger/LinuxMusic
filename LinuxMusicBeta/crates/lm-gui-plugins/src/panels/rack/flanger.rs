//! Flanger's rack face: a studio effects unit of the seventies, 1U. Brushed aluminium plate, black silk screen,
//! round skirted knobs on printed scales in three groups (sweep, stereo, feedback), a rocker for the feedback's
//! phase and an amber pilot lamp. All its seven controls are on the face. The unit has no live frame, so no meter.

use std::sync::LazyLock;

use crate::raster::{Canvas, Rgba};
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "flanger";

const INK: u32 = 0x1c1c1e;
const KNOB: RackKnob = RackKnob::new(KnobKind::Skirted, 30, 0x24262a, 0xf2f0e6);
const KNOB_Y: f32 = 38.0;
/// Knobs: centre, legend, the words at the scale's two ends
const KNOBS: [(f32, &str, &str, &str); 6] = [
    (250.0, "MANUAL", "MIN", "MAX"),
    (318.0, "PERIOD", "FAST", "SLOW"),
    (386.0, "WIDTH", "0", "MAX"),
    (472.0, "PHASE", "0", "360"),
    (558.0, "REGEN", "-", "+"),
    (626.0, "NOISE", "0", "MAX"),
];
const SWITCH_X: f32 = 690.0;
const LAMP: (f32, f32) = (206.0, 34.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0xbfc2c4, finish: Finish::Brushed });
    // the maker's name and the model, at the left
    kit::text_bold(c, 18.0, 13.0, "SOLARIS", 12.0, INK, Align::Left);
    kit::rule(c, (18.0, 31.0), (170.0, 31.0), 0.8, INK);
    kit::text(c, 18.0, 36.0, "STUDIO FLANGER", 5.0, INK, Align::Left);
    kit::text(c, 18.0, 46.0, "MODEL FL-7", 4.0, INK, Align::Left);
    kit::text(c, 18.0, 55.0, "ANALOG DELAY LINE", 3.6, 0x4a4c50, Align::Left);
    // the amber pilot lamp (always lit: the unit has no meter to show)
    kit::jewel(c, LAMP.0, LAMP.1, 5.0, 0xffa41e, 1.0);
    kit::text(c, LAMP.0, 46.0, "ON", 4.0, INK, Align::Center);
    // the groups, each under a line with its name
    for (from, to, name) in [(224.0, 412.0, "SWEEP"), (448.0, 496.0, "STEREO"), (530.0, 654.0, "FEEDBACK")] {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.0) / 2.0 + 5.0;
        kit::rule(c, (from, 7.0), (mid - half, 7.0), 0.8, INK);
        kit::rule(c, (mid + half, 7.0), (to, 7.0), 0.8, INK);
        kit::text(c, mid, 4.5, name, 4.0, INK, Align::Center);
    }
    for (x, name, lo, hi) in KNOBS {
        kit::scale(c, (x, KNOB_Y), 19.0, 11, 2.4, INK);
        kit::text(c, x - 25.0, KNOB_Y + 12.0, lo, 3.6, INK, Align::Center);
        kit::text(c, x + 25.0, KNOB_Y + 12.0, hi, 3.6, INK, Align::Center);
        kit::text(c, x, KNOB_Y + 24.0, name, 4.4, INK, Align::Center);
    }
    kit::text(c, SWITCH_X, 4.5, "INVERT", 4.0, INK, Align::Center);
    kit::text(c, SWITCH_X, 61.0, "REGEN PHASE", 3.6, INK, Align::Center);
    // a serial plate at the right
    kit::round_rect(c, 716.0, 22.0, 32.0, 26.0, 2.0, Rgba::hex(0x2a2a2c));
    kit::text(c, 732.0, 27.0, "SER", 3.6, 0xc8c8c0, Align::Center);
    kit::text(c, 732.0, 35.0, "0238", 5.0, 0xc8c8c0, Align::Center);
    kit::screw(c, 721.0, 42.0, 1.4, 35.0);
    kit::screw(c, 743.0, 42.0, 1.4, 120.0);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0xbfc2c4,
    controls: vec![
        kit::backdrop(760.0, 70.0, draw_face),
        kit::knob("delayTime", KNOBS[0].0, KNOB_Y, KNOB, 1.0, "Manual", "s").log(),
        kit::knob("lfoPeriod", KNOBS[1].0, KNOB_Y, KNOB, 1.0, "Period", "s").log(),
        kit::knob("lfoAmount", KNOBS[2].0, KNOB_Y, KNOB, 0.05, "Width", "s"),
        kit::knob("stereoPhase", KNOBS[3].0, KNOB_Y, KNOB, 1.0, "Phase", "°"),
        kit::knob("feedback", KNOBS[4].0, KNOB_Y, KNOB, 0.02, "Regen", ""),
        kit::knob("noise", KNOBS[5].0, KNOB_Y, KNOB, 0.05, "Noise", ""),
        kit::switch("invert", SWITCH_X, 34.0, SwitchKind::Rocker, 0xffa41e, "Invert"),
    ],
    labels: vec![],
    file_drop: None,
});
