//! Graphic equaliser family's rack face: "MARROWLAKE MLG-1510 DUAL GRAPHIC", a 3U graphic equaliser of the mid eighties,
//! black wrinkle paint, two banks of LED faders (the fifteen-band mbeq on the left, the ten-band CAPS on the right), a
//! solo lamp switch under every fader, a MODE and a M/S knob, and an LED ladder for the level in and out (the plugin's
//! live frame: the peak of each side at the input and at the output). Every control of the plugin is on the face: the
//! 50 faders and switches, MODE and M/S. The bank that is not MODE's is still live, its curve simply not in the sound.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SliderCap, SliderSlot, SwitchKind};
use crate::raster::Canvas;
use crate::spec::{Control, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "graphiceqfamily";

const PLATE: u32 = 0x33363b;
const INK: u32 = 0xdfe2e5;
const DIM: u32 = 0x9ca1a7;
const RED: u32 = 0xff3b2f;
const AMBER: u32 = 0xffb020;
const FADER: u32 = 0x2a2c30;

const MB_KEYS: [&str; 15] = [
    "mb50", "mb100", "mb156", "mb220", "mb311", "mb440", "mb622", "mb880", "mb1250", "mb1750", "mb2500", "mb3500",
    "mb5000", "mb10000", "mb20000",
];
const MB_SOLOS: [&str; 15] = [
    "mbSolo50", "mbSolo100", "mbSolo156", "mbSolo220", "mbSolo311", "mbSolo440", "mbSolo622", "mbSolo880",
    "mbSolo1250", "mbSolo1750", "mbSolo2500", "mbSolo3500", "mbSolo5000", "mbSolo10000", "mbSolo20000",
];
const MB_NAMES: [&str; 15] =
    ["50", "100", "156", "220", "311", "440", "622", "880", "1K25", "1K75", "2K5", "3K5", "5K", "10K", "20K"];
const CP_KEYS: [&str; 10] = ["cp31", "cp63", "cp125", "cp250", "cp500", "cp1000", "cp2000", "cp4000", "cp8000", "cp16000"];
const CP_SOLOS: [&str; 10] = [
    "cpSolo31", "cpSolo63", "cpSolo125", "cpSolo250", "cpSolo500", "cpSolo1000", "cpSolo2000", "cpSolo4000",
    "cpSolo8000", "cpSolo16000",
];
const CP_NAMES: [&str; 10] = ["31", "63", "125", "250", "500", "1K", "2K", "4K", "8K", "16K"];

const MODE_KEYS: [&str; 2] = ["mbeq", "caps"];
const MS_KEYS: [&str; 3] = ["lr", "mid", "side"];

/// The faders: the first box's left edge, the pitch, the box (width, top, height); the caps bank starts after a gap
const MB_X: f32 = 24.0;
const CP_X: f32 = 448.0;
const PITCH: f32 = 27.0;
const BOX: (f32, f32, f32) = (14.0, 76.0, 92.0);
const SOLO_Y: f32 = 192.0;
const NAME_Y: f32 = 172.0;
/// The MODE and M/S knobs, and the meters
const MODE_AT: (f32, f32) = (196.0, 32.0);
const MS_AT: (f32, f32) = (296.0, 32.0);
const METER: (f32, f32, f32, f32) = (620.0, 12.0, 118.0, 40.0);

fn bank_x(bank: usize, k: usize) -> f32 {
    let x = if bank == 0 { MB_X } else { CP_X };
    x + k as f32 * PITCH
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Wrinkle });
    // the maker, a rule and the model
    kit::text_bold(c, 14.0, 10.0, "MARROWLAKE", 13.0, INK, Align::Left);
    kit::rule(c, (14.0, 27.0), (176.0, 27.0), 1.2, RED);
    kit::text(c, 14.0, 33.0, "DUAL GRAPHIC EQUALISER", 4.6, INK, Align::Left);
    kit::text(c, 14.0, 42.0, "MODEL MLG-1510  15 + 10 BANDS", 3.7, DIM, Align::Left);
    // the knobs' legends: the title under each, the positions beside them
    kit::text(c, MODE_AT.0, 52.0, "MODE", 4.4, INK, Align::Center);
    kit::text(c, MODE_AT.0 - 22.0, 36.0, "MBEQ", 3.4, DIM, Align::Center);
    kit::text(c, MODE_AT.0 + 22.0, 36.0, "CAPS", 3.4, DIM, Align::Center);
    kit::text(c, MS_AT.0, 52.0, "M/S", 4.4, INK, Align::Center);
    kit::text(c, MS_AT.0 - 24.0, 36.0, "LR", 3.4, DIM, Align::Center);
    kit::text(c, MS_AT.0, 60.0, "MID", 3.4, DIM, Align::Center);
    kit::text(c, MS_AT.0 + 24.0, 36.0, "SIDE", 3.4, DIM, Align::Center);
    // the meter's window and its legends
    kit::window(c, METER.0 - 4.0, METER.1 - 4.0, METER.2 + 8.0, METER.3 + 8.0, 2.0, 0x0c0d0f);
    kit::text(c, METER.0 + 7.0, 60.0, "IN", 3.6, DIM, Align::Center);
    kit::text(c, METER.0 + 37.0, 60.0, "IN", 3.6, DIM, Align::Center);
    kit::text(c, METER.0 + 67.0, 60.0, "OUT", 3.6, DIM, Align::Center);
    kit::text(c, METER.0 + 97.0, 60.0, "OUT", 3.6, DIM, Align::Center);
    // the two banks' legends, under a fine rule each
    kit::rule(c, (MB_X - 4.0, 66.0), (MB_X + 14.0 * PITCH + 18.0, 66.0), 0.8, DIM);
    kit::text(c, MB_X + 34.0, 62.0, "MBEQ  15 BANDS  -70 TO +30 DB", 4.0, INK, Align::Left);
    kit::rule(c, (CP_X - 4.0, 66.0), (CP_X + 9.0 * PITCH + 18.0, 66.0), 0.8, DIM);
    kit::text(c, CP_X + 34.0, 62.0, "CAPS  10 BANDS  -48 TO +24 DB", 4.0, INK, Align::Left);
    // the frequencies under each fader, and the solo legend
    for (k, name) in MB_NAMES.iter().enumerate() {
        kit::text(c, bank_x(0, k) + BOX.0 / 2.0, NAME_Y, name, 3.4, INK, Align::Center);
    }
    for (k, name) in CP_NAMES.iter().enumerate() {
        kit::text(c, bank_x(1, k) + BOX.0 / 2.0, NAME_Y, name, 3.4, INK, Align::Center);
    }
    kit::text(c, 4.0, SOLO_Y + 1.5, "SOLO", 3.4, DIM, Align::Left);
    // a few screws of the plate
    kit::screw(c, 748.0, 8.0, 2.4, 0.6);
    kit::screw(c, 748.0, 202.0, 2.4, 1.8);
    kit::screw(c, 8.0, 202.0, 2.4, 0.2);
}

