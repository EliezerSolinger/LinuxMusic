//! Echo family's rack face: "BRENNWALD RD-60, 3-HEAD SLAPBACK DECK", a sixties reel-to-reel tape deck made an echo
//! unit, 4U full width. A cream enamel front with black silk screen, the three echoes of the unit in three sections:
//! the tape (speed, a dry level, four playback heads with a position and a level each, a tape window with its reels
//! drawn in); the TAP stereo echo (left and right time, feedback and level, a dry level, and three lit switches,
//! CROSS, HAAS and SWAP); the reverse delay (time, crossfade, dry, wet, feedback). Below, the mode dial (tape, tap,
//! reverse), the tempo sync (a note value of the host's tempo, and the multiples of it for the two sides), and the
//! ducking (amount and release). The live frame drives the meter strip: the ducking's reduction and the output's
//! peaks of each side. Every parameter and field of the plugin is on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "echofamily";

const INK: u32 = 0x1b1a17;
const SOFT: u32 = 0x5f5b50;

const PLATE: u32 = 0xd8cfb4;
/// The black bakelite of the tape and the echo knobs, with an ivory mark
const BAKE: RackKnob = RackKnob::new(KnobKind::Bakelite, 26, 0x1d1b18, 0xf2ecd9);
/// The aluminium knobs of the ducking
const KNURL: RackKnob = RackKnob::new(KnobKind::Knurled, 26, 0xc9ccd0, 0x1b1b1b);
/// The selectors: a black dial with a light mark
const DIAL: RackKnob = RackKnob::new(KnobKind::Dial, 32, 0x2b2622, 0xf0e8d0);
/// The multiples of the tempo sync: a stepped knob of eight
const STEP: RackKnob = RackKnob::new(KnobKind::Stepped, 26, 0xe8e2cf, 0x1d1b18).steps(8);
/// The lit switches' colour
const LAMP: u32 = 0xf1a32e;

/// The top band's rows (the knobs' centres) and the columns of each section
const ROW: [f32; 3] = [92.0, 146.0, 200.0];
const HEADS: [f32; 4] = [100.0, 152.0, 204.0, 256.0];
const TAP_L: f32 = 330.0;
const TAP_R: f32 = 382.0;
const TAP_DRY: f32 = 436.0;
const TAP_SWITCH: f32 = 490.0;
const REV_A: f32 = 604.0;
const REV_B: f32 = 656.0;
const REV_C: f32 = 630.0;
/// The bottom band's centre line
const BOTTOM: f32 = 256.0;
const SYNC_X: f32 = 150.0;
const SYNC_L: f32 = 290.0;
const SYNC_R: f32 = 330.0;
const DUCK_X: f32 = 384.0;
const RELEASE_X: f32 = 430.0;
/// The meter strip: left, top, width, height
const METER: (f32, f32, f32, f32) = (470.0, 238.0, 276.0, 34.0);

const MODES: [&str; 3] = ["tape", "tap", "reverse"];
const SYNCS: [&str; 10] = ["free", "whole", "half", "quarter", "dotted_quarter", "eighth", "dotted_eighth", "triplet_quarter", "triplet_eighth", "sixteenth"];

/// Cream enamel: a pale gradient and a soft shade at the foot
fn enamel(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    kit::gradient_rect(c, x, y, w, h, Rgba::rgb(232, 225, 206), Rgba::rgb(210, 201, 180));
}

