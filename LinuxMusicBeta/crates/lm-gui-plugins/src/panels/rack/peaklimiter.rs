//! Peak limiter's rack face: a broadcast and mastering true-peak limiter of the late nineties ("ALDERCOTT, Peak Limiter
//! Model PL-9"), 2U. A dark teal brushed-metal plate with cream silk screen, machined aluminium fluted knobs and a
//! hybrid read-out of its time: red seven-segment digits for the ceiling, two rows of amber LED segments for the gain
//! reduction of each side, two rows of green LED segments for the peaks that leave it, and a red lamp that lights
//! while the limiter works.
//!
//! All the unit's controls are on the face: DRIVE, CEILING, RELEASE (with the AUTO lit button that hands the release
//! to the programme), LINK (the stereo link) and the three-position CHARACTER selector (CLEAN, FET, DIODE: the
//! `character` field). The meters read the live frame: the gain reduction of each side (dB, positive, 0 to 20 dB
//! across the window) and the output's peak of each side (dBFS, 30 dB across the window), with a small mark on the
//! output window where the CEILING is.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "peaklimiter";

const PLATE: u32 = 0x1f4c58;
const INK: u32 = 0xece6d2;
const DIM: u32 = 0xa4bcbc;
const AMBER: u32 = 0xffb02e;
const BIG: RackKnob = RackKnob::new(KnobKind::Fluted, 40, 0xc9ccd0, 0x1a1a1c);
const SMALL: RackKnob = RackKnob::new(KnobKind::Fluted, 28, 0xc9ccd0, 0x1a1a1c);
const SELECTOR: RackKnob = RackKnob::new(KnobKind::Pointer, 30, 0x16171a, 0xece6d2);
const TOP_Y: f32 = 48.0;
const LOW_Y: f32 = 106.0;
/// DRIVE, CEILING, RELEASE: centre x, parameter, name, legends at the two ends of the scale
const BIG_KNOBS: [(f32, &str, &str, &str, &str); 3] = [
    (530.0, "drive", "DRIVE", "0", "24"),
    (606.0, "ceiling", "CEILING", "-20", "0"),
    (682.0, "release", "RELEASE", "20", "2K"),
];
const LINK_X: f32 = 530.0;
const SELECTOR_X: f32 = 614.0;
const AUTO: (f32, f32) = (736.0, 48.0);
/// The gain-reduction window and the output window: left, top, width, height
const GR: (f32, f32, f32, f32) = (222.0, 20.0, 250.0, 36.0);
const OUT: (f32, f32, f32, f32) = (222.0, 90.0, 250.0, 36.0);
/// The gain reduction across the window (dB), and the output's range under full scale (dB)
const GR_RANGE: f32 = 20.0;
const OUT_RANGE: f32 = 30.0;
const CHARACTERS: [&str; 3] = ["clean", "fet", "diode"];
const LAMP: (f32, f32) = (150.0, 98.0);
const CEILING_WINDOW: (f32, f32, f32, f32) = (18.0, 80.0, 96.0, 36.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Brushed });
    // the maker, the name of the unit and what it is
    kit::text_bold(c, 18.0, 12.0, "ALDERCOTT", 13.0, INK, Align::Left);
    kit::rule(c, (18.0, 31.0), (196.0, 31.0), 0.8, DIM);
    kit::text(c, 18.0, 36.0, "PEAK LIMITER  MODEL PL-9", 5.4, INK, Align::Left);
    kit::text(c, 18.0, 47.0, "TRUE-PEAK LOOK-AHEAD BRICKWALL", 3.8, DIM, Align::Left);
    kit::text(c, 18.0, 55.0, "FOR BROADCAST AND MASTERING", 3.8, DIM, Align::Left);
    // the ceiling's window and the lamp
    kit::text(c, CEILING_WINDOW.0 + 2.0, 70.0, "CEILING", 4.2, INK, Align::Left);
    kit::text(c, CEILING_WINDOW.0 + CEILING_WINDOW.2, 70.0, "DBFS", 3.6, DIM, Align::Right);
    kit::window(
        c,
        CEILING_WINDOW.0 - 3.0,
        CEILING_WINDOW.1 - 3.0,
        CEILING_WINDOW.2 + 6.0,
        CEILING_WINDOW.3 + 6.0,
        2.0,
        0x0a0505,
    );
    kit::text(c, LAMP.0, 112.0, "LIMIT", 4.2, INK, Align::Center);
    // the gain-reduction window: its scale above it, its name under it
    kit::window(c, GR.0 - 4.0, GR.1 - 4.0, GR.2 + 8.0, GR.3 + 8.0, 2.0, 0x070a0a);
    for db in [0.0f32, 5.0, 10.0, 15.0, 20.0] {
        let x = GR.0 + GR.2 * db / GR_RANGE;
        kit::text(c, x, GR.1 - 12.0, &format!("{db:.0}"), 3.8, DIM, Align::Center);
    }
    kit::text(c, GR.0, GR.1 + GR.3 + 8.0, "GAIN REDUCTION  DB", 4.2, INK, Align::Left);
    kit::text(c, GR.0 + GR.2, GR.1 + GR.3 + 8.0, "L / R", 3.8, DIM, Align::Right);
    // the output window
    kit::window(c, OUT.0 - 4.0, OUT.1 - 4.0, OUT.2 + 8.0, OUT.3 + 8.0, 2.0, 0x070a0a);
    for db in [-30.0f32, -20.0, -10.0, -6.0, -3.0, 0.0] {
        let x = OUT.0 + OUT.2 * (1.0 + db / OUT_RANGE);
        kit::text(c, x, OUT.1 + OUT.3 + 8.0, &format!("{db:.0}"), 3.8, DIM, Align::Center);
    }
    kit::text(c, OUT.0, OUT.1 - 14.0, "OUTPUT PEAK  DBFS", 4.2, INK, Align::Left);
    kit::text(c, OUT.0 + OUT.2, OUT.1 - 14.0, "L / R", 3.8, DIM, Align::Right);
    // the knobs
    for (x, _, name, low, high) in BIG_KNOBS {
        kit::scale(c, (x, TOP_Y), 26.0, 11, 3.0, INK);
        kit::text(c, x, 4.0, name, 4.8, INK, Align::Center);
        kit::text(c, x - 27.0, TOP_Y + 21.0, low, 3.8, DIM, Align::Center);
        kit::text(c, x + 27.0, TOP_Y + 21.0, high, 3.8, DIM, Align::Center);
    }
    kit::text(c, BIG_KNOBS[0].0, 72.5, "DB", 3.6, DIM, Align::Center);
    kit::text(c, BIG_KNOBS[1].0, 70.5, "DBFS", 3.6, DIM, Align::Center);
    kit::text(c, BIG_KNOBS[2].0, 72.5, "MS", 3.6, DIM, Align::Center);
    kit::scale(c, (LINK_X, LOW_Y), 19.0, 11, 2.4, INK);
    kit::text(c, LINK_X, 128.0, "STEREO LINK", 4.2, INK, Align::Center);
    kit::text(c, LINK_X - 22.0, LOW_Y + 10.0, "0", 3.6, DIM, Align::Center);
    kit::text(c, LINK_X + 23.0, LOW_Y + 10.0, "100", 3.6, DIM, Align::Center);
    // the character selector: its three positions around the knob
    kit::scale(c, (SELECTOR_X, LOW_Y), 21.0, 3, 3.0, INK);
    kit::text(c, SELECTOR_X, LOW_Y - 29.5, "FET", 4.0, INK, Align::Center);
    kit::text(c, SELECTOR_X - 24.0, LOW_Y + 10.0, "CLEAN", 4.0, INK, Align::Right);
    kit::text(c, SELECTOR_X + 24.0, LOW_Y + 10.0, "DIODE", 4.0, INK, Align::Left);
    kit::text(c, SELECTOR_X, 128.0, "CHARACTER", 4.2, INK, Align::Center);
    // the AUTO button, under the release's scale
    kit::text(c, AUTO.0, AUTO.1 - 19.0, "AUTO", 4.2, INK, Align::Center);
    kit::text(c, AUTO.0, AUTO.1 + 16.0, "RELEASE", 3.6, DIM, Align::Center);
    // a group line under the release controls, and the maker's plaque
    kit::rule(c, (500.0, 82.0), (748.0, 82.0), 0.5, DIM);
    kit::round_rect(c, 676.0, 100.0, 72.0, 26.0, 1.5, Rgba::hex(0xb9a977));
    kit::text_bold(c, 712.0, 105.0, "PL-9", 7.0, 0x2a2414, Align::Center);
    kit::text(c, 712.0, 115.0, "NO. 98-0417", 3.6, 0x2a2414, Align::Center);
    kit::screw(c, 682.0, 113.0, 1.5, 30.0);
    kit::screw(c, 742.0, 113.0, 1.5, 100.0);
}

