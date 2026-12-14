//! Room Reverbs (N04 of docs/ladspa-port-inventory.md): three algorithmic reverbs of the LADSPA sets the legacy program
//! ships, one under each Algorithm choice (the field `algorithm`):
//! - `gverb` (GVerb, Juhana Sadeharju, LADSPA wrapper by Steve Harris): a four-line feedback delay network in a room of
//!   a size in metres, with a tapped early section, input damping and per-line dampers; a mono input, a stereo output
//!   that carries the dry signal too (`Dry`, at -70 dB as the default);
//! - `jvrev` (JVRev, Tim Goetze, caps: a rewrite of STK's Stanford reverb): three allpass lattices into four combs
//!   whose feedback sets the decay (T60), mixed with the dry signal by `Blend`; a mono input, a stereo output;
//! - `tap` (TAP Reverberator, Tom Szilagyi): comb and allpass networks of 43 room types (the field `tapRoom`, the
//!   table of `tap_reverb_presets.h`), with the switches for combs, allpasses, the bandpass and the enhanced stereo;
//!   a stereo input and output, computed in the original's fixed point (signed 32-bit words, 2 147 483 per full scale).
//!
//! The unit (its rack face is the one of `panels/rack/roomreverbs.rs`: "VELDARO MVR-4 MULTI-VERB", a digital
//! multi-effect rack of the nineties with a reverb page of algorithm names) is the same three algorithms ported from
//! their C and C++ to Rust and proven against the compiled originals (`tests/room_reverbs.rs`, the references of
//! `tests/data/roomreverbs/`). The arithmetic is the original's, in the original's order, with the single precision of the
//! C as `f32` and its `double` promotions as `f64`; where the compiler fuses a multiply and an add (the references are
//! built with clang on arm64), the port fuses the same products (`mul_add`). The original runs its setters once per host
//! block; the port cuts the block into pieces at each event (the framework's grid), and a piece goes from the settings at
//! its start to those at its end, frame by frame (the knobs' ramps). The levels (dry, early, tail, the TAP's dry and wet),
//! the dampers, the T60, the blend, the decay and the TAP's feedbacks glide linearly; a constant setting is the original's
//! value exactly. The original's taps keep the decay of the block before (it sets the room, then the time), so the port
//! keeps that: the taps' decay is the time at the start of each 256-frame block (7 s for the first).
//!
//! Departures: (1) the early section's line is 44 000 samples at the rates the original was built for and longer at higher
//! rates (the longest tap, the room at 300 m, reaches past 44 000 samples at 192 kHz; the original reads outside its line
//! there, the port reads the sample the tap names). (2) The room size is clamped to its range, 1 to 300 m (a longer room
//! would reach past the lines). (3) A change of room is a crossfade: a second GVerb engine starts at the new room, fed the same input, and the two outputs
//! fade over 100 ms; the old engine keeps its tail during the fade, and a further change during a fade starts the incoming
//! engine again. Both engines are allocated at the build. A delay length is never slewed (that would be a Doppler sweep).
//! (4) The feedback lines and the filters are flushed below the flush floor (GVerb's flush_to_zero, as the diffusers are).
//!
//! Measured (48 kHz, the test's cases): GVerb matches its reference to -108 to -113 dB and JVRev to -136 to -147 dB.
//! TAP is -70 to -93 dB: its reference is built with `-ffast-math`, which reassociates the float sums of its filters
//! differently at each call site (the same sources built with those flags reproduce the shipped file bit for bit, built
//! without them they do not), so the port drifts from it by integer LSBs that the feedback (a high-pass with a pole near
//! 1) carries. Its block energies agree to 0.001 dB. The fast-math division by a constant is taken as a multiplication by
//! its reciprocal, as the reference does.
//!
//! Mono channels (`MONO_REST`): the algorithms take one signal in (GVerb and JVRev the mean of the two sides, as Calf's
//! Mono Input does) and give two sides out, which the channel folds to its mean. The TAP's enhanced stereo rests at
//! 0 on a mono channel (its two sides are then alike).
//!
//! The denormal guard of JVRev (caps' `normal`, an offset of 5e-14 added and taken back per block, its sign flipped
//! every block) is kept as an offset of +5e-14 without the flip: the flip changes a sum by less than one unit of the
//! last place of a value near 1e-13, below every residue measured here. Latency: none (none of the three reports one).
//!
//! Parameters (keys, ranges and defaults as the LADSPA hints; a switch is a stepped 0-1 parameter, default 1):
//! `gvRoomSize` (1-300 m, 75.75), `gvRevTime` (0.1-30 s, 7.575), `gvDamping` (0-1, 0.5), `gvBandwidth` (0-1, 0.75),
//! `gvDry` (-70-0 dB, -70), `gvEarly` (-70-0 dB, 0), `gvTail` (-70-0 dB, -17.5); `jvT60` (0-4.6 s, 2.3), `jvBlend`
//! (0-0.28, 0.07); `tapDecay` (0-10 000 ms, 2500), `tapDry` and `tapWet` (-70 to 10 dB, 0), `tapCombs`,
//! `tapAllpasses`, `tapBandpass`, `tapStereo` (switches). Fields: `algorithm` (`gverb`, `jvrev`, `tap`; `gverb`) and
//! `tapRoom` (the 43 room types by their RDF names, lowerCamel, in the table's order; `afterBurn`, the RDF's default). The parameters of the algorithms not
//! chosen do nothing. A change of the algorithm rebuilds the unit (its tail stays with the old one); a change of the room
//! keeps the sound (the TAP's delay lines go on, as the original's do on a change of type).
//!
//! Sources (read only, legado/plugins/LadspaEffect): `swh/ladspa/gverb_1216.c`, `swh/ladspa/gverb/{gverb.c,
//! gverbdsp.c,gverb.h,gverbdsp.h}` (GPL, Copyright (C) 1999 Juhana Sadeharju); `caps/Reverb.cc`, `caps/Reverb.h`,
//! `caps/basics.h`, `caps/dsp/Delay.h`, `caps/dsp/util.h` (GPL, Copyright 2002-7 Tim Goetze); `tap/tap-plugins/
//! tap_reverb.c`, `tap_reverb.h`, `tap_reverb_presets.h` (GPL, Copyright (C) 2004 Tom Szilagyi). Ported to Rust;
//! distributed under the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_dsp::small_effects::Ramp;
use lm_plugin::{BuildContext, Descriptor, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports};

pub const ID: &str = "roomreverbs";

/// The parameters, in the schema's order
const KEYS: [&str; 16] = [
    "gvRoomSize",
    "gvRevTime",
    "gvDamping",
    "gvBandwidth",
    "gvDry",
    "gvEarly",
    "gvTail",
    "jvT60",
    "jvBlend",
    "tapDecay",
    "tapDry",
    "tapWet",
    "tapCombs",
    "tapAllpasses",
    "tapBandpass",
    "tapStereo",
];
const GV_ROOM: usize = 0;
const GV_REVTIME: usize = 1;
const GV_DAMPING: usize = 2;
const GV_BANDWIDTH: usize = 3;
const GV_DRY: usize = 4;
const GV_EARLY: usize = 5;
const GV_TAIL: usize = 6;
const JV_T60: usize = 7;
const JV_BLEND: usize = 8;
const TAP_DECAY: usize = 9;
const TAP_DRY: usize = 10;
const TAP_WET: usize = 11;
const TAP_COMBS: usize = 12;
const TAP_ALLPASSES: usize = 13;
const TAP_BANDPASS: usize = 14;
const TAP_STEREO: usize = 15;

/// The choice field `algorithm`: its keys, in the order the engines are numbered
pub const ALGORITHM_KEYS: [&str; 3] = ["gverb", "jvrev", "tap"];
const GVERB: usize = 0;
const JVREV: usize = 1;

