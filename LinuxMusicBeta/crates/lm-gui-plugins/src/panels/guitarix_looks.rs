//! The faces of the Guitarix units in the rack: each unit a piece of gear of its own (its metal and its finish, its
//! legends' ink, its knobs, its trim), and all of them of one house: the black nameplate with the orange "GUITARIX"
//! and the unit's model number at the top right, the orange jewel at the left, the house's orange switches, meters
//! and selectors (`gxwidgets`). A stompbox that copies a famous pedal wears that pedal's colors.
//!
//! The legends are silk-screened on the plate (capitals, in English, as on gear); the labels of a notebook's pages
//! stay texts of the panel, shown with their page.

use super::guitarix::{HANDLE, Item, K, Unit, rack_fit};
use super::guitarix_units::UNITS;
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::rackkit::{self as kit, Align, Finish, KnobKind, Plate, RackKnob};
use crate::spec::SurfaceCx;

/// The house's orange
pub const ORANGE: u32 = 0xff9000;

/// What is printed or milled on a plate besides its legends
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trim {
    Plain,
    /// A band of the accent color behind the title
    Band,
    /// A line of the accent color under the title
    Underline,
    /// The controls in a recessed, darker field
    Inset,
    /// The two ends of the plate in the accent color
    Ends,
    /// A thin frame of the accent color around the plate
    Frame,
}

/// A unit's look
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub plate: Plate,
    /// The legends' ink
    pub ink: u32,
    pub accent: u32,
    pub knob: KnobKind,
    /// The knobs' body and mark
    pub body: u32,
    pub mark: u32,
    pub trim: Trim,
}

const fn look(color: u32, finish: Finish, ink: u32, accent: u32, knob: KnobKind, body: u32, mark: u32, trim: Trim) -> Look {
    Look { plate: Plate { color, finish }, ink, accent, knob, body, mark, trim }
}

use Finish::{Anodized, Brushed, Enamel, Hammertone, Wrinkle};
use KnobKind::{Capped, Dial, Encoder, Fluted, Pointer, Skirted};
use Trim::{Band, Ends, Frame, Inset, Plain, Underline};

const WHITE: u32 = 0xf2f0e8;
const BLACK: u32 = 0x141414;
const CREAM: u32 = 0xe9dfc2;

