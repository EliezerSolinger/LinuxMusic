//! Amplifikation Lite (legado/plugins/AmplifikationLite/AmplifikationLiteControls.cpp): the original's own look,
//! kept (rule I-22, the artwork is Kuassa's, used with permission: docs/plugins-visual.md). The 600×230 background,
//! the seven silver knobs (a film strip of 101 frames of 36×36) and the two silver three-position switches (a strip
//! of three frames of 31×39), each at the pixel of the legacy view (matched against a screenshot of the original),
//! the IR load button (only while the cabinet is EXT) and the About hotspot, whose picture shows in the panel itself
//! (the panel's second view, a click anywhere goes back).
//!
//! The switches are the `channel` and `cabinet` choice fields (named, never indexes): a click on the lever's upper,
//! middle or lower third picks the first, second or third key, so each of them stays a MIDI-mappable field.

use std::sync::LazyLock;

use crate::asset;
use crate::assets::{self, Asset};
use crate::raster::{Canvas, Rgba};
use crate::spec::{
    Bind, Control, PanelSpec, StaticText, SurfText, SurfaceCx, SurfaceSpec, button, knob, surface, toggle,
};
use crate::widgets::{KnobStyle, StripKnob};

pub const ID: &str = "amplifikation";

pub static BACKGROUND: Asset = asset!("amplifikation/background.png");
pub static SILVER_KNOB: Asset = asset!("amplifikation/silverknob.png");
pub(crate) static SILVER_SWITCH: Asset = asset!("amplifikation/silverswitch.png");
pub(crate) static IR_LOAD: Asset = asset!("amplifikation/irload.png");
pub(crate) static LOGO: Asset = asset!("amplifikation/logo.png");
static ABOUT: Asset = asset!("amplifikation/about.png");

pub static ASSETS: &[&Asset] = &[&BACKGROUND, &SILVER_KNOB, &SILVER_SWITCH, &IR_LOAD, &LOGO, &ABOUT];

/// The panel (the background's size)
const SIZE: (f32, f32) = (600.0, 230.0);
/// Each control's top-left corner, as in the legacy view
pub(crate) const KNOBS: [(&str, f32, f32, &str); 7] = [
    ("input", 53.0, 146.0, "Input"),
    ("gain", 168.0, 146.0, "Gain"),
    ("bass", 236.0, 146.0, "Bass"),
    ("middle", 293.0, 146.0, "Middle"),
    ("treble", 350.0, 146.0, "Treble"),
    ("presence", 406.0, 146.0, "Presence"),
    ("volume", 475.0, 146.0, "Volume"),
];
pub(crate) const CHANNEL_SWITCH: (f32, f32) = (141.0, 145.0);
pub(crate) const CABINET_SWITCH: (f32, f32) = (525.0, 145.0);
pub(crate) const IR_BUTTON: (f32, f32) = (557.0, 160.0);
/// The About hotspot: x, y, w, h
const ABOUT_AREA: (f32, f32, f32, f32) = (562.0, 198.0, 26.0, 26.0);
/// The LOW LAT lever's centre: on the grille's free right side, over the dark mesh (the logo is at the left of it)
pub(crate) const LOW_LAT: (f32, f32) = (548.0, 88.0);
pub(crate) const LOW_LAT_INK: u32 = 0xc8c8c8;
pub(crate) const SWITCH_W: f32 = 31.0;
pub(crate) const SWITCH_FRAME_H: f32 = 39.0;

pub(crate) const CHANNELS: [&str; 3] = ["clean", "rhythm", "lead"];
pub(crate) const CABINETS: [&str; 3] = ["int", "off", "ext"];

/// The view with the About picture
const ABOUT_VIEW: u8 = 1;

