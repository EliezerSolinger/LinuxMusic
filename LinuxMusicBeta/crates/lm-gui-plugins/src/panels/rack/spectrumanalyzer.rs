//! Spectrum Analyzer's rack face: a laboratory audio spectrum analyzer of the late seventies, 3U. Beige enamel plate,
//! a big amber phosphor screen at the left with its graticule, black fluted knobs for the four display selectors
//! (frequency range, level range, FFT block, window) and square lit push buttons for the eight switches.
//!
//! All the parameters of the quick panel are on the face: the display selectors are knobs over the plugin's choice
//! fields, the switches are the buttons (the advanced knobs stay in the full panel). The screen reads the live frame:
//! the left (and, in stereo, the right) spectrum, the peak-hold or frozen-reference trace over it, and the waterfall
//! of the last spectra below when its button is on. Its graticule follows the range fields and the two log buttons.
//! With no frame the screen shows the graticule only.

use std::sync::LazyLock;

use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "spectrumanalyzer";

const INK: u32 = 0x2a2620;
const DIM: u32 = 0x6d6555;
const AMBER: u32 = 0xffa41e;
const KNOB: RackKnob = RackKnob::new(KnobKind::Fluted, 28, 0x1d1c1a, 0xf0e8d4);

// the frame of the plugin (`lm_plugins_effects::spectrum_analyzer`)
const SPEC_COLS: usize = 1024;
const WF_COLS: usize = 256;
const WF_ROWS: usize = 96;
const HEADER: usize = 8;

/// The screen's window
const SCREEN: (f32, f32, f32, f32) = (22.0, 40.0, 456.0, 142.0);
/// The right section's knobs and buttons
const KNOB_Y: f32 = 80.0;
const KNOB_X: [f32; 4] = [541.0, 599.0, 657.0, 715.0];
const BUTTON_X: [f32; 4] = [541.0, 599.0, 657.0, 715.0];
const ROW_A: f32 = 154.0;
const ROW_B: f32 = 187.0;

const FREQ_KEYS: [&str; 5] = ["full", "audible", "bass", "mids", "high"];
const AMP_KEYS: [&str; 4] = ["extended", "audible", "loud", "silent"];
const BLOCK_KEYS: [&str; 7] = ["256", "512", "1024", "2048", "4096", "8192", "16384"];
const WINDOW_KEYS: [&str; 4] = ["rectangular", "blackmanHarris", "hamming", "hanning"];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0xc9c2a6, finish: Finish::Enamel });
    // the maker's block
    kit::text_bold(c, 22.0, 13.0, "BRANT", 12.0, INK, Align::Left);
    kit::rule(c, (88.0, 13.0), (88.0, 29.0), 0.8, DIM);
    kit::text_bold(c, 97.0, 12.0, "SA-300", 7.5, INK, Align::Left);
    kit::text(c, 97.0, 22.0, "AUDIO SPECTRUM ANALYZER", 4.6, INK, Align::Left);
    // the screen in its bezel
    let (x, y, w, h) = SCREEN;
    kit::round_rect(c, x - 8.0, y - 8.0, w + 16.0, h + 16.0, 5.0, Rgba::hex(0x25221e));
    kit::round_rect(c, x - 6.0, y - 6.0, w + 12.0, h + 12.0, 4.0, Rgba::hex(0x14120f));
    kit::window(c, x, y, w, h, 3.0, 0x140a02);
    for (sx, sy, a) in [(x - 3.0, y - 3.0, 35.0), (x + w + 3.0, y - 3.0, 120.0), (x - 3.0, y + h + 3.0, 80.0), (x + w + 3.0, y + h + 3.0, 160.0)] {
        kit::screw(c, sx, sy, 1.5, a);
    }
    kit::text(c, x + w / 2.0, y + h + 10.0, "INPUT  A-B  FFT ANALYSIS  0-FS", 4.2, INK, Align::Center);
    // the right section
    kit::rule(c, (500.0, 14.0), (500.0, 196.0), 0.6, DIM);
    section(c, 514.0, 742.0, 38.0, "DISPLAY");
    let rings: [(f32, &[&str], &str); 4] = [
        (KNOB_X[0], &["FULL", "AUD", "BASS", "MID", "HIGH"], "RANGE"),
        (KNOB_X[1], &["EXT", "AUD", "LOUD", "LOW"], "LEVEL"),
        (KNOB_X[2], &["256", "2K", "16K"], "BLOCK"),
        (KNOB_X[3], &["RECT", "BH", "HAMM", "HANN"], "WINDOW"),
    ];
    for (x, labels, name) in rings {
        kit::scale(c, (x, KNOB_Y), 19.0, if name == "BLOCK" { 7 } else { labels.len() as u32 }, 2.4, INK);
        kit::scale_labels(c, (x, KNOB_Y), 28.0, labels, 3.6, INK);
        kit::text(c, x, KNOB_Y + 32.0, name, 4.6, INK, Align::Center);
    }
    section(c, 514.0, 742.0, 127.0, "FUNCTION");
    let a = ["PAUSE", "FREEZE REF", "PEAK HOLD", "AVERAGE"];
    let b = ["WATERFALL", "STEREO", "LOG FREQ", "LOG LEVEL"];
    for k in 0..4 {
        kit::text(c, BUTTON_X[k], ROW_A - 18.0, a[k], 4.0, INK, Align::Center);
        kit::text(c, BUTTON_X[k], ROW_B - 18.0, b[k], 4.0, INK, Align::Center);
    }
    // a serial plate
    kit::round_rect(c, 440.0, 12.0, 38.0, 20.0, 2.0, Rgba::hex(0x8e8a7c));
    kit::text(c, 459.0, 15.0, "SERIAL", 3.6, 0x1a1a1a, Align::Center);
    kit::text(c, 459.0, 22.0, "30417", 4.4, 0x1a1a1a, Align::Center);
    kit::vent(c, 514.0, 14.0, 90.0, 8.0, 12);
}