/// The reels in the tape window: two hubs with three spokes each and the tape between them
fn reel_window(c: &mut Canvas) {
    kit::window(c, 16.0, 76.0, 48.0, 34.0, 3.0, 0x231f1a);
    for cx in [28.0f32, 52.0] {
        c.fill_circle(cx, 93.0, 8.0, &Paint::Solid(Rgba::rgb(44, 40, 36)));
        c.fill_circle(cx, 93.0, 8.0, &Paint::Solid(Rgba::alpha(255, 255, 255, 10)));
        for k in 0..3 {
            let a = k as f32 * std::f32::consts::TAU / 3.0;
            let (x, y) = (cx + 6.0 * a.cos(), 93.0 + 6.0 * a.sin());
            c.line((cx, 93.0), (x, y), 1.4, Cap::Round, &Paint::Solid(Rgba::rgb(170, 160, 140)));
        }
        c.fill_circle(cx, 93.0, 2.2, &Paint::Solid(Rgba::rgb(190, 184, 170)));
    }
    c.line((36.0, 100.0), (44.0, 100.0), 1.0, Cap::Round, &Paint::Solid(Rgba::rgb(120, 60, 40)));
    kit::text(c, 40.0, 106.0, "TAPE", 3.4, 0xcfc7b0, Align::Center);
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Enamel });
    enamel(c, 0.0, 0.0, cx.w, cx.h);
    // the maker and the model, top left; the unit's three names, top right
    kit::text_bold(c, 16.0, 10.0, "BRENNWALD", 12.0, INK, Align::Left);
    kit::rule(c, (16.0, 25.0), (124.0, 25.0), 0.9, INK);
    kit::text(c, 16.0, 29.0, "RD-60 3-HEAD SLAPBACK DECK", 3.8, SOFT, Align::Left);
    kit::text(c, 744.0, 12.0, "TAPE  /  TAP  /  REVERSE", 4.4, INK, Align::Right);
    kit::text(c, 744.0, 19.0, "ECHO UNIT", 3.4, SOFT, Align::Right);

    // the sections: titles, and the rules between them
    kit::text_bold(c, 152.0, 42.0, "TAPE HEADS", 5.4, INK, Align::Center);
    kit::text_bold(c, 428.0, 42.0, "TAP STEREO ECHO", 5.4, INK, Align::Center);
    kit::text_bold(c, 658.0, 42.0, "REVERSE DELAY", 5.4, INK, Align::Center);
    kit::rule(c, (292.0, 34.0), (292.0, 228.0), 0.8, SOFT);
    kit::rule(c, (568.0, 34.0), (568.0, 228.0), 0.8, SOFT);
    kit::rule(c, (14.0, 228.0), (746.0, 228.0), 0.8, SOFT);

    // the tape: the speed and the dry level, the reel window, the four heads
    reel_window(c);
    kit::text(c, 40.0, 126.0, "SPEED", 3.8, INK, Align::Center);
    kit::text(c, 40.0, 182.0, "DRY", 3.8, INK, Align::Center);
    for (k, x) in HEADS.iter().enumerate() {
        kit::text(c, *x, 62.0, &format!("HEAD {}", k + 1), 4.2, INK, Align::Center);
        kit::text(c, *x, 110.0, "POS", 3.4, SOFT, Align::Center);
        kit::text(c, *x, 164.0, "LEVEL", 3.4, SOFT, Align::Center);
    }

    // the TAP: the two sides, the dry level, the three switches
    kit::text(c, TAP_L, 62.0, "L", 4.6, INK, Align::Center);
    kit::text(c, TAP_R, 62.0, "R", 4.6, INK, Align::Center);
    for x in [TAP_L, TAP_R] {
        kit::text(c, x, 110.0, "TIME", 3.4, SOFT, Align::Center);
        kit::text(c, x, 164.0, "FDBK", 3.4, SOFT, Align::Center);
        kit::text(c, x, 218.0, "LEVEL", 3.4, SOFT, Align::Center);
    }
    kit::text(c, TAP_DRY, 110.0, "DRY", 3.4, SOFT, Align::Center);
    kit::text(c, TAP_SWITCH, 110.0, "CROSS", 3.4, SOFT, Align::Center);
    kit::text(c, TAP_SWITCH, 164.0, "HAAS", 3.4, SOFT, Align::Center);
    kit::text(c, TAP_SWITCH, 218.0, "SWAP", 3.4, SOFT, Align::Center);

    // the reverse: the time and the crossfade, the dry and the wet, the feedback
    kit::text(c, REV_A, 110.0, "TIME", 3.4, SOFT, Align::Center);
    kit::text(c, REV_B, 110.0, "XFADE", 3.4, SOFT, Align::Center);
    kit::text(c, REV_A, 164.0, "DRY", 3.4, SOFT, Align::Center);
    kit::text(c, REV_B, 164.0, "WET", 3.4, SOFT, Align::Center);
    kit::text(c, REV_C, 218.0, "FEEDBACK", 3.4, SOFT, Align::Center);

    // the bottom band: the mode, the tempo sync, the ducking
    kit::text_bold(c, 40.0, 234.0, "MODE", 3.8, INK, Align::Center);
    kit::text(c, 64.0, 247.0, "TAPE", 3.4, INK, Align::Left);
    kit::text(c, 64.0, 255.0, "TAP", 3.4, INK, Align::Left);
    kit::text(c, 64.0, 263.0, "REVERSE", 3.4, INK, Align::Left);
    kit::text_bold(c, 210.0, 234.0, "TEMPO SYNC", 3.8, INK, Align::Center);
    let legends = [
        ["FREE", "1/1", "1/2", "1/4", "1/4 DOT"],
        ["1/8", "1/8 DOT", "1/4 TRIP", "1/8 TRIP", "1/16"],
    ];
    for (col, names) in legends.iter().enumerate() {
        for (row, name) in names.iter().enumerate() {
            kit::text(c, 178.0 + 46.0 * col as f32, 240.0 + 7.0 * row as f32, name, 3.2, INK, Align::Left);
        }
    }
    kit::text(c, SYNC_L, 234.0, "SYNC L", 3.8, INK, Align::Center);
    kit::text(c, SYNC_L, 270.0, "x NOTES", 3.2, SOFT, Align::Center);
    kit::text(c, SYNC_R, 234.0, "SYNC R", 3.8, INK, Align::Center);
    kit::text(c, SYNC_R, 270.0, "x NOTES", 3.2, SOFT, Align::Center);
    kit::text_bold(c, 407.0, 234.0, "DUCKING", 3.8, INK, Align::Center);
    kit::text(c, DUCK_X, 270.0, "AMOUNT", 3.2, SOFT, Align::Center);
    kit::text(c, RELEASE_X, 270.0, "RELEASE", 3.2, SOFT, Align::Center);
    kit::text(c, 540.0, 232.0, "METER", 3.6, SOFT, Align::Left);
}