/// A decorated surface that draws only (the mouse passes through)
pub(crate) fn decoration(
    w: f32,
    h: f32,
    draw: crate::spec::SurfDrawFn,
    field_reads: &'static [&'static str],
    tag: u32,
) -> SurfaceSpec {
    SurfaceSpec {
        w,
        h,
        primary: "",
        reads: &[],
        field_reads,
        draw,
        texts: None,
        handles: None,
        drag: None,
        grab: 0.0,
        set_on_press: false,
        live: false,
        wheel: false,
        wheel_edit: None,
        wheel_at: None,
        peaks: None,
        tag,
        markers: None,
    }
}

/// The lever of a switch, at the frame its field's key is at (tag 0: the channel, 1: the cabinet)
pub(crate) fn draw_switch(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let (field, keys) = if cx.tag == 0 { ("channel", CHANNELS) } else { ("cabinet", CABINETS) };
    let value = (cx.field)(field);
    let position = value.as_text().and_then(|t| keys.iter().position(|k| *k == t)).unwrap_or(0);
    let strip = assets::image(&SILVER_SWITCH);
    c.pixmap_part(
        strip,
        (0, position as u32 * SWITCH_FRAME_H as u32, SWITCH_W as u32, SWITCH_FRAME_H as u32),
        0.0,
        0.0,
        false,
    );
}

/// The About view: the picture and the note, over a dark fill
fn draw_about(c: &mut Canvas, _: &SurfaceCx<'_>) {
    c.fill_rect(0.0, 0.0, SIZE.0, SIZE.1, Rgba::rgb(20, 20, 22));
    c.pixmap(assets::image(&ABOUT), 12.0, 12.0, false);
    c.pixmap(assets::image(&LOGO), 355.0, 150.0, false);
}

fn about_texts(_: &SurfaceCx<'_>) -> Vec<SurfText> {
    let lines = [
        crate::i18n::tr("Modeled in LinuxMusic from measurements"),
        crate::i18n::tr("of Kuassa's Amplifikation Lite."),
        crate::i18n::tr("Artwork by Kuassa, used with permission."),
        crate::i18n::tr("Click to go back."),
    ];
    lines
        .iter()
        .enumerate()
        .map(|(i, text)| SurfText {
            x: 345.0,
            y: 40.0 + i as f32 * 18.0,
            px: 12.0,
            text: (*text).to_owned(),
            color: if i == 3 { 0x909090 } else { 0xd8d8d8 },
            centered: false,
        })
        .collect()
}

/// A control that shows only in the panel's own view (the About picture hides the rest)
fn view0(mut c: Control) -> Control {
    c.view = Some(0);
    c
}

pub(crate) fn draw_nothing(_: &mut Canvas, _: bool) {}