/// A group's name over a line
fn section(c: &mut Canvas, from: f32, to: f32, y: f32, name: &str) {
    let mid = (from + to) / 2.0;
    let half = kit::text_width(name, 4.6) / 2.0 + 6.0;
    kit::rule(c, (from, y), (mid - half, y), 0.8, INK);
    kit::rule(c, (mid + half, y), (to, y), 0.8, INK);
    kit::text(c, mid, y - 2.8, name, 4.6, INK, Align::Center);
}

/// A choice field's key
fn choice(cx: &SurfaceCx<'_>, field: &str) -> String {
    (cx.field)(field).as_text().unwrap_or("").to_owned()
}

/// The frequency range's ends in Hz (the full range starts at 0 on the linear axis)
fn freq_range(cx: &SurfaceCx<'_>, log: bool) -> (f32, f32) {
    let rate = Some(cx.live(1, 48_000.0)).filter(|r| *r >= 8_000.0).unwrap_or(48_000.0);
    let nyquist = rate / 2.0;
    match choice(cx, "freqRange").as_str() {
        "audible" => (20.0, 20_000.0),
        "bass" => (20.0, 300.0),
        "mids" => (200.0, 5_000.0),
        "high" => (4_000.0, 20_000.0),
        _ => (if log { 5.0 } else { 0.0 }, nyquist),
    }
}

/// The level range's ends in dB
fn amp_range(cx: &SurfaceCx<'_>) -> (f32, f32) {
    match choice(cx, "ampRange").as_str() {
        "extended" => (-80.0, 20.0),
        "loud" => (-30.0, 0.0),
        "silent" => (-60.0, -10.0),
        _ => (-50.0, 0.0),
    }
}

fn freq_label(f: f32) -> String {
    if f >= 1000.0 { format!("{}K", (f / 1000.0).round() as i32) } else { format!("{}", f.round() as i32) }
}

/// The share (0 to 1) of the screen's width at the frequency
fn freq_x(f: f32, (lo, hi): (f32, f32), log: bool) -> f32 {
    if log { (f.max(1.0).log10() - lo.max(1.0).log10()) / (hi.log10() - lo.max(1.0).log10()) } else { (f - lo) / (hi - lo) }
}

