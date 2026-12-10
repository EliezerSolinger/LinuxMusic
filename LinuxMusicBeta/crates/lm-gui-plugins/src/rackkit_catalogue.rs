//! The kit's catalogue: pages that show every knob, fader, switch, indicator, display and plate finish of the
//! [`crate::rackkit`] at once, in several colors, to be looked at (the test `catalogue_pictures` saves them as PNG at
//! the rack's zoom, 0.7, and at 2x, `LM_RACK_FACES=<dir>`, else the temporary directory's `lm-rack-faces/`).
//!
//! The knobs, faders and switches on the pages are the kit's real controls (`kit::knob`, `kit::slider`,
//! `kit::switch`), placed on parameters that [`params`] gives their values; the indicators, displays and finishes
//! are drawn by the pages' backdrops with the kit's own functions.

use crate::rackkit::{
    self as kit, Align, Finish, Glass, HSliderCap, KnobKind, Plate, RackKnob, SliderCap, SliderSlot, SwitchKind,
};
use crate::raster::{Canvas, Rgba};
use crate::spec::{Control, PanelSpec, SurfaceCx};

/// A name for a parameter that carries its value: `k12v35` is the 12th control, at 35 % of its range
fn key(n: usize, percent: u32) -> &'static str {
    Box::leak(format!("k{n}v{percent}").into_boxed_str())
}

/// What the catalogue's parameters are: (value, minimum, maximum), the value read from the key's name
pub fn params(key: &str) -> (f64, f64, f64) {
    let percent = key.rsplit('v').next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(50.0);
    (percent / 100.0, 0.0, 1.0)
}

const DARK: u32 = 0x25272b;
const LIGHT: u32 = 0xd6d0be;
const DARK_INK: u32 = 0xc8cbd0;
const LIGHT_INK: u32 = 0x23211d;

/// A page: its size, backdrop and controls
fn page(w: f32, h: f32, draw: crate::spec::SurfDrawFn, controls: Vec<Control>) -> PanelSpec {
    let mut all = vec![kit::backdrop(w, h, draw)];
    all.extend(controls);
    PanelSpec {
        plugin: "catalogue",
        size: (w, h),
        background: None,
        view_backgrounds: &[],
        fill: DARK,
        controls: all,
        labels: vec![],
        file_drop: None,
    }
}

// ---- the knobs' page -------------------------------------------------------------------------------------------

