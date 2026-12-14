//! API 550A and 550B (lm-plugins-analog `api550a`, `api550b`): the 500-series modules (one slot wide and three rack
//! units tall in the real thing) laid out horizontally on a Full-width 2U rack panel, as a person would (the artwork:
//! `assets-src/api550/faceplate.py`): the bands run left to right. Each band a FREQ selector (a stepped knob, the
//! labels printed round it) and a GAIN knob (-12 to +12 dB in steps of 2: the plugin snaps to the module's 0, 2, 4, 6,
//! 9, 12; 8 and 10 are both the 9 dB step); the first and last band a SHELF/PEAK lever; the 550A a BAND PASS lever;
//! the IN button (lit when the EQ is in the circuit). The real knobs are concentric; these are separate. No meter and
//! no back: the module has neither.

use std::sync::LazyLock;

use crate::analogwidgets::{AnalogKnob, draw_toggle};
use crate::asset;
use crate::assets::Asset;
use crate::raster::{Canvas, Paint, Rgba};
use crate::spec::{Bind, PanelSpec, toggle, knob};
use crate::widgets::KnobStyle;
use crate::{RackWidth, rack_size};

pub const ID_A: &str = "api550a";
pub const ID_B: &str = "api550b";

static FRONT_A: Asset = asset!("api550a/front.svg");
static FRONT_B: Asset = asset!("api550b/front.svg");
pub static ASSETS: &[&Asset] = &[&FRONT_A, &FRONT_B];

// the artwork's places (faceplate.py's)
const CY: f32 = 72.0;
const FREQ_DX: f32 = -41.0;
const GAIN_DX: f32 = 41.0;
const MID_DX: f32 = -1.0;
const TOGGLE: (f32, f32) = (20.0, 30.0);
const BUTTON: (f32, f32) = (30.0, 22.0);

/// A band: its name, frequency key and number of positions, gain key, shelf key
type Band = (&'static str, &'static str, f64, &'static str, Option<&'static str>);

const BANDS_A: [Band; 3] = [
    ("Low", "lowFrequency", 4.0, "lowGain", Some("lowShelf")),
    ("Mid", "midFrequency", 4.0, "midGain", None),
    ("High", "highFrequency", 4.0, "highGain", Some("highShelf")),
];
const BANDS_B: [Band; 4] = [
    ("Low", "lowFrequency", 6.0, "lowGain", Some("lowShelf")),
    ("Low-mid", "lowMidFrequency", 6.0, "lowMidGain", None),
    ("High-mid", "highMidFrequency", 6.0, "highMidGain", None),
    ("High", "highFrequency", 6.0, "highGain", Some("highShelf")),
];

/// The shelf lever: up is SHELF
fn draw_lever(c: &mut Canvas, on: bool) {
    draw_toggle(c, (TOGGLE.0 / 2.0, TOGGLE.1 / 2.0), on);
}

/// The IN button: a black push button with its lamp, lit when the EQ is in
fn draw_in(c: &mut Canvas, on: bool) {
    let (w, h) = BUTTON;
    c.fill_rrect(0.5, 0.5, w - 1.0, h - 1.0, 3.0, &Paint::Solid(Rgba::rgb(14, 14, 16)));
    let cap = if on { Rgba::rgb(52, 56, 62) } else { Rgba::rgb(36, 38, 42) };
    c.fill_rrect(2.5, 2.5, w - 5.0, h - 7.0, 2.0, &Paint::Solid(cap));
    let lamp = if on { Rgba::rgb(240, 70, 50) } else { Rgba::rgb(70, 28, 26) };
    c.fill_circle(w / 2.0, h - 4.5, 1.8, &Paint::Solid(lamp));
}

/// The first band's left edge and the bands' width, the band-pass lever's x, the IN button's x
type Layout = (f32, f32, Option<f32>, f32);
const LAYOUT_A: Layout = (110.0, 160.0, Some(640.0), 700.0);
const LAYOUT_B: Layout = (100.0, 152.0, None, 738.0);

fn panel(id: &'static str, front: &'static Asset, layout: Layout, bands: &[Band]) -> PanelSpec {
    let (x0, bw, band_pass, in_x) = layout;
    let mut controls = Vec::new();
    for (i, (name, freq, _, gain, shelf)) in bands.iter().enumerate() {
        let c = x0 + i as f32 * bw + bw / 2.0;
        let (fw, fh) = AnalogKnob::ApiSmall.size();
        controls.push(knob(
            freq,
            c + FREQ_DX - fw / 2.0,
            CY - fh / 2.0,
            KnobStyle::Analog(AnalogKnob::ApiSmall),
            1.0,
            lm_port::intern(&format!("{name} frequency")),
            lm_port::intern(&format!("{name} frequency:")),
            "",
        ));
        let (gw, gh) = AnalogKnob::ApiLarge.size();
        controls.push(knob(
            gain,
            c + GAIN_DX - gw / 2.0,
            CY - gh / 2.0,
            KnobStyle::Analog(AnalogKnob::ApiLarge),
            2.0,
            lm_port::intern(&format!("{name} gain")),
            lm_port::intern(&format!("{name} gain:")),
            "dB",
        ));
        if let Some(shelf) = shelf {
            controls.push(toggle(
                Bind::Switch { param: shelf },
                shelf,
                c + MID_DX - TOGGLE.0 / 2.0,
                CY - TOGGLE.1 / 2.0,
                TOGGLE.0,
                TOGGLE.1,
                draw_lever,
                lm_port::intern(&format!("{name} shelf")),
            ));
        }
    }
    if let Some(x) = band_pass {
        controls.push(toggle(
            Bind::Switch { param: "bandPass" },
            "bandPass",
            x - TOGGLE.0 / 2.0,
            CY - TOGGLE.1 / 2.0,
            TOGGLE.0,
            TOGGLE.1,
            draw_lever,
            "Band pass",
        ));
    }
    controls.push(toggle(
        Bind::Switch { param: "in" },
        "in",
        in_x - BUTTON.0 / 2.0,
        CY - BUTTON.1 / 2.0,
        BUTTON.0,
        BUTTON.1,
        draw_in,
        "In",
    ));
    PanelSpec {
        plugin: id,
        size: rack_size(2, RackWidth::Full),
        background: Some(front),
        view_backgrounds: &[],
        fill: 0x34526f,
        controls,
        labels: vec![],
        file_drop: None,
    }
}

pub static PANEL_A: LazyLock<PanelSpec> = LazyLock::new(|| panel(ID_A, &FRONT_A, LAYOUT_A, &BANDS_A));
pub static PANEL_B: LazyLock<PanelSpec> = LazyLock::new(|| panel(ID_B, &FRONT_B, LAYOUT_B, &BANDS_B));