/// Every unit's look, by its Guitarix id
#[rustfmt::skip]
const LOOKS: &[(&str, Look)] = &[
    // ---- the amp and what belongs to it: black wrinkle and gold, cream skirted knobs
    ("ampstack", look(0x1b1b1d, Wrinkle, 0xd9b45a, 0xc9a14a, Skirted, 0xe6dcc0, 0x1a1a1a, Underline)),
    ("poweramp", look(0x232326, Wrinkle, 0xd9b45a, 0xc9a14a, Skirted, 0x26262a, 0xe9dfc2, Frame)),
    ("ampmodul", look(0x2a2523, Wrinkle, CREAM, 0x8c2f22, Skirted, 0xe6dcc0, 0x1a1a1a, Band)),
    ("amp.tonestack", look(0xc9bd9a, Enamel, 0x2b2118, 0x6b3f22, Skirted, 0x1e1e20, WHITE, Underline)),
    ("cab", look(0x3a2c20, Wrinkle, CREAM, 0xb08a4a, Pointer, 0x1c1c1e, CREAM, Ends)),
    ("pre", look(0x54585c, Hammertone, WHITE, 0xc9a14a, Pointer, 0x18181a, WHITE, Plain)),
    ("IR", look(0x15171a, Anodized, 0x9fd0ff, 0x2f7fd0, Encoder, 0x2a2d32, 0x9fd0ff, Inset)),
    ("tonemodul", look(0xb7b9bb, Brushed, BLACK, 0x7a1f1f, Fluted, 0x1f1f21, WHITE, Underline)),
    // ---- wahs: black wrinkle, each its own
    ("crybaby", look(0x18181a, Wrinkle, WHITE, 0xb8b8b8, Pointer, 0x101012, WHITE, Frame)),
    ("GCB_95", look(0x1c1c1e, Wrinkle, 0xe8d9a0, 0xb02a22, Pointer, 0x101012, 0xe8d9a0, Band)),
    ("wah", look(0x8e9296, Hammertone, BLACK, 0x1d1d1f, Capped, 0x1a1a1c, 0xc8c8c8, Ends)),
    ("rolandwah", look(0x9a9c9e, Enamel, BLACK, 0xe0661e, Pointer, 0x1a1a1c, 0xe0661e, Band)),
    // ---- the famous pedals in their colors
    ("ts9sim", look(0x3f9a5c, Enamel, WHITE, 0x1f5a34, Pointer, 0x161618, WHITE, Plain)),
    ("aclipper", look(0x141416, Wrinkle, WHITE, WHITE, Pointer, 0x0e0e10, WHITE, Frame)),
    ("mxrdis", look(0xe2b21c, Enamel, BLACK, BLACK, Pointer, 0x141416, WHITE, Plain)),
    ("bossds1", look(0xe6702a, Enamel, BLACK, BLACK, Pointer, 0x141416, WHITE, Inset)),
    ("bmp", look(0xbfc2c5, Brushed, BLACK, 0xb3231d, Capped, 0x141416, WHITE, Underline)),
    ("muff", look(0x1a1a1c, Enamel, WHITE, 0xb3231d, Capped, 0x101012, WHITE, Band)),
    ("fuzzface", look(0x9c2a22, Hammertone, WHITE, WHITE, Capped, 0x121214, 0xd8d8d8, Plain)),
    ("fuzzfacefm", look(0x2f5fa3, Hammertone, WHITE, WHITE, Capped, 0x121214, 0xd8d8d8, Plain)),
    ("fuzzfacerm", look(0x5f6266, Hammertone, WHITE, 0xd9b45a, Capped, 0x121214, 0xd8d8d8, Plain)),
    ("rangem", look(0x777b80, Hammertone, BLACK, BLACK, Pointer, 0xe6dcc0, 0x1a1a1a, Frame)),
    ("scream", look(0xc8b48a, Enamel, 0x3a2412, 0x8c2f22, Pointer, 0x241a12, CREAM, Underline)),
    ("lpbboost", look(0xc3c5c7, Brushed, BLACK, 0x1f5fa8, Pointer, 0x141416, WHITE, Band)),
    ("hogsfoot", look(0xc3c5c7, Brushed, BLACK, 0x2a8a4a, Pointer, 0x141416, WHITE, Band)),
    ("mole", look(0xc3c5c7, Brushed, BLACK, 0x6a3fa0, Pointer, 0x141416, WHITE, Band)),
    ("foxeylady", look(0x1d1d20, Enamel, 0xf0c8e0, 0xc23a8a, Capped, 0x101012, 0xf0c8e0, Underline)),
    ("cstbt1", look(0xd8762a, Hammertone, BLACK, BLACK, Skirted, 0x141416, WHITE, Plain)),
    ("astrofuzz", look(0xb89a4a, Brushed, BLACK, 0x1d1d1f, Fluted, 0x1a1a1c, CREAM, Frame)),
    ("hornet", look(0xe8c81c, Enamel, BLACK, BLACK, Capped, 0x141416, 0xe8c81c, Ends)),
    ("ruin", look(0x161618, Wrinkle, 0xe04a3a, 0xb3231d, Pointer, 0x0e0e10, 0xe04a3a, Inset)),
    ("ffreak", look(0x5a3a86, Enamel, 0xf0e6ff, 0xe0b83a, Capped, 0x141416, 0xe0b83a, Band)),
    ("fumaster", look(0x3a6a4a, Hammertone, CREAM, CREAM, Skirted, 0x141416, CREAM, Plain)),
    ("fuzzdrive", look(0x2a4a7a, Enamel, WHITE, 0xe0b83a, Pointer, 0x141416, WHITE, Underline)),
    ("eldist", look(0xe6dcc0, Enamel, 0x2b2118, 0x8c2f22, Pointer, 0x2b2118, CREAM, Plain)),
    ("buzz", look(0xeceae4, Enamel, BLACK, 0xb3231d, Fluted, 0x141416, WHITE, Frame)),
    ("bfuzz", look(0x1f2f52, Hammertone, WHITE, 0xc0c4c8, Capped, 0x101012, WHITE, Ends)),
    ("axface", look(0xaeb2b6, Hammertone, BLACK, 0x2f5fa3, Fluted, 0x141416, WHITE, Underline)),
    ("coverd", look(0xb8923a, Enamel, BLACK, 0x3a2412, Pointer, 0x141416, CREAM, Plain)),
    ("overdrive", look(0xd8a62a, Enamel, BLACK, 0x3a2412, Skirted, 0x141416, WHITE, Underline)),
    ("highbooster", look(0xb7a06a, Hammertone, BLACK, BLACK, Pointer, 0x241a12, CREAM, Plain)),
    ("buffb", look(0x6e7276, Anodized, WHITE, 0xc0c4c8, Pointer, 0x141416, WHITE, Plain)),
    ("trbuff", look(0x3a3d41, Anodized, WHITE, 0xc0c4c8, Pointer, 0x141416, WHITE, Plain)),
    ("susta", look(0x2a7a7a, Enamel, WHITE, 0x0f3f3f, Capped, 0x141416, WHITE, Band)),
    ("hfb", look(0x8fc0de, Enamel, BLACK, 0x1f4f7a, Pointer, 0x141416, WHITE, Underline)),
    ("thick_distortion", look(0x5a3a26, Hammertone, CREAM, 0xd8a62a, Skirted, 0x141416, CREAM, Plain)),
    ("distortion2", look(0x6a1f24, Enamel, CREAM, 0xd9b45a, Capped, 0x141416, CREAM, Frame)),
    ("bitdowner", look(0x2b2e33, Anodized, 0x7fe08a, 0x2f9f4a, Encoder, 0x202327, 0x7fe08a, Inset)),
    ("gx_distortion", look(0x232326, Anodized, 0xf0a060, 0xb3231d, Capped, 0x141416, 0xf0a060, Inset)),
    ("mbd", look(0x2a2a2e, Brushed, 0xf0d0a0, 0xc8641e, Capped, 0x141416, 0xf0d0a0, Underline)),
    ("mbclip", look(0x34373c, Anodized, WHITE, 0xb3231d, Fluted, 0x141416, WHITE, Band)),
    ("bboom", look(0x26221e, Wrinkle, 0xe8c070, 0xe8c070, Skirted, 0x141416, 0xe8c070, Frame)),
    // ---- modulation: blues, violets, the vibes in hammered grey
    ("chorus", look(0x3f7fbf, Enamel, WHITE, 0x1f4f8f, Pointer, 0x141416, WHITE, Band)),
    ("chorus_mono", look(0x6fb2d8, Enamel, BLACK, 0x1f4f8f, Pointer, 0x141416, WHITE, Plain)),
    ("mbchor", look(0x243a5a, Anodized, 0xbfe0ff, 0x4f9fe0, Capped, 0x16181c, 0xbfe0ff, Inset)),
    ("flanger", look(0x6a3f9a, Enamel, WHITE, 0x3a1f5a, Capped, 0x141416, WHITE, Underline)),
    ("flanger_mono", look(0x8a5fb8, Enamel, WHITE, 0x3a1f5a, Pointer, 0x141416, WHITE, Plain)),
    ("flanger_mono_gx", look(0x2a2038, Anodized, 0xe0c8ff, ORANGE, Encoder, 0x1c1826, 0xe0c8ff, Frame)),
    ("phaser", look(0xe08a1e, Enamel, BLACK, BLACK, Skirted, 0x141416, WHITE, Band)),
    ("phaser_mono", look(0xe8a84a, Enamel, BLACK, BLACK, Pointer, 0x141416, WHITE, Plain)),
    ("tremolo", look(0x7a4a2a, Hammertone, CREAM, CREAM, Skirted, 0xe6dcc0, 0x1a1a1a, Underline)),
    ("univibe", look(0x6a6e72, Hammertone, WHITE, 0xd9b45a, Skirted, 0x141416, WHITE, Frame)),
    ("univibe_mono", look(0x8a8e92, Hammertone, BLACK, 0x2a2a2e, Skirted, 0x141416, WHITE, Plain)),
    ("ring_modulator", look(0x3f6a4a, Brushed, WHITE, 0xd0d4d8, Dial, 0x1a1c1e, WHITE, Underline)),
    ("ringModulatorSt", look(0x2f4f3a, Brushed, WHITE, 0xd0d4d8, Dial, 0x1a1c1e, WHITE, Frame)),
    ("smbPitchShift", look(0x1a1c22, Anodized, 0xffd070, 0xe0a030, Encoder, 0x24262c, 0xffd070, Inset)),
    ("feedback", look(0x4a1f1f, Wrinkle, 0xf0c0a0, 0xe04a3a, Pointer, 0x141416, 0xf0c0a0, Plain)),
    // ---- delays and echoes: the studio's blues and blacks
    ("echo", look(0x2a5a6a, Enamel, WHITE, 0xd8e8f0, Pointer, 0x141416, WHITE, Plain)),
    ("delay", look(0x1f3f6a, Enamel, WHITE, 0xd8e8f0, Capped, 0x141416, WHITE, Underline)),
    ("dide", look(0x16181c, Anodized, 0x7fd0ff, 0x2f8fd0, Encoder, 0x24272c, 0x7fd0ff, Inset)),
    ("didest", look(0x1c1e24, Anodized, 0xa0e0c0, 0x2fa07a, Encoder, 0x24272c, 0xa0e0c0, Inset)),
    ("mbe", look(0x2a3440, Brushed, WHITE, 0x5fb0e0, Capped, 0x141416, WHITE, Band)),
    ("mbdel", look(0x343a2a, Brushed, WHITE, 0xb0d05f, Capped, 0x141416, WHITE, Band)),
    ("duckDelay", look(0xd8c02a, Enamel, BLACK, BLACK, Pointer, 0x141416, WHITE, Ends)),
    ("duckDelaySt", look(0xc8a81e, Enamel, BLACK, BLACK, Capped, 0x141416, WHITE, Frame)),
    ("reversedelay", look(0x3a2a5a, Anodized, 0xe0d0ff, 0x9a7fe0, Dial, 0x1c1826, 0xe0d0ff, Underline)),
    ("stereodelay", look(0x9aa0a6, Brushed, BLACK, 0x1f3f6a, Fluted, 0x141416, WHITE, Underline)),
    ("stereoecho", look(0xb0a890, Brushed, BLACK, 0x5a3a26, Fluted, 0x141416, WHITE, Underline)),
    // ---- reverbs
    ("freeverb", look(0x7a8a9a, Enamel, WHITE, 0x2a3a4a, Pointer, 0x141416, WHITE, Plain)),
    ("stereoverb", look(0x56687a, Anodized, WHITE, 0xc0d0e0, Capped, 0x141416, WHITE, Frame)),
    ("zita_rev1", look(0x17181b, Anodized, 0xe8e8e8, 0xc8372a, Dial, 0x26282c, 0xe8e8e8, Inset)),
    ("dattorros_progenitor", look(0xcabf9f, Brushed, 0x2b2118, 0x6a1f24, Fluted, 0x1f1f21, CREAM, Underline)),
    // ---- equalizers and filters: the studio's aluminum
    ("eqs", look(0xb9bcbf, Brushed, BLACK, 0x1f3f6a, Fluted, 0x1f1f21, WHITE, Inset)),
    ("eq", look(0xa9adb1, Brushed, BLACK, 0x7a1f1f, Dial, 0x1f1f21, WHITE, Underline)),
    ("graphiceq", look(0x1e2024, Anodized, WHITE, ORANGE, Pointer, 0x141416, WHITE, Inset)),
    ("baxandall", look(0xd0c8b0, Enamel, 0x2b2118, 0x2b2118, Skirted, 0x1e1e20, CREAM, Frame)),
    ("biquad", look(0x4a4e52, Anodized, WHITE, 0x9fd0ff, Encoder, 0x24272c, 0x9fd0ff, Plain)),
    ("low_highpass", look(0x8a8e92, Brushed, BLACK, BLACK, Fluted, 0x1f1f21, WHITE, Frame)),
    ("moog", look(0x1c1c1e, Enamel, CREAM, 0x7a4a2a, Skirted, 0x141416, CREAM, Ends)),
    // ---- dynamics
    ("compressor", look(0x3a5a7a, Anodized, WHITE, 0xd8e8f0, Fluted, 0x141416, WHITE, Underline)),
    ("expander", look(0x4a6a5a, Anodized, WHITE, 0xd8f0e0, Fluted, 0x141416, WHITE, Underline)),
    ("abgate", look(0x2a2a2e, Brushed, 0xf0e0a0, 0xd8b02a, Capped, 0x141416, 0xf0e0a0, Frame)),
    ("mbc", look(0x26303c, Anodized, WHITE, 0x4f9fe0, Capped, 0x16181c, WHITE, Inset)),
    ("mbcs", look(0x30262e, Anodized, WHITE, 0xe04f8f, Capped, 0x16181c, WHITE, Inset)),
    // ---- the rest
    ("gain", look(0x5a5e62, Brushed, WHITE, ORANGE, Skirted, 0x141416, WHITE, Plain)),
    ("panoram_enhancer", look(0x2a3a3a, Anodized, 0xc0f0f0, 0x4fc0c0, Dial, 0x1a2224, 0xc0f0f0, Underline)),
    ("bassEnhancer", look(0x2e2620, Hammertone, 0xf0d0a0, 0xc8641e, Skirted, 0x141416, 0xf0d0a0, Plain)),
];