/// Each knob kind with its name and four (body, mark) colorings
#[allow(clippy::type_complexity)]
fn kinds() -> Vec<(KnobKind, &'static str, [(u32, u32); 4])> {
    let std4 = [(0x24262a, 0xece8dc), (0xd9d4c4, 0x1a1a1a), (0x9c2c24, 0xf4efe4), (0x2d5a8a, 0xffffff)];
    vec![
        (KnobKind::Pointer, "POINTER", std4),
        (
            KnobKind::Fluted,
            "FLUTED",
            [(0xb9bcc0, 0x1a1a1a), (0x8d9196, 0xf2f0e8), (0xc9a24a, 0x1a1a1a), (0x30333a, 0xe8e4d8)],
        ),
        (KnobKind::Skirted, "SKIRTED", std4),
        (
            KnobKind::Capped,
            "CAPPED",
            [(0xc4322b, 0xf2efe6), (0x2d6fb3, 0xf2efe6), (0xe0b030, 0x1a1a1a), (0x3e9a5a, 0xf2efe6)],
        ),
        (
            KnobKind::Encoder,
            "ENCODER",
            [(0x2c2e33, 0xff4a30), (0x5a5e66, 0xf2f2f0), (0xc9ccd0, 0x202020), (0x1a3a66, 0x60d0ff)],
        ),
        (
            KnobKind::Dial,
            "DIAL",
            [(0x2a1a12, 0xf0e8d0), (0xd8cdae, 0x2a1a12), (0x23262a, 0xe8e8e0), (0x6a1e1a, 0xf0e8d0)],
        ),
        (KnobKind::Ribbed, "RIBBED", std4),
        (KnobKind::ChickenHead, "CHICKEN HEAD", std4),
        (
            KnobKind::Bakelite,
            "BAKELITE 60S",
            [(0x3a2418, 0xc9a24a), (0x2a2420, 0xcfd2d6), (0x6a2a1c, 0xd8b45a), (0x1c1a18, 0xb98a3a)],
        ),
        (
            KnobKind::ConsoleCap,
            "CONSOLE CAP 70S",
            [(0xc4322b, 0xf4f0e6), (0x2d6fb3, 0xf4f0e6), (0xd6d0c0, 0x2a2a2a), (0x3e9a5a, 0xf4f0e6)],
        ),
        (
            KnobKind::Knurled,
            "KNURLED 70S",
            [(0xc2c5c9, 0x14141a), (0x9a9ea4, 0x14141a), (0xb8a070, 0x14141a), (0x4a4e56, 0xf0f0ea)],
        ),
        (
            KnobKind::SoftTouch,
            "SOFT TOUCH 80S",
            [(0x2e3034, 0xe8e8e0), (0x4a5a74, 0xf4f4f0), (0x7a2a2c, 0xf4f4f0), (0x8a8e92, 0x202226)],
        ),
        (
            KnobKind::RackCap,
            "RACK CAP 90S",
            [(0x7a7e86, 0xf4f4f4), (0xa8acb2, 0x16181c), (0x44484e, 0xffd24a), (0x3a4a66, 0xe8f0ff)],
        ),
        (
            KnobKind::TubeSkirt,
            "TUBE SKIRT 50S",
            [(0x161412, 0xf0ece0), (0x2a1c14, 0xf4e8c4), (0x1a1a1c, 0xe4e0d4), (0x3a3028, 0xffffff)],
        ),
        (
            KnobKind::Jog,
            "JOG WHEEL 90S",
            [(0x3c4046, 0x40e0ff), (0x24262a, 0xff5a3c), (0x6a5a40, 0xffd060), (0x2a3a52, 0x60ff90)],
        ),
        (
            KnobKind::Collet,
            "COLLET 70S",
            [(0xc4322b, 0xf4f0e6), (0x2d6fb3, 0xf4f0e6), (0xe0b030, 0xf4f0e6), (0x3e9a5a, 0xf4f0e6)],
        ),
        (
            KnobKind::Stepped,
            "STEPPED",
            [(0x1c1d20, 0xe8e4d8), (0x33363c, 0xe8e4d8), (0xc9ccd0, 0x1c1d20), (0x7a2a2c, 0xe8e4d8)],
        ),
    ]
}

const ROW: f32 = 74.0;
const KNOBS_W: f32 = 1120.0;
const KNOBS_TOP: f32 = 34.0;

fn draw_knobs_page(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w / 2.0, cx.h, Plate { color: DARK, finish: Finish::Anodized });
    let mut right = Canvas::new(cx.w / 2.0, cx.h, c.scale);
    kit::plate(&mut right, cx.w / 2.0, cx.h, Plate { color: LIGHT, finish: Finish::Enamel });
    c.composite(&right, cx.w / 2.0, 0.0);
    kit::text_bold(c, 14.0, 10.0, "KNOBS: LEFT ON DARK, RIGHT ON LIGHT", 11.0, DARK_INK, Align::Left);
    let per = kinds().len().div_ceil(2);
    for (i, (_, name, _)) in kinds().iter().enumerate() {
        let (col, row) = (i / per, i % per);
        let ink = if col == 0 { DARK_INK } else { LIGHT_INK };
        let x = col as f32 * cx.w / 2.0;
        kit::text(c, x + 14.0, KNOBS_TOP + row as f32 * ROW + ROW / 2.0 - 3.0, name, 5.0, ink, Align::Left);
    }
}

