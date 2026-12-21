//! The window of each mastering plugin: its title, its lines of sections, and the widget of each parameter.
//!
//! Geometry and grouping follow the project's own panels (read for the sections and labels only, not imported):
//! `crates/lm-gui-plugins/src/panels/ssl_bus_comp.rs` (THRESHOLD, ATTACK, RATIO, RELEASE, MAKE-UP, side-chain high-pass,
//! the COMPRESSOR and STEREO LINK keys), `pultec_eqp1a.rs` (BOOST and ATTEN for the lows and the highs, LOW FREQUENCY in
//! CPS, BANDWIDTH, HIGH FREQUENCY in KCS, ATTEN SEL, the IN toggle), `rack/peaklimiter.rs` (CEILING, RELEASE, STEREO
//! LINK, CHARACTER, AUTO), `rack/maximizer.rs` (CEILING, GAIN, RELEASE, WET, RESIDUE, DECAY, KNEE, TRUE PEAK, DITHER,
//! AUTO REL, LISTEN, MODE) and `mixing/ssl_config.rs` (WIDTH, BASS, FREQ, AIR of the stereo section).
//!
//! The names of the choices are the project's: the SSL's ratio, attack and release marks, the Pultec's frequencies
//! (the unit's: LOW in CPS, HIGH and ATTEN SEL in KCS), and the keys of the limiter and the maximiser.

use crate::engine::Kind;
use crate::ui::panel::{self, Item, Layout, MeterKind, Scale, SectionSpec, Widget};

pub(crate) const RATIOS: &[&str] = &["2:1", "4:1", "10:1"];
pub(crate) const ATTACKS: &[&str] = &["0.1 ms", "0.3 ms", "1 ms", "3 ms", "10 ms", "30 ms"];
pub(crate) const RELEASES: &[&str] = &["0.1 s", "0.3 s", "0.6 s", "1.2 s", "AUTO"];
pub(crate) const PULTEC_LOW: &[&str] = &["20 Hz", "30 Hz", "60 Hz", "100 Hz"];
pub(crate) const PULTEC_HIGH: &[&str] = &["3 kHz", "4 kHz", "5 kHz", "8 kHz", "10 kHz", "12 kHz", "16 kHz"];
pub(crate) const PULTEC_ATTEN: &[&str] = &["5 kHz", "10 kHz", "20 kHz"];
const CHARACTERS: &[&str] = &["clean", "fet", "diode"];
const MODES: &[&str] = &["hard", "scaling", "lookahead", "maximiser"];

const KNOB: Widget = Widget::Knob;
const FADER: Widget = Widget::Fader;
const SWITCH: Widget = Widget::Switch;
const LIN: Scale = Scale::Lin;
const LOG: Scale = Scale::Log;

/// One item: parameter, widget, scale, label, row, column, span (columns)
const fn it(id: usize, widget: Widget, scale: Scale, label: &'static str, row: usize, col: usize, span: usize) -> Item {
    Item { id, widget, scale, label, row, col, span }
}

// ---- SSL 4000 G bus compressor --------------------------------------------------------------------------------------

const SSL_COMP: &[Item] = &[
    it(0, KNOB, LIN, "THRESHOLD", 0, 0, 1),
    it(1, Widget::Choice(RATIOS), LIN, "RATIO", 0, 1, 1),
    it(2, Widget::Choice(ATTACKS), LIN, "ATTACK", 0, 2, 1),
    it(3, Widget::Choice(RELEASES), LIN, "RELEASE", 0, 3, 1),
    it(4, KNOB, LIN, "MAKE-UP", 0, 4, 1),
];
const SSL_SIDE: &[Item] = &[it(5, KNOB, LIN, "SIDE-CHAIN HP", 0, 0, 1)];
const SSL_KEYS: &[Item] = &[it(7, SWITCH, LIN, "COMP IN", 0, 0, 1), it(6, SWITCH, LIN, "STEREO LINK", 0, 1, 1)];
const SSL_LINES: &[&[SectionSpec]] = &[&[
    SectionSpec { title: "COMPRESSOR", items: SSL_COMP },
    SectionSpec { title: "SIDE-CHAIN", items: SSL_SIDE },
    SectionSpec { title: "KEYS", items: SSL_KEYS },
]];

// ---- Pultec EQP-1A ----------------------------------------------------------------------------------------------------

const PUL_LOW: &[Item] = &[
    it(1, KNOB, LIN, "BOOST", 0, 0, 1),
    it(2, KNOB, LIN, "ATTEN", 0, 1, 1),
    it(0, Widget::Choice(PULTEC_LOW), LIN, "FREQ", 0, 2, 1),
];
const PUL_HIGH: &[Item] = &[
    it(4, KNOB, LIN, "BOOST", 0, 0, 1),
    it(7, KNOB, LIN, "ATTEN", 0, 1, 1),
    it(3, Widget::Choice(PULTEC_HIGH), LIN, "FREQ", 0, 2, 1),
    it(6, Widget::Choice(PULTEC_ATTEN), LIN, "ATTEN SEL", 0, 3, 1),
];
const PUL_BAND: &[Item] = &[it(5, KNOB, LIN, "BW", 0, 0, 1)];
const PUL_IN: &[Item] = &[it(8, SWITCH, LIN, "IN", 0, 0, 1)];
const PULTEC_LINES: &[&[SectionSpec]] = &[
    &[SectionSpec { title: "LOW", items: PUL_LOW }, SectionSpec { title: "HIGH", items: PUL_HIGH }],
    &[SectionSpec { title: "BANDWIDTH", items: PUL_BAND }, SectionSpec { title: "POWER", items: PUL_IN }],
];

