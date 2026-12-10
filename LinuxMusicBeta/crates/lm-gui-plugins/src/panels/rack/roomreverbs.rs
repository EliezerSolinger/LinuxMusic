//! Room reverbs' rack face: the VELDARO MVR-4 "Multi-Verb", a digital multi-effect rack of the nineties, 2U. Anodized
//! gunmetal with a silver silk screen; at the left a vacuum fluorescent page that names the algorithm in use and its
//! main figures; then the knobs of the three algorithms in their groups (GVERB, JVREV, TAP), the algorithm selector and
//! the room jog (43 rooms), and the TAP switches as lit buttons. Every control is a parameter or a field of the plugin,
//! and the page reads the fields and the parameters it names; the figures a knob does not use stay where they are (the
//! group the page names is the one that sounds).

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::{Canvas, Rgba};
use crate::spec::{Control, Kind, PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "roomreverbs";

const PLATE: u32 = 0x2f343c;
const INK: u32 = 0xd5dbe3;
const DIM: u32 = 0x8a929c;
const ICE: u32 = 0x8fd8ff;

/// GVerb's knobs: grey caps with a dark line (the rack's plastic of the nineties)
const GV_KNOB: RackKnob = RackKnob::new(KnobKind::RackCap, 30, 0xa9afb7, 0x1b1e22);
/// The lower row's, a size smaller so that the names fit under them
const GV_SMALL: RackKnob = RackKnob::new(KnobKind::RackCap, 26, 0xa9afb7, 0x1b1e22);
/// JVRev's: black soft-touch rubber with a pale dot
const JV_KNOB: RackKnob = RackKnob::new(KnobKind::SoftTouch, 30, 0x262a31, 0x9fd8ff);
/// TAP's: collet-capped knobs of steel
const TAP_KNOB: RackKnob = RackKnob::new(KnobKind::Collet, 30, 0x8c929b, 0x1b1e22);
/// The algorithm: a stepped selector of three detents
const ALG_KNOB: RackKnob = RackKnob::new(KnobKind::Stepped, 32, 0x23272e, 0xd5dbe3).steps(3);
/// The room: a smoked jog wheel with its lit mark
const ROOM_JOG: RackKnob = RackKnob::new(KnobKind::Jog, 40, 0x3b4048, 0x9fd8ff);

const ALGORITHM_KEYS: [&str; 3] = ["gverb", "jvrev", "tap"];
const ALGORITHM_LEGENDS: [&str; 3] = ["GVERB", "JVREV", "TAP"];
/// The room types of the field `tapRoom` (in the plugin's order)
/// The room types of the field `tapRoom` (in the plugin's order) and their names in TAP's RDF
const ROOM_KEYS: [&str; 43] = [
    "afterBurn",
    "afterBurnLong",
    "ambience",
    "ambienceThick",
    "ambienceThickHd",
    "cathedral",
    "cathedralHd",
    "drumChamber",
    "garage",
    "garageBright",
    "gymnasium",
    "gymnasiumBright",
    "gymnasiumBrightHd",
    "hallSmall",
    "hallMedium",
    "hallLarge",
    "hallLargeHd",
    "plateSmall",
    "plateMedium",
    "plateLarge",
    "plateLargeHd",
    "pulseChamber",
    "pulseChamberReverse",
    "resonator96Ms",
    "resonator152Ms",
    "resonator208Ms",
    "roomSmall",
    "roomMedium",
    "roomLarge",
    "roomLargeHd",
    "slapChamber",
    "slapChamberHd",
    "slapChamberBright",
    "slapChamberBrightHd",
    "smoothHallSmall",
    "smoothHallMedium",
    "smoothHallLarge",
    "smoothHallLargeHd",
    "vocalPlate",
    "vocalPlateHd",
    "warbleChamber",
    "warehouse",
    "warehouseHd",
];
const ROOM_LABELS: [&str; 43] = [
    "AfterBurn",
    "AfterBurn (Long)",
    "Ambience",
    "Ambience (Thick)",
    "Ambience (Thick) - HD",
    "Cathedral",
    "Cathedral - HD",
    "Drum Chamber",
    "Garage",
    "Garage (Bright)",
    "Gymnasium",
    "Gymnasium (Bright)",
    "Gymnasium (Bright) - HD",
    "Hall (Small)",
    "Hall (Medium)",
    "Hall (Large)",
    "Hall (Large) - HD",
    "Plate (Small)",
    "Plate (Medium)",
    "Plate (Large)",
    "Plate (Large) - HD",
    "Pulse Chamber",
    "Pulse Chamber (Reverse)",
    "Resonator (96 ms)",
    "Resonator (152 ms)",
    "Resonator (208 ms)",
    "Room (Small)",
    "Room (Medium)",
    "Room (Large)",
    "Room (Large) - HD",
    "Slap Chamber",
    "Slap Chamber - HD",
    "Slap Chamber (Bright)",
    "Slap Chamber (Bright) - HD",
    "Smooth Hall (Small)",
    "Smooth Hall (Medium)",
    "Smooth Hall (Large)",
    "Smooth Hall (Large) - HD",
    "Vocal Plate",
    "Vocal Plate - HD",
    "Warble Chamber",
    "Warehouse",
    "Warehouse - HD",
];

/// The rows of the knobs: their centres' y, and the top row's and the lower row's
const ROW_A: f32 = 66.0;
const ROW_B: f32 = 114.0;

/// The knobs: parameter, centre x, centre y, name, wheel step, unit
const KNOBS: [(&str, f32, f32, &str, f64, &str); 11] = [
    ("gvRoomSize", 232.0, ROW_A, "ROOM SIZE", 3.0, "M"),
    ("gvRevTime", 286.0, ROW_A, "REV TIME", 0.3, "S"),
    ("gvDamping", 340.0, ROW_A, "DAMPING", 0.01, ""),
    ("gvBandwidth", 394.0, ROW_A, "BANDWIDTH", 0.01, ""),
    ("gvDry", 232.0, ROW_B, "DRY", 0.5, "DB"),
    ("gvEarly", 286.0, ROW_B, "EARLY", 0.5, "DB"),
    ("gvTail", 340.0, ROW_B, "TAIL", 0.5, "DB"),
    ("jvT60", 456.0, ROW_A, "T60", 0.05, "S"),
    ("jvBlend", 510.0, ROW_A, "BLEND", 0.003, ""),
    ("tapDecay", 580.0, ROW_A, "DECAY", 100.0, "MS"),
    ("tapDry", 634.0, ROW_A, "DRY", 0.5, "DB"),
];
const TAP_WET: (f32, f32) = (688.0, ROW_A);
const TAP_WET_KNOB: (&str, &str, f64) = ("tapWet", "WET", 0.5);
/// The TAP switches, lit buttons along the lower row: parameter, centre x, name
const SWITCHES: [(&str, f32, &str); 4] = [
    ("tapCombs", 580.0, "COMBS"),
    ("tapAllpasses", 624.0, "ALLPASS"),
    ("tapBandpass", 668.0, "BANDPASS"),
    ("tapStereo", 712.0, "STEREO"),
];
/// The algorithm selector and the room jog, at the lower left
const ALG: (f32, f32) = (44.0, ROW_B);
const ROOM: (f32, f32) = (116.0, ROW_B);
/// The page: the glass's place
const PAGE: (f32, f32, f32, f32) = (16.0, 40.0, 176.0, 44.0);

/// The group legends over the knob groups
const GROUPS: [(f32, f32, f32, &str); 3] =
    [(313.0, 216.0, 410.0, "GVERB ROOM"), (483.0, 440.0, 526.0, "JVREV HALL"), (634.0, 560.0, 712.0, "TAP ROOMS")];

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Anodized });
    // the maker and the model
    kit::text_bold(c, 18.0, 7.0, "VELDARO", 12.0, INK, Align::Left);
    kit::text(c, 18.0, 23.0, "MVR-4  MULTI-VERB", 4.6, DIM, Align::Left);
    kit::text(c, 742.0, 24.0, "DIGITAL REVERB PROCESSOR", 3.4, DIM, Align::Right);
    // the groups' legends and rules
    for (x, a, b, name) in GROUPS {
        kit::text(c, x, 8.0, name, 4.2, INK, Align::Center);
        kit::rule(c, (a, 19.0), (b, 19.0), 0.6, DIM);
    }
    // the knobs' names (above each, in the gap of the scale's foot)
    for (_, x, y, name, _, _) in KNOBS {
        // the lower row's names go under their knobs (the scale's foot is open there)
        let top = if y == ROW_B { y + 20.0 } else { y - 20.0 - 9.0 };
        kit::text(c, x, top, name, 3.8, INK, Align::Center);
    }
    kit::text(c, TAP_WET.0, TAP_WET.1 - 29.0, TAP_WET_KNOB.1, 3.8, INK, Align::Center);
    // the algorithm's legends round the selector, the room's name above the jog
    for (k, label) in ALGORITHM_LEGENDS.iter().enumerate() {
        // (the upper legend sits between the page and the knob, the lower ones clear the knob's ring)
        let radius = if k == 1 { 25.0 } else { 31.0 };
        let p = kit::polar(ALG, -135.0 + 135.0 * k as f32, radius);
        kit::text(c, p.0, p.1 - 1.8, label, 3.4, if k == 0 { INK } else { DIM }, Align::Center);
    }
    kit::text(c, ROOM.0, ROOM.1 - 29.0, "ROOM", 3.8, INK, Align::Center);
    // the switches' names
    for (_, x, name) in SWITCHES {
        kit::text(c, x, ROW_B - 17.0, name, 3.4, INK, Align::Center);
    }
    // the plaque
    kit::round_rect(c, 652.0, 128.0, 90.0, 9.0, 1.5, Rgba::rgb(170, 176, 184));
    kit::text(c, 697.0, 130.0, "SER. NO. 88-1204", 3.0, 0x2a2e36, Align::Center);
    kit::screw(c, 22.0, 132.0, 1.4, 60.0);
    kit::screw(c, 752.0, 132.0, 1.4, 20.0);
}

