//! CAPS loudspeaker cabinets' rack face: a guitar speaker cabinet's baffle, "ALDERMOOR CB-12" (an invented maker and
//! model), 2U half width. Black tolex over the whole front, a wheat grille cloth on the right with the cone's round
//! shadow under it and a white piping round the cloth, and the control strip on the left: the design (the original's
//! CabinetI or the refined CabinetII) on a two-position selector, the speaker on an eight-position selector with its
//! names printed round it, and the output gain in dB.
//!
//! Every field and parameter of the plugin is on the face. The cabinet has no meter, so no live frame.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "capscab";

/// The tolex, the silver of the legends and the dimmer one, the piping's white
const PLATE: u32 = 0x1c1c1d;
const SILVER: u32 = 0xd6d4cb;
const SOFT: u32 = 0x8f8d85;
const PIPING: u32 = 0xe9e5d6;

const DESIGN_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 30, 0x0d0d0e, 0xe9e5d6).steps(2);
const SPEAKER_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 34, 0x0d0d0e, 0xe9e5d6).steps(8);
const GAIN_KNOB: RackKnob = RackKnob::new(KnobKind::TubeSkirt, 36, 0x0d0d0e, 0xe9e5d6);

const DESIGN_KEYS: [&str; 2] = ["cabinetI", "cabinetII"];
const SPEAKER_KEYS: [&str; 8] =
    ["none", "unmatchedOffAxis", "unmatchedOnAxis", "supertramp", "littleWing68", "martial", "mesa", "proJr"];
const DESIGN_RING: [&str; 2] = ["I", "II"];
const SPEAKER_RING: [&str; 8] = ["FLAT", "OFF", "ON", "TRMP", "WING", "MARTL", "MESA", "PRO"];

/// The knobs' centres: the design, the speaker, the gain
const KNOB_Y: f32 = 78.0;
const DESIGN_X: f32 = 38.0;
const SPEAKER_X: f32 = 104.0;
const GAIN_X: f32 = 172.0;

/// The grille cloth's box
const GRILLE: (f32, f32, f32, f32) = (230.0, 14.0, 136.0, 112.0);

fn legend(c: &mut Canvas, x: f32, y: f32, s: &str) {
    kit::text(c, x, y, s, 3.9, SILVER, Align::Center);
}