/// How a unit's legends are made
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Legend {
    /// Thin silk-screen
    Silk,
    /// Heavy silk-screen, as on a stompbox
    Bold,
    /// A filled box of the ink's color with the legend in the plate's
    Inverse,
    /// The legend in a thin box
    Boxed,
    /// Engraved in the metal: dark, with the light caught on its lower edge
    Engraved,
    /// Embossing tape from a label maker: a glossy strip with raised white letters
    Tape,
    /// A small aluminum tag held by two rivets, its legend stamped black
    Tag,
}

fn luminance(color: u32) -> f32 {
    let c = Rgba::hex(color);
    0.3 * c.r + 0.59 * c.g + 0.11 * c.b
}

/// The legends of a unit: the pedal's own where it copies one, else what its metal asks (tape and tags on hammered
/// and wrinkled boxes, engraving on bright brushed metal, stompbox print on enamel), one of two by the unit's name
pub fn legend_of(unit: &str) -> Legend {
    let l = look_of(unit);
    let odd = unit.bytes().map(u32::from).sum::<u32>() % 2 == 1;
    match unit {
        "aclipper" | "ruin" => Legend::Inverse,
        "ts9sim" | "mxrdis" | "bossds1" | "bmp" | "muff" | "lpbboost" | "hogsfoot" | "mole" => Legend::Bold,
        "fuzzface" | "fuzzfacefm" | "fuzzfacerm" | "ampstack" => Legend::Silk,
        "crybaby" | "GCB_95" | "cab" => Legend::Tag,
        "rangem" | "cstbt1" | "tremolo" => Legend::Tape,
        _ => match l.plate.finish {
            Hammertone => if odd { Legend::Tape } else { Legend::Tag },
            Wrinkle => if odd { Legend::Tag } else { Legend::Silk },
            Brushed if luminance(l.plate.color) > 0.5 && l.trim != Inset => Legend::Engraved,
            Brushed => Legend::Silk,
            Enamel => if odd { Legend::Bold } else { Legend::Boxed },
            Anodized | Finish::Tolex | Finish::WoodCheeks | Finish::DiamondPlate => if odd { Legend::Silk } else { Legend::Inverse },
        },
    }
}