/// The choice field `tapRoom`: the room types of TAP's table, in its order
/// The choice field `tapRoom`: the room types of TAP's table, in its order, by their names in the RDF (`tap_reverb.rdf`,
/// lowerCamel); the first is the RDF's default
pub const ROOM_KEYS: [&str; 43] = [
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

/// The labels of the room types (the RDF's, what the rack face shows), in the order of [`ROOM_KEYS`]
pub const ROOM_LABELS: [&str; 43] = [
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

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.roomreverbs.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: None,
    build,
    // a change of the algorithm rebuilds the unit: its tail stays with the old one
    tests: TestHints { no_adopt: &["algorithm"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:roomreverbs", 2)
            .param(ParamSpec::new(KEYS[GV_ROOM], 1.0, 300.0, 75.75).unit("m"))
            .param(ParamSpec::new(KEYS[GV_REVTIME], 0.1, 30.0, 7.575).unit("s"))
            .param(ParamSpec::new(KEYS[GV_DAMPING], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[GV_BANDWIDTH], 0.0, 1.0, 0.75))
            .param(ParamSpec::new(KEYS[GV_DRY], -70.0, 0.0, -70.0).unit("dB"))
            .param(ParamSpec::new(KEYS[GV_EARLY], -70.0, 0.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[GV_TAIL], -70.0, 0.0, -17.5).unit("dB"))
            .param(ParamSpec::new(KEYS[JV_T60], 0.0, 4.6, 2.3).unit("s"))
            .param(ParamSpec::new(KEYS[JV_BLEND], 0.0, 0.28, 0.07))
            .param(ParamSpec::new(KEYS[TAP_DECAY], 0.0, 10_000.0, 2500.0).unit("ms"))
            .param(ParamSpec::new(KEYS[TAP_DRY], -70.0, 10.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[TAP_WET], -70.0, 10.0, 0.0).unit("dB"))
            .param(ParamSpec::new(KEYS[TAP_COMBS], 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[TAP_ALLPASSES], 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[TAP_BANDPASS], 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[TAP_STEREO], 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .field(FieldSpec::choice("algorithm", &ALGORITHM_KEYS, ALGORITHM_KEYS[GVERB]))
            .field(FieldSpec::choice("tapRoom", &ROOM_KEYS, ROOM_KEYS[0])),
    ]
}

type Params = Knobs<16>;

/// The original's float to integer conversion of a sample, the `(sample)` cast of the fixed-point TAP: truncation
/// toward zero, as C does it for values in range
#[inline]
fn trunc(x: f32) -> i32 {
    x as i32
}

/// C's `LIMIT(v, l, u)`
#[inline]
fn limit(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// caps' `clamp`: the value between the bounds (the port's `getport`)
#[inline]
fn clamp64(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// `DB_CO` and TAP's `db2lin`: a level in dB as a factor (0 below -90 dB)
#[inline]
fn db_co(g: f32) -> f32 {
    if g > -90.0 { 10f32.powf(g * 0.05) } else { 0.0 }
}

/// `f_round`: the nearest integer, ties to even (`lrintf`)
#[inline]
fn round_even(f: f32) -> f32 {
    f.round_ties_even()
}

/// GVerb's `flush_to_zero`: values of an exponent below 2^-111 (and the denormals) are zero
#[inline]
fn flush(f: f32) -> f32 {
    if (f.to_bits() & 0x7f80_0000) < 0x0800_0000 { 0.0 } else { f }
}

/// caps' denormal guard, the offset that is added and taken back (see the header)
const NOISE_FLOOR: f32 = 5e-14;

// ---------------------------------------------------------------------------------------------------------------------
// GVerb (gverb.c, gverbdsp.c, gverb_1216.c)

/// `ty_fixeddelay`: the sample written `n` writes ago is read back
#[derive(Clone, Debug)]
struct Fixed {
    buf: Vec<f32>,
    idx: usize,
}

impl Fixed {
    fn new(size: usize) -> Self {
        Self { buf: vec![0.0; size], idx: 0 }
    }

    #[inline]
    fn read(&self, n: usize) -> f32 {
        let size = self.buf.len();
        self.buf[(self.idx + size - n) % size]
    }

    /// The sample `n` writes ago, `n` fractional: between the two samples either side of it (exact when it is whole)
    #[inline]
    fn read_at(&self, n: f32) -> f32 {
        let whole = n as usize;
        let frac = n - whole as f32;
        if frac == 0.0 {
            self.read(whole)
        } else {
            (1.0 - frac) * self.read(whole) + frac * self.read(whole + 1)
        }
    }

    #[inline]
    fn write(&mut self, x: f32) {
        self.buf[self.idx] = x;
        self.idx = (self.idx + 1) % self.buf.len();
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// `ty_damper`: a one-pole low-pass whose damping is the share of the old value (the piece's damping, per sample)
#[derive(Clone, Copy, Debug, Default)]
struct Damper {
    delay: f32,
}

impl Damper {
    #[inline]
    fn run(&mut self, x: f32, damping: f32) -> f32 {
        let y = flush(f64::from(x).mul_add(1.0 - f64::from(damping), f64::from(self.delay * damping)) as f32);
        self.delay = y;
        y
    }
}

/// `ty_diffuser`: an allpass with its own delay line
#[derive(Clone, Debug)]
struct Diffuser {
    buf: Vec<f32>,
    idx: usize,
    coeff: f32,
}

impl Diffuser {
    fn new(size: usize, coeff: f32) -> Self {
        Self { buf: vec![0.0; size], idx: 0, coeff }
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let b = self.buf[self.idx];
        let w = flush((-b).mul_add(self.coeff, x));
        let y = w.mul_add(self.coeff, b);
        self.buf[self.idx] = w;
        self.idx = (self.idx + 1) % self.buf.len();
        y
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// The feedback matrix of the four lines (`gverb_fdnmatrix`)
#[inline]
fn fdn_matrix(a: [f32; 4]) -> [f32; 4] {
    let [dl0, dl1, dl2, dl3] = a;
    [
        0.5 * (dl0 + dl1 - dl2 - dl3),
        0.5 * (dl0 - dl1 - dl2 + dl3),
        0.5 * (-dl0 + dl1 - dl2 + dl3),
        0.5 * (dl0 + dl1 + dl2 + dl3),
    ]
}

const FDN: usize = 4;
/// The tapped early section's delay line (`fixeddelay_make(44000)`), at least this long
const TAP_LINE: usize = 44_000;

/// The length of the early section's line at a rate: the longest tap (the room at its largest, 300 m) reaches back
/// its own length, so the line is longer than that (at the rates the original's line was enough for, it is 44 000)
fn tap_line_len(rate: u32) -> usize {
    let largest = (rate as f32 * 300.0) * 0.00294;
    TAP_LINE.max(6 + round_even(0.410 * largest) as usize)
}

/// The settings of GVerb at one frame: the levels, the dampers, and the lengths and gains the room and the time set
/// (`gverb_set_roomsize`, `gverb_set_revtime`, ...). A piece's settings go from the ones at its start to the ones at its
/// end, frame by frame; the lengths are fractional in between (the lines are read between their samples)
#[derive(Clone, Copy, Debug, PartialEq)]
struct GvPoint {
    dry: f32,
    early: f32,
    tail: f32,
    damping: f32,
    input_damping: f32,
    len: [f32; FDN],
    gain: [f32; FDN],
    tap_len: [f32; FDN],
    tap_gain: [f32; FDN],
}

/// The host block of the original's settings (the session's 256 frames)
const BLOCK: usize = 256;

/// `gverb_set_revtime`'s decay per sample, for a time in seconds
fn decay_alpha(rate: u32, revtime: f32) -> f32 {
    let ga = 10f32.powf(-60.0f32 / 20.0f32);
    let n = f64::from(rate as f32 * revtime);
    ga.powf((1.0f64 / n) as f32)
}

impl GvPoint {
    /// The settings at one end of a piece: `v` gives each key's value there. The taps take the decay `tap_alpha`: the
    /// original sets the room before the time, so its taps keep the decay of the block before (see `Gverb::process`)
    fn at(rate: u32, v: impl Fn(usize) -> f32, tap_alpha: f32) -> Self {
        // the room's range (the schema's): a longer room would reach past the lines
        let room = clamp64(v(GV_ROOM), 1.0, 300.0);
        let roomsize = if room <= 1.0 || room.is_nan() { 1.0 } else { room };
        let largest = (rate as f32 * roomsize) * 0.00294;
        let fdn_len = [
            round_even(1.000_000 * largest),
            round_even(0.816_490 * largest),
            round_even(0.707_100 * largest),
            round_even(0.632_450 * largest),
        ];
        let tap_len = [
            5.0 + round_even(0.410 * largest),
            5.0 + round_even(0.300 * largest),
            5.0 + round_even(0.155 * largest),
            5.0 + round_even(0.000 * largest),
        ];
        let alpha = decay_alpha(rate, v(GV_REVTIME));
        Self {
            dry: db_co(v(GV_DRY)),
            early: db_co(v(GV_EARLY)),
            tail: db_co(v(GV_TAIL)),
            damping: v(GV_DAMPING),
            input_damping: (1.0 - f64::from(v(GV_BANDWIDTH))) as f32,
            len: fdn_len,
            gain: std::array::from_fn(|i| -alpha.powf(fdn_len[i])),
            tap_len,
            tap_gain: std::array::from_fn(|i| tap_alpha.powf(tap_len[i])),
        }
    }

    /// The settings `t` of the way from `a` to `b` (linear, as the knobs ramp)
    #[inline]
    fn mix(a: &Self, b: &Self, t: f32) -> Self {
        let l = |x: f32, y: f32| x + (y - x) * t;
        Self {
            dry: l(a.dry, b.dry),
            early: l(a.early, b.early),
            tail: l(a.tail, b.tail),
            damping: l(a.damping, b.damping),
            input_damping: l(a.input_damping, b.input_damping),
            len: std::array::from_fn(|i| l(a.len[i], b.len[i])),
            gain: std::array::from_fn(|i| l(a.gain[i], b.gain[i])),
            tap_len: std::array::from_fn(|i| l(a.tap_len[i], b.tap_len[i])),
            tap_gain: std::array::from_fn(|i| l(a.tap_gain[i], b.tap_gain[i])),
        }
    }
}

struct Gverb {
    rate: u32,
    /// the room this engine is at (its delay lengths follow it; the knob's room is the crossfade's business)
    room: f32,
    /// the frames processed so far, and the decay the taps keep for the block in progress (see `process`)
    frames_done: usize,
    tap_alpha: f32,
    ldifs: Vec<Diffuser>,
    rdifs: Vec<Diffuser>,
    inputdamper: Damper,
    fdndels: Vec<Fixed>,
    fdndamps: [Damper; FDN],
    tapdelay: Fixed,
    d: [f32; FDN],
    u: [f32; FDN],
}

impl Gverb {
    /// `gverb_new(rate, 300, 50, 7, 0.5, 15, 0.5, 0.5, 0.5)`: the diffusers' and the lines' sizes (fixed for the unit's
    /// life, from the constructor's room of 50 m); the settings come with the first piece
    fn new(rate: u32, room: f32) -> Self {
        let rate_f = rate as f32;
        let maxroomsize = 300.0f32;
        let roomsize0 = 50.0f32;
        let spread = 15.0f32;
        let maxdelay = ((rate_f * maxroomsize) as f64 / 340.0) as f32;
        let largest0 = ((rate_f * roomsize0) as f64 / 340.0) as f32;
        let gb3 = (0.632_450f64 * f64::from(largest0)) as f32;
        let fdnlen3 = round_even(gb3) as i32;
        let diffscale = fdnlen3 as f32 / 1341.0f32;
        // the diffusers' sizes (the constructor's, fixed for the unit's life)
        let spread1 = spread;
        let spread2 = (3.0f64 * f64::from(spread)) as f32;
        let b = 210i32;
        let a = (f64::from(spread1) * 0.125_541) as i32;
        let c = 210 + 159 + a;
        let cc = c - b;
        let a2 = (f64::from(spread2) * 0.854_046) as i32;
        let d = 210 + 159 + 562 + a2;
        let dd = d - c;
        let e = 1341 - d;
        let l = [b, cc, dd, e];
        let ldifs = vec![
            Diffuser::new(((diffscale * l[0] as f32) as i32) as usize, 0.75),
            Diffuser::new(((diffscale * l[1] as f32) as i32) as usize, 0.75),
            Diffuser::new(((diffscale * l[2] as f32) as i32) as usize, 0.625),
            Diffuser::new(((diffscale * l[3] as f32) as i32) as usize, 0.625),
        ];
        let b = 210i32;
        let a = (f64::from(spread1) * -0.568_366) as i32;
        let c = 210 + 159 + a;
        let cc = c - b;
        let a2 = (f64::from(spread2) * -0.126_815) as i32;
        let d = 210 + 159 + 562 + a2;
        let dd = d - c;
        let e = 1341 - d;
        let r = [b, cc, dd, e];
        let rdifs = vec![
            Diffuser::new(((diffscale * r[0] as f32) as i32) as usize, 0.75),
            Diffuser::new(((diffscale * r[1] as f32) as i32) as usize, 0.75),
            Diffuser::new(((diffscale * r[2] as f32) as i32) as usize, 0.625),
            Diffuser::new(((diffscale * r[3] as f32) as i32) as usize, 0.625),
        ];
        let line = (maxdelay as i32 + 1000) as usize;
        Self {
            rate,
            room,
            frames_done: 0,
            tap_alpha: decay_alpha(rate, 7.0),
            ldifs,
            rdifs,
            inputdamper: Damper::default(),
            fdndels: (0..FDN).map(|_| Fixed::new(line)).collect(),
            fdndamps: [Damper::default(); FDN],
            tapdelay: Fixed::new(tap_line_len(rate)),
            d: [0.0; FDN],
            u: [0.0; FDN],
        }
    }

    /// `gverb_do`: one sample of mono input, the two sides out
    #[inline]
    fn tank(&mut self, x: f32, p: &GvPoint) -> (f32, f32) {
        let x = if x.is_nan() || x.abs() > 100_000.0 { 0.0 } else { x };
        let z = self.inputdamper.run(x, p.input_damping);
        let z = self.ldifs[0].run(z);
        for i in 0..FDN {
            self.u[i] = p.tap_gain[i] * self.tapdelay.read_at(p.tap_len[i]);
        }
        self.tapdelay.write(flush(z));
        for i in 0..FDN {
            self.d[i] = self.fdndamps[i].run(p.gain[i] * self.fdndels[i].read_at(p.len[i]), p.damping);
        }
        let mut sum = 0.0f32;
        let mut sign = 1.0f32;
        for i in 0..FDN {
            sum += sign * (p.tail * self.d[i] + p.early * self.u[i]);
            sign = -sign;
        }
        sum = x.mul_add(p.early, sum);
        let f = fdn_matrix(self.d);
        for i in 0..FDN {
            self.fdndels[i].write(flush(self.u[i] + f[i]));
        }
        let mut lsum = sum;
        let mut rsum = sum;
        lsum = self.ldifs[1].run(lsum);
        lsum = self.ldifs[2].run(lsum);
        lsum = self.ldifs[3].run(lsum);
        rsum = self.rdifs[1].run(rsum);
        rsum = self.rdifs[2].run(rsum);
        rsum = self.rdifs[3].run(rsum);
        (lsum, rsum)
    }

    /// A new room: the engine starts again at it, its lines empty (the crossfade feeds it from here)
    fn start(&mut self, room: f32) {
        self.room = room;
        self.frames_done = 0;
        self.reset();
    }

    /// The settings at the two ends of a piece of `len` frames, for this engine's room. The original sets the room, then
    /// the time, once a 256-frame block: its taps keep the decay of the block before, which is the time at the block's
    /// start (the constructor's 7 s for the first block)
    fn piece(&mut self, k: &Params, len: usize) -> (GvPoint, GvPoint) {
        if self.frames_done % BLOCK == 0 {
            self.tap_alpha = if self.frames_done == 0 {
                decay_alpha(self.rate, 7.0)
            } else {
                decay_alpha(self.rate, k.ramp(GV_REVTIME).from)
            };
        }
        self.frames_done += len;
        let (room, tap_alpha) = (self.room, self.tap_alpha);
        let a = GvPoint::at(self.rate, |i| if i == GV_ROOM { room } else { k.ramp(i).from }, tap_alpha);
        let b = GvPoint::at(self.rate, |i| if i == GV_ROOM { room } else { k.ramp(i).to }, tap_alpha);
        (a, b)
    }

    /// One frame: the input (the mean of the two sides) at the settings `p`, the two sides out
    #[inline]
    fn sample(&mut self, x: f32, p: &GvPoint) -> [f32; 2] {
        let (l, r) = self.tank(x, p);
        [x.mul_add(p.dry, l), x.mul_add(p.dry, r)]
    }

    fn reset(&mut self) {
        self.inputdamper.delay = 0.0;
        for line in &mut self.fdndels {
            line.clear();
        }
        for dmp in &mut self.fdndamps {
            dmp.delay = 0.0;
        }
        for dif in self.ldifs.iter_mut().chain(self.rdifs.iter_mut()) {
            dif.clear();
        }
        self.d = [0.0; FDN];
        self.u = [0.0; FDN];
        self.tapdelay.clear();
    }
}

/// The crossfade's length, in seconds: a change of room is heard as a fade from the old room to the new one
const ROOM_FADE_SECONDS: f32 = 0.1;

/// GVerb's room with two engines, both allocated at the build: the active one, and the one a change of room starts. A
/// change of room starts the other at the new room (fed the same input from there) and fades the outputs over
/// `ROOM_FADE_SECONDS`; the old engine keeps ringing its tail during the fade, and is then left. A change during a fade
/// waits as the pending room, and the next fade starts toward it when this one is over (never a restart mid-fade)
struct GvFade {
    rate: u32,
    engines: [Box<Gverb>; 2],
    active: usize,
    /// the frames into the fade, while one runs
    fade: Option<usize>,
}

impl GvFade {
    /// The frames until an engine in use reaches the end of one of its blocks of `BLOCK` frames (a piece ends there,
    /// so that the next one starts on it: the tap's decay is read at a block's start)
    fn next_cut(&self) -> usize {
        let to_end = |e: &Gverb| BLOCK - e.frames_done % BLOCK;
        let old = to_end(&self.engines[self.active]);
        if self.fade.is_some() { old.min(to_end(&self.engines[1 - self.active])) } else { old }
    }

    fn new(rate: u32, room: f32) -> Self {
        let room = clamp64(room, 1.0, 300.0);
        Self { rate, engines: [Box::new(Gverb::new(rate, room)), Box::new(Gverb::new(rate, room))], active: 0, fade: None }
    }

    fn process(&mut self, frames: &mut [[f32; 2]], k: &Params) {
        // (the room is the knob's own value, not its glide's: the crossfade to a new room is the glide)
        let target = clamp64(k.target(GV_ROOM), 1.0, 300.0);
        let old = self.active;
        let new = 1 - old;
        // a change of room, when no fade runs, starts the other engine at the new room. During a fade the newest room is
        // the pending one: the knob's value is read again at the next block, so the latest value wins and the ones in
        // between are dropped; the next fade starts from the engine that has gone idle
        if self.fade.is_none() && self.engines[old].room != target {
            self.engines[new].start(target);
            self.fade = Some(0);
        }
        let fade_len = ((self.rate as f32 * ROOM_FADE_SECONDS) as usize).max(1);
        let len = frames.len();
        let pa = self.engines[old].piece(k, len);
        // (the incoming engine's settings are only needed during a fade)
        let pb = if self.fade.is_some() { self.engines[new].piece(k, len) } else { pa };
        let mut fade = self.fade;
        let mut active = old;
        for (f, frame) in frames.iter_mut().enumerate() {
            let t = Ramp::progress(f, len.max(1));
            let x = 0.5 * (frame[0] + frame[1]);
            let at = |pts: &(GvPoint, GvPoint), steady_ab: bool| if steady_ab { pts.0 } else { GvPoint::mix(&pts.0, &pts.1, t) };
            match fade {
                None => {
                    let p = if active == old { at(&pa, pa.0 == pa.1) } else { at(&pb, pb.0 == pb.1) };
                    *frame = self.engines[active].sample(x, &p);
                }
                Some(fr) => {
                    let out_old = self.engines[old].sample(x, &at(&pa, pa.0 == pa.1));
                    let out_new = self.engines[new].sample(x, &at(&pb, pb.0 == pb.1));
                    let w = (fr as f32 / fade_len as f32).min(1.0);
                    *frame = [(1.0 - w) * out_old[0] + w * out_new[0], (1.0 - w) * out_old[1] + w * out_new[1]];
                    fade = if fr + 1 >= fade_len {
                        active = new;
                        None
                    } else {
                        Some(fr + 1)
                    };
                }
            }
        }
        self.active = active;
        self.fade = fade;
    }

    fn reset(&mut self) {
        for e in &mut self.engines {
            e.reset();
        }
        self.fade = None;
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// JVRev (caps Reverb.cc)

/// caps' `DSP::Delay`: a power-of-two ring whose read point trails the write point by the length given
#[derive(Clone, Debug)]
struct Delay {
    data: Vec<f32>,
    mask: usize,
    read: usize,
    write: usize,
}

impl Delay {
    fn new(n: usize) -> Self {
        let size = n.next_power_of_two();
        Self { data: vec![0.0; size], mask: size - 1, read: 0, write: n & (size - 1) }
    }

    fn reset(&mut self) {
        self.data.fill(0.0);
    }

    #[inline]
    fn put(&mut self, x: f32) {
        self.data[self.write] = x;
        self.write = (self.write + 1) & self.mask;
    }

    #[inline]
    fn get(&mut self) -> f32 {
        let x = self.data[self.read];
        self.read = (self.read + 1) & self.mask;
        x
    }

    #[inline]
    fn putget(&mut self, x: f32) -> f32 {
        self.put(x);
        self.get()
    }
}

/// `Lattice::process`: an allpass of a delay line with the coefficient `d`
#[inline]
fn lattice(line: &mut Delay, x: f32, d: f64) -> f32 {
    let y = line.get();
    let x = (f64::from(x) - d * f64::from(y)) as f32;
    line.put(x);
    (d * f64::from(x) + f64::from(y)) as f32
}

/// `DSP::isprime`
fn isprime(v: i32) -> bool {
    if v <= 3 {
        return true;
    }
    if v & 1 == 0 {
        return false;
    }
    let lim = f64::from(v).sqrt() as i32 + 1;
    let mut i = 3;
    while i < lim {
        if v % i == 0 {
            return false;
        }
        i += 2;
    }
    true
}

/// The delay lengths of the nine lines at a rate (`JVRev::init`)
fn jv_lengths(fs: f64) -> [usize; 9] {
    let default: [i32; 9] = [1777, 1847, 1993, 2137, 389, 127, 43, 211, 209];
    let mut out = [0usize; 9];
    for (i, len) in default.iter().enumerate() {
        let mut v = if fs != 44_100.0 {
            let mut v = (fs / 44_100.0 * f64::from(*len)) as i32;
            v |= 1;
            while !isprime(v) {
                v += 2;
            }
            v
        } else {
            *len
        };
        if v < 1 {
            v = 1;
        }
        out[i] = v as usize;
    }
    out
}

struct JvRev {
    rate: u32,
    fs: f64,
    comb: [Delay; 4],
    allpass: [Delay; 3],
    left: Delay,
    right: Delay,
    lengths: [usize; 9],
    apc: f64,
}

impl JvRev {
    fn new(rate: u32) -> Self {
        let lengths = jv_lengths(f64::from(rate));
        Self {
            rate,
            fs: f64::from(rate),
            comb: std::array::from_fn(|i| Delay::new(lengths[i])),
            allpass: std::array::from_fn(|i| Delay::new(lengths[i + 4])),
            left: Delay::new(lengths[7]),
            right: Delay::new(lengths[8]),
            lengths,
            apc: 0.7,
        }
    }

    /// `JVRev::set_t60`: the feedback of each comb for a T60
    fn comb_c(&self, t60: f32) -> [f32; 4] {
        let t = if 0.000_01f64 > f64::from(t60) { 0.000_01f32 } else { t60 };
        std::array::from_fn(|i| 10f64.powf(-3.0 * self.lengths[i] as f64 / (f64::from(t) * self.fs)) as f32)
    }

    /// A piece: the T60 and the blend go from their values at its start to those at its end, frame by frame
    fn process(&mut self, frames: &mut [[f32; 2]], k: &Params) {
        let c0 = self.comb_c(clamp64(k.ramp(JV_T60).from, 0.0, 4.6));
        let c1 = self.comb_c(clamp64(k.ramp(JV_T60).to, 0.0, 4.6));
        let w0 = f64::from(clamp64(k.ramp(JV_BLEND).from, 0.0, 0.28));
        let w1 = f64::from(clamp64(k.ramp(JV_BLEND).to, 0.0, 0.28));
        let steady = c0 == c1 && w0 == w1;
        let n = frames.len().max(1);
        let apc = -self.apc;
        for (f, frame) in frames.iter_mut().enumerate() {
            let (c, wet) = if steady {
                (c0, w0)
            } else {
                let t = Ramp::progress(f, n);
                (std::array::from_fn(|j| c0[j] + (c1[j] - c0[j]) * t), w0 + (w1 - w0) * f64::from(t))
            };
            let dry = 1.0 - wet;
            let x0 = 0.5 * (frame[0] + frame[1]);
            let mut a = x0 + NOISE_FLOOR;
            let x = (f64::from(x0) * dry) as f32;
            a = lattice(&mut self.allpass[0], a, apc);
            a = lattice(&mut self.allpass[1], a, apc);
            a = lattice(&mut self.allpass[2], a, apc);
            a -= NOISE_FLOOR;
            let mut tank = 0.0f32;
            for j in 0..4 {
                // JVComb::process
                let y = a + c[j] * self.comb[j].get();
                self.comb[j].put(y);
                tank += y;
            }
            frame[0] = (f64::from(x) + wet * f64::from(self.left.putget(tank))) as f32;
            frame[1] = (f64::from(x) + wet * f64::from(self.right.putget(tank))) as f32;
        }
    }

    fn reset(&mut self) {
        for line in self.comb.iter_mut().chain(self.allpass.iter_mut()) {
            line.reset();
        }
        self.left.reset();
        self.right.reset();
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// TAP Reverberator (tap_reverb.c, tap_reverb.h, tap_reverb_presets.h): the fixed-point arithmetic of the original

/// One room type of the table: the comb filters (delay s, feedback %, frequency response), the allpass filters (delay
/// s, feedback %), the corners of the bandpass (Hz: low, high)
struct Room {
    combs: &'static [(f32, f32, f32)],
    allps: &'static [(f32, f32)],
    bandpass: (f32, f32),
}

/// TAP's room table (`reverb_data`, 43 types)
const ROOMS: [Room; 43] = [
    // 00 ROOM, longest comb 139 ms
    Room {
        combs: &[
            (0.1015, 70.22, 0.4845),
            (0.1042, 80.76, 0.4000),
            (0.1108, 65.25, 0.4000),
            (0.1309, 80.00, 0.5342),
            (0.1386, 52.84, 0.4000),
        ],
        allps: &[(0.0067, 65.00), (0.0061, 65.00), (0.0059, 65.00), (0.0055, 65.00), (0.0101, 80.00)],
        bandpass: (400.0, 10000.0),
    },
    // 01 HALL, longest comb 194 ms
    Room {
        combs: &[
            (0.1077, 70.22, 0.4845),
            (0.1124, 80.76, 0.4000),
            (0.1185, 65.25, 0.4000),
            (0.1866, 80.00, 0.5342),
            (0.1943, 52.84, 0.4000),
        ],
        allps: &[(0.0067, 65.00), (0.0061, 65.00), (0.0059, 65.00), (0.0055, 65.00), (0.0101, 80.00)],
        bandpass: (400.0, 10000.0),
    },
    // 02 TIGHT, longest comb 52 ms
    Room {
        combs: &[
            (0.0251, 64.80, 0.2026),
            (0.0306, 70.48, 0.2731),
            (0.0350, 67.40, 0.5727),
            (0.0405, 72.69, 0.3128),
            (0.0449, 61.23, 0.7225),
            (0.0515, 67.84, 0.6167),
        ],
        allps: &[(0.0056, 75.00), (0.0051, 90.00), (0.0048, 85.00), (0.0044, 70.00)],
        bandpass: (80.0, 15000.0),
    },
    // 03 TIGHT, longest comb 52 ms
    Room {
        combs: &[
            (0.0251, 64.80, 0.2026),
            (0.0306, 70.48, 0.2731),
            (0.0350, 67.40, 0.5727),
            (0.0405, 72.69, 0.3128),
            (0.0449, 61.23, 0.7225),
            (0.0515, 67.84, 0.6167),
        ],
        allps: &[
            (0.0056, 75.00),
            (0.0051, 90.00),
            (0.0048, 85.00),
            (0.0044, 70.00),
            (0.0014, 45.51),
            (0.0015, 77.95),
            (0.0017, 65.47),
            (0.0019, 57.57),
        ],
        bandpass: (80.0, 15000.0),
    },
    // 04 SMALL, longest comb 90 ms
    Room {
        combs: &[
            (0.0251, 64.80, 0.2026),
            (0.0306, 70.48, 0.2731),
            (0.0350, 67.40, 0.5727),
            (0.0405, 72.69, 0.3128),
            (0.0449, 61.23, 0.7225),
            (0.0515, 67.84, 0.6167),
            (0.0800, 53.77, 0.7048),
            (0.0899, 45.48, 0.6960),
        ],
        allps: &[
            (0.0056, 75.00),
            (0.0051, 90.00),
            (0.0048, 85.00),
            (0.0044, 70.00),
            (0.0014, 45.51),
            (0.0015, 77.95),
            (0.0017, 65.47),
            (0.0019, 57.57),
            (0.0071, 60.00),
            (0.0111, 80.00),
            (0.0126, 70.00),
        ],
        bandpass: (80.0, 15000.0),
    },
    // 05 LARGE, longest comb 250 ms
    Room {
        combs: &[
            (0.2236, 62.93, 0.3416),
            (0.2329, 75.14, 0.3602),
            (0.2390, 70.34, 0.2687),
            (0.2438, 82.99, 0.5093),
            (0.2499, 89.97, 0.2467),
            (0.2282, 60.75, 0.3416),
            (0.1392, 55.00, 0.3744),
            (0.1348, 75.00, 0.2467),
        ],
        allps: &[(0.0167, 75.00), (0.0163, 65.00), (0.0158, 85.00), (0.0155, 80.00)],
        bandpass: (100.0, 6500.0),
    },
    // 06 LARGE, longest comb 250 ms
    Room {
        combs: &[
            (0.2236, 62.93, 0.3416),
            (0.2329, 75.14, 0.3602),
            (0.2390, 70.34, 0.2687),
            (0.2438, 82.99, 0.5093),
            (0.2499, 89.97, 0.2467),
            (0.2282, 60.75, 0.3416),
            (0.2352, 52.90, 0.3106),
            (0.1392, 55.00, 0.3744),
            (0.1469, 68.00, 0.5771),
            (0.1348, 75.00, 0.2467),
        ],
        allps: &[
            (0.0167, 75.00),
            (0.0163, 65.00),
            (0.0158, 85.00),
            (0.0155, 80.00),
            (0.0064, 85.00),
            (0.0068, 75.00),
            (0.0072, 65.00),
        ],
        bandpass: (100.0, 6500.0),
    },
    // 07 SMALL, longest comb 84 ms
    Room {
        combs: &[
            (0.0520, 70.22, 0.4720),
            (0.0598, 80.76, 0.4000),
            (0.0644, 65.25, 0.4000),
            (0.0737, 80.00, 0.6957),
            (0.0845, 52.84, 0.7205),
        ],
        allps: &[
            (0.0049, 67.11),
            (0.0069, 59.05),
            (0.0073, 87.59),
            (0.0079, 59.67),
            (0.0085, 65.87),
            (0.0095, 75.18),
            (0.0100, 71.46),
        ],
        bandpass: (400.0, 10000.0),
    },
    // 08 TIGHT, longest comb 42 ms
    Room {
        combs: &[
            (0.0280, 82.20, 0.4720),
            (0.0303, 80.20, 0.5652),
            (0.0325, 77.30, 0.6211),
            (0.0389, 75.30, 0.5217),
            (0.0415, 59.67, 0.6522),
        ],
        allps: &[(0.0067, 65.00), (0.0061, 65.00), (0.0059, 65.00), (0.0055, 65.00)],
        bandpass: (100.0, 10000.0),
    },
    // 09 TIGHT, longest comb 42 ms
    Room {
        combs: &[
            (0.0280, 82.20, 0.4720),
            (0.0303, 80.20, 0.5652),
            (0.0325, 77.30, 0.6211),
            (0.0389, 75.30, 0.5217),
            (0.0415, 59.67, 0.6522),
        ],
        allps: &[(0.0067, 75.00), (0.0061, 65.00), (0.0059, 65.00), (0.0055, 65.00), (0.0071, 75.00)],
        bandpass: (200.0, 15000.0),
    },
    // 10 ROOM, longest comb 139 ms
    Room {
        combs: &[
            (0.1015, 70.22, 0.4845),
            (0.1042, 80.76, 0.4000),
            (0.1108, 65.25, 0.4000),
            (0.1309, 80.00, 0.5342),
            (0.1386, 52.84, 0.4000),
            (0.0520, 72.08, 0.4000),
        ],
        allps: &[(0.0067, 65.00), (0.0061, 65.00), (0.0059, 65.00), (0.0055, 65.00), (0.0101, 80.00)],
        bandpass: (400.0, 10000.0),
    },
    // 11 HALL, longest comb 168 ms
    Room {
        combs: &[
            (0.0536, 82.20, 0.3416),
            (0.0629, 52.84, 0.3602),
            (0.0690, 77.30, 0.3168),
            (0.0738, 75.30, 0.5093),
            (0.0799, 59.67, 0.3106),
            (0.1634, 80.00, 0.5652),
            (0.1680, 80.00, 0.5714),
        ],
        allps: &[(0.0058, 65.00), (0.0055, 65.00), (0.0063, 71.46), (0.0069, 80.00)],
        bandpass: (600.0, 18000.0),
    },
    // 12 HALL, longest comb 168 ms
    Room {
        combs: &[
            (0.0536, 82.20, 0.3416),
            (0.0629, 52.84, 0.3602),
            (0.0690, 77.30, 0.3168),
            (0.0738, 75.30, 0.5093),
            (0.0799, 59.67, 0.3106),
            (0.1634, 80.00, 0.5652),
            (0.1680, 80.00, 0.5714),
        ],
        allps: &[
            (0.0058, 65.00),
            (0.0055, 65.00),
            (0.0063, 71.46),
            (0.0069, 80.00),
            (0.0121, 80.00),
            (0.0127, 66.49),
            (0.0137, 88.21),
        ],
        bandpass: (600.0, 18000.0),
    },
    // 13 SMALL, longest comb 80 ms
    Room {
        combs: &[
            (0.0536, 82.20, 0.4783),
            (0.0629, 52.84, 0.4348),
            (0.0690, 77.30, 0.5000),
            (0.0738, 75.30, 0.4500),
            (0.0799, 59.67, 0.4500),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (100.0, 8000.0),
    },
    // 14 SMALL, longest comb 80 ms
    Room {
        combs: &[
            (0.0536, 82.20, 0.4000),
            (0.0629, 52.84, 0.4348),
            (0.0690, 77.30, 0.5000),
            (0.0738, 75.30, 0.4500),
            (0.0799, 59.67, 0.4500),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (100.0, 8000.0),
    },
    // 15 SMALL, longest comb 85 ms
    Room {
        combs: &[
            (0.0586, 82.20, 0.4000),
            (0.0679, 52.84, 0.4348),
            (0.0740, 77.30, 0.5000),
            (0.0788, 75.30, 0.4500),
            (0.0849, 59.67, 0.4500),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (100.0, 8000.0),
    },
    // 16 SMALL, longest comb 85 ms
    Room {
        combs: &[
            (0.0586, 82.20, 0.4000),
            (0.0679, 52.84, 0.4348),
            (0.0740, 77.30, 0.5000),
            (0.0788, 75.30, 0.4500),
            (0.0849, 59.67, 0.4500),
        ],
        allps: &[
            (0.0067, 65.00),
            (0.0063, 65.00),
            (0.0058, 65.00),
            (0.0055, 65.00),
            (0.0141, 80.00),
            (0.0133, 57.19),
            (0.0151, 65.25),
        ],
        bandpass: (100.0, 8000.0),
    },
    // 17 SMALL, longest comb 77 ms
    Room {
        combs: &[
            (0.0506, 82.20, 0.3416),
            (0.0599, 52.84, 0.3602),
            (0.0660, 77.30, 0.3168),
            (0.0708, 75.30, 0.5093),
            (0.0769, 59.67, 0.3106),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (100.0, 8000.0),
    },
    // 18 SMALL, longest comb 80 ms
    Room {
        combs: &[
            (0.0536, 82.20, 0.3416),
            (0.0629, 52.84, 0.3602),
            (0.0690, 77.30, 0.3168),
            (0.0738, 75.30, 0.5093),
            (0.0799, 59.67, 0.3106),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (100.0, 8000.0),
    },
    // 19 SMALL, longest comb 80 ms
    Room {
        combs: &[
            (0.0536, 82.20, 0.3416),
            (0.0629, 52.84, 0.3602),
            (0.0690, 77.30, 0.3168),
            (0.0738, 75.30, 0.5093),
            (0.0799, 59.67, 0.3106),
            (0.0582, 77.66, 0.3416),
            (0.0652, 68.35, 0.3106),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (100.0, 8000.0),
    },
    // 20 SMALL, longest comb 80 ms
    Room {
        combs: &[
            (0.0536, 82.20, 0.3416),
            (0.0629, 52.84, 0.3602),
            (0.0690, 77.30, 0.3168),
            (0.0738, 75.30, 0.5093),
            (0.0799, 59.67, 0.3106),
            (0.0582, 77.66, 0.3416),
            (0.0652, 68.35, 0.3106),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00), (0.0126, 70.84), (0.0138, 86.35)],
        bandpass: (100.0, 8000.0),
    },
    // 21 SMALL, longest comb 91 ms
    Room {
        combs: &[(0.0752, 61.53, 0.4000), (0.0536, 28.64, 0.4000), (0.0907, 85.11, 0.4000), (0.0660, 47.88, 0.4000)],
        allps: &[(0.0039, 80.00), (0.0043, 70.84), (0.0045, 58.43), (0.0049, 43.53)],
        bandpass: (50.0, 10000.0),
    },
    // 22 LARGE, longest comb 218 ms
    Room {
        combs: &[(0.1742, 47.26, 0.4783), (0.1526, 23.06, 0.1863), (0.2021, 72.08, 0.4000), (0.2175, 90.07, 0.4000)],
        allps: &[(0.0039, 80.00), (0.0043, 70.84), (0.0045, 58.43), (0.0049, 43.53)],
        bandpass: (50.0, 10000.0),
    },
    // 23 ROOM, longest comb 102 ms
    Room {
        combs: &[(0.0969, 52.22, 0.6149), (0.0984, 54.70, 0.6025), (0.1000, 80.00, 0.5217), (0.1015, 53.46, 0.2671)],
        allps: &[(0.0017, 46.64), (0.0021, 47.88)],
        bandpass: (100.0, 13000.0),
    },
    // 24 HALL, longest comb 157 ms
    Room {
        combs: &[(0.1526, 52.22, 0.6149), (0.1541, 65.87, 0.6025), (0.1557, 80.00, 0.5217), (0.1572, 53.46, 0.2671)],
        allps: &[(0.0075, 46.64), (0.0078, 47.88)],
        bandpass: (100.0, 13000.0),
    },
    // 25 LARGE, longest comb 213 ms
    Room {
        combs: &[(0.2082, 52.22, 0.6149), (0.2098, 54.70, 0.6025), (0.2113, 80.00, 0.5217), (0.2129, 53.46, 0.2671)],
        allps: &[(0.0075, 46.64), (0.0078, 47.88)],
        bandpass: (100.0, 13000.0),
    },
    // 26 ROOM, longest comb 117 ms
    Room {
        combs: &[
            (0.0536, 82.20, 0.4000),
            (0.0629, 75.80, 0.5901),
            (0.0690, 77.30, 0.5000),
            (0.0738, 75.30, 0.4500),
            (0.0799, 59.67, 0.4500),
            (0.1170, 74.56, 0.4783),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (100.0, 13000.0),
    },
    // 27 HALL, longest comb 173 ms
    Room {
        combs: &[
            (0.0536, 82.20, 0.4000),
            (0.0629, 75.80, 0.5901),
            (0.0690, 77.30, 0.5000),
            (0.0738, 75.30, 0.4500),
            (0.0799, 59.67, 0.4500),
            (0.1727, 74.56, 0.5590),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (100.0, 13000.0),
    },
    // 28 HALL, longest comb 191 ms
    Room {
        combs: &[
            (0.0814, 82.20, 0.4000),
            (0.0892, 75.80, 0.5901),
            (0.0953, 77.30, 0.5000),
            (0.1046, 75.30, 0.5714),
            (0.1108, 59.67, 0.4500),
            (0.1912, 39.81, 0.6832),
        ],
        allps: &[(0.0073, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (100.0, 13000.0),
    },
    // 29 HALL, longest comb 191 ms
    Room {
        combs: &[
            (0.0814, 82.20, 0.4000),
            (0.0892, 75.80, 0.5901),
            (0.0953, 77.30, 0.5000),
            (0.1046, 75.30, 0.5714),
            (0.1108, 59.67, 0.4500),
            (0.1912, 39.81, 0.6832),
        ],
        allps: &[(0.0073, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00), (0.0164, 66.49), (0.0181, 56.57)],
        bandpass: (100.0, 13000.0),
    },
    // 30 HALL, longest comb 153 ms
    Room {
        combs: &[
            (0.1170, 82.20, 0.5466),
            (0.1232, 75.18, 0.4907),
            (0.1309, 69.60, 0.6335),
            (0.1417, 49.74, 0.6957),
            (0.1526, 59.67, 0.5528),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (1000.0, 10000.0),
    },
    // 31 HALL, longest comb 153 ms
    Room {
        combs: &[
            (0.1170, 82.20, 0.5466),
            (0.1232, 75.18, 0.4907),
            (0.1309, 69.60, 0.6335),
            (0.1417, 49.74, 0.6957),
            (0.1526, 59.67, 0.5528),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00), (0.0143, 56.57), (0.0153, 66.49)],
        bandpass: (1000.0, 10000.0),
    },
    // 32 HALL, longest comb 163 ms
    Room {
        combs: &[
            (0.1170, 82.20, 0.6398),
            (0.1232, 75.18, 0.7453),
            (0.1309, 69.60, 0.6398),
            (0.1417, 49.74, 0.6957),
            (0.1526, 59.67, 0.7205),
            (0.1634, 84.49, 0.7453),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (2000.0, 15000.0),
    },
    // 33 HALL, longest comb 163 ms
    Room {
        combs: &[
            (0.1170, 82.20, 0.6398),
            (0.1232, 75.18, 0.7453),
            (0.1309, 69.60, 0.6398),
            (0.1417, 49.74, 0.6957),
            (0.1526, 59.67, 0.7205),
            (0.1634, 84.49, 0.7453),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00), (0.0128, 80.00), (0.0136, 88.83)],
        bandpass: (2000.0, 15000.0),
    },
    // 34 SMALL, longest comb 77 ms
    Room {
        combs: &[
            (0.0506, 82.20, 0.6832),
            (0.0599, 73.94, 0.6832),
            (0.0660, 61.53, 0.7453),
            (0.0708, 75.30, 0.7702),
            (0.0769, 59.67, 0.8012),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (1000.0, 7000.0),
    },
    // 35 SMALL, longest comb 80 ms
    Room {
        combs: &[
            (0.0536, 82.20, 0.6832),
            (0.0629, 73.94, 0.6832),
            (0.0690, 61.53, 0.7453),
            (0.0738, 75.30, 0.7702),
            (0.0799, 59.67, 0.8012),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (1000.0, 7000.0),
    },
    // 36 SMALL, longest comb 85 ms
    Room {
        combs: &[
            (0.0586, 82.20, 0.6832),
            (0.0679, 73.94, 0.6832),
            (0.0740, 61.53, 0.7453),
            (0.0788, 75.30, 0.7702),
            (0.0849, 59.67, 0.8012),
        ],
        allps: &[(0.0067, 65.00), (0.0063, 65.00), (0.0058, 65.00), (0.0055, 65.00)],
        bandpass: (1000.0, 7000.0),
    },
    // 37 SMALL, longest comb 85 ms
    Room {
        combs: &[
            (0.0586, 82.20, 0.6832),
            (0.0679, 73.94, 0.6832),
            (0.0740, 61.53, 0.7453),
            (0.0788, 75.30, 0.7702),
            (0.0849, 59.67, 0.8012),
        ],
        allps: &[
            (0.0067, 65.00),
            (0.0063, 65.00),
            (0.0058, 65.00),
            (0.0055, 65.00),
            (0.0122, 80.00),
            (0.0138, 65.25),
            (0.0143, 75.00),
        ],
        bandpass: (1000.0, 7000.0),
    },
    // 38 SMALL, longest comb 95 ms
    Room {
        combs: &[
            (0.0505, 70.22, 0.4720),
            (0.0582, 80.76, 0.4000),
            (0.0629, 65.25, 0.4000),
            (0.0892, 80.00, 0.6957),
            (0.0953, 52.84, 0.7205),
        ],
        allps: &[(0.0044, 65.00), (0.0037, 67.11), (0.0057, 80.00), (0.0060, 56.57)],
        bandpass: (400.0, 10000.0),
    },
    // 39 SMALL, longest comb 95 ms
    Room {
        combs: &[
            (0.0505, 70.22, 0.4720),
            (0.0582, 80.76, 0.4000),
            (0.0629, 65.25, 0.4000),
            (0.0892, 80.00, 0.6957),
            (0.0953, 52.84, 0.7205),
        ],
        allps: &[(0.0044, 65.00), (0.0037, 67.11), (0.0057, 80.00), (0.0060, 56.57), (0.0142, 80.00), (0.0151, 59.67)],
        bandpass: (400.0, 10000.0),
    },
    // 40 LARGE, longest comb 224 ms
    Room {
        combs: &[
            (0.2051, 52.84, 0.7826),
            (0.2082, 68.35, 0.7019),
            (0.2113, 80.00, 0.6832),
            (0.2206, 83.25, 0.7081),
            (0.2237, 67.73, 0.5280),
        ],
        allps: &[(0.0067, 65.00), (0.0061, 65.00), (0.0059, 65.00), (0.0055, 65.00)],
        bandpass: (400.0, 10000.0),
    },
    // 41 SMALL, longest comb 77 ms
    Room {
        combs: &[
            (0.0280, 82.20, 0.4720),
            (0.0304, 80.20, 0.5652),
            (0.0329, 77.30, 0.6211),
            (0.0389, 75.30, 0.5217),
            (0.0415, 59.67, 0.6522),
            (0.0768, 80.00, 0.7702),
        ],
        allps: &[(0.0057, 65.00), (0.0062, 65.00), (0.0066, 77.04), (0.0050, 65.00), (0.0038, 56.57)],
        bandpass: (100.0, 10000.0),
    },
    // 42 SMALL, longest comb 77 ms
    Room {
        combs: &[
            (0.0280, 82.20, 0.4720),
            (0.0304, 80.20, 0.5652),
            (0.0329, 77.30, 0.6211),
            (0.0389, 75.30, 0.5217),
            (0.0415, 59.67, 0.6522),
            (0.0768, 80.00, 0.7702),
        ],
        allps: &[
            (0.0057, 65.00),
            (0.0062, 65.00),
            (0.0137, 77.04),
            (0.0050, 65.00),
            (0.0038, 56.57),
            (0.0147, 60.91),
            (0.0164, 52.84),
        ],
        bandpass: (100.0, 10000.0),
    },
];

/// Full scale in the fixed point (the original's `F2S`)
const F2S: f32 = 2_147_483.0;
/// The bandwidth of the bandpass and of the comb filters' tone (octaves)
const BANDPASS_BWIDTH: f32 = 1.5;
const ENH_STEREO_RATIO: f32 = 0.998;
const FR_R_COMP: f32 = 0.75;
const MAX_COMB_DELAY: f32 = 250.0;
const MAX_ALLP_DELAY: f32 = 20.0;

/// `biquad` (its coefficients float, its memories the fixed-point words)
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    a1: f32,
    a2: f32,
    b0: f32,
    b1: f32,
    b2: f32,
    x1: i32,
    x2: i32,
    y1: i32,
    y2: i32,
}

impl Biquad {
    /// `lp_set_params`
    fn set_lp(&mut self, fc: f32, bw: f32, fs: f32) {
        let (cs, alpha) = Self::prewarp(fc, bw, fs);
        let a0r = (1.0 / (1.0 + f64::from(alpha))) as f32;
        self.b0 = (f64::from(a0r) * (1.0 - f64::from(cs)) * 0.5) as f32;
        self.b1 = (f64::from(a0r) * (1.0 - f64::from(cs))) as f32;
        self.b2 = (f64::from(a0r) * (1.0 - f64::from(cs)) * 0.5) as f32;
        self.a1 = (f64::from(a0r) * (2.0 * f64::from(cs))) as f32;
        self.a2 = (f64::from(a0r) * (f64::from(alpha) - 1.0)) as f32;
    }

    /// `hp_set_params`
    fn set_hp(&mut self, fc: f32, bw: f32, fs: f32) {
        let (cs, alpha) = Self::prewarp(fc, bw, fs);
        let a0r = (1.0 / (1.0 + f64::from(alpha))) as f32;
        let cs = f64::from(cs);
        self.b0 = (f64::from(a0r) * (1.0 + cs) * 0.5) as f32;
        self.b1 = (f64::from(a0r) * -(1.0 + cs)) as f32;
        self.b2 = (f64::from(a0r) * (1.0 + cs) * 0.5) as f32;
        self.a1 = (f64::from(a0r) * (2.0 * cs)) as f32;
        self.a2 = (f64::from(a0r) * (f64::from(alpha) - 1.0)) as f32;
    }

    /// The shared part of the two: cos of the frequency and the bandwidth's `alpha`, with the original's types
    fn prewarp(fc: f32, bw: f32, fs: f32) -> (f32, f32) {
        let omega = (2.0 * std::f64::consts::PI * f64::from(fc) / f64::from(fs)) as f32;
        let sn = f64::from(omega).sin() as f32;
        let cs = f64::from(omega).cos() as f32;
        let alpha = (f64::from(sn)
            * (std::f64::consts::LN_2 / 2.0 * f64::from(bw) * f64::from(omega) / f64::from(sn)).sinh())
            as f32;
        (cs, alpha)
    }

    fn clear(&mut self) {
        self.x1 = 0;
        self.x2 = 0;
        self.y1 = 0;
        self.y2 = 0;
    }

    /// `biquad_run`: the input and the memories are words, the sum is float and is truncated to a word. The sum is
    /// evaluated as the reference's fast-math build fuses it (the two pairs of products with fused multiply-adds, the
    /// feedforward's last product fused as well)
    #[inline]
    fn run(&mut self, x: i32) -> i32 {
        let xf = x as f32;
        let (x1, x2, y1, y2) = (self.x1 as f32, self.x2 as f32, self.y1 as f32, self.y2 as f32);
        let p1 = self.b1.mul_add(x1, self.b0 * xf);
        let p2 = self.a2.mul_add(y2, self.a1 * y1);
        let y = trunc(self.b2.mul_add(x2, p1) + p2);
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// `comp_coeffs`' feedback of a comb's pair for a decay, at the comb's length as it is now
fn comb_feedback(c: &Comb, decay: f32, sr: f32) -> f32 {
    let e = 1000.0f32 * c.buflen as f32 * FR_R_COMP.mul_add(c.freq_resp, 1.0)
        / (c.feedback / 100.0f32).powf(0.89)
        / decay
        / sr;
    0.001f32.powf(e)
}

/// `comp_coeffs`' feedback and input gain of an allpass's pair for a decay, at the allpass's length as it is now
fn allp_coefficients(a: &Allp, decay: f32, sr: f32) -> (f32, f32) {
    let e = 11_000.0f32 * a.buflen as f32 / (a.feedback / 100.0f32).powf(0.88) / decay / sr;
    let g = 0.001f32.powf(e);
    let in_gain = -0.06f32 / (a.feedback / 100.0f32) / ((decay + 3500.0f32) / 10_000.0f32).powf(1.5);
    (g, in_gain)
}

/// `push_buffer`: the word that falls out of the ring, the new one in, the read point on
#[inline]
fn push(buf: &mut [i32], buflen: usize, pos: &mut usize, x: i32) -> i32 {
    let out = buf[*pos];
    buf[*pos] = x;
    *pos += 1;
    if *pos >= buflen {
        *pos = 0;
    }
    out
}

#[derive(Clone, Debug)]
struct Comb {
    feedback: f32,
    fb_gain: f32,
    /// the feedback at the start and at the end of the piece (the decay's glide)
    fb_from: f32,
    fb_to: f32,
    freq_resp: f32,
    buf: Vec<i32>,
    buflen: usize,
    pos: usize,
    filter: Biquad,
    last_out: i32,
}

impl Comb {
    /// `comb_run`
    #[inline]
    fn run(&mut self, insample: i32) -> i32 {
        let fed = trunc(self.fb_gain * self.last_out as f32);
        let filtered = self.filter.run(fed);
        let pushin = trunc(self.fb_gain.mul_add(insample as f32, filtered as f32));
        let out = push(&mut self.buf, self.buflen, &mut self.pos, pushin);
        self.last_out = out;
        out
    }
}

#[derive(Clone, Debug)]
struct Allp {
    feedback: f32,
    fb_gain: f32,
    in_gain: f32,
    /// the feedback and the input gain at the start and at the end of the piece (the decay's glide)
    fb_from: f32,
    fb_to: f32,
    in_from: f32,
    in_to: f32,
    buf: Vec<i32>,
    buflen: usize,
    pos: usize,
    last_out: i32,
}

impl Allp {
    /// `allp_run`
    #[inline]
    fn run(&mut self, insample: i32) -> i32 {
        let pushin = trunc(self.fb_gain.mul_add(self.last_out as f32, self.in_gain * self.fb_gain * insample as f32));
        let out = push(&mut self.buf, self.buflen, &mut self.pos, pushin);
        self.last_out = out;
        out
    }
}

struct Tap {
    rate: u32,
    sr: f32,
    combs: Vec<Comb>,
    allps: Vec<Allp>,
    num_combs: usize,
    num_allps: usize,
    low: [Biquad; 2],
    high: [Biquad; 2],
    old_stereo: f32,
    old_mode: f32,
    combs_on: bool,
    allps_on: bool,
    bandpass_on: bool,
}

impl Tap {
    fn new(rate: u32) -> Self {
        let comb_len = (MAX_COMB_DELAY as usize) * rate as usize / 1000;
        let allp_len = (MAX_ALLP_DELAY as usize) * rate as usize / 1000;
        let max_combs = ROOMS.iter().map(|r| r.combs.len()).max().unwrap_or(0);
        let max_allps = ROOMS.iter().map(|r| r.allps.len()).max().unwrap_or(0);
        let tap = Self {
            rate,
            sr: rate as f32,
            combs: (0..2 * max_combs)
                .map(|_| Comb {
                    feedback: 0.0,
                    fb_gain: 0.0,
                    freq_resp: 0.0,
                    buf: vec![0; comb_len],
                    buflen: 0,
                    pos: 0,
                    filter: Biquad::default(),
                    last_out: 0,
                    fb_from: 0.0,
                    fb_to: 0.0,
                })
                .collect(),
            allps: (0..2 * max_allps)
                .map(|_| Allp {
                    feedback: 0.0,
                    fb_gain: 0.0,
                    in_gain: 0.0,
                    buf: vec![0; allp_len],
                    buflen: 0,
                    pos: 0,
                    last_out: 0,
                    fb_from: 0.0,
                    fb_to: 0.0,
                    in_from: 0.0,
                    in_to: 0.0,
                })
                .collect(),
            num_combs: 0,
            num_allps: 0,
            low: [Biquad::default(); 2],
            high: [Biquad::default(); 2],
            old_stereo: -10.0,
            old_mode: -10.0,
            combs_on: true,
            allps_on: true,
            bandpass_on: true,
        };
        tap
    }

    /// `load_plugin_data`: the room's lengths, feedbacks and filters (the ring buffers are kept, as the original keeps
    /// them when the type changes)
    fn load(&mut self, m: usize) {
        let room = &ROOMS[m];
        let sr = self.sr;
        self.num_combs = 2 * room.combs.len();
        for (i, &(delay, feedback, freq_resp)) in room.combs.iter().enumerate() {
            let (l, r) = (2 * i, 2 * i + 1);
            let buflen = (delay * sr) as usize;
            let fr = limit(freq_resp * (sr / 44_100.0f32).powf(0.8), 0.0, 1.0);
            let fc = 2000.0f32 + 13_000.0f32 * (1.0f32 - freq_resp) * sr / 44_100.0f32;
            for c in [l, r] {
                let comb = &mut self.combs[c];
                comb.buflen = buflen;
                comb.feedback = feedback;
                comb.freq_resp = if c == l { fr } else { comb.freq_resp };
                comb.pos = 0;
                comb.last_out = 0;
                comb.filter.set_lp(fc, BANDPASS_BWIDTH, sr);
            }
        }
        self.num_allps = 2 * room.allps.len();
        for (i, &(delay, feedback)) in room.allps.iter().enumerate() {
            let (l, r) = (2 * i, 2 * i + 1);
            let buflen = (delay * sr) as usize;
            for c in [l, r] {
                let allp = &mut self.allps[c];
                allp.buflen = buflen;
                allp.feedback = feedback;
                allp.pos = 0;
                allp.last_out = 0;
            }
        }
        let (bl, bh) = room.bandpass;
        for side in 0..2 {
            self.low[side].set_lp(bh, BANDPASS_BWIDTH, sr);
            self.high[side].set_hp(bl, BANDPASS_BWIDTH, sr);
        }
    }

    /// `comp_coeffs`: the feedbacks of the lines for the decay, and the sides' lengths (the enhanced stereo: one side a
    /// little shorter). The original takes a side's length before its own change in the same pass, and so do we. Run
    /// when the room or the enhanced stereo changes: the feedbacks then are the decay's at its end, with no glide
    fn comp_coeffs(&mut self, decay: f32, stereo: f32, mode: f32) {
        if mode != self.old_mode {
            self.load(mode as usize);
        }
        let sr = self.sr;
        for i in 0..self.num_combs / 2 {
            let (l, r) = (2 * i, 2 * i + 1);
            let g = comb_feedback(&self.combs[l], decay, sr);
            for c in [l, r] {
                self.combs[c].fb_gain = g;
                self.combs[c].fb_from = g;
                self.combs[c].fb_to = g;
            }
            if stereo > 0.0 {
                if i % 2 == 0 {
                    self.combs[r].buflen = (ENH_STEREO_RATIO * self.combs[l].buflen as f32) as usize;
                } else {
                    self.combs[l].buflen = (ENH_STEREO_RATIO * self.combs[r].buflen as f32) as usize;
                }
            } else if i % 2 == 0 {
                self.combs[r].buflen = self.combs[l].buflen;
            } else {
                self.combs[l].buflen = self.combs[r].buflen;
            }
        }
        for i in 0..self.num_allps / 2 {
            let (l, r) = (2 * i, 2 * i + 1);
            let (g, in_gain) = allp_coefficients(&self.allps[l], decay, sr);
            for c in [l, r] {
                self.allps[c].fb_gain = g;
                self.allps[c].fb_from = g;
                self.allps[c].fb_to = g;
                self.allps[c].in_gain = in_gain;
                self.allps[c].in_from = in_gain;
                self.allps[c].in_to = in_gain;
            }
            if stereo > 0.0 {
                if i % 2 == 0 {
                    self.allps[r].buflen = (ENH_STEREO_RATIO * self.allps[l].buflen as f32) as usize;
                } else {
                    self.allps[l].buflen = (ENH_STEREO_RATIO * self.allps[r].buflen as f32) as usize;
                }
            } else if i % 2 == 0 {
                self.allps[r].buflen = self.allps[l].buflen;
            } else {
                self.allps[l].buflen = self.allps[r].buflen;
            }
        }
    }

    /// The decay moved within a room and an enhanced stereo that stay: the feedbacks go from the decay at the piece's
    /// start to the decay at its end (the lengths as they are now, as the original's next pass takes them)
    fn glide_coeffs(&mut self, decay0: f32, decay1: f32) {
        let sr = self.sr;
        for i in 0..self.num_combs / 2 {
            let (l, r) = (2 * i, 2 * i + 1);
            let g0 = comb_feedback(&self.combs[l], decay0, sr);
            let g1 = comb_feedback(&self.combs[l], decay1, sr);
            for c in [l, r] {
                self.combs[c].fb_from = g0;
                self.combs[c].fb_to = g1;
            }
        }
        for i in 0..self.num_allps / 2 {
            let (l, r) = (2 * i, 2 * i + 1);
            let (g0, in0) = allp_coefficients(&self.allps[l], decay0, sr);
            let (g1, in1) = allp_coefficients(&self.allps[l], decay1, sr);
            for c in [l, r] {
                self.allps[c].fb_from = g0;
                self.allps[c].fb_to = g1;
                self.allps[c].in_from = in0;
                self.allps[c].in_to = in1;
            }
        }
    }

    /// The feedbacks and the input gains at `t` of the way through the piece
    fn set_gains(&mut self, t: f32) {
        for c in &mut self.combs[..self.num_combs] {
            c.fb_gain = c.fb_from + (c.fb_to - c.fb_from) * t;
        }
        for a in &mut self.allps[..self.num_allps] {
            a.fb_gain = a.fb_from + (a.fb_to - a.fb_from) * t;
            a.in_gain = a.in_from + (a.in_to - a.in_from) * t;
        }
    }

    /// `run_Reverb`'s start: the room and the enhanced stereo (their changes are structural), else the decay's glide
    fn refresh(&mut self, k: &Params, room: usize) {
        let decay0 = limit(k.ramp(TAP_DECAY).from, 0.0, 10_000.0);
        let decay1 = limit(k.ramp(TAP_DECAY).to, 0.0, 10_000.0);
        let stereo = limit(k.get(TAP_STEREO), -2.0, 2.0);
        let mode = room as f32;
        if mode != self.old_mode || stereo != self.old_stereo {
            self.comp_coeffs(decay1, stereo, mode);
            self.old_mode = mode;
            self.old_stereo = stereo;
        } else if decay0 != decay1 {
            // (only a decay that moves is worked out again, as the original's comp_coeffs is run only then)
            self.glide_coeffs(decay0, decay1);
        }
    }

    /// The glide is over: the feedbacks rest at the decay's end, to be the ones of the next piece's start
    fn settle_coeffs(&mut self) {
        for c in &mut self.combs[..self.num_combs] {
            c.fb_from = c.fb_to;
        }
        for a in &mut self.allps[..self.num_allps] {
            a.fb_from = a.fb_to;
            a.in_from = a.in_to;
        }
    }

    /// A piece: the levels and the feedbacks go from their values at the piece's start to those at its end
    fn process(&mut self, frames: &mut [[f32; 2]], k: &Params, room: usize) {
        self.refresh(k, room);
        let dry0 = db_co(limit(k.ramp(TAP_DRY).from, -70.0, 10.0));
        let dry1 = db_co(limit(k.ramp(TAP_DRY).to, -70.0, 10.0));
        let wet0 = db_co(limit(k.ramp(TAP_WET).from, -70.0, 10.0));
        let wet1 = db_co(limit(k.ramp(TAP_WET).to, -70.0, 10.0));
        self.combs_on = limit(k.get(TAP_COMBS), -2.0, 2.0) > 0.0;
        self.allps_on = limit(k.get(TAP_ALLPASSES), -2.0, 2.0) > 0.0;
        self.bandpass_on = limit(k.get(TAP_BANDPASS), -2.0, 2.0) > 0.0;
        let n = frames.len().max(1);
        let decay_moves = limit(k.ramp(TAP_DECAY).from, 0.0, 10_000.0) != limit(k.ramp(TAP_DECAY).to, 0.0, 10_000.0);
        for (f, frame) in frames.iter_mut().enumerate() {
            let t = Ramp::progress(f, n);
            self.set_gains(t);
            let dry = dry0 + (dry1 - dry0) * t;
            let wet = wet0 + (wet1 - wet0) * t;
            let in_l = trunc(F2S * frame[0]);
            let in_r = trunc(F2S * frame[1]);
            let mut cl = in_l;
            let mut cr = in_r;
            if self.combs_on {
                for i in 0..self.num_combs / 2 {
                    cl = cl.wrapping_add(self.combs[2 * i].run(in_l));
                    cr = cr.wrapping_add(self.combs[2 * i + 1].run(in_r));
                }
            }
            if self.allps_on {
                for i in 0..self.num_allps / 2 {
                    let y = self.allps[2 * i].run(cl);
                    cl = cl.wrapping_add(y);
                    let y = self.allps[2 * i + 1].run(cr);
                    cr = cr.wrapping_add(y);
                }
            }
            if self.bandpass_on {
                cl = self.low[0].run(cl);
                cl = self.high[0].run(cl);
                cr = self.low[1].run(cr);
                cr = self.high[1].run(cr);
            }
            let out_l = trunc((cl as f32).mul_add(wet, in_l as f32 * dry));
            let out_r = trunc((cr as f32).mul_add(wet, in_r as f32 * dry));
            // (the reciprocal: the reference is built with fast math, which divides by a constant that way)
            frame[0] = out_l as f32 * (1.0 / F2S);
            frame[1] = out_r as f32 * (1.0 / F2S);
        }
        if decay_moves {
            self.settle_coeffs();
        }
    }

    /// `activate_Reverb`: the rings and the filters empty, the settings to be worked out again
    fn reset(&mut self) {
        for c in &mut self.combs {
            c.buf.fill(0);
            c.pos = 0;
            c.last_out = 0;
            c.filter.clear();
        }
        for a in &mut self.allps {
            a.buf.fill(0);
            a.pos = 0;
            a.last_out = 0;
        }
        for b in self.low.iter_mut().chain(self.high.iter_mut()) {
            b.clear();
        }
        self.old_stereo = -10.0;
        self.old_mode = -10.0;
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The unit

enum Engine {
    GVerb(Box<GvFade>),
    JvRev(Box<JvRev>),
    Tap(Box<Tap>),
}

impl Engine {
    fn rate(&self) -> u32 {
        match self {
            Engine::GVerb(g) => g.rate,
            Engine::JvRev(j) => j.rate,
            Engine::Tap(t) => t.rate,
        }
    }
}

pub struct RoomReverb {
    knobs: Params,
    algorithm: usize,
    room: usize,
    engine: Engine,
}

impl std::fmt::Debug for RoomReverb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomReverb")
            .field("algorithm", &self.algorithm)
            .field("room", &self.room)
            .finish_non_exhaustive()
    }
}

impl RoomReverb {
    fn new(knobs: Params, algorithm: usize, room: usize, rate: u32) -> Self {
        let engine = match algorithm {
            GVERB => Engine::GVerb(Box::new(GvFade::new(rate, knobs.get(GV_ROOM)))),
            JVREV => Engine::JvRev(Box::new(JvRev::new(rate))),
            // (the choice is checked by the state: the last key is TAP's)
            _ => Engine::Tap(Box::new(Tap::new(rate))),
        };
        Self { knobs, algorithm, room, engine }
    }
}

impl Effect for RoomReverb {
    /// On a mono channel the TAP's sides are alike: its enhanced stereo rests
    const MONO_REST: &'static [(usize, f32)] = &[(TAP_STEREO, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn next_cut(&self) -> usize {
        match &self.engine {
            Engine::GVerb(g) => g.next_cut(),
            _ => usize::MAX,
        }
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        // a piece goes from the settings at its start to those at its end (the knobs' ramps); the pieces are cut at
        // every change, so a change glides from where the last piece ended
        let k = &self.knobs;
        match &mut self.engine {
            Engine::GVerb(g) => g.process(frames, k),
            Engine::JvRev(j) => j.process(frames, k),
            Engine::Tap(t) => t.process(frames, k, self.room),
        }
        self.knobs.settle();
    }

    fn reset(&mut self) {
        match &mut self.engine {
            Engine::GVerb(g) => g.reset(),
            Engine::JvRev(j) => j.reset(),
            Engine::Tap(t) => t.reset(),
        }
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if self.algorithm != old.algorithm || self.engine.rate() != old.engine.rate() {
            return false;
        }
        std::mem::swap(&mut self.engine, &mut old.engine);
        // the knobs glide on from where the old unit's ramps ended
        self.knobs.adopt(&old.knobs);
        true
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Params::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let algorithm = view.choice("algorithm", |k| ALGORITHM_KEYS.iter().position(|s| *s == k))?;
    let room = view.choice("tapRoom", |k| ROOM_KEYS.iter().position(|s| *s == k))?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(RoomReverb::new(knobs, algorithm, room, rate)))
}