/// The grille cloth: wheat threads woven in two directions with a few silver ones, the cone's shadow under it, in a
/// piping of white
fn draw_grille(c: &mut Canvas) {
    let (x, y, w, h) = GRILLE;
    // the piping, with its shadow on the tolex
    c.fill_rrect(x - 3.0, y - 2.0, w + 6.0, h + 6.0, 4.0, &Paint::Solid(Rgba::alpha(0, 0, 0, 120)));
    kit::round_rect(c, x - 4.0, y - 4.0, w + 8.0, h + 8.0, 4.0, Rgba::hex(PIPING));
    kit::round_rect(c, x - 2.5, y - 2.5, w + 5.0, h + 5.0, 3.0, Rgba::hex(0x8a8576));
    // the cloth
    kit::round_rect(c, x, y, w, h, 2.0, Rgba::hex(0xb7a577));
    let mut k = 0u32;
    let mut yy = y;
    while yy < y + h {
        let n = kit::noise(k * 3 + 1);
        let tone =
            if n > 0.82 { Rgba::alpha(236, 232, 214, 110) } else { Rgba::alpha(70, 56, 30, 38 + (n * 40.0) as u8) };
        c.fill_rect(x, yy, w, 0.5, tone);
        yy += 1.2;
        k += 1;
    }
    let mut xx = x;
    k = 0;
    while xx < x + w {
        let n = kit::noise(k * 5 + 9);
        let tone =
            if n > 0.88 { Rgba::alpha(240, 236, 218, 90) } else { Rgba::alpha(60, 46, 24, 28 + (n * 30.0) as u8) };
        c.fill_rect(xx, y, 0.5, h, tone);
        xx += 1.2;
        k += 1;
    }
    // the cone seen through the cloth: a round shadow, its surround's ring and the dust cap's highlight
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let r = h * 0.44;
    c.fill_circle(
        cx,
        cy,
        r + 5.0,
        &Paint::Radial {
            cx,
            cy,
            radius: r + 5.0,
            stops: vec![
                (0.0, Rgba::alpha(30, 22, 8, 96)),
                (0.55, Rgba::alpha(30, 22, 8, 72)),
                (0.86, Rgba::alpha(30, 22, 8, 120)),
                (1.0, Rgba::alpha(30, 22, 8, 0)),
            ],
        },
    );
    c.fill_circle(
        cx - r * 0.12,
        cy - r * 0.16,
        r * 0.3,
        &Paint::Radial {
            cx: cx - r * 0.12,
            cy: cy - r * 0.16,
            radius: r * 0.3,
            stops: vec![(0.0, Rgba::alpha(255, 244, 214, 70)), (1.0, Rgba::alpha(255, 244, 214, 0))],
        },
    );
    // the light from above across the cloth
    c.fill_rrect(
        x,
        y,
        w,
        h,
        2.0,
        &Paint::Linear {
            x0: x,
            y0: y,
            x1: x,
            y1: y + h,
            stops: vec![
                (0.0, Rgba::alpha(255, 255, 255, 34)),
                (0.5, Rgba::alpha(0, 0, 0, 0)),
                (1.0, Rgba::alpha(0, 0, 0, 46)),
            ],
        },
    );
    // the badge on the cloth, lower right
    c.fill_rrect(x + w - 46.0, y + h - 14.0, 38.0, 8.0, 1.5, &Paint::Solid(Rgba::alpha(20, 18, 14, 190)));
    kit::text_bold(c, x + w - 27.0, y + h - 13.0, "ALDERMOOR", 3.6, SILVER, Align::Center);
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Tolex });
    // the maker and the model, silver on the tolex
    kit::text_bold(c, 18.0, 10.0, "ALDERMOOR", 11.0, SILVER, Align::Left);
    kit::text(c, 18.0, 26.0, "CB-12 SPEAKER CABINET", 4.0, SOFT, Align::Left);
    kit::rule(c, (18.0, 38.0), (196.0, 38.0), 0.6, SOFT);

    // the selectors' printed rings and the legends under the knobs
    kit::scale_labels(c, (DESIGN_X, KNOB_Y), 25.0, &DESIGN_RING, 4.0, SILVER);
    kit::scale_labels(c, (SPEAKER_X, KNOB_Y), 31.0, &SPEAKER_RING, 3.0, SILVER);
    legend(c, DESIGN_X, KNOB_Y + 30.0, "DESIGN");
    legend(c, SPEAKER_X, KNOB_Y + 33.0, "SPEAKER");
    legend(c, GAIN_X, KNOB_Y + 30.0, "GAIN DB");
    kit::scale(c, (GAIN_X, KNOB_Y), 26.0, 9, 3.0, SOFT);
    kit::text(c, GAIN_X - 28.0, KNOB_Y + 16.0, "-24", 3.0, SOFT, Align::Center);
    kit::text(c, GAIN_X + 28.0, KNOB_Y + 16.0, "+24", 3.0, SOFT, Align::Center);

    draw_grille(c);
    kit::screw(c, 12.0, 126.0, 2.6, 40.0);
    kit::screw(c, 368.0, 130.0, 2.6, 110.0);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let controls = vec![
        kit::backdrop(380.0, 140.0, draw_face),
        kit::knob("design", DESIGN_X, KNOB_Y, DESIGN_KNOB, 1.0, "Design", "").choices(&DESIGN_KEYS),
        kit::knob("speaker", SPEAKER_X, KNOB_Y, SPEAKER_KNOB, 1.0, "Speaker", "").choices(&SPEAKER_KEYS),
        kit::knob("gain", GAIN_X, KNOB_Y, GAIN_KNOB, 0.5, "Gain", "dB"),
    ];
    PanelSpec {
        plugin: ID,
        size: rack_size(2, RackWidth::Half),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