fn hex_of(c: Rgba) -> u32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (b(c.r) << 16) | (b(c.g) << 8) | b(c.b)
}

/// One legend at `x` (its middle, or its left end for `Align::Left`), its capitals' top at `y`
fn legend(c: &mut Canvas, l: Look, kind: Legend, x: f32, y: f32, s: &str, size: f32, align: Align) {
    if s.is_empty() {
        return;
    }
    let tw = kit::text_width(s, size);
    let left = if align == Align::Left { x } else { x - tw / 2.0 };
    let mid = left + tw / 2.0;
    match kind {
        Legend::Silk => kit::text(c, mid, y, s, size, l.ink, Align::Center),
        Legend::Bold => kit::text_bold(c, mid, y, s, size, l.ink, Align::Center),
        Legend::Inverse => {
            kit::round_rect(c, left - 3.0, y - 2.5, tw + 6.0, size + 5.0, 1.2, Rgba::hex(l.ink));
            kit::text_bold(c, mid, y, s, size, l.plate.color, Align::Center);
        }
        Legend::Boxed => {
            let (x0, y0, x1, y1) = (left - 3.0, y - 2.5, left + tw + 3.0, y + size + 2.5);
            for (a, b) in [((x0, y0), (x1, y0)), ((x0, y1), (x1, y1)), ((x0, y0), (x0, y1)), ((x1, y0), (x1, y1))] {
                kit::rule(c, a, b, 0.7, l.ink);
            }
            kit::text(c, mid, y, s, size, l.ink, Align::Center);
        }
        Legend::Engraved => {
            let plate = Rgba::hex(l.plate.color);
            kit::text_bold(c, mid + 0.5, y + 0.7, s, size, hex_of(kit::shade(plate, 0.35)), Align::Center);
            kit::text_bold(c, mid, y, s, size, hex_of(kit::shade(plate, -0.75)), Align::Center);
        }
        Legend::Tape => {
            // the tape in the accent's color where that is dark enough to carry white letters, else black
            let tape = if luminance(l.accent) < 0.4 && l.accent != l.plate.color { l.accent } else { 0x121214 };
            let (x0, y0, w, h) = (left - 4.0, y - 3.0, tw + 8.0, size + 6.0);
            c.fill_rect(x0 + 0.6, y0 + 0.8, w, h, Rgba::alpha(0, 0, 0, 70));
            c.fill_rect(x0, y0, w, h, Rgba::hex(tape));
            c.fill_rect(x0, y0, w, 1.0, Rgba::alpha(255, 255, 255, 60));
            c.fill_rect(x0, y0 + h - 1.0, w, 1.0, Rgba::alpha(0, 0, 0, 90));
            // the raised letters: stretched white, a shadow under them
            kit::text_bold(c, mid + 0.4, y + 0.6, s, size, 0x000000, Align::Center);
            kit::text_bold(c, mid, y, s, size, 0xf4f4f0, Align::Center);
        }
        Legend::Tag => {
            let (x0, y0, w, h) = (left - 7.0, y - 3.0, tw + 14.0, size + 6.0);
            c.fill_rect(x0 + 0.6, y0 + 0.8, w, h, Rgba::alpha(0, 0, 0, 80));
            kit::gradient_rect(c, x0, y0, w, h, Rgba::hex(0xd6d8da), Rgba::hex(0xa9acaf));
            c.fill_rect(x0, y0, w, 0.8, Rgba::alpha(255, 255, 255, 120));
            c.fill_rect(x0, y0 + h - 0.8, w, 0.8, Rgba::alpha(0, 0, 0, 110));
            for rx in [x0 + 2.6, x0 + w - 2.6] {
                c.fill_circle(rx, y0 + h / 2.0, 1.3, &Paint::Solid(Rgba::hex(0x6a6d70)));
                c.fill_circle(rx - 0.3, y0 + h / 2.0 - 0.3, 0.6, &Paint::Solid(Rgba::hex(0xe8eaec)));
            }
            kit::text_bold(c, mid, y, s, size, 0x161618, Align::Center);
        }
    }
}