fn knobs_page() -> PanelSpec {
    let mut controls = Vec::new();
    let per = kinds().len().div_ceil(2);
    let mut n = 0;
    for (i, (kind, _, colors)) in kinds().into_iter().enumerate() {
        let (col, row) = (i / per, i % per);
        let (x0, y) = (col as f32 * KNOBS_W / 2.0 + 150.0, KNOBS_TOP + row as f32 * ROW + ROW / 2.0);
        for (j, (body, mark)) in colors.into_iter().enumerate() {
            let pct = [15, 50, 85, 30][j];
            let d = if kind == KnobKind::Jog { 52 } else { 44 };
            let mut k = RackKnob::new(kind, d, body, mark);
            if kind == KnobKind::Stepped {
                k = k.steps(6);
            }
            controls.push(kit::knob(key(n, pct), x0 + j as f32 * 76.0, y, k, 0.01, "Knob", ""));
            n += 1;
        }
        // a small one of the first coloring, and a very small one
        let (body, mark) = colors[0];
        for (j, d) in [26u8, 18].into_iter().enumerate() {
            let mut k = RackKnob::new(kind, d, body, mark);
            if kind == KnobKind::Stepped {
                k = k.steps(5);
            }
            controls.push(kit::knob(key(n, 70), x0 + 4.0 * 76.0 + 6.0 + j as f32 * 40.0, y, k, 0.01, "Knob", ""));
            n += 1;
        }
    }
    page(KNOBS_W, KNOBS_TOP + per as f32 * ROW + 6.0, draw_knobs_page, controls)
}

// ---- the faders' page ------------------------------------------------------------------------------------------

const FADERS_W: f32 = 1120.0;
const FADERS_H: f32 = 640.0;
const CAPS: [(SliderCap, &str, [u32; 2]); 6] = [
    (SliderCap::Bar, "BAR", [0xc9ccd0, 0xc4322b]),
    (SliderCap::Ridged, "RIDGED", [0x2a2b2e, 0xb9bcc0]),
    (SliderCap::Console, "CONSOLE 70S", [0xc4322b, 0x2d6fb3]),
    (SliderCap::FlatAlu, "FLAT ALU 80S", [0xb9bcc0, 0x8a8e94]),
    (SliderCap::Tall, "TALL 90S", [0x8e9196, 0x5a5e66]),
    (SliderCap::Mini, "MINI GRAPHIC", [0x161618, 0x3a3d44]),
];
const SLOTS: [(SliderSlot, &str); 4] = [
    (SliderSlot::Plain, "PLAIN"),
    (SliderSlot::Scaled, "SCALED"),
    (SliderSlot::Recessed, "RECESSED"),
    (SliderSlot::Lit, "LIT"),
];
const FADER_H: f32 = 104.0;
const FADER_W: f32 = 34.0;

fn draw_faders_page(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x2c2e33, finish: Finish::Anodized });
    kit::text_bold(c, 14.0, 10.0, "FADERS: CAPS ACROSS, SLOTS DOWN, TWO COLORS EACH", 11.0, DARK_INK, Align::Left);
    for (ci, (_, name, _)) in CAPS.iter().enumerate() {
        kit::text(c, 120.0 + ci as f32 * 165.0, 30.0, name, 4.6, DARK_INK, Align::Left);
    }
    for (si, (_, name)) in SLOTS.iter().enumerate() {
        kit::text(c, 14.0, 52.0 + si as f32 * 132.0 + FADER_H / 2.0 - 3.0, name, 5.0, DARK_INK, Align::Left);
    }
    kit::text(c, 14.0, 548.0, "HORIZONTAL: CROSSFADER, PAN", 5.0, DARK_INK, Align::Left);
}

