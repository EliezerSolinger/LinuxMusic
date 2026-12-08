//! Eq's rack face: an eight-band parametric equalizer of the early nineties, 2U. Deep teal anodized plate, cream
//! silk screen, silver flat encoders and amber lit push buttons, a blue LCD at the left with the response.
//!
//! The quick controls: each of the eight bands has its lit button, a frequency encoder and, under it, a gain encoder
//! (the two passes have the slope selector there instead); input and output encoders sit beside two LED columns.
//! The bandwidth and resonance of the bands are left to the full panel. The LCD draws the summed response of the
//! active bands from the parameters, with the input's and the output's spectra behind it when the live frame holds
//! them (and the band handles numbered 1 to 8); the LED columns read the frame's input and output peaks.

use std::f64::consts::{LN_2, PI};
use std::sync::LazyLock;

use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "eq";

const PLATE: u32 = 0x1c4745;
const INK: u32 = 0xe6efe6;
const DIM: u32 = 0x9ab8b0;
const AMBER: u32 = 0xffb020;
const KNOB: RackKnob = RackKnob::new(KnobKind::Encoder, 26, 0x9aa2a6, 0x14181a);
/// The frame's layout: where the spectra start and their length (the plugin's `FRAME_FLOATS` is 8 + 2 * 256)
const SPECTRUM_IN: usize = 8;
const BANDS_PER_SPECTRUM: usize = 256;
const FRAME_FLOATS: usize = 8 + 2 * BANDS_PER_SPECTRUM;
const SLOPES: &[&str] = &["12db", "24db", "48db"];

/// The display's window and the LED columns' window
const GLASS: (f32, f32, f32, f32) = (18.0, 34.0, 236.0, 82.0);
const BARS: (f32, f32, f32, f32) = (266.0, 34.0, 28.0, 82.0);
/// The level encoders' column, the grid's first column and its pitch
const LEVEL_X: f32 = 322.0;
const COL0: f32 = 372.0;
const PITCH: f32 = 51.0;
const BUTTON_Y: f32 = 21.0;
const ROW_F: f32 = 54.0;
const ROW_G: f32 = 102.0;

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    HighPass,
    LowShelf,
    Peak,
    HighShelf,
    LowPass,
}

/// A band: its name, switch, frequency, resonance (bandwidth for a peak), gain and slope keys, and its shape
struct Band {
    name: &'static str,
    active: &'static str,
    freq: &'static str,
    res: &'static str,
    gain: Option<&'static str>,
    slope: Option<&'static str>,
    shape: Shape,
}

const BANDS: [Band; 8] = [
    Band { name: "1 HI-PASS", active: "hpActive", freq: "hpFreq", res: "hpRes", gain: None, slope: Some("hpSlope"), shape: Shape::HighPass },
    Band { name: "2 LO SHELF", active: "lowShelfActive", freq: "lowShelfFreq", res: "lowShelfRes", gain: Some("lowShelfGain"), slope: None, shape: Shape::LowShelf },
    Band { name: "3 BELL", active: "peak1Active", freq: "peak1Freq", res: "peak1Bw", gain: Some("peak1Gain"), slope: None, shape: Shape::Peak },
    Band { name: "4 BELL", active: "peak2Active", freq: "peak2Freq", res: "peak2Bw", gain: Some("peak2Gain"), slope: None, shape: Shape::Peak },
    Band { name: "5 BELL", active: "peak3Active", freq: "peak3Freq", res: "peak3Bw", gain: Some("peak3Gain"), slope: None, shape: Shape::Peak },
    Band { name: "6 BELL", active: "peak4Active", freq: "peak4Freq", res: "peak4Bw", gain: Some("peak4Gain"), slope: None, shape: Shape::Peak },
    Band { name: "7 HI SHELF", active: "highShelfActive", freq: "highShelfFreq", res: "highShelfRes", gain: Some("highShelfGain"), slope: None, shape: Shape::HighShelf },
    Band { name: "8 LO-PASS", active: "lpActive", freq: "lpFreq", res: "lpRes", gain: None, slope: Some("lpSlope"), shape: Shape::LowPass },
];

