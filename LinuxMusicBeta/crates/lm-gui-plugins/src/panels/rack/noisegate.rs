//! Noise gate's rack face: a frequency-conscious studio gate of the eighties, 2U. Charcoal brushed steel, off-white
//! and signal-orange silk screen, pale pointer knobs, two rows: the level and the envelope above (THRESHOLD,
//! RANGE; ATTACK, HOLD, RELEASE), the hysteresis and the key filters below (KEY HP, KEY LP, KEY LISTEN); at the
//! right, in a recessed window, the traffic lights (CLOSED, HOLD, OPEN: the plugin's live frame, its state) over a
//! LED ladder of the gain taken off (its lowest gain since the last frame), and the look-ahead button and the
//! GATE / DUCK lever. All eleven controls are on the face.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "noisegate";

const PLATE: u32 = 0x2c3036;
const INK: u32 = 0xeeebe2;
const DIM: u32 = 0x9ba1a8;
const ORANGE: u32 = 0xee6a30;
const BIG: RackKnob = RackKnob::new(KnobKind::Pointer, 38, 0xdad7cf, 0xd2491c);
const SMALL: RackKnob = RackKnob::new(KnobKind::Pointer, 30, 0xdad7cf, 0x24272b);
const ROW1: f32 = 50.0;
const ROW2: f32 = 114.0;
/// The knobs: centre, row, parameter, name, the legends at the two ends of the scale, size, wheel step, log
type Knob = (f32, f32, &'static str, &'static str, &'static str, &'static str, RackKnob, f64, bool);
const KNOBS: [Knob; 8] = [
    (238.0, ROW1, "threshold", "THRESHOLD", "-60", "+6DB", BIG, 0.5, false),
    (318.0, ROW1, "range", "RANGE", "0", "FULL", BIG, 1.0, false),
    (398.0, ROW1, "attack", "ATTACK", "20US", "100MS", SMALL, 0.05, true),
    (482.0, ROW1, "hold", "HOLD", "1MS", "2S", SMALL, 5.0, true),
    (566.0, ROW1, "release", "RELEASE", "5MS", "4S", SMALL, 10.0, true),
    (238.0, ROW2, "hysteresis", "HYSTERESIS", "0", "12DB", SMALL, 0.1, false),
    (398.0, ROW2, "keyhp", "KEY HP", "20", "2K", SMALL, 5.0, true),
    (482.0, ROW2, "keylp", "KEY LP", "500", "20K", SMALL, 100.0, true),
];
/// The window of the lights and the ladder
const WINDOW: (f32, f32, f32, f32) = (608.0, 14.0, 142.0, 62.0);
const LAMPS: [(f32, &str, u32); 3] =
    [(634.0, "CLOSED", 0xff3a2c), (679.0, "HOLD", 0xffb020), (724.0, "OPEN", 0x40e070)];