/// The look of a unit
pub fn look_of(unit: &str) -> Look {
    LOOKS.iter().find(|(id, _)| *id == unit).map_or(LOOKS[0].1, |(_, l)| *l)
}

/// A knob of the unit: the legacy size in the unit's kind and colors
pub fn knob(l: Look, k: K) -> RackKnob {
    let d = match k {
        K::Small => 24,
        K::Mid => 48,
        K::Big => 66,
        _ => 36,
    };
    RackKnob::new(l.knob, d, l.body, l.mark)
}

/// Ink that reads on `color`
fn ink_on(color: u32) -> u32 {
    let c = Rgba::hex(color);
    if 0.3 * c.r + 0.59 * c.g + 0.11 * c.b > 0.45 { BLACK } else { WHITE }
}

/// The unit's model number: the house's prefix and its place in the catalogue
pub fn model(index: usize) -> String {
    format!("GX-{}", 101 + index)
}

/// A silk-screened label's capital height from the legacy label's pixel size
fn label_size(px: u32) -> f32 {
    (px as f32 * 0.42).clamp(3.6, 6.0)
}

fn is_knob(k: K) -> bool {
    matches!(k, K::Small | K::SmallR | K::Mid | K::Big)
}

/// The centre of a knob of the legacy layout (its widget's box is the image and a margin)
pub fn knob_center(it: &Item) -> (f32, f32) {
    let (w, h) = super::guitarix::knob_kind(it.k).size();
    (it.x + w / 2.0, it.y + h / 2.0)
}