// ---- Peak limiter -------------------------------------------------------------------------------------------------------

const LIM_LIMIT: &[Item] = &[it(0, KNOB, LIN, "DRIVE", 0, 0, 1), it(1, FADER, LIN, "CEILING", 0, 1, 1)];
const LIM_TIMING: &[Item] = &[it(2, KNOB, LOG, "RELEASE", 0, 0, 1), it(3, SWITCH, LIN, "AUTO", 0, 1, 1)];
const LIM_STEREO: &[Item] = &[it(4, KNOB, LIN, "STEREO LINK", 0, 0, 1)];
const LIM_CHAR: &[Item] = &[it(5, Widget::Choice(CHARACTERS), LIN, "CHARACTER", 0, 0, 1)];
const LIMITER_LINES: &[&[SectionSpec]] = &[&[
    SectionSpec { title: "LIMIT", items: LIM_LIMIT },
    SectionSpec { title: "TIMING", items: LIM_TIMING },
    SectionSpec { title: "STEREO", items: LIM_STEREO },
    SectionSpec { title: "CHARACTER", items: LIM_CHAR },
]];

// ---- Maximizer ----------------------------------------------------------------------------------------------------------

const MAX_LEVEL: &[Item] = &[
    it(0, FADER, LIN, "CEILING", 0, 0, 1),
    it(1, FADER, LIN, "GAIN", 0, 1, 1),
    it(6, KNOB, LIN, "KNEE", 0, 2, 1),
];
const MAX_RELEASE: &[Item] = &[it(2, KNOB, LOG, "RELEASE", 0, 0, 1), it(9, SWITCH, LIN, "AUTO REL", 0, 1, 1)];
const MAX_MIX: &[Item] = &[it(3, KNOB, LIN, "WET", 0, 0, 1), it(4, KNOB, LIN, "RESIDUE", 0, 1, 1)];
const MAX_DETAIL: &[Item] = &[
    it(5, KNOB, LIN, "DECAY", 0, 0, 1),
    it(7, SWITCH, LIN, "TRUE PEAK", 0, 1, 1),
    it(8, SWITCH, LIN, "DITHER 16", 0, 2, 1),
    it(10, SWITCH, LIN, "LISTEN", 0, 3, 1),
];
const MAX_MODE: &[Item] = &[it(11, Widget::Choice(MODES), LIN, "MODE", 0, 0, 1)];
const MAXIMIZER_LINES: &[&[SectionSpec]] = &[
    &[
        SectionSpec { title: "LEVEL", items: MAX_LEVEL },
        SectionSpec { title: "RELEASE", items: MAX_RELEASE },
        SectionSpec { title: "MIX", items: MAX_MIX },
    ],
    &[SectionSpec { title: "DETAIL", items: MAX_DETAIL }, SectionSpec { title: "MODE", items: MAX_MODE }],
];

// ---- Master stereo ------------------------------------------------------------------------------------------------------

const MST_STEREO: &[Item] = &[
    it(0, FADER, LIN, "WIDTH", 0, 0, 1),
    it(1, KNOB, LIN, "MONO BASS", 0, 1, 1),
    it(2, KNOB, LOG, "BASS FREQ", 0, 2, 1),
];
const MST_AIR: &[Item] = &[it(3, FADER, LIN, "AIR", 0, 0, 1)];
const MASTER_LINES: &[&[SectionSpec]] =
    &[&[SectionSpec { title: "STEREO", items: MST_STEREO }, SectionSpec { title: "AIR", items: MST_AIR }]];

/// The window's title
pub fn title(kind: Kind) -> &'static str {
    match kind {
        Kind::Ssl => "LM SSL BUS COMPRESSOR (SSL 4000 G)",
        Kind::Pultec => "LM PULTEC EQP-1A",
        Kind::Limiter => "LM PEAK LIMITER",
        Kind::Maximizer => "LM MAXIMIZER",
        Kind::Master => "LM MASTER STEREO",
    }
}

fn lines(kind: Kind) -> &'static [&'static [SectionSpec]] {
    match kind {
        Kind::Ssl => SSL_LINES,
        Kind::Pultec => PULTEC_LINES,
        Kind::Limiter => LIMITER_LINES,
        Kind::Maximizer => MAXIMIZER_LINES,
        Kind::Master => MASTER_LINES,
    }
}

/// The layout of the window of `kind`
pub fn layout(kind: Kind) -> Layout {
    let mut l = panel::build(title(kind), lines(kind));
    match kind {
        Kind::Ssl => panel::add_meter_section(&mut l, "GAIN REDUCTION", MeterKind::Gr),
        Kind::Limiter => panel::add_meter_section(&mut l, "GAIN REDUCTION", MeterKind::Gr),
        Kind::Maximizer => panel::add_meter_section(&mut l, "METERS", MeterKind::InOutGr),
        Kind::Pultec | Kind::Master => {}
    }
    l
}

/// The window's default size
pub fn default_size(kind: Kind) -> (u32, u32) {
    let l = layout(kind);
    (l.width.ceil() as u32, l.height.ceil() as u32)
}