/// An amplitude's share (0 at the top) of the trace area's height
fn amp_y(amp: f32, (lo, hi): (f32, f32), log: bool) -> f32 {
    if log {
        let db = 10.0 * amp.max(f32::MIN_POSITIVE).log10();
        ((db - hi) / (lo - hi)).clamp(0.0, 1.0)
    } else {
        let top = 10f32.powf(hi / 10.0);
        ((amp - top) / (10f32.powf(lo / 10.0) - top)).clamp(0.0, 1.0)
    }
}

fn amber(a: f32) -> Rgba {
    Rgba { r: 1.0, g: 0.64, b: 0.12, a }
}

fn draw_screen(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Amber);
    let log_x = (cx.param)("logX") >= 0.5;
    let log_y = (cx.param)("logY") >= 0.5;
    let waterfall = (cx.param)("waterfall") >= 0.5;
    let stereo = (cx.param)("stereo") >= 0.5;
    let hold = (cx.param)("peakHold") >= 0.5;
    let frozen = (cx.param)("refFreeze") >= 0.5;
    let freqs = freq_range(cx, log_x);
    let amps = amp_range(cx);
    let (x0, x1) = (28.0, cx.w - 8.0);
    let (y0, bottom) = (8.0, cx.h - 15.0);
    let pw = x1 - x0;
    // the spectrum takes the upper part when the waterfall is under it
    let y1 = if waterfall { y0 + (bottom - y0) * 0.56 } else { bottom };
    let grid = amber(0.2);
    // the graticule: level lines every 10 dB, frequency lines on the decades (or evenly on the linear axis)
    let mut db = (amps.1 / 10.0).floor() * 10.0;
    while db >= amps.0 {
        let y = y0 + amp_y(10f32.powf(db / 10.0), amps, log_y) * (y1 - y0);
        c.fill_rect(x0, y, pw, 0.5, grid);
        kit::lcd_text(c, x0 - 3.0, y - 1.8, &format!("{}", db as i32), 3.6, Glass::Amber, Align::Right);
        db -= 10.0;
    }
    let marks: Vec<f32> = if log_x {
        let mut v = Vec::new();
        let mut d = 1.0f32;
        while d <= 100_000.0 {
            for m in [1.0, 2.0, 5.0] {
                let f = d * m;
                if f >= freqs.0.max(1.0) && f <= freqs.1 {
                    v.push(f);
                }
            }
            d *= 10.0;
        }
        v
    } else {
        (0..=4).map(|k| freqs.0 + (freqs.1 - freqs.0) * k as f32 / 4.0).collect()
    };
    for f in marks {
        let x = x0 + freq_x(f, freqs, log_x).clamp(0.0, 1.0) * pw;
        c.fill_rect(x, y0, 0.5, bottom - y0, grid);
        kit::lcd_text(c, x, bottom + 3.0, &freq_label(f), 3.6, Glass::Amber, Align::Center);
    }
    c.fill_rect(x0, y1, pw, 0.8, amber(0.5));
    // the setting's readout, top right
    let block = Some(choice(cx, "blockSize")).filter(|b| !b.is_empty()).unwrap_or_else(|| "2048".to_owned());
    let window = match choice(cx, "window").as_str() {
        "rectangular" => "RECT",
        "hamming" => "HAMM",
        "hanning" => "HANN",
        _ => "BH",
    };
    kit::lcd_text(c, cx.w - 12.0, 11.0, &format!("{} {}", block, window), 4.4, Glass::Amber, Align::Right);
    if frozen {
        kit::lcd_text(c, x0 + 6.0, 11.0, "REF", 4.4, Glass::Amber, Align::Left);
    }
    let frame = cx.frame;
    let series = |k: usize| -> &[f32] {
        // a frame shorter than the plugin's is not a spectrum: nothing is drawn
        if frame.len() < HEADER + 4 * SPEC_COLS {
            return &[];
        }
        let at = HEADER + k * SPEC_COLS;
        frame.get(at..(at + SPEC_COLS).min(frame.len())).unwrap_or(&[])
    };
    let trace = |c: &mut Canvas, data: &[f32], width: f32, color: Rgba, fill: bool| {
        if data.len() < 2 {
            return;
        }
        let n = pw as usize;
        let pts: Vec<(f32, f32)> = (0..n)
            .map(|px| {
                let a = px * data.len() / n;
                let b = (((px + 1) * data.len() / n).max(a + 1)).min(data.len());
                let v = data[a..b].iter().copied().filter(|v| v.is_finite()).fold(0.0f32, f32::max);
                (x0 + px as f32, y0 + amp_y(v, amps, log_y) * (y1 - y0))
            })
            .collect();
        if fill {
            let mut poly = pts.clone();
            poly.push((x1 - 1.0, y1));
            poly.push((x0, y1));
            c.fill_polygon(&poly, &Paint::Solid(Rgba { a: 0.16, ..color }));
        }
        for w in pts.windows(2) {
            c.line(w[0], w[1], width, Cap::Flat, &Paint::Solid(color));
        }
    };
    if stereo {
        trace(c, series(1), 0.9, Rgba { r: 1.0, g: 0.88, b: 0.55, a: 0.7 }, false);
    }
    trace(c, series(0), 1.1, amber(1.0), true);
    if hold || frozen {
        trace(c, series(2), 0.7, Rgba { r: 1.0, g: 0.95, b: 0.8, a: 0.75 }, false);
    }
    // the waterfall: the newest line on top, the level as the amber's brightness
    if waterfall {
        let at = HEADER + 4 * SPEC_COLS;
        let (wy, wh) = (y1 + 3.0, bottom - y1 - 3.0);
        let rows = (wh as usize).min(WF_ROWS);
        for r in 0..rows {
            let row = r * WF_ROWS / rows;
            let step = 2;
            for px in (0..pw as usize).step_by(step) {
                let i = at + row * WF_COLS + px * WF_COLS / pw as usize;
                let Some(v) = frame.get(i).copied().filter(|v| v.is_finite()) else { continue };
                let rgb = v as u32;
                let lum = ((rgb >> 16) & 255).max((rgb >> 8) & 255).max(rgb & 255) as f32 / 255.0;
                if lum > 0.04 {
                    c.fill_rect(x0 + px as f32, wy + r as f32 * wh / rows as f32, step as f32, wh / rows as f32 + 0.3, amber(lum.min(1.0) * 0.95));
                }
            }
        }
    }
}