/// The ceiling, in red digits
fn draw_ceiling(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::LedRed);
    let ceiling = (cx.param)("ceiling");
    kit::seg7(c, cx.w - 6.0, 5.0, &kit::number(ceiling, 1, 5), 26.0, Glass::LedRed);
}

/// A decibel value of a linear peak
fn to_db(v: f32) -> f32 {
    20.0 * v.max(1e-6).log10()
}

/// The output's peak of side `i` of the frame in dBFS, held as a meter holds it: the highest of the recent peaks,
/// each lowered by 24 dB for each second of its age
fn held_db(cx: &SurfaceCx<'_>, i: usize) -> f32 {
    let now = to_db(cx.live(i, 0.0));
    cx.history
        .iter()
        .map(|(age, frame)| to_db(frame.get(i).copied().unwrap_or(0.0)) - 24.0 * age / 1000.0)
        .fold(now, f32::max)
}

/// One row of amber LED segments, `level` of the way across, going to red over `red`
fn amber_row(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, segments: u32, level: f32, red: f32) {
    let lit = (level.clamp(0.0, 1.0) * segments as f32).round() as u32;
    let pitch = w / segments as f32;
    for k in 0..segments {
        let t = (k as f32 + 0.5) / segments as f32;
        let base = Rgba::hex(if t >= red { 0xff4a30 } else { AMBER });
        let on = k < lit;
        let tone = if on { base } else { kit::shade(base, -0.84) };
        let sx = x + k as f32 * pitch + pitch * 0.15;
        if on {
            kit::round_rect(
                c,
                sx - 0.8,
                y - 0.8,
                pitch * 0.7 + 1.6,
                h + 1.6,
                1.2,
                if t >= red { Rgba::alpha(255, 74, 48, 40) } else { Rgba::alpha(255, 176, 46, 40) },
            );
        }
        kit::round_rect(c, sx, y, pitch * 0.7, h, 0.7, tone);
    }
}

