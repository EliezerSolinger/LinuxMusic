//! Tremolo's rack face: "GREYLOCK Tube Tremolo, Model T-60", the vibrato channel of a sixties guitar amplifier made
//! a rack box of its own, 2U. A black wrinkle-paint cabinet front with a brushed aluminium control panel set into
//! it, black silk screen, a big dark bakelite selector for the kind of tremolo (bias, optical, harmonic, pan), four
//! round cream knobs with skirts (speed, intensity, wave, stereo phase), a selector for the tempo lock (a note value of the
//! host's tempo), and two red jewel pilot lamps, left and right, that beat with the wave (the plugin's live frame:
//! the two lamps). All its six controls are on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "tremolo";

const INK: u32 = 0x161614;
const SOFT: u32 = 0x4a4a46;
/// The control panel: its left, top, width and height
const PANEL: (f32, f32, f32, f32) = (12.0, 12.0, 736.0, 116.0);
const KNOB: RackKnob = RackKnob::new(KnobKind::Skirted, 36, 0xe8dfc6, 0x1c1812);
const SELECTOR: RackKnob = RackKnob::new(KnobKind::Dial, 52, 0x2a1d15, 0xf3e6c0);
const SMALL_SELECTOR: RackKnob = RackKnob::new(KnobKind::Dial, 38, 0x2a1d15, 0xf3e6c0);
const KNOB_Y: f32 = 72.0;
const TYPE_X: f32 = 268.0;
const KINDS: [&str; 4] = ["bias", "optical", "harmonic", "pan"];
const KIND_LEGENDS: [&str; 4] = ["BIAS", "OPTICAL", "HARMONIC", "PAN"];
/// The four knobs: centre, parameter, name, unit, the two ends of the scale, the wheel's step
const KNOBS: [(f32, &str, &str, &str, &str, &str, f64); 4] = [
    (356.0, "rate", "SPEED", "Hz", "0.5", "12", 0.1),
    (428.0, "depth", "INTENSITY", "%", "0", "10", 1.0),
    (500.0, "shape", "WAVE", "%", "SINE", "SQUARE", 1.0),
    (572.0, "phase", "STEREO PHASE", "°", "0", "180", 2.0),
];
const LOCK_X: f32 = 672.0;
const SYNCS: [&str; 7] = ["free", "whole", "half", "quarter", "triplet", "eighth", "sixteenth"];
const SYNC_LEGENDS: [&str; 7] = ["FREE", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"];
const LAMPS: [(f32, f32); 2] = [(62.0, 100.0), (104.0, 100.0)];

/// Brushed aluminium: a pale gradient, fine lines along it
fn brushed(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    kit::gradient_rect(c, x, y, w, h, Rgba::rgb(214, 216, 216), Rgba::rgb(176, 179, 180));
    let rows = (h * c.scale) as u32;
    for k in 0..rows {
        let n = kit::noise(k * 11 + 7);
        let a = ((n - 0.5).abs() * 90.0) as u8;
        let line = if n > 0.5 { Rgba::alpha(255, 255, 255, a) } else { Rgba::alpha(0, 0, 0, a) };
        c.fill_rect(x, y + k as f32 / c.scale, w, 1.0 / c.scale, line);
    }
    // the bevel: lit above and to the left, in shadow below and to the right
    c.fill_rect(x, y, w, 1.2, Rgba::alpha(255, 255, 255, 150));
    c.fill_rect(x, y, 1.2, h, Rgba::alpha(255, 255, 255, 90));
    c.fill_rect(x, y + h - 1.2, w, 1.2, Rgba::alpha(0, 0, 0, 120));
    c.fill_rect(x + w - 1.2, y, 1.2, h, Rgba::alpha(0, 0, 0, 90));
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x15191a, finish: Finish::Wrinkle });
    // the shadow of the panel on the cabinet, then the panel
    c.fill_rect(PANEL.0 + 1.5, PANEL.1 + 2.0, PANEL.2, PANEL.3, Rgba::alpha(0, 0, 0, 120));
    brushed(c, PANEL.0, PANEL.1, PANEL.2, PANEL.3);
    for (k, (x, y)) in [(22.0, 22.0), (738.0, 22.0), (22.0, 118.0), (738.0, 118.0)].into_iter().enumerate() {
        kit::screw(c, x, y, 3.0, 25.0 + 41.0 * k as f32);
    }
    // the maker, the name of the unit and the model
    kit::text_bold(c, 40.0, 24.0, "GREYLOCK", 14.0, INK, Align::Left);
    kit::rule(c, (40.0, 44.0), (206.0, 44.0), 1.0, INK);
    kit::text_bold(c, 40.0, 50.0, "TUBE TREMOLO", 6.0, INK, Align::Left);
    kit::text(c, 40.0, 60.0, "MODEL T-60", 4.6, INK, Align::Left);
    kit::text(c, 40.0, 68.0, "VIBRATO / AUTO-PAN", 3.6, SOFT, Align::Left);
    // the lamps: a name under each, and what they show
    kit::text(c, 83.0, 80.0, "RATE", 4.4, INK, Align::Center);
    kit::rule(c, (44.0, 86.0), (122.0, 86.0), 0.6, SOFT);
    for ((x, _), name) in LAMPS.iter().zip(["LEFT", "RIGHT"]) {
        kit::text(c, *x, 114.0, name, 3.6, INK, Align::Center);
    }
    // the kind selector: the four names around it, a tick for each
    for (k, name) in KIND_LEGENDS.iter().enumerate() {
        let angle = -135.0 + 90.0 * k as f32;
        let p = kit::polar((TYPE_X, KNOB_Y), angle, 43.0);
        let align = if angle < -90.0 {
            Align::Right
        } else if angle > 90.0 {
            Align::Left
        } else {
            Align::Center
        };
        let dx = match align {
            Align::Right => 3.0,
            Align::Left => -3.0,
            Align::Center => 0.0,
        };
        let dy = if angle.abs() > 90.0 { -2.0 } else { -4.8 };
        kit::text(c, p.0 + dx, p.1 + dy - if angle.abs() > 90.0 { 0.0 } else { 0.0 }, name, 4.6, INK, align);
    }
    kit::scale(c, (TYPE_X, KNOB_Y), 31.0, 4, 3.0, INK);
    kit::text(c, TYPE_X, 22.0, "TYPE", 5.0, INK, Align::Center);
    // the four knobs: a scale around each, its name above, the two ends under
    for (x, _, name, _, lo, hi, _) in KNOBS {
        kit::scale(c, (x, KNOB_Y), 23.0, 11, 2.6, INK);
        kit::text(c, x, 36.0, name, 4.8, INK, Align::Center);
        kit::text(c, x - 17.0, KNOB_Y + 27.0, lo, 3.6, INK, Align::Center);
        kit::text(c, x + 17.0, KNOB_Y + 27.0, hi, 3.6, INK, Align::Center);
    }
    kit::text(c, KNOBS[0].0, KNOB_Y + 27.0, "HZ", 3.5, SOFT, Align::Center);
    kit::text(c, KNOBS[3].0, KNOB_Y + 27.0, "DEG", 3.5, SOFT, Align::Center);
    // the tempo lock
    kit::rule(c, (630.0, 30.0), (646.0, 30.0), 0.8, INK);
    kit::rule(c, (698.0, 30.0), (714.0, 30.0), 0.8, INK);
    kit::text(c, LOCK_X, 27.0, "TEMPO LOCK", 4.4, INK, Align::Center);
    for (k, name) in SYNC_LEGENDS.iter().enumerate() {
        let angle = -135.0 + 45.0 * k as f32;
        let p = kit::polar((LOCK_X, KNOB_Y), angle, 33.0);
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
        kit::text(c, p.0 + dx, p.1 - 2.0, name, 3.6, INK, align);
    }
    kit::scale(c, (LOCK_X, KNOB_Y), 24.0, 7, 2.2, INK);
    kit::text(c, LOCK_X, KNOB_Y + 27.0, "NOTE", 3.6, SOFT, Align::Center);
    // a serial plate low in the panel's right corner
    kit::round_rect(c, 668.0, 106.0, 62.0, 13.0, 1.5, Rgba::hex(0x1e1e1c));
    kit::text(c, 699.0, 109.5, "SER NO. 6471", 3.6, 0xd6d2c2, Align::Center);
}

