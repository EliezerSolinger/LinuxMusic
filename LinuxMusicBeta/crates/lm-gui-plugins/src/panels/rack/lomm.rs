//! LOMM's rack face: a mastering band compressor of the early nineties, 2U. Black anodized plate, machined aluminium
//! knobs, and in the middle a window of LED ladders: for each of the three bands (high, mid, low) the level going in
//! and the level after the band's gain (the detector's domain: the output knobs do not move it), read from the live frame (dBFS, the louder of the two sides, a slow fall like a peak
//! hold). A lit button per band switches it in or out.
//!
//! The quick controls only (the plugin has 50 parameters: its whole panel opens from the rack): input and output, the
//! depth, time, upward and downward depth, the knee and the mix, the two crossover frequencies, the three band
//! switches, stereo link, mid/side and lookahead. The per-band thresholds, ratios, times and gains, the balance,
//! range and the rest stay in the full panel.

use std::sync::LazyLock;

use crate::raster::{Canvas, Rgba};
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "lomm";

const INK: u32 = 0xd6d8da;
const SOFT: u32 = 0x8c9094;
const ACCENT: u32 = 0x58d878;
const BIG: RackKnob = RackKnob::new(KnobKind::Fluted, 38, 0xb4b8bc, 0x1a1b1d);
const SMALL: RackKnob = RackKnob::new(KnobKind::Fluted, 26, 0xb4b8bc, 0x1a1b1d);
/// The ladders' window
const LADDERS: (f32, f32, f32, f32) = (250.0, 22.0, 272.0, 78.0);
/// The right-hand grid: four columns and two rows
const COL: [f32; 4] = [574.0, 626.0, 678.0, 730.0];
const ROW1: f32 = 40.0;
const ROW2: f32 = 104.0;
const BAND_X: f32 = 206.0;
const BAND_Y: [f32; 3] = [35.0, 60.0, 85.0];
const BANDS: [&str; 3] = ["HIGH", "MID", "LOW"];
const BAND_KEYS: [&str; 3] = ["highBandEnabled", "midBandEnabled", "lowBandEnabled"];
const BOTTOM_Y: f32 = 112.0;
const SWITCHES: [(f32, &str); 3] = [(300.0, "LINK"), (386.0, "M/S"), (472.0, "LOOK")];
/// The ladders' floor: a level at this many dBFS is an empty ladder
const FLOOR: f32 = -72.0;

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0x17181a, finish: Finish::Anodized });
    // the maker and the model, a green stripe beside them
    c.fill_rect(18.0, 13.0, 3.0, 28.0, Rgba::hex(ACCENT));
    kit::text_bold(c, 28.0, 12.0, "VANTEL", 13.0, INK, Align::Left);
    kit::text_bold(c, 172.0, 12.0, "MB-3", 13.0, INK, Align::Right);
    kit::text(c, 28.0, 32.0, "MASTERING BAND COMPRESSOR", 4.4, SOFT, Align::Left);
    // input and output, the big knobs
    for (x, name) in [(44.0, "INPUT"), (126.0, "OUTPUT")] {
        kit::scale(c, (x, 88.0), 24.0, 11, 3.0, SOFT);
        kit::text(c, x - 19.0, 112.0, "-48", 3.6, SOFT, Align::Center);
        kit::text(c, x + 19.0, 112.0, "+48", 3.6, SOFT, Align::Center);
        kit::text(c, x, 120.0, name, 5.0, INK, Align::Center);
    }
    // the band switches, with their names
    for (k, name) in BANDS.iter().enumerate() {
        kit::text(c, BAND_X + 20.0, BAND_Y[k] - 2.2, name, 4.4, INK, Align::Left);
    }
    kit::text(c, BAND_X + 3.0, 15.0, "BAND", 4.0, SOFT, Align::Left);
    // the ladders' scale above the window
    for db in [-72, -48, -24, 0] {
        let x = LADDERS.0 + 30.0 + (LADDERS.2 - 38.0) * (db as f32 - FLOOR) / -FLOOR;
        kit::rule(c, (x, 16.5), (x, 19.0), 0.8, SOFT);
        kit::text(c, x, 9.0, &db.to_string(), 3.6, SOFT, Align::Center);
    }
    kit::text(c, LADDERS.0 + LADDERS.2, 9.0, "DBFS", 3.6, SOFT, Align::Right);
    kit::window(c, LADDERS.0, LADDERS.1, LADDERS.2, LADDERS.3, 2.0, 0x050606);
    // the switches under the window
    for (x, name) in SWITCHES {
        kit::text(c, x, 125.0, name, 4.0, INK, Align::Center);
    }
    // the right-hand grid
    let group = |c: &mut Canvas, from: f32, to: f32, y: f32, name: &str| {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 4.0) / 2.0 + 5.0;
        kit::rule(c, (from, y), (mid - half, y), 0.8, SOFT);
        kit::rule(c, (mid + half, y), (to, y), 0.8, SOFT);
        kit::text(c, mid, y - 2.5, name, 4.0, INK, Align::Center);
    };
    group(c, COL[0] - 20.0, COL[3] + 20.0, 8.0, "COMPRESSION");
    group(c, COL[0] - 20.0, COL[3] + 20.0, 73.0, "CROSSOVER AND OUTPUT");
    for (x, name) in [(COL[0], "DEPTH"), (COL[1], "TIME"), (COL[2], "UP"), (COL[3], "DOWN")] {
        kit::scale(c, (x, ROW1), 18.0, 9, 2.2, SOFT);
        kit::text(c, x, 61.0, name, 4.4, INK, Align::Center);
    }
    for (x, name) in [(COL[0], "HI/MID"), (COL[1], "MID/LOW"), (COL[2], "KNEE"), (COL[3], "MIX")] {
        kit::scale(c, (x, ROW2), 18.0, 9, 2.2, SOFT);
        kit::text(c, x, 125.0, name, 4.4, INK, Align::Center);
    }
    kit::text(c, 516.0, 125.0, "SER 3-0412", 3.6, SOFT, Align::Center);
    kit::screw(c, 746.0, 130.0, 1.6, 20.0);
    kit::screw(c, 14.0, 130.0, 1.6, 100.0);
}

