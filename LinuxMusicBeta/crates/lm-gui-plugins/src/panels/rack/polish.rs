//! Polish's rack face: "NORTHGATE ACOUSTICS, Tonal Enhancer Model Q-1", a one-knob enhancer of the early two
//! thousands, 2U half width. Midnight-blue anodized plate, silver silk screen, one big smoked jog-wheel knob for
//! AMOUNT (a cyan mark that lights), a six-position rotary for the CHARACTER with its names printed around it, a
//! window with five columns of cyan and amber LEDs (the reduction of each of the four bands and of the limiter: the
//! plugin's live frame), a lit A/B square button (COMPARE) and a small OUT trim. All its controls are on the face.
//! The selector is the `character` field (its positions fall on the knob's 270 degrees, PUNCH at the left end).

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "polish";

const PLATE: u32 = 0x1c2634;
const INK: u32 = 0xdde4ea;
const DIM: u32 = 0x8d9aa8;
const CYAN: u32 = 0x38dcff;
const AMBER: u32 = 0xffb030;
const AMOUNT: (f32, f32) = (86.0, 84.0);
const AMOUNT_KNOB: RackKnob = RackKnob::new(KnobKind::Jog, 60, 0x2a2e34, CYAN);
const SELECTOR: (f32, f32) = (222.0, 84.0);
const SELECTOR_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 32, 0xc9ced4, 0x1c2634).steps(6);
/// The character field's choices, in the order of the knob's travel, and what is printed for each
const CHARACTERS: [&str; 6] = ["punch", "warm", "bright", "glue", "loud", "wide"];
const LEGENDS: [&str; 6] = ["PUNCH", "WARM", "BRIGHT", "GLUE", "LOUD", "WIDE"];
/// The LED window and its columns
const WINDOW: (f32, f32, f32, f32) = (302.0, 42.0, 62.0, 38.0);
const COLUMNS: [&str; 5] = ["LO", "LM", "HM", "AIR", "LIM"];
const SEGMENTS: u32 = 8;
/// Each column's full scale, dB
const RANGES: [f32; 5] = [12.0, 12.0, 12.0, 12.0, 6.0];
const COMPARE: (f32, f32) = (318.0, 109.0);
const TRIM: (f32, f32) = (350.0, 109.0);
const TRIM_KNOB: RackKnob = RackKnob::new(KnobKind::Collet, 22, 0xc9ced4, 0x1c2634);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Anodized });
    // the maker's name, the model, a thin line
    kit::text_bold(c, 14.0, 9.0, "NORTHGATE", 11.0, INK, Align::Left);
    kit::text(c, 117.0, 12.0, "ACOUSTICS", 4.4, DIM, Align::Left);
    kit::rule(c, (14.0, 27.0), (366.0, 27.0), 0.6, DIM);
    kit::text(c, 14.0, 33.0, "TONAL ENHANCER", 5.0, INK, Align::Left);
    kit::text(c, 14.0, 42.0, "MODEL Q-1  24 BIT", 3.8, DIM, Align::Left);
    // AMOUNT: a printed scale round the jog wheel
    kit::scale(c, AMOUNT, 36.0, 11, 3.0, INK);
    kit::text(c, AMOUNT.0 - 34.0, AMOUNT.1 + 30.0, "MIN", 3.8, INK, Align::Center);
    kit::text(c, AMOUNT.0 + 34.0, AMOUNT.1 + 30.0, "MAX", 3.8, INK, Align::Center);
    kit::text_bold(c, AMOUNT.0, 125.0, "AMOUNT", 6.0, INK, Align::Center);
    // CHARACTER: six stops with their names
    kit::scale(c, SELECTOR, 21.0, 6, 3.0, INK);
    for (k, name) in LEGENDS.iter().enumerate() {
        let angle = -135.0 + 54.0 * k as f32;
        let p = kit::polar(SELECTOR, angle, 29.0);
        let align = if angle < -10.0 {
            Align::Right
        } else if angle > 10.0 {
            Align::Left
        } else {
            Align::Center
        };
        let nudge = if angle.abs() < 10.0 {
            0.0
        } else if angle < 0.0 {
            3.0
        } else {
            -3.0
        };
        kit::text(c, p.0 + nudge, p.1 - 2.2, name, 4.0, INK, align);
    }
    kit::text_bold(c, SELECTOR.0, 125.0, "CHARACTER", 6.0, INK, Align::Center);
    // the window of LEDs, its names under it
    kit::window(c, WINDOW.0 - 5.0, WINDOW.1 - 5.0, WINDOW.2 + 10.0, WINDOW.3 + 10.0, 2.0, 0x070a0e);
    let pitch = WINDOW.2 / 5.0;
    for (k, name) in COLUMNS.iter().enumerate() {
        kit::text(
            c,
            WINDOW.0 + pitch * (k as f32 + 0.5),
            WINDOW.1 + WINDOW.3 + 9.0,
            name,
            3.6,
            if k == 4 { AMBER } else { INK },
            Align::Center,
        );
    }
    kit::text(c, WINDOW.0 + WINDOW.2 / 2.0, 30.5, "GAIN REDUCTION", 3.5, DIM, Align::Center);
    // the switch and the trim, named under
    kit::text(c, COMPARE.0, 127.0, "A/B", 4.2, INK, Align::Center);
    kit::scale(c, TRIM, 14.5, 5, 2.2, DIM);
    kit::text(c, TRIM.0, 127.0, "OUT", 4.2, INK, Align::Center);
}

/// The five columns of LEDs: how far each band and the limiter are turning the sound down, held and falling
fn draw_columns(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let pitch = cx.w / 5.0;
    for k in 0..5 {
        let level = (kit::held(cx, k, 14.0) / RANGES[k]).clamp(0.0, 1.0);
        let lit = (level * SEGMENTS as f32).ceil() as u32;
        let seg = cx.h / SEGMENTS as f32;
        for s in 0..SEGMENTS {
            let color = if k == 4 { Rgba::hex(AMBER) } else { Rgba::hex(CYAN) };
            let on = s < lit;
            let x = pitch * k as f32 + pitch * 0.2;
            let y = cx.h - (s + 1) as f32 * seg + seg * 0.14;
            if on {
                kit::round_rect(
                    c,
                    x - 0.8,
                    y - 0.8,
                    pitch * 0.6 + 1.6,
                    seg * 0.72 + 1.6,
                    1.2,
                    Rgba { a: 0.16, ..color },
                );
            }
            let tone = if on { color } else { kit::shade(color, -0.82) };
            kit::round_rect(c, x, y, pitch * 0.6, seg * 0.72, 0.8, tone);
        }
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Half),
    background: None,
    view_backgrounds: &[],
    fill: PLATE,
    controls: [vec![
        kit::backdrop(380.0, 140.0, draw_face),
        kit::live("reduction", WINDOW.0, WINDOW.1, WINDOW.2, WINDOW.3, &[], draw_columns),
        kit::knob("amount", AMOUNT.0, AMOUNT.1, AMOUNT_KNOB, 1.0, "Amount", "%"),
        kit::knob("character", SELECTOR.0, SELECTOR.1, SELECTOR_KNOB, 1.0, "Character", "").choices(&CHARACTERS),
        kit::switch("compare", COMPARE.0, COMPARE.1, SwitchKind::SquareButton, CYAN, "Compare"),
        kit::knob("trim", TRIM.0, TRIM.1, TRIM_KNOB, 0.5, "Out", "dB"),
    ], kit::low_latency(276.0, 100.0, kit::SwitchKind::MiniToggle, INK, false)].concat(),
    labels: vec![],
    file_drop: None,
});