const LAMP_Y: f32 = 30.0;
const LADDER: (f32, f32, f32, f32) = (618.0, 52.0, 122.0, 8.0);
/// The ladder's full length (dB)
const RANGE: f32 = 60.0;
const LISTEN: (f32, f32) = (566.0, ROW2);
const AHEAD: (f32, f32) = (644.0, 108.0);
const LEVER: (f32, f32) = (716.0, 108.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: PLATE, finish: Finish::Brushed });
    // the maker
    kit::text_bold(c, 18.0, 14.0, "KORVEN", 14.0, INK, Align::Left);
    kit::rule(c, (18.0, 36.0), (190.0, 36.0), 1.0, ORANGE);
    kit::text(c, 18.0, 42.0, "FREQUENCY CONSCIOUS GATE", 4.6, INK, Align::Left);
    kit::text_bold(c, 18.0, 54.0, "MODEL G-8", 5.6, ORANGE, Align::Left);
    kit::text(c, 18.0, 66.0, "VCA GATE  KEY FILTERS", 3.8, DIM, Align::Left);
    // a little ventilation and the serial plate
    kit::vent(c, 18.0, 96.0, 150.0, 7.0, 15);
    kit::vent(c, 18.0, 108.0, 150.0, 7.0, 15);
    kit::round_rect(c, 18.0, 121.0, 74.0, 12.0, 1.5, crate::raster::Rgba::rgb(190, 194, 198));
    kit::text(c, 55.0, 124.0, "SER 8-04417", 3.8, 0x23262a, Align::Center);
    // the knobs and their scales
    for (x, y, _, name, low, high, knob, _, _) in KNOBS {
        let r = knob.size().0 / 2.0 + 4.5;
        kit::scale(c, (x, y), r, 11, 2.4, INK);
        let top = y - r - 3.0;
        kit::text(c, x, top - 7.0, name, 4.6, INK, Align::Center);
        kit::text(c, x - r - 4.0, y + 14.0, low, 3.8, DIM, Align::Center);
        kit::text(c, x + r + 4.0, y + 14.0, high, 3.8, DIM, Align::Center);
    }
    // the groups
    for (x0, x1, y, name) in
        [(208.0, 346.0, 6.0, "LEVEL"), (366.0, 596.0, 6.0, "ENVELOPE"), (366.0, 596.0, 73.0, "KEY FILTER")]
    {
        kit::rule(c, (x0, y + 6.0), (x1, y + 6.0), 0.6, DIM);
        kit::text(c, (x0 + x1) / 2.0, y - 1.0, name, 3.8, ORANGE, Align::Center);
    }
    kit::text(c, LISTEN.0, ROW2 + 12.0, "LISTEN", 3.8, INK, Align::Center);
    // the window: the traffic lights, the ladder
    kit::window(c, WINDOW.0, WINDOW.1, WINDOW.2, WINDOW.3, 3.0, 0x0b0c0d);
    for (x, name, _) in LAMPS {
        kit::text(c, x, LAMP_Y + 11.0, name, 3.8, INK, Align::Center);
    }
    for (k, label) in ["0", "20", "40", "60"].into_iter().enumerate() {
        kit::text(c, LADDER.0 + LADDER.2 * k as f32 / 3.0, LADDER.1 + LADDER.3 + 2.0, label, 3.5, DIM, Align::Center);
    }
    kit::text(c, WINDOW.0 + WINDOW.2 / 2.0, WINDOW.1 + 55.5, "GAIN REDUCTION  DB", 3.4, INK, Align::Center);
    // the switches
    kit::text(c, AHEAD.0, AHEAD.1 + 13.0, "LOOK-AHEAD", 3.8, INK, Align::Center);
    kit::text(c, AHEAD.0, AHEAD.1 + 19.0, "2 MS", 3.5, DIM, Align::Center);
    kit::text(c, LEVER.0, LEVER.1 - 28.0, "DUCK", 4.2, INK, Align::Center);
    kit::text(c, LEVER.0, LEVER.1 + 22.0, "GATE", 4.2, INK, Align::Center);
    kit::rule(c, (LEVER.0 - 14.0, LEVER.1 - 18.0), (LEVER.0 - 14.0, LEVER.1 + 18.0), 0.6, DIM);
    kit::rule(c, (AHEAD.0 + 28.0, AHEAD.1 - 18.0), (AHEAD.0 + 28.0, AHEAD.1 + 18.0), 0.6, DIM);
}

/// The state of the gate on three lamps: shut, in hold, open (the live frame's first value)
fn draw_lamps(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let state = cx.live(0, 0.0).round().clamp(0.0, 2.0) as usize;
    for (k, (x, _, color)) in LAMPS.into_iter().enumerate() {
        kit::led(c, x - WINDOW.0, 0.0 + 6.0, 5.0, color, if k == state { 1.0 } else { 0.0 });
    }
}

/// How far the gate has taken the signal down (the lowest gain since the last frame), on a ladder of LEDs
fn draw_ladder(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    let gain = cx.live(1, 1.0).clamp(1e-4, 1.0);
    let down = -20.0 * gain.log10();
    kit::led_bar(c, 0.0, 0.0, cx.w, cx.h, 26, (down / RANGE).clamp(0.0, 1.0), 0.5, 2.0);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut controls = vec![
        kit::backdrop(760.0, 140.0, draw_face),
        kit::live("lamps", WINDOW.0, LAMP_Y - 6.0, WINDOW.2, 12.0, &[], draw_lamps),
        kit::live("ladder", LADDER.0, LADDER.1, LADDER.2, LADDER.3, &[], draw_ladder),
    ];
    for (x, y, key, name, _, _, knob, step, log) in KNOBS {
        let unit = match key {
            "threshold" | "range" | "hysteresis" => "dB",
            "keyhp" | "keylp" => "Hz",
            _ => "ms",
        };
        let k = kit::knob(key, x, y, knob, step, name_of(name), unit);
        controls.push(if log { k.log() } else { k });
    }
    controls.push(kit::switch("listen", LISTEN.0, LISTEN.1, SwitchKind::LitButton, 0xffb020, "Key listen"));
    controls.push(kit::switch("lookahead", AHEAD.0, AHEAD.1, SwitchKind::LitButton, 0x40d060, "Look-ahead"));
    controls.push(kit::switch("duck", LEVER.0, LEVER.1, SwitchKind::Lever, 0xffffff, "Gate / duck"));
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

/// The name a knob shows when it is turned (the legend in capitals, in plain case)
fn name_of(legend: &'static str) -> &'static str {
    match legend {
        "THRESHOLD" => "Threshold",
        "RANGE" => "Range",
        "ATTACK" => "Attack",
        "HOLD" => "Hold",
        "RELEASE" => "Release",
        "HYSTERESIS" => "Hysteresis",
        "KEY HP" => "Key high-pass",
        _ => "Key low-pass",
    }
}