/// The Fuzz Face's face: the round box drawn around the knobs, which are its eyes, and the smile under them
fn face(c: &mut Canvas, u: &Unit, place: &impl Fn(&Item) -> Item, l: Look) {
    let eyes: Vec<(f32, f32)> = u.items.iter().filter(|i| is_knob(i.k)).map(|i| knob_center(&place(i))).collect();
    if eyes.is_empty() {
        return;
    }
    let (x0, x1) = eyes.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), e| (a.min(e.0), b.max(e.0)));
    let y = eyes.iter().map(|e| e.1).sum::<f32>() / eyes.len() as f32;
    let (cx, rx, ry) = ((x0 + x1) / 2.0, (x1 - x0) / 2.0 + 52.0, 56.0);
    let cy = y.clamp(ry + 22.0, (c.height as f32 / c.scale) - ry - 3.0);
    let at = |deg: f32, k: f32| {
        let a = deg.to_radians();
        (cx + rx * k * a.cos(), cy + ry * k * a.sin())
    };
    let rim = Paint::Solid(kit::shade(Rgba::hex(l.plate.color), -0.45));
    let light = Paint::Solid(Rgba::alpha(255, 255, 255, 60));
    for k in 0..72 {
        let (a, b) = (k as f32 * 5.0, (k + 1) as f32 * 5.0);
        c.line(at(a, 1.0), at(b, 1.0), 2.2, Cap::Round, &rim);
        if (180.0..360.0).contains(&a) {
            c.line(at(a, 0.975), at(b, 0.975), 0.8, Cap::Round, &light);
        }
    }
    let ink = Paint::Solid(Rgba::hex(l.ink));
    for k in 0..20 {
        let (a, b) = (40.0 + k as f32 * 5.0, 45.0 + k as f32 * 5.0);
        c.line(at(a, 0.8), at(b, 0.8), 1.6, Cap::Round, &ink);
    }
}