/// The live meter: the ducking's reduction and the output's two peaks, each a bar of LEDs (yellow, then red at the top)
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    // (a live surface draws in its own corner: the strip starts at 0, 0)
    let (x, y, w, h) = (0.0, 0.0, METER.2, METER.3);
    kit::window(c, x, y, w, h, 2.0, 0x1a1816);
    let rows = [("DUCK", cx.live(0, 0.0)), ("OUT L", cx.live(1, 0.0)), ("OUT R", cx.live(2, 0.0))];
    for (k, (name, level)) in rows.into_iter().enumerate() {
        let ry = y + 4.0 + 10.0 * k as f32;
        kit::text(c, x + 6.0, ry + 2.0, name, 3.4, 0xcfc7b0, Align::Left);
        kit::led_bar(c, x + 48.0, ry, w - 60.0, 6.0, 40, level.clamp(0.0, 1.0), 0.7, 0.9);
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 280.0, draw_face),
        kit::live("meter", METER.0, METER.1, METER.2, METER.3, &[], draw_meter),
        kit::knob("mode", 40.0, BOTTOM, DIAL, 1.0, "Mode", "").choices(&MODES),
        kit::knob("sync", SYNC_X, BOTTOM, DIAL, 1.0, "Tempo sync", "").choices(&SYNCS),
        kit::knob("syncLeft", SYNC_L, BOTTOM, STEP, 1.0, "Sync multiple L", "x"),
        kit::knob("syncRight", SYNC_R, BOTTOM, STEP, 1.0, "Sync multiple R", "x"),
        kit::knob("duck", DUCK_X, BOTTOM, KNURL, 1.0, "Ducking", "%"),
        kit::knob("duckRelease", RELEASE_X, BOTTOM, KNURL, 10.0, "Ducking release", "ms").log(),
        // the tape
        kit::knob("tapeSpeed", 40.0, ROW[1], BAKE, 0.1, "Tape speed", "in/s"),
        kit::knob("tapeDry", 40.0, ROW[2], BAKE, 1.0, "Tape dry level", "dB"),
        // the TAP sides, the dry, the switches
        kit::knob("tapLeftTime", TAP_L, ROW[0], BAKE, 10.0, "Left delay", "ms"),
        kit::knob("tapLeftFeedback", TAP_L, ROW[1], BAKE, 1.0, "Left feedback", "%"),
        kit::knob("tapLeftLevel", TAP_L, ROW[2], BAKE, 0.5, "Left level", "dB"),
        kit::knob("tapRightTime", TAP_R, ROW[0], BAKE, 10.0, "Right delay", "ms"),
        kit::knob("tapRightFeedback", TAP_R, ROW[1], BAKE, 1.0, "Right feedback", "%"),
        kit::knob("tapRightLevel", TAP_R, ROW[2], BAKE, 0.5, "Right level", "dB"),
        kit::knob("tapDry", TAP_DRY, ROW[0], BAKE, 0.5, "TAP dry level", "dB"),
        kit::switch("tapCross", TAP_SWITCH, ROW[0], SwitchKind::LitButton, LAMP, "Cross"),
        kit::switch("tapHaas", TAP_SWITCH, ROW[1], SwitchKind::LitButton, LAMP, "Haas"),
        kit::switch("tapSwap", TAP_SWITCH, ROW[2], SwitchKind::LitButton, LAMP, "Swap outputs"),
        // the reverse
        kit::knob("revTime", REV_A, ROW[0], BAKE, 0.05, "Reverse time", "s"),
        kit::knob("revXfade", REV_B, ROW[0], BAKE, 50.0, "Crossfade", "smp"),
        kit::knob("revDry", REV_A, ROW[1], BAKE, 0.5, "Reverse dry level", "dB"),
        kit::knob("revWet", REV_B, ROW[1], BAKE, 0.5, "Reverse wet level", "dB"),
        kit::knob("revFeedback", REV_C, ROW[2], BAKE, 0.01, "Reverse feedback", ""),
    ];
    for (k, x) in HEADS.iter().enumerate() {
        let pos = ["head1Pos", "head2Pos", "head3Pos", "head4Pos"][k];
        let level = ["head1Level", "head2Level", "head3Level", "head4Level"][k];
        controls.push(kit::knob(pos, *x, ROW[0], BAKE, 0.04, "Head position", "in"));
        controls.push(kit::knob(level, *x, ROW[1], BAKE, 1.0, "Head level", "dB"));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(4, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