pub static PANEL: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls: Vec<Control> = Vec::new();
    for (param, x, y, name) in KNOBS {
        controls.push(view0(knob(
            param,
            x,
            y,
            KnobStyle::Strip(StripKnob::Silver),
            0.001,
            name,
            leak(format!("{name}:")),
            "",
        )));
    }
    // the switches: the lever drawn by a decoration, a button over each third of it that picks that key
    for (field, name, keys, (x, y), tag, tip) in [
        ("channel", "Channel", CHANNELS, CHANNEL_SWITCH, 0, "Channel: clean, rhythm, lead"),
        (
            "cabinet",
            "Cabinet",
            CABINETS,
            CABINET_SWITCH,
            1,
            "Cabinet: INT (built-in), OFF, EXT (a loaded impulse response)",
        ),
    ] {
        let mut lever =
            surface(decoration(SWITCH_W, SWITCH_FRAME_H, draw_switch, leak_fields(field), tag), field, x, y, name);
        lever.view = Some(0);
        controls.push(lever);
        for (i, key) in keys.iter().enumerate() {
            let top = (i as f32 * SWITCH_FRAME_H / 3.0).floor();
            let height = ((i + 1) as f32 * SWITCH_FRAME_H / 3.0).floor() - top;
            let mut third = toggle(
                Bind::Choice { field, key },
                leak(format!("{field}-{key}")),
                x,
                y + top,
                SWITCH_W,
                height,
                draw_nothing,
                name,
            )
            .tip(tip);
            third.view = Some(0);
            controls.push(third);
        }
    }
    // LOW LAT: the unit's low-latency mode, on the grille
    controls.extend(
        crate::rackkit::low_latency(LOW_LAT.0, LOW_LAT.1, crate::rackkit::SwitchKind::MiniToggle, LOW_LAT_INK, false)
            .into_iter()
            .map(view0),
    );
    // the load button of the external cabinet's impulse response (an audio file, imported through the port)
    let mut load = button(
        Bind::Open { field: "ir", action: None, extensions: &[] },
        "ir",
        IR_BUTTON.0,
        IR_BUTTON.1,
        &IR_LOAD,
        &IR_LOAD,
        "Impulse response",
    )
    .tip("Load the EXT cabinet's impulse response");
    load.only = Some(("cabinet", "ext"));
    controls.push(view0(load));
    // the About hotspot, invisible, and the About view that a click anywhere closes
    let (ax, ay, aw, ah) = ABOUT_AREA;
    controls.push(view0(toggle(Bind::View(ABOUT_VIEW), "about", ax, ay, aw, ah, draw_nothing, "About").tip("About")));
    let mut about = surface(decoration(SIZE.0, SIZE.1, draw_about, &[], 2), "about-picture", 0.0, 0.0, "About");
    if let crate::spec::Kind::Surface(s) = &mut about.kind {
        s.texts = Some(about_texts);
    }
    about.view = Some(ABOUT_VIEW);
    controls.push(about);
    let mut back = toggle(Bind::View(0), "about-back", 0.0, 0.0, SIZE.0, SIZE.1, draw_nothing, "Back");
    back.view = Some(ABOUT_VIEW);
    controls.push(back);
    let labels: Vec<StaticText> = Vec::new();
    PanelSpec {
        plugin: ID,
        size: SIZE,
        background: Some(&BACKGROUND),
        view_backgrounds: &[],
        fill: 0x141416,
        controls,
        labels,
        file_drop: None,
    }
});

pub(crate) fn leak(s: String) -> &'static str {
    lm_port::intern(&s)
}

/// The fields a lever reads, as the static slice a surface wants
pub(crate) fn leak_fields(field: &'static str) -> &'static [&'static str] {
    match field {
        "channel" => &["channel"],
        _ => &["cabinet"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The panel drawn without a window: the artwork, the knobs at their defaults and the levers at their first
    /// position; saved (`LM_PANEL_SNAPSHOTS=<folder>`) to be compared by eye with the original's screenshot
    #[test]
    fn the_panel_draws_the_artwork_with_its_knobs_and_levers() {
        let spec = &*PANEL;
        let params = |key: &str| (if key == "input" { 0.2 } else { 0.5 }, 0.0, 1.0);
        let mut canvas = Canvas::new(SIZE.0, SIZE.1, 2.0);
        canvas.pixmap(assets::image(&BACKGROUND), 0.0, 0.0, false);
        let bare = canvas.pixel(2 * 62, 2 * 154);
        crate::rackkit::paint_controls(&mut canvas, spec, &params, &[]);
        assert_ne!(canvas.pixel(2 * 62, 2 * 154), bare, "the input knob is drawn over the artwork");
        if let Ok(dir) = std::env::var("LM_PANEL_SNAPSHOTS") {
            std::fs::create_dir_all(&dir).unwrap();
            canvas.save_png(&format!("{dir}/amplifikation.png"));
        }
    }

    #[test]
    fn the_strip_knob_has_a_frame_for_every_position() {
        let img = assets::image(&SILVER_KNOB);
        assert_eq!((img.width(), img.height()), (36, 3636));
        let mut first = Canvas::new(36.0, 36.0, 1.0);
        let mut last = Canvas::new(36.0, 36.0, 1.0);
        StripKnob::Silver.draw(&mut first, -135);
        StripKnob::Silver.draw(&mut last, 135);
        let differs = (0..36).any(|y| (0..36).any(|x| first.pixel(x, y) != last.pixel(x, y)));
        assert!(differs, "the pointer moves");
    }
}