fn faders_page() -> PanelSpec {
    let mut controls = Vec::new();
    let mut n = 0;
    for (si, (slot, _)) in SLOTS.iter().enumerate() {
        for (ci, (cap, _, colors)) in CAPS.iter().enumerate() {
            for (j, color) in colors.iter().enumerate() {
                let x = 120.0 + ci as f32 * 165.0 + j as f32 * 60.0;
                controls.push(kit::slider_styled(
                    key(n, [30, 72][j]),
                    x,
                    44.0 + si as f32 * 132.0,
                    FADER_W,
                    FADER_H,
                    *cap,
                    *slot,
                    *color,
                    "Fader",
                ));
                n += 1;
            }
        }
    }
    // the horizontal ones: a crossfader and a pan slider in each slot
    for (si, (slot, _)) in SLOTS.iter().enumerate() {
        controls.push(kit::hslider(
            key(n, 30),
            40.0 + si as f32 * 270.0,
            568.0,
            130.0,
            22.0,
            HSliderCap::Crossfader,
            *slot,
            0x1c1d20,
            "Cross",
        ));
        n += 1;
        controls.push(kit::hslider(
            key(n, 62),
            40.0 + si as f32 * 270.0 + 150.0,
            568.0,
            100.0,
            22.0,
            HSliderCap::Pan,
            *slot,
            0x3a3d44,
            "Pan",
        ));
        n += 1;
    }
    page(FADERS_W, FADERS_H, draw_faders_page, controls)
}

// ---- the switches' and indicators' page ------------------------------------------------------------------------

const SWITCHES_W: f32 = 1120.0;
const SWITCHES_H: f32 = 560.0;

const SWITCH_KINDS: [(SwitchKind, &str); 8] = [
    (SwitchKind::Lever, "LEVER"),
    (SwitchKind::Rocker, "ROCKER"),
    (SwitchKind::LitButton, "LIT BUTTON"),
    (SwitchKind::Slide, "SLIDE"),
    (SwitchKind::LedButton, "LED BUTTON"),
    (SwitchKind::BatToggle, "BAT TOGGLE 60S"),
    (SwitchKind::SquareButton, "SQUARE BUTTON 80S"),
    (SwitchKind::Selector, "SELECTOR"),
];

fn draw_switches_page(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x34363b, finish: Finish::Brushed });
    kit::text_bold(c, 14.0, 10.0, "SWITCHES, INDICATORS AND DISPLAYS", 11.0, DARK_INK, Align::Left);
    for (i, (_, name)) in SWITCH_KINDS.iter().enumerate() {
        kit::text(c, 24.0 + i as f32 * 136.0, 34.0, name, 4.2, DARK_INK, Align::Left);
    }
    kit::text(c, 24.0, 160.0, "LAMPS, OFF AND ON: LED, JEWEL, NEON, PANEL LAMP, PEAK PAIR", 4.6, DARK_INK, Align::Left);
    // lamps in a row, off then lit
    let colors = [0xff3a2c, 0x30e070, 0xffc828];
    let mut x = 40.0;
    for level in [0.0f32, 1.0] {
        for color in colors {
            kit::led(c, x, 190.0, 4.0, color, level);
            kit::jewel(c, x, 222.0, 5.0, color, level);
            kit::panel_lamp(c, x, 258.0, 6.0, color, level);
            x += 34.0;
        }
        x += 14.0;
    }
    for (i, level) in [0.0f32, 1.0].into_iter().enumerate() {
        kit::neon(c, 330.0 + i as f32 * 40.0, 190.0, 6.0, level);
        kit::neon(c, 330.0 + i as f32 * 40.0, 232.0, 9.0, level);
    }
    for (i, (sig, peak)) in [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0)].into_iter().enumerate() {
        kit::peak_pair(c, 440.0 + i as f32 * 60.0, 190.0, 3.4, sig, peak);
    }
    kit::text(c, 24.0, 286.0, "ROUND NEEDLE METERS", 4.6, DARK_INK, Align::Left);
    for (i, (paper, defl, lamp)) in
        [(0xe8dcb4u32, 0.2f32, 1.0f32), (0xf2f0e6, 0.6, 0.0), (0xf0c850, 0.9, 1.0)].into_iter().enumerate()
    {
        kit::needle_meter(c, 60.0 + i as f32 * 100.0, 346.0, 34.0, defl, paper, "LEVEL", lamp);
    }
    for (i, (paper, defl)) in [(0xe8dcb4u32, 0.5f32), (0xd8d8d0, 0.8)].into_iter().enumerate() {
        kit::needle_meter(c, 380.0 + i as f32 * 60.0, 330.0, 20.0, defl, paper, "", 1.0);
        kit::needle_meter(c, 380.0 + i as f32 * 60.0, 384.0, 14.0, defl, paper, "", 0.0);
    }
    // the digital displays
    kit::text(c, 600.0, 160.0, "NIXIE", 4.6, DARK_INK, Align::Left);
    kit::window(c, 596.0, 176.0, 176.0, 62.0, 3.0, 0x0a0706);
    kit::nixie(c, 606.0, 184.0, 46.0, "1250.7");
    kit::window(c, 800.0, 176.0, 150.0, 40.0, 3.0, 0x0a0706);
    kit::nixie(c, 808.0, 182.0, 28.0, "440.5");
    kit::text(c, 600.0, 262.0, "DOT MATRIX LCD", 4.6, DARK_INK, Align::Left);
    for (i, (g, s)) in [
        (Glass::LcdGreen, "DELAY 250 MS"),
        (Glass::LcdBlue, "FEEDBACK 35%"),
        (Glass::Vfd, "MIX DRY-WET"),
        (Glass::Amber, "PRESET 12 A"),
    ]
    .into_iter()
    .enumerate()
    {
        let (x, y) = (600.0 + (i % 2) as f32 * 260.0, 276.0 + (i / 2) as f32 * 64.0);
        kit::window(c, x - 4.0, y - 4.0, 12.0 * 6.0 * 3.0 + 16.0, 56.0, 3.0, 0x080808);
        kit::glass(c, x, y, 12.0 * 6.0 * 3.0 + 8.0, 48.0, g);
        kit::dot_matrix(c, x + 6.0, y + 7.0, s, 3.0, g);
    }
    kit::text(c, 24.0, 420.0, "SEVEN SEGMENT FOR COMPANY", 4.6, DARK_INK, Align::Left);
    kit::window(c, 20.0, 434.0, 170.0, 56.0, 3.0, 0x0a0000);
    kit::glass(c, 24.0, 438.0, 162.0, 48.0, Glass::LedRed);
    kit::seg7(c, 180.0, 444.0, "120.5", 34.0, Glass::LedRed);
}

