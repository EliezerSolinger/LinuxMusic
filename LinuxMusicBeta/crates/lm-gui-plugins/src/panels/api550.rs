//! API 550A and 550B (lm-plugins-analog `api550a`, `api550b`): the 500-series modules (one slot wide and three rack
//! units tall in the real thing) laid out horizontally on a Full-width 2U rack panel, as a person would (the artwork:
//! `assets-src/api550/faceplate.py`): the bands run left to right. Each band one concentric control, as on the real
//! module: the outer white winged knob is the GAIN (-12 to +12 dB in steps of 2: the plugin snaps to the module's 0,
//! 2, 4, 6, 9, 12; 8 and 10 are both the 9 dB step; its figures white round it) and the grey disc inside its blue
//! ring the FREQ selector (seven positions, the blue figures printed round it). Two hit regions: the disc's box on
//! top, the knob's box (wider than the knob, so that its centre is on the wing, not under the disc) under it; the
//! first and last band a SHELF/PEAK switch; the 550A an FLTR (band-pass) lever;
//! the IN button (lit when the EQ is in the circuit). The 550A's shelf switches are white push buttons, the 550B's
//! mini toggles. No meter and no back: the module has neither.

use std::sync::LazyLock;

use crate::analogwidgets::{AnalogKnob, CONC_GAIN_CENTER, draw_toggle};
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
/// The concentric control's centre and the shelf switch, from the band's centre
const KNOB_DX: f32 = -22.0;
const MID_DX: f32 = 54.0;
/// The IN button's box sits this far below the knobs' line
const IN_DY: f32 = 8.0;
const TOGGLE: (f32, f32) = (20.0, 30.0);
const BUTTON: (f32, f32) = (24.0, 30.0);

/// A band: its name, frequency key and number of positions, gain key, shelf key
type Band = (&'static str, &'static str, f64, &'static str, Option<&'static str>);

const BANDS_A: [Band; 3] = [
    ("Low", "lowFrequency", 6.0, "lowGain", Some("lowShelf")),
    ("Mid", "midFrequency", 6.0, "midGain", None),
    ("High", "highFrequency", 6.0, "highGain", Some("highShelf")),
];
const BANDS_B: [Band; 4] = [
    ("Low", "lowFrequency", 6.0, "lowGain", Some("lowShelf")),
    ("Low-mid", "lowMidFrequency", 6.0, "lowMidGain", None),
    ("High-mid", "highMidFrequency", 6.0, "highMidGain", None),
    ("High", "highFrequency", 6.0, "highGain", Some("highShelf")),
];

/// The shelf lever of the 550B (a metal mini toggle): up is SHELF
fn draw_lever(c: &mut Canvas, on: bool) {
    draw_toggle(c, (TOGGLE.0 / 2.0, TOGGLE.1 / 2.0), on);
}

/// A white push button (cream, pushed in when `on`) at the box's `(cx, cy)`: a soft shadow under it, not a dark frame
fn white_button(c: &mut Canvas, cx: f32, cy: f32, size: f32, on: bool) {
    let h = size / 2.0;
    let r = size * 0.32;
    let dy = if on { 0.6 } else { 1.4 };
    c.fill_rrect(cx - h - 0.4, cy - h + dy, size + 0.8, size + 0.8, r + 0.4, &Paint::Solid(Rgba::alpha(0, 0, 0, 70)));
    let cap = if on { Rgba::rgb(210, 208, 200) } else { Rgba::rgb(242, 240, 232) };
    let (inset, press) = if on { (0.8, 0.8) } else { (0.0, 0.0) };
    c.fill_rrect(cx - h + inset, cy - h + inset + press, size - 2.0 * inset, size - 2.0 * inset, r, &Paint::Solid(cap));
    if !on {
        c.fill_rect(cx - h + 2.5, cy - h + 1.0, size - 5.0, 1.0, Rgba::alpha(255, 255, 255, 160));
    }
}

/// The 550A's LF / HF shelf push buttons: pushed in is SHELF, out is PEAK
fn draw_shelf_button(c: &mut Canvas, on: bool) {
    white_button(c, BUTTON.0 / 2.0, BUTTON.1 / 2.0, 16.0, on);
}

/// The IN push button, white, with its red LED above it (lit when the EQ is in the circuit)
fn draw_in(c: &mut Canvas, on: bool) {
    let (w, _) = BUTTON;
    white_button(c, w / 2.0, 19.0, 16.0, on);
    let (lamp, glow) = if on { (Rgba::rgb(240, 40, 30), 90) } else { (Rgba::rgb(96, 20, 18), 0) };
    if on {
        c.fill_circle(w / 2.0, 4.5, 4.2, &Paint::Solid(Rgba::alpha(255, 60, 40, glow)));
    }
    c.fill_circle(w / 2.0, 4.5, 2.2, &Paint::Solid(lamp));
}

/// The first band's left edge and the bands' width, the band-pass lever's x, the IN button's x
type Layout = (f32, f32, Option<f32>, f32);
const LAYOUT_A: Layout = (110.0, 160.0, Some(640.0), 700.0);
// the IN column is left of the right mounting hole (its lamp overlapped the hole at 738)
const LAYOUT_B: Layout = (100.0, 152.0, None, 716.0);

fn panel(id: &'static str, front: &'static Asset, layout: Layout, bands: &[Band]) -> PanelSpec {
    let (x0, bw, band_pass, in_x) = layout;
    let mut controls = Vec::new();
    for (i, (name, freq, _, gain, shelf)) in bands.iter().enumerate() {
        let c = x0 + i as f32 * bw + bw / 2.0;
        // the gain knob (outer part) first, the frequency disc (inner part) over it: the topmost control wins the click
        let kx = c + KNOB_DX;
        controls.push(knob(
            gain,
            kx - CONC_GAIN_CENTER.0,
            CY - CONC_GAIN_CENTER.1,
            KnobStyle::Analog(AnalogKnob::ApiConcGain),
            2.0,
            lm_port::intern(&format!("{name} gain")),
            lm_port::intern(&format!("{name} gain:")),
            "dB",
        ));
        let (fw, fh) = AnalogKnob::ApiConcFreq.size();
        controls.push(knob(
            freq,
            kx - fw / 2.0,
            CY - fh / 2.0,
            KnobStyle::Analog(AnalogKnob::ApiConcFreq),
            1.0,
            lm_port::intern(&format!("{name} frequency")),
            lm_port::intern(&format!("{name} frequency:")),
            "",
        ));
        if let Some(shelf) = shelf {
            let button = bands.len() == 3;
            let (w, h) = if button { BUTTON } else { TOGGLE };
            controls.push(toggle(
                Bind::Switch { param: shelf },
                shelf,
                c + MID_DX - w / 2.0,
                CY - h / 2.0,
                w,
                h,
                if button { draw_shelf_button } else { draw_lever },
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
        CY - BUTTON.1 / 2.0 + IN_DY,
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