fn col(k: usize) -> f32 {
    COL0 + PITCH * k as f32
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Anodized });
    // the maker and the model
    kit::text_bold(c, 18.0, 9.0, "QUELLIN", 12.0, INK, Align::Left);
    kit::rule(c, (100.0, 11.0), (100.0, 21.0), 0.8, DIM);
    kit::text_bold(c, 108.0, 9.0, "PQ-8", 12.0, AMBER, Align::Left);
    kit::text(c, 262.0, 8.0, "PARAMETRIC", 4.4, INK, Align::Right);
    kit::text(c, 262.0, 15.0, "EQUALIZER", 4.4, INK, Align::Right);
    kit::window(c, GLASS.0, GLASS.1, GLASS.2, GLASS.3, 2.0, 0x0a1230);
    kit::window(c, BARS.0, BARS.1, BARS.2, BARS.3, 2.0, 0x07100e);
    kit::text(c, GLASS.0 + 2.0, 122.0, "RESPONSE / SPECTRUM", 3.8, DIM, Align::Left);
    kit::text(c, BARS.0 + 7.5, 122.0, "IN", 3.8, INK, Align::Center);
    kit::text(c, BARS.0 + 21.5, 122.0, "OUT", 3.8, INK, Align::Center);
    // the level column
    let mid = LEVEL_X;
    kit::rule(c, (mid - 22.0, 5.2), (mid - 13.0, 5.2), 0.8, DIM);
    kit::rule(c, (mid + 13.0, 5.2), (mid + 22.0, 5.2), 0.8, DIM);
    kit::text(c, mid, 3.0, "LEVEL", 4.0, INK, Align::Center);
    for (y, name) in [(52.0, "INPUT"), (100.0, "OUTPUT")] {
        kit::scale(c, (mid, y), 17.0, 11, 1.6, INK);
        kit::text(c, mid, y + 20.0, name, 4.2, INK, Align::Center);
    }
    kit::rule(c, (342.0, 8.0), (342.0, 130.0), 0.6, 0x3c6a66);
    // the bands: names over their buttons, rings and legends round the encoders
    for (k, b) in BANDS.iter().enumerate() {
        let x = col(k);
        kit::text(c, x, 3.0, b.name, 4.0, INK, Align::Center);
        kit::scale(c, (x, ROW_F), 17.0, 11, 1.6, INK);
        kit::text(c, x, ROW_F + 20.0, "FREQ", 4.2, INK, Align::Center);
        if b.slope.is_some() {
            kit::scale(c, (x, ROW_G), 17.0, 3, 2.0, INK);
            kit::text(c, x - 13.0, ROW_G + 14.0, "12", 3.6, DIM, Align::Center);
            kit::text(c, x + 13.0, ROW_G + 14.0, "48", 3.6, DIM, Align::Center);
            kit::text(c, x, ROW_G + 20.0, "SLOPE", 4.2, INK, Align::Center);
        } else {
            kit::scale(c, (x, ROW_G), 17.0, 11, 1.6, INK);
            kit::text(c, x, ROW_G + 20.0, "GAIN", 4.2, INK, Align::Center);
        }
    }
    // a thin line between the two rows of encoders, and a serial plate
    kit::rule(c, (col(0) - 20.0, 79.0), (col(7) + 20.0, 79.0), 0.5, 0x3c6a66);
    kit::text(c, GLASS.0 + GLASS.2, 122.0, "SN 93-0218", 3.6, DIM, Align::Right);
    kit::screw(c, 9.0, 131.0, 1.5, 30.0);
    kit::screw(c, 751.0, 131.0, 1.5, 100.0);
}

