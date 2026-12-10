//! Organ (the cmt `organ` ported as the instrument `cmtorgan`): a console of our own, with the look of a two-manual
//! organ of the 1960s. On the left, six drawbars for the stops (16', 8', 5 1/3', 4', 2 2/3', 2'); on the right, the
//! envelope knobs of the lower and the upper manual (attack, decay, sustain, release), and three tablets (brass,
//! flute, reed). The faceplate is a dark walnut fill with ivory legends; nothing is taken from a real maker.

use std::sync::LazyLock;

use crate::raster::Rgba;
use crate::spec::{Bind, Control, PanelSpec, StaticText, fader, knob, label, led};
use crate::widgets::{KnobStyle, LedColor, Styled};

pub const ID: &str = "cmtorgan";

/// The stops: the parameter, its legend
const DRAWBARS: [(&str, &str); 6] = [
    ("sixteen", "16'"),
    ("eight", "8'"),
    ("fiveThird", "5 1/3'"),
    ("four", "4'"),
    ("twoThird", "2 2/3'"),
    ("two", "2'"),
];

/// An ivory knob of 29×29, with a dark ring
fn ivory() -> KnobStyle {
    KnobStyle::Styled(Styled {
        w: 29.0,
        h: 29.0,
        color: Rgba::hex(0xd9cfb4),
        outer: Some(Rgba::hex(0x1a120c)),
        inner_radius: 3.0,
        outer_radius: 11.0,
        center: (14.5, 14.5),
        line_width: 2.0,
    })
}

/// The four envelope knobs of one manual, at `x0` along `y`, with their legends under them (the attack, decay and
/// release in seconds; the sustain is a level)
fn manual(
    controls: &mut Vec<Control>,
    labels: &mut Vec<StaticText>,
    keys: [(&'static str, &'static str, &'static str); 4],
    x0: f32,
    y: f32,
) {
    for (i, (key, legend, unit)) in keys.into_iter().enumerate() {
        let x = x0 + 36.0 * i as f32;
        controls.push(knob(key, x, y, ivory(), 0.01, legend, legend, unit));
        labels.push(label(x - 2.0, y + 34.0, legend));
    }
}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls: Vec<Control> = Vec::new();
    let mut labels: Vec<StaticText> = vec![label(30.0, 14.0, "VELLUM & REED ORGAN CO.   VR-16 CONSOLE")];

    // The drawbars: a level of 0 to 1 each, linear in the travel (pulled out is louder; the middle is the middle), a
    // wheel notch of 1 %, the legends under them
    for (i, (key, stop)) in DRAWBARS.iter().enumerate() {
        let x = 30.0 + 38.0 * i as f32;
        controls.push(fader(key, x, 40.0, 140.0, stop, stop).fader_unit("").notch(0.01));
        labels.push(label(x - 6.0, 190.0, stop));
    }

    labels.push(label(262.0, 40.0, "LOWER MANUAL"));
    manual(
        &mut controls,
        &mut labels,
        [("attackLo", "ATT", "s"), ("decayLo", "DEC", "s"), ("sustainLo", "SUS", ""), ("releaseLo", "REL", "s")],
        262.0,
        58.0,
    );
    labels.push(label(262.0, 112.0, "UPPER MANUAL"));
    manual(
        &mut controls,
        &mut labels,
        [("attackHi", "ATT", "s"), ("decayHi", "DEC", "s"), ("sustainHi", "SUS", ""), ("releaseHi", "REL", "s")],
        262.0,
        130.0,
    );

    // The tablets: a lamp for each switch
    for (i, (key, legend)) in [("brass", "BRASS"), ("flute", "FLUTE"), ("reed", "REED")].into_iter().enumerate() {
        let x = 262.0 + 46.0 * i as f32;
        controls.push(led(Bind::Switch { param: key }, key, x, 204.0, LedColor::Green, "", legend));
        labels.push(label(x + 12.0, 218.0, legend));
    }

    PanelSpec {
        plugin: ID,
        size: (400.0, 240.0),
        background: None,
        fill: 0x1d1510,
        controls,
        view_backgrounds: &[],
        labels,
        file_drop: None,
    }
});