/// A band's ladder reading: the level now, or what the history held a moment ago minus a slow fall (peak hold)
fn level(cx: &SurfaceCx<'_>, i: usize) -> f32 {
    let now = cx.live(i, FLOOR);
    let held = cx
        .history
        .iter()
        .map(|(age, frame)| frame.get(i).copied().filter(|v| v.is_finite()).unwrap_or(FLOOR) - 18.0 * age / 1000.0)
        .fold(now, f32::max);
    ((held - FLOOR) / -FLOOR).clamp(0.0, 1.0)
}

/// Three bands, each an IN ladder and a POST ladder (the band after its compressor and its gain, not the box's output; the louder of the two sides), 36 segments over 72 dB
fn draw_ladders(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for band in 0..3 {
        let y = BAND_Y[band] - LADDERS.1 - 12.0;
        if band > 0 {
            kit::rule(c, (6.0, y - 1.5), (cx.w - 6.0, y - 1.5), 0.6, 0x2c2f31);
        }
        for (row, (name, first)) in [("IN", band * 2), ("POST", 6 + band * 2)].into_iter().enumerate() {
            let lvl = level(cx, first).max(level(cx, first + 1));
            let top = y + row as f32 * 12.0 + 1.0;
            kit::text(c, 8.0, top, name, 3.8, SOFT, Align::Left);
            kit::led_bar(c, 30.0, top, cx.w - 38.0, 7.0, 36, lvl, 0.75, 0.97);
        }
    }
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(2, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0x17181a,
    controls: vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("ladders", LADDERS.0, LADDERS.1, LADDERS.2, LADDERS.3, &[], draw_ladders),
        kit::knob("inputVolume", 44.0, 88.0, BIG, 0.5, "Input volume", "dB"),
        kit::knob("outputVolume", 126.0, 88.0, BIG, 0.5, "Output volume", "dB"),
        kit::knob("depth", COL[0], ROW1, SMALL, 0.01, "Depth", ""),
        kit::knob("time", COL[1], ROW1, SMALL, 0.1, "Time", ""),
        kit::knob("upwardDepth", COL[2], ROW1, SMALL, 0.02, "Upward depth", ""),
        kit::knob("downwardDepth", COL[3], ROW1, SMALL, 0.02, "Downward depth", ""),
        kit::knob("highMidSplit", COL[0], ROW2, SMALL, 0.01, "High/mid split", "Hz").log(),
        kit::knob("midLowSplit", COL[1], ROW2, SMALL, 0.01, "Mid/low split", "Hz").log(),
        kit::knob("knee", COL[2], ROW2, SMALL, 0.5, "Knee", "dB"),
        kit::knob("mix", COL[3], ROW2, SMALL, 0.01, "Mix", ""),
        kit::switch(BAND_KEYS[0], BAND_X, BAND_Y[0], SwitchKind::LitButton, ACCENT, "High band"),
        kit::switch(BAND_KEYS[1], BAND_X, BAND_Y[1], SwitchKind::LitButton, ACCENT, "Mid band"),
        kit::switch(BAND_KEYS[2], BAND_X, BAND_Y[2], SwitchKind::LitButton, ACCENT, "Low band"),
        kit::switch("stereoLink", SWITCHES[0].0, BOTTOM_Y, SwitchKind::LitButton, 0xffb020, "Stereo link"),
        kit::switch("midSide", SWITCHES[1].0, BOTTOM_Y, SwitchKind::LitButton, 0xffb020, "Mid/side"),
        kit::switch("lookahead", SWITCHES[2].0, BOTTOM_Y, SwitchKind::LitButton, 0x40a0ff, "Lookahead"),
    ],
    labels: vec![],
    file_drop: None,
});