/// One band's response in dB at `freq` (a biquad as the plugin's: RBJ shelves, peaks and passes)
fn band_db(cx: &SurfaceCx<'_>, b: &Band, freq: f64) -> f64 {
    let rate = cx.rate.max(8000.0);
    let (f0, res) = ((cx.param)(b.freq), (cx.param)(b.res).max(0.003));
    let gain = b.gain.map_or(0.0, |g| (cx.param)(g));
    let w0 = 2.0 * PI * f0 / rate;
    let (c, s) = (w0.cos(), w0.sin());
    let norm = |b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64| {
        let (b0, b1, b2, a1, a2) = (b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0);
        let w = (PI * freq / rate).sin();
        let phi = w * w * 4.0;
        let (bb, aa) = (b0 + b1 + b2, 1.0 + a1 + a2);
        10.0 * (bb * bb + (b0 * b2 * phi - (b1 * (b0 + b2) + 4.0 * b0 * b2)) * phi).max(1e-12).log10()
            - 10.0 * (aa * aa + (a2 * phi - (a1 * (1.0 + a2) + 4.0 * a2)) * phi).max(1e-12).log10()
    };
    match b.shape {
        Shape::Peak => {
            let a = 10f64.powf(gain / 40.0);
            let alpha = s * (LN_2 / 2.0 * res * w0 / s).sinh();
            norm(1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a)
        }
        Shape::HighShelf => {
            let a = 10f64.powf(gain / 40.0);
            let beta = a.sqrt() / res;
            norm(
                a * ((a + 1.0) + (a - 1.0) * c + beta * s),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                a * ((a + 1.0) + (a - 1.0) * c - beta * s),
                (a + 1.0) - (a - 1.0) * c + beta * s,
                2.0 * ((a - 1.0) - (a + 1.0) * c),
                (a + 1.0) - (a - 1.0) * c - beta * s,
            )
        }
        Shape::LowShelf => {
            let a = 10f64.powf(gain / 40.0);
            let beta = a.sqrt() / res;
            norm(
                a * ((a + 1.0) - (a - 1.0) * c + beta * s),
                2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                a * ((a + 1.0) - (a - 1.0) * c - beta * s),
                (a + 1.0) + (a - 1.0) * c + beta * s,
                -2.0 * ((a - 1.0) + (a + 1.0) * c),
                (a + 1.0) + (a - 1.0) * c - beta * s,
            )
        }
        Shape::HighPass | Shape::LowPass => {
            let alpha = s / (2.0 * res);
            let g = if b.shape == Shape::HighPass {
                norm((1.0 + c) * 0.5, -(1.0 + c), (1.0 + c) * 0.5, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
            } else {
                norm((1.0 - c) * 0.5, 1.0 - c, (1.0 - c) * 0.5, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
            };
            // a 24 dB/oct pass is two sections, a 48 dB/oct pass four
            match (cx.field)(b.slope.unwrap_or("")).as_text() {
                Some("24db") => g * 2.0,
                Some("48db") => g * 4.0,
                _ => g,
            }
        }
    }
}

/// The LCD: a graph of 20 Hz to 20 kHz across and +-18 dB high, the spectra, the summed response and the handles
fn draw_display(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let g = Glass::LcdBlue;
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, g);
    let (px, py, pw, ph) = (20.0, 4.0, cx.w - 26.0, cx.h - 16.0);
    let x_of = |f: f64| px + pw * ((f.log10() - 20f64.log10()) / (1000f64.log10())) as f32;
    let y_of = |db: f64| py + ph / 2.0 - (db.clamp(-24.0, 24.0) as f32) * ph / 36.0;
    let grid = Paint::Solid(Rgba::alpha(170, 190, 255, 60));
    // grid: decades and the 6 dB lines, 0 dB stronger
    for f in [30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 200.0, 300.0, 400.0, 500.0, 600.0, 700.0, 800.0, 900.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0, 9000.0] {
        c.line((x_of(f), py + ph - 1.5), (x_of(f), py + ph), 0.6, Cap::Flat, &grid);
    }
    for f in [100.0, 1000.0, 10_000.0] {
        c.line((x_of(f), py), (x_of(f), py + ph), 0.6, Cap::Flat, &grid);
    }
    for db in [-12.0, -6.0, 6.0, 12.0] {
        c.line((px, y_of(db)), (px + pw, y_of(db)), 0.5, Cap::Flat, &grid);
    }
    c.line((px, y_of(0.0)), (px + pw, y_of(0.0)), 0.9, Cap::Flat, &Paint::Solid(Rgba::alpha(170, 190, 255, 130)));
    for (db, s) in [(12.0, "+12"), (0.0, "0"), (-12.0, "-12")] {
        kit::lcd_text(c, px - 3.0, y_of(db) - 1.8, s, 3.6, g, Align::Right);
    }
    for (f, s) in [(100.0, "100"), (1000.0, "1K"), (10_000.0, "10K")] {
        kit::lcd_text(c, x_of(f), py + ph + 2.2, s, 3.6, g, Align::Center);
    }
    // the spectra: the input's dim, the output's lighter (the frame's NaN: that analyser is off)
    let (lo, hi, n) = (cx.live(4, 0.0), cx.live(5, 0.0), cx.live(6, 0.0) as usize);
    if cx.frame.len() >= FRAME_FLOATS && lo > 0.0 && hi > lo && n == BANDS_PER_SPECTRUM {
        let span = (f64::from(hi) / f64::from(lo)).ln();
        for (at, color) in [(SPECTRUM_IN, Rgba::alpha(120, 150, 255, 90)), (SPECTRUM_IN + BANDS_PER_SPECTRUM, Rgba::alpha(190, 235, 255, 110))] {
            for i in 0..pw as usize {
                let f = 20.0 * 1000f64.powf(i as f64 / f64::from(pw));
                let band = ((f / f64::from(lo)).ln() / span * n as f64).floor();
                if !(0.0..n as f64).contains(&band) {
                    continue;
                }
                let db = cx.frame[at + band as usize];
                if db.is_nan() {
                    break;
                }
                let h = (ph * (db + 90.0) / 90.0).clamp(0.0, ph);
                if h >= 1.0 {
                    c.fill_rect(px + i as f32, py + ph - h, 1.0, h, color);
                }
            }
        }
    }
    // the response: the sum of the active bands, a faint fill to the 0 dB line
    let on: Vec<&Band> = BANDS.iter().filter(|b| (cx.param)(b.active) >= 0.5).collect();
    if !on.is_empty() {
        let zero = y_of(0.0);
        let mut last: Option<(f32, f32)> = None;
        for i in 0..pw as usize {
            let f = 20.0 * 1000f64.powf(i as f64 / f64::from(pw));
            let db: f64 = on.iter().map(|b| band_db(cx, b, f)).sum();
            let p = (px + i as f32, y_of(db));
            c.fill_rect(p.0, p.1.min(zero), 1.0, (p.1 - zero).abs(), Rgba::alpha(255, 255, 255, 30));
            if let Some(l) = last {
                c.line(l, p, 1.4, Cap::Round, &Paint::Solid(Rgba::rgb(255, 255, 255)));
            }
            last = Some(p);
        }
    }
    // the handles: a filled dot with its number while the band is on, a hollow one while off
    for (k, b) in BANDS.iter().enumerate() {
        let x = x_of((cx.param)(b.freq).clamp(20.0, 20_000.0));
        let gain = b.gain.map_or(0.0, |gk| (cx.param)(gk));
        let y = y_of(gain);
        let lit = (cx.param)(b.active) >= 0.5;
        c.fill_circle(x, y, 2.6, &Paint::Solid(Rgba::rgb(14, 22, 70)));
        c.fill_circle(x, y, if lit { 1.9 } else { 1.0 }, &Paint::Solid(if lit { Rgba::rgb(255, 214, 90) } else { Rgba::alpha(200, 215, 255, 140) }));
        let label = (k + 1).to_string();
        let up = y > py + 9.0;
        kit::lcd_text(c, x, if up { y - 8.0 } else { y + 3.5 }, &label, 3.5, g, Align::Center);
    }
}

/// The input's and the output's peaks (the higher of the two sides), 48 dB of LEDs each
fn draw_bars(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for (k, first) in [0usize, 2].into_iter().enumerate() {
        let peak = kit::held(cx, first, 1.2).max(kit::held(cx, first + 1, 1.2));
        kit::led_bar(c, 2.5 + k as f32 * 14.5, 0.0, 7.0, cx.h, 18, kit::meter_level(peak, 48.0), 0.72, 0.92);
    }
}

fn reading(mut control: Control, fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = fields;
    }
    control
}