fn switches_page() -> PanelSpec {
    let mut controls = Vec::new();
    let mut n = 0;
    for (i, (kind, _)) in SWITCH_KINDS.iter().enumerate() {
        for (j, (color, pct)) in
            [(0xff4a30u32, 10u32), (0xff4a30, 90), (0x40e070, 90), (0xffc828, 90)].into_iter().enumerate()
        {
            let (w, h) = kind.size();
            let x = 24.0 + i as f32 * 136.0 + w / 2.0 + (j % 2) as f32 * 50.0;
            let y = 54.0 + h / 2.0 + (j / 2) as f32 * 46.0;
            controls.push(kit::switch(key(n, pct), x, y, *kind, color, "Switch"));
            n += 1;
        }
    }
    page(SWITCHES_W, SWITCHES_H, draw_switches_page, controls)
}

// ---- the plates' page ------------------------------------------------------------------------------------------

const PLATES_W: f32 = 1120.0;
const PLATES_H: f32 = 680.0;

const FINISHES: [(Finish, &str); 8] = [
    (Finish::Brushed, "BRUSHED"),
    (Finish::Anodized, "ANODIZED"),
    (Finish::Enamel, "ENAMEL"),
    (Finish::Hammertone, "HAMMERTONE"),
    (Finish::Wrinkle, "WRINKLE"),
    (Finish::Tolex, "TOLEX"),
    (Finish::WoodCheeks, "WOOD CHEEKS"),
    (Finish::DiamondPlate, "DIAMOND PLATE"),
];