/// A red jewel lamp: dim with a hint of glow when its side's wave is down, full when it is up (the live frame's lamps)
fn lamp(c: &mut Canvas, cx: &SurfaceCx<'_>, side: usize) {
    let level = cx.live(side, 0.5).clamp(0.0, 1.0);
    kit::jewel(c, cx.w / 2.0, cx.h / 2.0, 6.0, 0xff4a1c, 0.08 + 0.92 * level);
}

fn lamp_left(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    lamp(c, cx, 0);
}

fn lamp_right(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    lamp(c, cx, 1);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("lamp-left", LAMPS[0].0 - 14.0, LAMPS[0].1 - 14.0, 28.0, 28.0, &[], lamp_left),
        kit::live("lamp-right", LAMPS[1].0 - 14.0, LAMPS[1].1 - 14.0, 28.0, 28.0, &[], lamp_right),
        kit::knob("kind", TYPE_X, KNOB_Y, SELECTOR, 1.0, "Type", "").choices(&KINDS),
    ];
    for (x, key, name, unit, _, _, step) in KNOBS {
        let knob = kit::knob(key, x, KNOB_Y, KNOB, step, name, unit);
        controls.push(if key == "rate" { knob.log() } else { knob });
    }
    controls.push(kit::knob("sync", LOCK_X, KNOB_Y, SMALL_SELECTOR, 1.0, "Tempo lock", "").choices(&SYNCS));
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: 0x15191a,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