const READS: &[&str] = &[
    "hpActive", "hpFreq", "hpRes", "lowShelfActive", "lowShelfFreq", "lowShelfRes", "lowShelfGain", "peak1Active", "peak1Freq",
    "peak1Bw", "peak1Gain", "peak2Active", "peak2Freq", "peak2Bw", "peak2Gain", "peak3Active", "peak3Freq", "peak3Bw",
    "peak3Gain", "peak4Active", "peak4Freq", "peak4Bw", "peak4Gain", "highShelfActive", "highShelfFreq", "highShelfRes",
    "highShelfGain", "lpActive", "lpFreq", "lpRes",
];

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        reading(kit::live("response", GLASS.0, GLASS.1, GLASS.2, GLASS.3, READS, draw_display), &["hpSlope", "lpSlope"]),
        kit::live("bars", BARS.0 + 1.0, BARS.1 + 2.0, 26.0, BARS.3 - 4.0, &[], draw_bars),
        kit::knob("inputGain", LEVEL_X, 52.0, KNOB, 0.5, "Input gain", "dB"),
        kit::knob("outputGain", LEVEL_X, 100.0, KNOB, 0.5, "Output gain", "dB"),
    ];
    for (k, b) in BANDS.iter().enumerate() {
        let x = col(k);
        controls.push(kit::switch(b.active, x, BUTTON_Y, SwitchKind::LitButton, AMBER, "Band on"));
        controls.push(kit::knob(b.freq, x, ROW_F, KNOB, 1.0, "Frequency", "Hz").log());
        match (b.gain, b.slope) {
            (Some(g), _) => controls.push(kit::knob(g, x, ROW_G, KNOB, 0.25, "Gain", "dB")),
            (None, Some(s)) => controls.push(kit::knob(s, x, ROW_G, KNOB, 1.0, "Slope", "").choices(SLOPES)),
            _ => {}
        }
    }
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
