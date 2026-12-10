//! Tremolo and Autopan's rack face: "PELLORA TREMOLO / PAN, Model TP-60", the vibrato section of a sixties tube amplifier
//! made a rack box of its own, 2U and three quarters wide. A brown tolex cabinet front with an ivory enamel control
//! panel set into it, black silk screen, four black bakelite knobs with printed skirts (speed, intensity, gain,
//! stereo phase), two selectors of two positions (the mode: tremolo or autopan; the image of the autopan: left-right or
//! mid-side), a stepped selector for the tempo lock, and two orange neon pilot lamps, left and right, that glow with
//! each side's wave (the plugin's live frame). All its nine controls are on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "tremolopan";

const INK: u32 = 0x2a1c12;
const SOFT: u32 = 0x6b5a48;
const TOLEX: u32 = 0x3b2316;
const IVORY: u32 = 0xe7dcc1;
/// The control panel: its left, top, width and height
const PANEL: (f32, f32, f32, f32) = (12.0, 12.0, 546.0, 116.0);
const KNOB: RackKnob = RackKnob::new(KnobKind::Bakelite, 36, 0x1e1c1a, 0xf1e9d2);
const SELECTOR: RackKnob = RackKnob::new(KnobKind::Stepped, 30, 0x9c8f7c, 0x1e1c1a).steps(2);
const SYNC_SELECTOR: RackKnob = RackKnob::new(KnobKind::Stepped, 30, 0xb8432a, 0xf1e9d2).steps(7);
const KNOB_Y: f32 = 80.0;
/// The four knobs: centre x, parameter, name, unit, the two ends of the scale, the wheel's step
const KNOBS: [(f32, &str, &str, &str, &str, &str, f64); 4] = [
    (240.0, "rate", "RATE", "HZ", "0", "20", 0.1),
    (300.0, "depth", "DEPTH", "%", "0", "100", 1.0),
    (360.0, "gain", "GAIN", "DB", "-70", "+20", 0.5),
    (420.0, "phase", "PHASE", "DEG", "0", "180", 2.0),
];
const MODE_X: f32 = 110.0;
const IMAGE_X: f32 = 176.0;
const SYNC_X: f32 = 490.0;
const MODES: [&str; 2] = ["tremolo", "autopan"];
const IMAGES: [&str; 2] = ["lr", "ms"];
const SYNCS: [&str; 7] = ["free", "whole", "half", "quarter", "triplet", "eighth", "sixteenth"];
const SYNC_LEGENDS: [&str; 7] = ["FREE", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"];
/// The two neon lamps, on a surface of their own (its origin and size; the lamps are drawn inside it)
const LAMPS_AT: (f32, f32, f32, f32) = (26.0, 66.0, 56.0, 40.0);

/// The maker, the name of the unit and the model, the cabinet's silk screen
fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: TOLEX, finish: Finish::Tolex });
    // the panel's shadow on the cabinet, then the enamel panel with its rounded corners
    kit::round_rect(c, PANEL.0 + 1.0, PANEL.1 + 2.0, PANEL.2, PANEL.3, 3.0, Rgba::alpha(0, 0, 0, 110));
    kit::round_rect(c, PANEL.0, PANEL.1, PANEL.2, PANEL.3, 3.0, Rgba::hex(IVORY));
    for (k, (x, y)) in [(22.0, 22.0), (548.0, 22.0), (22.0, 118.0), (548.0, 118.0)].into_iter().enumerate() {
        kit::screw(c, x, y, 2.6, 30.0 + 45.0 * k as f32);
    }
    kit::text_bold(c, 30.0, 20.0, "PELLORA", 12.0, INK, Align::Left);
    kit::rule(c, (30.0, 36.0), (126.0, 36.0), 1.0, INK);
    kit::text_bold(c, 30.0, 40.0, "TREMOLO / PAN", 5.4, INK, Align::Left);
    kit::text(c, 30.0, 49.0, "MODEL TP-60", 4.2, INK, Align::Left);
    kit::text(c, 30.0, 57.0, "VIBRATO SECTION", 3.4, SOFT, Align::Left);

    // the lamps: a name under each
    kit::text(c, 40.0, 110.0, "LEFT", 3.6, INK, Align::Center);
    kit::text(c, 68.0, 110.0, "RIGHT", 3.6, INK, Align::Center);

    // the mode and the image: a title above, two legends under the selector
    kit::text(c, MODE_X, 50.0, "MODE", 4.6, INK, Align::Center);
    kit::text(c, MODE_X - 20.0, 104.0, "TREM", 3.8, INK, Align::Center);
    kit::text(c, MODE_X + 20.0, 104.0, "PAN", 3.8, INK, Align::Center);
    kit::text(c, IMAGE_X, 50.0, "IMAGE", 4.6, INK, Align::Center);
    kit::text(c, IMAGE_X - 20.0, 104.0, "L-R", 3.8, INK, Align::Center);
    kit::text(c, IMAGE_X + 20.0, 104.0, "M-S", 3.8, INK, Align::Center);

    // the four knobs: a scale around each, its name above, the ends under, the unit below
    for (x, _, name, unit, lo, hi, _) in KNOBS {
        kit::scale(c, (x, KNOB_Y), 22.0, 11, 2.4, INK);
        kit::text(c, x, 50.0, name, 4.6, INK, Align::Center);
        kit::text(c, x - 16.0, KNOB_Y + 24.0, lo, 3.4, INK, Align::Center);
        kit::text(c, x + 16.0, KNOB_Y + 24.0, hi, 3.4, INK, Align::Center);
        kit::text(c, x, KNOB_Y + 30.0, unit, 3.2, SOFT, Align::Center);
    }

    // the tempo lock: its legends round the selector; the title under it
    for (k, name) in SYNC_LEGENDS.iter().enumerate() {
        let angle = -135.0 + 45.0 * k as f32;
        let p = kit::polar((SYNC_X, KNOB_Y), angle, 31.0);
        let align = if angle < -20.0 {
            Align::Right
        } else if angle > 20.0 {
            Align::Left
        } else {
            Align::Center
        };
        let dx = match align {
            Align::Right => 1.5,
            Align::Left => -1.5,
            Align::Center => 0.0,
        };
        kit::text(c, p.0 + dx, p.1 - 2.0, name, 3.4, INK, align);
    }
    kit::scale(c, (SYNC_X, KNOB_Y), 21.0, 7, 2.0, INK);
    kit::text(c, SYNC_X, 113.0, "TEMPO LOCK", 3.6, SOFT, Align::Center);
}

/// The two neon lamps: each glows with its side's wave (the live frame: 0 dark to 1 full)
fn draw_lamps(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for (side, x) in [(0usize, 14.0f32), (1, 42.0)] {
        let level = cx.live(side, 0.5).clamp(0.0, 1.0);
        kit::neon(c, x, 12.0, 4.5, level);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let (lx, ly, lw, lh) = LAMPS_AT;
    let mut controls = vec![
        kit::backdrop(570.0, 140.0, draw_face),
        kit::live("lamps", lx, ly, lw, lh, &[], draw_lamps),
        kit::knob("mode", MODE_X, KNOB_Y, SELECTOR, 1.0, "Mode", "").choices(&MODES),
        kit::knob("image", IMAGE_X, KNOB_Y, SELECTOR, 1.0, "Image", "").choices(&IMAGES),
    ];
    for (x, key, name, unit, _, _, step) in KNOBS {
        controls.push(kit::knob(key, x, KNOB_Y, KNOB, step, name, unit));
    }
    controls.push(kit::knob("sync", SYNC_X, KNOB_Y, SYNC_SELECTOR, 1.0, "Tempo lock", "").choices(&SYNCS));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::ThreeQuarter),
        background: None,
        view_backgrounds: &[],
        fill: TOLEX,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