fn draw(c: &mut Canvas, index: usize, u: &Unit) {
    let l = look_of(u.unit);
    let ((w, h), place) = rack_fit(u);
    kit::plate(c, w, h, l.plate);
    let accent = Rgba::hex(l.accent);
    let mut title_ink = l.ink;
    match l.trim {
        Plain => {}
        Band => {
            c.fill_rect(0.0, 1.0, w, 19.0, accent);
            c.fill_rect(0.0, 20.0, w, 1.0, Rgba::alpha(0, 0, 0, 90));
            title_ink = ink_on(l.accent);
        }
        Underline => kit::rule(c, (HANDLE + 2.0, 19.0), (w - HANDLE - 2.0, 19.0), 1.4, l.accent),
        Inset => {
            // (the DS-1's black control panel on its orange box)
            let field = if u.unit == "bossds1" { Rgba::hex(0x161618) } else { kit::shade(Rgba::hex(l.plate.color), -0.32) };
            kit::round_rect(c, HANDLE - 4.0, 21.0, w - 2.0 * HANDLE + 8.0, h - 26.0, 4.0, field);
            c.fill_rect(HANDLE - 2.0, 21.0, w - 2.0 * HANDLE + 4.0, 1.0, Rgba::alpha(0, 0, 0, 120));
            c.fill_rect(HANDLE - 2.0, h - 6.0, w - 2.0 * HANDLE + 4.0, 1.0, Rgba::alpha(255, 255, 255, 30));
        }
        Ends => {
            c.fill_rect(1.0, 1.0, HANDLE - 5.0, h - 2.0, accent);
            c.fill_rect(w - HANDLE + 4.0, 1.0, HANDLE - 5.0, h - 2.0, accent);
        }
        Frame => {
            for (a, b) in [
                ((HANDLE - 4.0, 4.0), (w - HANDLE + 4.0, 4.0)),
                ((HANDLE - 4.0, h - 4.0), (w - HANDLE + 4.0, h - 4.0)),
                ((HANDLE - 4.0, 4.0), (HANDLE - 4.0, h - 4.0)),
                ((w - HANDLE + 4.0, 4.0), (w - HANDLE + 4.0, h - 4.0)),
            ] {
                kit::rule(c, a, b, 0.9, l.accent);
            }
        }
    }
    // the mounting screws, each slot at its own angle, and the house's orange jewel
    let screws: &[(f32, f32)] = if h > 80.0 { &[(13.0, 11.0), (13.0, -11.0), (-13.0, 11.0), (-13.0, -11.0)] } else { &[(13.0, 0.0), (-13.0, 0.0)] };
    for (k, (sx, sy)) in screws.iter().enumerate() {
        let x = if *sx < 0.0 { w + sx } else { *sx };
        let y = if *sy < 0.0 { h + sy } else if *sy == 0.0 { h / 2.0 } else { *sy };
        kit::screw(c, x, y, 4.2, kit::noise(index as u32 * 4 + k as u32) * 180.0);
    }
    if h > 80.0 {
        kit::jewel(c, 13.0, h / 2.0, 3.4, ORANGE, 1.0);
    }
    // the title, and the house's nameplate with the model number before it
    let kind = legend_of(u.unit);
    if l.trim == Band || matches!(kind, Legend::Silk | Legend::Bold | Legend::Boxed) {
        kit::text_bold(c, HANDLE + 4.0, 7.0, u.title, 6.4, title_ink, Align::Left);
    } else {
        legend(c, l, kind, HANDLE + 9.0, 7.0, u.title, 6.0, Align::Left);
    }
    let brand = "GUITARIX";
    let bw = kit::text_width(brand, 4.6) + 10.0;
    let bx = w - HANDLE - 4.0 - bw;
    kit::round_rect(c, bx, 4.5, bw, 11.5, 2.0, Rgba::hex(0x0d0d0e));
    c.fill_rect(bx + 1.0, 5.0, bw - 2.0, 0.8, Rgba::alpha(255, 255, 255, 40));
    kit::text_bold(c, bx + bw / 2.0, 8.0, brand, 4.6, ORANGE, Align::Center);
    kit::text(c, bx - 6.0, 8.2, &model(index), 4.2, title_ink, Align::Right);
    // what the pedal it copies is known by
    let mut l = l;
    match u.unit {
        "bossds1" => l.ink = WHITE,
        "fuzzface" | "fuzzfacefm" | "fuzzfacerm" | "axface" => face(c, u, &place, l),
        _ => {}
    }
    // the legends and the knobs' scales
    for it in u.items {
        let it = place(it);
        if it.view != 255 {
            continue;
        }
        if it.k == K::Label {
            let size = label_size(it.a);
            legend(c, l, kind, it.x + it.w / 2.0, it.y + 4.0, it.name.trim(), size, Align::Center);
        } else if is_knob(it.k) && it.cond == 0 {
            let r = f32::from(knob(l, it.k).d) / 2.0;
            let ticks = if it.k == K::Big { 21 } else { 11 };
            kit::scale(c, knob_center(&it), r + 3.0, ticks, 2.4, l.ink);
        }
    }
}