/// A surface that also redraws when the choice fields change
fn reading(mut control: Control, reads: &'static [&'static str], fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.reads = reads;
        s.field_reads = fields;
    }
    control
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let (sx, sy, sw, sh) = SCREEN;
    let mut controls = vec![
        kit::backdrop(760.0, 210.0, draw_face),
        reading(
            kit::live("screen", sx, sy, sw, sh, &[], draw_screen),
            &["logX", "logY", "waterfall", "stereo", "peakHold", "refFreeze"],
            &["freqRange", "ampRange", "blockSize", "window"],
        ),
    ];
    controls.extend([
        kit::knob("freqRange", KNOB_X[0], KNOB_Y, KNOB, 1.0, "Frequency range", "").choices(&FREQ_KEYS),
        kit::knob("ampRange", KNOB_X[1], KNOB_Y, KNOB, 1.0, "Level range", "").choices(&AMP_KEYS),
        kit::knob("blockSize", KNOB_X[2], KNOB_Y, KNOB, 1.0, "FFT block", "").choices(&BLOCK_KEYS),
        kit::knob("window", KNOB_X[3], KNOB_Y, KNOB, 1.0, "Window", "").choices(&WINDOW_KEYS),
    ]);
    let a = [("pause", 0xff4030, "Pause"), ("refFreeze", AMBER, "Freeze reference"), ("peakHold", AMBER, "Peak hold"), ("smooth", AMBER, "Average")];
    let b = [("waterfall", AMBER, "Waterfall"), ("stereo", AMBER, "Stereo"), ("logX", AMBER, "Log frequency"), ("logY", AMBER, "Log level")];
    for k in 0..4 {
        controls.push(kit::switch(a[k].0, BUTTON_X[k], ROW_A, SwitchKind::LitButton, a[k].1, a[k].2));
        controls.push(kit::switch(b[k].0, BUTTON_X[k], ROW_B, SwitchKind::LitButton, b[k].1, b[k].2));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(3, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: 0xc9c2a6,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