fn draw_plates_page(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x303236, finish: Finish::Anodized });
    kit::text_bold(c, 14.0, 10.0, "PLATE FINISHES, THREE COLORS EACH", 11.0, DARK_INK, Align::Left);
    let sets: [[u32; 3]; 8] = [
        [0xb9bcc0, 0xc9a24a, 0x5a5e66],
        [0x1c1d20, 0x24384e, 0x6a2a52],
        [0xe2d8b8, 0x6e1c22, 0x2e6a52],
        [0x4a6a82, 0x7a8a5a, 0xa8784a],
        [0x2a2a2c, 0x5a3a2a, 0x2a4a3a],
        [0xa4a8ac, 0x1e1e20, 0x5c4a3a],
        [0x30323a, 0xb9bcc0, 0xd8d0b0],
        [0xaeb2b6, 0x6a6e74, 0x8a7a52],
    ];
    for (i, (finish, name)) in FINISHES.iter().enumerate() {
        kit::text(c, 14.0, 36.0 + i as f32 * 74.0, name, 4.6, DARK_INK, Align::Left);
        for (j, color) in sets[i].into_iter().enumerate() {
            let mut swatch = Canvas::new(300.0, 56.0, c.scale);
            kit::plate(&mut swatch, 300.0, 56.0, Plate { color, finish: *finish });
            c.composite(&swatch, 130.0 + j as f32 * 316.0, 30.0 + i as f32 * 74.0);
        }
    }
    // the strips and the stripe
    kit::text(c, 14.0, 630.0, "STRIPES", 4.6, DARK_INK, Align::Left);
    let mut x = 130.0;
    for (color, pins) in [(0xc4322b, 0), (0xe0b030, 1), (0x2d6fb3, 2), (0xf2efe6, 1)] {
        let mut band = Canvas::new(120.0, 34.0, c.scale);
        kit::plate(&mut band, 120.0, 34.0, Plate { color: 0x24262a, finish: Finish::Anodized });
        kit::stripe(&mut band, 0.0, 12.0, 120.0, 8.0, color, pins);
        c.composite(&band, x, 622.0);
        x += 130.0;
    }
    kit::text(c, 660.0, 630.0, "TOLEX STRIP", 4.6, DARK_INK, Align::Left);
    let mut strip = Canvas::new(300.0, 34.0, c.scale);
    kit::tolex_strip(&mut strip, 0.0, 0.0, 300.0, 34.0, 0x9a9ea2);
    c.composite(&strip, 780.0, 622.0);
}

fn plates_page() -> PanelSpec {
    page(PLATES_W, PLATES_H, draw_plates_page, vec![])
}

// ---- the pedals' page ------------------------------------------------------------------------------------------

const PEDALS_W: f32 = 1120.0;
const PEDALS_H: f32 = 636.0;

