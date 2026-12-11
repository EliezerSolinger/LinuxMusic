//! Amplifikation Lite's rack face: the amp head set in a rack case, 3U. The head is the original's own artwork
//! (Kuassa's, used with permission: docs/plugins-visual.md): its background cropped at its own scale, so the
//! grille, the logo, the brushed-silver control strip with its printed legends and scales are the original's
//! pixels, and the seven silver knobs and the two levers sit at the original's pixels. All nine controls are on the
//! same parameters and named choice fields as the full panel (`channel`, `cabinet`); the IR load button shows only
//! while the cabinet is EXT. The kit draws only the case's plate and screws. The full panel opens from the gear.

use std::sync::LazyLock;

use super::super::amplifikation::{
    decoration, draw_nothing, draw_switch, leak, leak_fields, BACKGROUND, CABINETS, CABINET_SWITCH, CHANNELS,
    CHANNEL_SWITCH, IR_BUTTON, IR_LOAD, KNOBS, SILVER_SWITCH, SWITCH_FRAME_H, SWITCH_W,
};
use crate::assets;
use crate::rackkit::{self as kit, Finish, Plate};
use crate::raster::Canvas;
use crate::spec::{button, knob, surface, toggle, Bind, PanelSpec, SurfDrawFn, SurfaceCx};
use crate::widgets::{KnobStyle, StripKnob};
use crate::{rack_size, RackWidth};

pub const ID: &str = "amplifikation";

/// The crop of the original's 600x230 background: its columns and rows, at its own scale
const SRC_X: u32 = 6;
const SRC_W: u32 = 588;
const SRC_Y: u32 = 10;
const HEIGHT: f32 = 210.0;
/// Where the head's left edge is on the face (centred)
const HEAD_X: f32 = (760.0 - SRC_W as f32) / 2.0;

/// A control's top-left corner of the original's, moved to the face
fn at(x: f32, y: f32) -> (f32, f32) {
    (x - SRC_X as f32 + HEAD_X, y - SRC_Y as f32)
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x101011, finish: Finish::Wrinkle });
    c.pixmap_part(assets::image(&BACKGROUND), (SRC_X, SRC_Y, SRC_W, HEIGHT as u32), HEAD_X, 0.0, false);
    // the original's About mark (its corner of the picture) has no use here: the body's own pixels cover it
    let (ax, ay, aw, ah) = (562u32, 198u32, 26u32, 22u32);
    let (px, py) = at(ax as f32, ay as f32);
    c.pixmap_part(assets::image(&BACKGROUND), (ax - 40, ay, aw, ah), px, py, false);
    // the case's screws, on the plate each side of the head
    for x in [HEAD_X / 2.0, 760.0 - HEAD_X / 2.0] {
        kit::screw(c, x, 22.0, 4.0, 40.0);
        kit::screw(c, x, HEIGHT - 22.0, 4.0, 125.0);
    }
}

/// The channel selector: the amp's own three-way switch, or (the Kuassa pedals) fixed on one channel, its lever drawn
/// at that channel and no selector
#[derive(Clone, Copy)]
enum Channel {
    Selector,
    Fixed(SurfDrawFn),
}

/// The lever at a fixed channel: `N` is its index in [`CHANNELS`]
fn draw_lever<const N: u32>(c: &mut Canvas, _: &SurfaceCx<'_>) {
    let strip = assets::image(&SILVER_SWITCH);
    c.pixmap_part(strip, (0, N * SWITCH_FRAME_H as u32, SWITCH_W as u32, SWITCH_FRAME_H as u32), 0.0, 0.0, false);
}

/// The face of the amp (`plugin` = `amplifikation`) or of one of its pedals (the same controls, the channel fixed)
fn build(plugin: &'static str, channel: Channel) -> PanelSpec {
    let mut controls = vec![kit::backdrop(760.0, HEIGHT, draw_face)];
    for (param, x, y, name) in KNOBS {
        let (x, y) = at(x, y);
        controls.push(knob(
            param,
            x,
            y,
            KnobStyle::Strip(StripKnob::Silver),
            0.001,
            name,
            leak(format!("{name}:")),
            "",
        ));
    }
    let fields: &[(&'static str, &'static str, &[&'static str], (f32, f32), u32, &'static str)] = &[
        ("channel", "Channel", &CHANNELS, CHANNEL_SWITCH, 0, "Channel: clean, rhythm, lead"),
        (
            "cabinet",
            "Cabinet",
            &CABINETS,
            CABINET_SWITCH,
            1,
            "Cabinet: INT (built-in), OFF, EXT (a loaded impulse response)",
        ),
    ];
    for &(field, name, keys, origin, tag, tip) in fields {
        let (x, y) = at(origin.0, origin.1);
        if let (Channel::Fixed(lever), "channel") = (channel, field) {
            controls.push(surface(decoration(SWITCH_W, SWITCH_FRAME_H, lever, &[], tag), field, x, y, name));
            continue;
        }
        controls.push(surface(
            decoration(SWITCH_W, SWITCH_FRAME_H, draw_switch, leak_fields(field), tag),
            field,
            x,
            y,
            name,
        ));
        for (i, key) in keys.iter().enumerate() {
            let top = (i as f32 * SWITCH_FRAME_H / 3.0).floor();
            let height = ((i + 1) as f32 * SWITCH_FRAME_H / 3.0).floor() - top;
            controls.push(
                toggle(
                    Bind::Choice { field, key },
                    leak(format!("{field}-{key}")),
                    x,
                    y + top,
                    SWITCH_W,
                    height,
                    draw_nothing,
                    name,
                )
                .tip(tip),
            );
        }
    }
    let (x, y) = at(IR_BUTTON.0, IR_BUTTON.1);
    let mut load = button(
        Bind::Open { field: "ir", action: None, extensions: &[] },
        "ir",
        x,
        y,
        &IR_LOAD,
        &IR_LOAD,
        "Impulse response",
    )
    .tip("Load the EXT cabinet's impulse response");
    load.only = Some(("cabinet", "ext"));
    controls.push(load);
    PanelSpec {
        plugin,
        size: rack_size(3, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: 0x101011,
        controls,
        labels: vec![],
        file_drop: None,
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| build(ID, Channel::Selector));

/// The Kuassa pedals: the amp fixed on one channel (`kuassa-clean`, `kuassa-rhythm`, `kuassa-lead`)
pub const CLEAN_ID: &str = "kuassa-clean";
pub const RHYTHM_ID: &str = "kuassa-rhythm";
pub const LEAD_ID: &str = "kuassa-lead";
pub static CLEAN_FACE: LazyLock<PanelSpec> = LazyLock::new(|| build(CLEAN_ID, Channel::Fixed(draw_lever::<0>)));
pub static RHYTHM_FACE: LazyLock<PanelSpec> = LazyLock::new(|| build(RHYTHM_ID, Channel::Fixed(draw_lever::<1>)));
pub static LEAD_FACE: LazyLock<PanelSpec> = LazyLock::new(|| build(LEAD_ID, Channel::Fixed(draw_lever::<2>)));