/// Four LED ladders: the input's left and right, the output's left and right (0 VU is -18 dBFS, 48 dB of range)
fn draw_meter(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    for (k, x) in [0.0f32, 30.0, 60.0, 90.0].into_iter().enumerate() {
        let level = kit::meter_level(kit::held(cx, k, 0.8), 48.0);
        kit::led_bar(c, METER.0 + x, METER.1, 14.0, METER.3, 12, level, 0.7, 0.95);
    }
}

fn faders() -> Vec<Control> {
    let mut out = Vec::new();
    for (k, key) in MB_KEYS.iter().enumerate() {
        out.push(kit::slider_styled(
            key,
            bank_x(0, k),
            BOX.1,
            BOX.0,
            BOX.2,
            SliderCap::Tall,
            SliderSlot::Lit,
            FADER,
            "Band",
        ));
    }
    for (k, key) in CP_KEYS.iter().enumerate() {
        out.push(kit::slider_styled(
            key,
            bank_x(1, k),
            BOX.1,
            BOX.0,
            BOX.2,
            SliderCap::Tall,
            SliderSlot::Lit,
            FADER,
            "Band",
        ));
    }
    out
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 210.0, draw_face),
        kit::live("meter", METER.0, METER.1, METER.2, METER.3, &[], draw_meter),
        kit::knob(
            "mode",
            MODE_AT.0,
            MODE_AT.1,
            RackKnob::new(KnobKind::Stepped, 28, 0x17181b, AMBER).steps(2),
            1.0,
            "Mode",
            "",
        )
        .choices(&MODE_KEYS),
        kit::knob(
            "ms",
            MS_AT.0,
            MS_AT.1,
            RackKnob::new(KnobKind::Stepped, 28, 0x17181b, AMBER).steps(3),
            1.0,
            "Stereo",
            "",
        )
        .choices(&MS_KEYS),
    ];
    controls.extend(faders());
    for (k, key) in MB_SOLOS.iter().enumerate() {
        controls.push(kit::switch(
            key,
            bank_x(0, k) + BOX.0 / 2.0,
            SOLO_Y,
            SwitchKind::LitButton,
            AMBER,
            "Solo",
        ));
    }
    for (k, key) in CP_SOLOS.iter().enumerate() {
        controls.push(kit::switch(
            key,
            bank_x(1, k) + BOX.0 / 2.0,
            SOLO_Y,
            SwitchKind::LitButton,
            AMBER,
            "Solo",
        ));
    }
    PanelSpec {
        plugin: ID,
        size: rack_size(3, RackWidth::Full),
        background: None,
        view_backgrounds: &[],
        fill: PLATE,
        controls,
        labels: vec![],
        file_drop: None,
    }
});