/// The plate as a surface: `SurfaceSpec::tag` is the unit's place in the table
pub fn skin_surface(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    if let Some(u) = UNITS.get(cx.tag as usize) {
        draw(c, cx.tag as usize, u);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every unit has a look of its own, and no two units look the same
    #[test]
    fn every_unit_has_its_own_look() {
        for u in UNITS {
            assert!(LOOKS.iter().any(|(id, _)| *id == u.unit), "{} has no look", u.unit);
        }
        for (i, (a, la)) in LOOKS.iter().enumerate() {
            assert!(UNITS.iter().any(|u| u.unit == *a), "{a} is no unit");
            for (b, lb) in &LOOKS[i + 1..] {
                let same = la.plate == lb.plate && la.accent == lb.accent && la.knob == lb.knob && la.trim == lb.trim;
                assert!(!same, "{a} and {b} look the same");
            }
        }
    }

    /// The legends read on their plate
    #[test]
    fn the_ink_reads_on_the_plate() {
        let lum = |c: u32| {
            let c = Rgba::hex(c);
            0.3 * c.r + 0.59 * c.g + 0.11 * c.b
        };
        for (id, l) in LOOKS {
            // (the DS-1's ink is its title's, on the orange: the legends on its black panel are white)
            let plate = if l.trim == Trim::Inset && *id != "bossds1" { lum(l.plate.color) * 0.68 } else { lum(l.plate.color) };
            assert!((lum(l.ink) - plate).abs() > 0.3, "{id}: ink {:.2} on plate {:.2}", lum(l.ink), plate);
        }
    }
}