/// The page: the algorithm's name and its two figures, in the colors of the glass
fn draw_page(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Vfd);
    let alg = (cx.field)("algorithm");
    let alg = alg.as_text().unwrap_or("gverb");
    let room = (cx.field)("tapRoom");
    let room = room.as_text().unwrap_or(ROOM_KEYS[0]);
    let label = ROOM_KEYS.iter().position(|k| *k == room).map_or(ROOM_LABELS[0], |i| ROOM_LABELS[i]).to_uppercase();
    let (line1, line2, line3) = match alg {
        "jvrev" => (
            "JVREV STANFORD".to_string(),
            format!("T60 {:.1} S", (cx.param)("jvT60")),
            format!("BLEND {:.0} PCT", (cx.param)("jvBlend") * 100.0 / 0.28),
        ),
        "tap" => (
            "TAP ROOM".to_string(),
            label,
            format!("DECAY {:.0} MS  WET {:+.0} DB", (cx.param)("tapDecay"), (cx.param)("tapWet")),
        ),
        _ => (
            "GVERB ROOM".to_string(),
            format!("SIZE {:.0} M", (cx.param)("gvRoomSize")),
            format!("RT60 {:.1} S", (cx.param)("gvRevTime")),
        ),
    };
    // (the longest room name, 24 characters, is set at the narrowest pitch that keeps the three lines on the glass)
    kit::dot_matrix(c, 8.0, 5.0, &line1, 1.15, Glass::Vfd);
    kit::dot_matrix(c, 8.0, 17.0, &line2, 1.15, Glass::Vfd);
    kit::dot_matrix(c, 8.0, 29.0, &line3, 1.15, Glass::Vfd);
}