/// The page's ten pedals, five to a row (neighbours in a row are a chain: each one's input cable meets the next's
/// output): (the pedal, its x, its y)
static PEDALS: std::sync::LazyLock<Vec<(kit::Pedal, f32, f32)>> = std::sync::LazyLock::new(|| {
    use kit::{PedalFinish as F, PedalKind as K, PedalKnob, PedalSwitch};
    let counter = std::cell::Cell::new(0usize);
    let knobs = |names: &[&'static str]| -> &'static [PedalKnob] {
        let list: Vec<PedalKnob> = names
            .iter()
            .map(|name| {
                counter.set(counter.get() + 1);
                let n = counter.get();
                PedalKnob::new(key(n + 100, 20 + (n as u32 * 17) % 70), name, 0.01)
            })
            .collect();
        Box::leak(list.into_boxed_slice())
    };
    let switches = |names: &[&'static str]| -> &'static [PedalSwitch] {
        let list: Vec<PedalSwitch> = names
            .iter()
            .map(|name| {
                counter.set(counter.get() + 1);
                let n = counter.get();
                PedalSwitch { param: key(n + 100, if n % 2 == 0 { 100 } else { 0 }), name }
            })
            .collect();
        Box::leak(list.into_boxed_slice())
    };
    let black = 0x151517;
    let cream = 0xd9d0b8;
    let list = vec![
        kit::Pedal::new(K::Standard, F::Powder(0x2f9a52), "TUBE DRIVER")
            .sub("OVERDRIVE")
            .knobs(KnobKind::Davies, black, 0xf2f0e8, knobs(&["Drive", "Tone", "Level"])),
        kit::Pedal::new(K::Small, F::Hammertone(0x2c5f9e), "BLUE ROOM")
            .sub("REVERB")
            .knobs(KnobKind::Davies, cream, 0x1a1a1a, knobs(&["Mix", "Decay"]))
            .switches(switches(&["Hi"])),
        kit::Pedal::new(K::Mini, F::Sparkle(0xa82424), "FUZZ")
            .sub("MINI")
            .knobs(KnobKind::WhiteLine, black, 0xf4f2ea, knobs(&["Fuzz", "Vol"])),
        kit::Pedal::new(K::Wide, F::Brushed, "BIG SUSTAIN")
            .sub("SUSTAINER")
            .ink(0x1d1d1f)
            .knobs(KnobKind::WhiteLine, black, 0xf4f2ea, knobs(&["Vol", "Tone", "Sustain"]))
            .switches(switches(&["Bass", "Mid"])),
        kit::Pedal::new(K::Compact, F::Powder(0xe3bd22), "COMPACT OD")
            .sub("OVERDRIVE")
            .ink(0x1b1b1d)
            .led(0x30e060)
            .knobs(KnobKind::SilverRing, black, 0xf4f2ea, knobs(&["Tone", "Level", "Gain"])),
        kit::Pedal::new(K::Standard, F::Sparkle(0x5b2a8e), "PURPLE FLAKE")
            .sub("MODULATION")
            .led(0x3a8cff)
            .knobs(KnobKind::Davies, black, 0xf2f0e8, knobs(&["Rate", "Depth", "Mix", "Tone"])),
        kit::Pedal::new(K::Small, F::Powder(0xe6dec6), "VINTAGE BOOST")
            .sub("CLEAN BOOST")
            .ink(0x222222)
            .knobs(KnobKind::Knurled, 0xaeb2b6, 0x151515, knobs(&["Boost"])),
        kit::Pedal::new(K::Compact, F::Powder(0x1f2023), "DARK COMP")
            .sub("COMPRESSOR")
            .knobs(KnobKind::SilverRing, black, 0xf4f2ea, knobs(&["Level", "Sens"])),
        kit::Pedal::new(K::Mini, F::Hammertone(0x8d959b), "MICRO ECHO")
            .sub("DELAY")
            .ink(0x18181a)
            .led(0x30e060)
            .knobs(KnobKind::WhiteLine, black, 0xf4f2ea, knobs(&["Time", "Fdbk"]))
            .switches(switches(&["Mod"])),
        kit::Pedal::new(K::Standard, F::Hammertone(0xb8431f), "HOT STAGE")
            .sub("DISTORTION")
            .knobs(KnobKind::Davies, black, 0xf2f0e8, knobs(&["Dist", "Level"]))
            .switches(switches(&["Clip", "Bright"])),
    ];
    list.into_iter()
        .enumerate()
        .map(|(i, p)| (p, (i % 5) as f32 * 190.0, 24.0 + (i / 5) as f32 * 302.0))
        .collect()
});

fn draw_pedals_page(c: &mut Canvas, _cx: &SurfaceCx<'_>) {
    let kinds = ["STANDARD", "SMALL", "MINI", "WIDE", "COMPACT", "STANDARD", "SMALL", "COMPACT", "MINI", "STANDARD"];
    let finishes = [
        "POWDER COAT",
        "HAMMERTONE",
        "SPARKLE",
        "BRUSHED ALUMINIUM",
        "POWDER COAT",
        "SPARKLE",
        "POWDER COAT",
        "POWDER COAT",
        "HAMMERTONE",
        "HAMMERTONE",
    ];
    for (i, (pedal, x, y)) in PEDALS.iter().enumerate() {
        let mut tray = Canvas::new(kit::PEDAL_SIZE.0, kit::PEDAL_SIZE.1, c.scale);
        pedal.draw(&mut tray);
        c.composite(&tray, *x, *y);
        kit::text(c, x + 8.0, y + 284.0, &format!("{} / {}", kinds[i], finishes[i]), 4.4, DARK_INK, Align::Left);
    }
    kit::text(c, 972.0, 40.0, "PEDAL FORMAT", 5.0, DARK_INK, Align::Left);
    for (i, line) in [
        "ONE RACK COLUMN WIDE,",
        "FOUR RACK UNITS HIGH",
        "190 X 280 PX",
        "",
        "INPUT ON THE RIGHT,",
        "OUTPUT ON THE LEFT:",
        "THE CABLES MEET",
        "BETWEEN NEIGHBOURS",
        "",
        "THE FOOTSWITCH IS",
        "THE UNIT'S BYPASS",
    ]
    .iter()
    .enumerate()
    {
        kit::text(c, 972.0, 60.0 + i as f32 * 9.0, line, 3.8, DARK_INK, Align::Left);
    }
}

fn pedals_page() -> PanelSpec {
    let controls = PEDALS.iter().flat_map(|(p, x, y)| p.controls(*x, *y)).collect();
    page(PEDALS_W, PEDALS_H, draw_pedals_page, controls)
}

// ---- the instruments' page (the drawing kit of `rackkit_instruments`) -----------------------------------------------

fn draw_instruments_page(c: &mut Canvas, _cx: &SurfaceCx<'_>) {
    crate::rackkit_instruments::catalogue_page(c);
}

fn instruments_page() -> PanelSpec {
    let (w, h) = crate::rackkit_instruments::CATALOGUE_SIZE;
    page(w, h, draw_instruments_page, vec![])
}

// ---- the whole catalogue ---------------------------------------------------------------------------------------

/// The catalogue's pages: (their name, the page)
pub fn pages() -> Vec<(&'static str, PanelSpec)> {
    vec![
        ("knobs", knobs_page()),
        ("faders", faders_page()),
        ("switches", switches_page()),
        ("plates", plates_page()),
        ("pedals", pedals_page()),
        ("instruments", instruments_page()),
    ]
}

/// A page drawn at `scale` device pixels per pixel
pub fn picture(spec: &PanelSpec, scale: f32) -> Canvas {
    kit::preview(spec, &|k| params(k), &[], scale)
}

/// Saves every page, and all of them in one picture (`catalogue.png`), at the rack's zoom (0.7) and at 2x, in `dir`
/// (`<name>-<scale>.png`). The paths written
pub fn save_pictures(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut written = Vec::new();
    let pages = pages();
    for (zoom, tag) in [(0.7f32, "0.7x"), (2.0, "2x")] {
        let mut all = Canvas::new(1120.0, pages.iter().map(|(_, p)| p.size.1).sum(), zoom);
        all.fill_rect(0.0, 0.0, 1120.0, 4000.0, Rgba::hex(DARK));
        let mut y = 0.0;
        for (name, spec) in &pages {
            let pic = picture(spec, zoom);
            let path = dir.join(format!("catalogue-{name}-{tag}.png"));
            pic.save_png(&path.to_string_lossy());
            written.push(path);
            all.composite(&pic, 0.0, y);
            y += spec.size.1;
        }
        let path = dir.join(format!("catalogue-{tag}.png"));
        all.save_png(&path.to_string_lossy());
        written.push(path);
    }
    written
}

#[cfg(test)]
mod tests {
    #[test]
    fn catalogue_pictures() {
        let dir = std::env::var("LM_RACK_FACES")
            .map_or_else(|_| std::env::temp_dir().join("lm-rack-faces"), std::path::PathBuf::from);
        std::fs::create_dir_all(&dir).unwrap();
        let written = super::save_pictures(&dir);
        assert_eq!(written.len(), 14);
        // every control of every page is inside its page and on a parameter the page names
        for (name, page) in super::pages() {
            for control in &page.controls {
                let (w, h) = control.size();
                assert!(
                    control.x >= 0.0
                        && control.y >= 0.0
                        && control.x + w <= page.size.0 + 0.01
                        && control.y + h <= page.size.1 + 0.01,
                    "{name}: {:?} is off the page",
                    control.id
                );
            }
        }
    }
}