/// The gain reduction of each side (the frame's first two values, dB), two rows
fn draw_reduction(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let row = (cx.h - 4.0) / 2.0;
    for side in 0..2 {
        let down = kit::held(cx, side, 20.0).max(0.0);
        amber_row(c, 0.0, side as f32 * (row + 4.0), cx.w, row, 40, down / GR_RANGE, 0.6);
    }
}

/// The output's peak of each side (the frame's third and fourth values), two rows of LED segments, and a mark where
/// the ceiling is
fn draw_output(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let row = (cx.h - 4.0) / 2.0;
    for side in 0..2 {
        let level = (1.0 + held_db(cx, 2 + side) / OUT_RANGE).clamp(0.0, 1.0);
        kit::led_bar(c, 0.0, side as f32 * (row + 4.0), cx.w, row, 40, level, 0.8, 0.97);
    }
    let ceiling = ((cx.param)("ceiling") as f32).clamp(-OUT_RANGE, 0.0);
    let x = cx.w * (1.0 + ceiling / OUT_RANGE);
    c.fill_polygon(&[(x - 3.0, -4.0), (x + 3.0, -4.0), (x, 0.5)], &Paint::Solid(Rgba::hex(INK)));
    c.fill_polygon(&[(x - 3.0, cx.h + 4.0), (x + 3.0, cx.h + 4.0), (x, cx.h - 0.5)], &Paint::Solid(Rgba::hex(INK)));
}

/// The red lamp: lit while either side is being turned down
fn draw_lamp(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let down = kit::held(cx, 0, 60.0).max(kit::held(cx, 1, 60.0));
    kit::jewel(c, cx.w / 2.0, cx.h / 2.0, 4.0, 0xff3a2a, (down / 1.5).clamp(0.0, 1.0));
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::readout(
            "ceiling",
            CEILING_WINDOW.0,
            CEILING_WINDOW.1,
            CEILING_WINDOW.2,
            CEILING_WINDOW.3,
            &["ceiling"],
            draw_ceiling,
        ),
        kit::live("reduction", GR.0, GR.1, GR.2, GR.3, &[], draw_reduction),
        kit::live("output", OUT.0, OUT.1, OUT.2, OUT.3, &["ceiling"], draw_output),
        kit::live("lamp", LAMP.0 - 9.0, LAMP.1 - 9.0, 18.0, 18.0, &[], draw_lamp),
    ];
    let steps = [0.5, 0.1, 10.0];
    let units = ["dB", "dB", "ms"];
    for (k, (x, key, name, _, _)) in BIG_KNOBS.into_iter().enumerate() {
        let knob = kit::knob(key, x, TOP_Y, BIG, steps[k], name, units[k]);
        controls.push(if key == "release" { knob.log() } else { knob });
    }
    controls.push(kit::knob("link", LINK_X, LOW_Y, SMALL, 1.0, "Stereo link", "%"));
    controls.push(kit::knob("character", SELECTOR_X, LOW_Y, SELECTOR, 1.0, "Character", "").choices(&CHARACTERS));
    controls.push(kit::switch("auto", AUTO.0, AUTO.1, SwitchKind::LitButton, AMBER, "Auto release"));
    controls.extend(kit::low_latency(192.0, 100.0, kit::SwitchKind::MiniToggle, INK, false));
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