/// The page reads the two fields (its redraw is each frame; the fields name what it shows)
fn reading(mut control: Control, fields: &'static [&'static str]) -> Control {
    if let Kind::Surface(s) = &mut control.kind {
        s.field_reads = fields;
    }
    control
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let (x, y, w, h) = PAGE;
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        reading(kit::live("page", x, y, w, h, &[], draw_page), &["algorithm", "tapRoom"]),
    ];
    for (key, x, y, name, step, unit) in KNOBS {
        let knob = match key {
            k if k.starts_with("gv") && y == ROW_B => GV_SMALL,
            k if k.starts_with("gv") => GV_KNOB,
            k if k.starts_with("jv") => JV_KNOB,
            _ => TAP_KNOB,
        };
        controls.push(kit::knob(key, x, y, knob, step, name, unit));
    }
    controls.push(kit::knob(TAP_WET_KNOB.0, TAP_WET.0, TAP_WET.1, TAP_KNOB, TAP_WET_KNOB.2, TAP_WET_KNOB.1, "DB"));
    for (key, x, name) in SWITCHES {
        controls.push(kit::switch(key, x, ROW_B, SwitchKind::LedButton, ICE, name));
    }
    controls.push(kit::knob("algorithm", ALG.0, ALG.1, ALG_KNOB, 1.0, "Algorithm", "").choices(&ALGORITHM_KEYS));
    controls.push(kit::knob("tapRoom", ROOM.0, ROOM.1, ROOM_JOG, 1.0, "Room", "").choices(&ROOM_KEYS));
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
