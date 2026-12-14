//! Plate and Freeverb Family (N27 of docs/ladspa-port-inventory.md): four reverbs of the LADSPA sets the legacy program
//! ships, one under each Model choice (the field `model`):
//! - `dattorro` (C* Plate, Tim Goetze, caps): a Dattorro plate of one input (the mean of the two sides, as the mono
//!   algorithms of the room reverbs take it) and two outputs, the dry signal folded to the same mean;
//! - `dattorroStereo` (C* Plate2x2, caps): the same tank, with the dry signal kept apart on each side;
//! - `freeverb` (Freeverb v3, Jezar at Dreampoint, cmt: Richard W.E. Furse's wrapper): eight parallel combs and four
//!   allpasses per side, with its own stereo spread, the Freeze Mode, Room Size, Damping, Wet, Dry and Width;
//! - `steelPlate` (Plate reverb, Steve Harris, swh): a physical model of a steel plate, eight non-linear waveguides
//!   in a feedback junction network, a plate of a size given by its time.
//!
//! The unit (its rack face is the one of `panels/rack/platefamily.rs`: a 70s budget plate-and-freeverb rackmount
//! reverb) is the four algorithms ported from their C and C++ to Rust and proven against the compiled originals
//! (`tests/plate_family.rs`, the references of `tests/data/platefamily/`). The arithmetic is the original's, in the
//! original's order: `f32` where the original's samples are `float`, `f64` where a `double` promotes the expression.
//!
//! Twists (the inventory's): the Dattorro models take a pre-delay (`dtPreDelay`, ms, before the tank's input), a freeze
//! (`dtFreeze`: the input of the tank is faded out and the tail's decay goes to 1, so the tail holds until it is let
//! go; the fade is 30 ms) and a duck (`dtDuck`: the wet signal is turned down by that much while the input is loud, full
//! at -20 dBFS, with a 2 ms attack and a 250 ms release). Freeverb already had its Freeze Mode and its Width in the
//! original, so its only addition is a pre-delay (`fvPreDelay`) of the input of its combs. The steel plate is ported as
//! it is (DISTINCT). At each twist's rest (no pre-delay, no freeze, no duck) the ports are the originals'.
//!
//! Measured (48 kHz, the test's cases): see `tests/plate_family.rs` for the residues.
//!
//! Departures, each a plain defect of the original or a consequence of the port:
//! - the sign of the denormal guard `normal` (caps' offset of 5e-14, flipped each sample by the Plate and each block by the
//!   wrapper) is kept as in the original per sample for Plate, and not flipped per block: the host's block size must not
//!   change the sound, and the flip changes values of 1e-13 only (below every residue measured here). Plate2x2 never
//!   flipped it, as in the original;
//! - the steel plate's junction values (`out`) are cleared by `reset`: the original keeps them over an activate, which
//!   after the waveguides are cleared is a stale click;
//! - `reset` clears every memory of Freeverb and the Dattorro (the original's mute keeps the tail of a frozen Freeverb);
//! - the continuous controls glide over each piece (the crate's ramp, as the other units do: levels, the filters'
//!   coefficients, the wet and dry, the steel plate's loss filters). The pre-delays move at most `DELAY_SLEW` samples a
//!   sample, since a delay changed across a piece would warp the line. The steel plate's time is not a glide: a moved
//!   length warps the line (a Doppler shift), so a time change starts a second engine at the new time, from silence,
//!   and the two cross over `STEEL_FADE_S` (100 ms) while the old one rings out; a time changed during a fade takes
//!   effect when it is over. The freezes fade over 30 ms (the Dattorro's and the Freeverb's; a freeze frozen at the
//!   start is at once frozen);
//! - Freeverb's output samples are flushed to zero below the normal floats (the original has no guard on its output
//!   sums, which go subnormal in a silent tail; the combs and allpasses keep the original's guards).
//!
//! Latency: none (none of the four reports one).
//!
//! Parameters (keys, ranges and defaults as the LADSPA hints, with the stated departures): `dtBandwidth` (0.005-0.999,
//! 0.502), `dtTail` (0-0.749, 0.3745), `dtDamping` (0.0005-1, 0.250375), `dtBlend` (0-1, 0.25), `dtPreDelay` (0-250 ms,
//! 0), `dtFreeze` and `fvFreeze` (switches, 0), `dtDuck` (0-1, 0); `fvRoomSize` (0-1, 0.5), `fvDamping` (0-1, 0.5: the
//! hint's middle is undefined on its logarithmic scale), `fvWet` (0-1, 0.33: the wrapper's hint is 0, which is silent;
//! 1/3 is the algorithm's own starting point, the unity wet gain), `fvDry` (0-1, 0.5: the hint's maximum is a 2x dry
//! gain; 0.5 is unity), `fvWidth` (0-1, 0.5), `fvPreDelay` (0-250 ms, 0); `plTime` (0.01-8.5 s, 4.255), `plDamping`
//! (0-1, 0.25), `plWet` (0-1, 0.25). Field: `model` (`dattorro`, `dattorroStereo`, `freeverb`, `steelPlate`;
//! `dattorro`). The parameters of the models not chosen do nothing.
//!
//! Sources (read only, legado/plugins/LadspaEffect): `caps/Reverb.cc`, `caps/Reverb.h`, `caps/basics.h`,
//! `caps/Descriptor.h`, `caps/dsp/Delay.h`, `caps/dsp/OnePole.h`, `caps/dsp/Sine.h`, `caps/dsp/util.h` (GPL, Copyright
//! 2002-7 Tim Goetze); `cmt/cmt/src/freeverb/freeverb.cpp` and `Components/revmodel.cpp`, `comb.*`, `allpass.*`,
//! `tuning.h`, `denormals.h` (GPL, Copyright 2000-2002 Richard W.E. Furse; Freeverb by Jezar at Dreampoint, public
//! domain); `swh/ladspa/plate_1423.c`, `plate_1423.xml`, `swh/ladspa/util/waveguide_nl.h` (GPL, Steve Harris).
//! Ported to Rust; distributed under the program's GPL-2.0-or-later.

use lm_base::Result;
use lm_dsp::small_effects::Ramp;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s};

pub const ID: &str = "platefamily";

/// The parameters, in the schema's order
const KEYS: [&str; 17] = [
    "dtBandwidth",
    "dtTail",
    "dtDamping",
    "dtBlend",
    "dtPreDelay",
    "dtFreeze",
    "dtDuck",
    "fvFreeze",
    "fvRoomSize",
    "fvDamping",
    "fvWet",
    "fvDry",
    "fvWidth",
    "fvPreDelay",
    "plTime",
    "plDamping",
    "plWet",
];
const DT_BANDWIDTH: usize = 0;
const DT_TAIL: usize = 1;
const DT_DAMPING: usize = 2;
const DT_BLEND: usize = 3;
const DT_PREDELAY: usize = 4;
const DT_FREEZE: usize = 5;
const DT_DUCK: usize = 6;
const FV_FREEZE: usize = 7;
const FV_ROOM: usize = 8;
const FV_DAMPING: usize = 9;
const FV_WET: usize = 10;
const FV_DRY: usize = 11;
const FV_WIDTH: usize = 12;
const FV_PREDELAY: usize = 13;
const PL_TIME: usize = 14;
const PL_DAMPING: usize = 15;
const PL_WET: usize = 16;

/// The choice field `model`: the algorithms, in the order of the engines
pub const MODEL_KEYS: [&str; 4] = ["dattorro", "dattorroStereo", "freeverb", "steelPlate"];
const DATTORRO: usize = 0;
const DATTORRO_STEREO: usize = 1;
const FREEVERB: usize = 2;

/// The parameters' values, and the ramps of the last piece to this one: each continuous control glides across a piece
type Params = Knobs<17>;

/// The denormal guard's start (caps' `NOISE_FLOOR`, as a float)
const NOISE_FLOOR: f32 = 5e-14;

/// The duck's detector and its full depth (a level, linear: -20 dBFS)
const DUCK_ATTACK_S: f64 = 0.002;
const DUCK_RELEASE_S: f64 = 0.25;
const DUCK_FULL: f32 = 0.1;
/// The freeze's fade
const FREEZE_S: f64 = 0.03;
/// The longest pre-delay (ms)
const PREDELAY_MS: f32 = 250.0;
/// A pre-delay (samples) moves at most this far per sample: a delay changed across a piece would warp the line (the read
/// speed is 1 minus the change), so it glides over its own stretch of samples instead
const DELAY_SLEW: f32 = 0.5;

/// A pre-delay setting (ms) as samples at a rate
fn predelay_samples(ms: f32, fs: f64) -> f32 {
    (f64::from(clamp(ms, 0.0, PREDELAY_MS)) * 0.001 * fs) as f32
}

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.platefamily.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    // the duck's reduction, the peak since the last frame (one float)
    display: Some(DisplaySpec { bytes: 4 }),
    build,
    // a change of the model rebuilds the unit: its tail stays with the old one
    tests: TestHints { no_adopt: &["model"], ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:platefamily", 1)
            .param(ParamSpec::new(KEYS[DT_BANDWIDTH], 0.005, 0.999, 0.502))
            .param(ParamSpec::new(KEYS[DT_TAIL], 0.0, 0.749, 0.3745))
            .param(ParamSpec::new(KEYS[DT_DAMPING], 0.0005, 1.0, 0.250_375))
            .param(ParamSpec::new(KEYS[DT_BLEND], 0.0, 1.0, 0.25))
            .param(ParamSpec::new(KEYS[DT_PREDELAY], 0.0, 250.0, 0.0).unit("ms"))
            .param(ParamSpec::new(KEYS[DT_FREEZE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[DT_DUCK], 0.0, 1.0, 0.0))
            .param(ParamSpec::new(KEYS[FV_FREEZE], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(KEYS[FV_ROOM], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[FV_DAMPING], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[FV_WET], 0.0, 1.0, 0.33))
            .param(ParamSpec::new(KEYS[FV_DRY], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[FV_WIDTH], 0.0, 1.0, 0.5))
            .param(ParamSpec::new(KEYS[FV_PREDELAY], 0.0, 250.0, 0.0).unit("ms"))
            .param(ParamSpec::new(KEYS[PL_TIME], 0.01, 8.5, 4.255).unit("s"))
            .param(ParamSpec::new(KEYS[PL_DAMPING], 0.0, 1.0, 0.25))
            .param(ParamSpec::new(KEYS[PL_WET], 0.0, 1.0, 0.25))
            .field(FieldSpec::choice("model", &MODEL_KEYS, MODEL_KEYS[DATTORRO])),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// Shared pieces

/// caps' `getport`: a value between the bounds of its hint
#[inline]
fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// `undenormalise` (Freeverb) and `is_denormal` flushing: zero unless the value is a normal float
#[inline]
fn flush(x: f32) -> f32 {
    if x.is_normal() { x } else { 0.0 }
}

/// A one-pole coefficient for a time constant in seconds at a rate (the fade of a smoothed control)
fn smoothing(seconds: f64, fs: f64) -> f32 {
    (1.0 - (-1.0 / (seconds * fs)).exp()) as f32
}

/// caps' `DSP::Delay`: a power-of-two ring with a read and a write position; the sample written `n` writes ago is
/// `at(n)` (the write starts `n` samples ahead of the read, so a line of `n` is a delay of `n`)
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

    /// `operator[]`: the sample written `i` writes ago
    #[inline]
    fn at(&self, i: usize) -> f32 {
        self.data[self.write.wrapping_sub(i) & self.mask]
    }

    /// `get_at`: the fractional lookup, linear interpolation (the position truncated toward zero, as the original's
    /// float to integer conversion does)
    #[inline]
    fn get_at(&self, f: f32) -> f32 {
        let n = f as usize;
        let f = f - n as f32;
        (1.0 - f) * self.at(n) + f * self.at(n + 1)
    }
}

/// caps' `Lattice::process`: an allpass on a delay line with the coefficient `d` (the arithmetic in double)
#[inline]
fn lattice(line: &mut Delay, x: f32, d: f64) -> f32 {
    let y = line.get();
    let x = (f64::from(x) - d * f64::from(y)) as f32;
    line.put(x);
    (d * f64::from(x) + f64::from(y)) as f32
}

/// caps' `DSP::OnePoleLP`
#[derive(Clone, Debug, Default)]
struct OnePole {
    a0: f32,
    b1: f32,
    y1: f32,
}

impl OnePole {
    fn set(&mut self, d: f64) {
        self.a0 = d as f32;
        self.b1 = (1.0 - d) as f32;
    }

    fn reset(&mut self) {
        self.y1 = 0.0;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        self.y1 = self.a0 * x + self.b1 * self.y1;
        self.y1
    }
}

/// caps' `DSP::Sine`: the direct form I recursive sine generator (in double)
#[derive(Clone, Debug, Default)]
struct Sine {
    z: usize,
    y: [f64; 2],
    b: f64,
}

impl Sine {
    fn set_f(&mut self, f: f64, fs: f64, phase: f64) {
        let w = f * std::f64::consts::PI / fs;
        self.b = 2.0 * w.cos();
        self.y[0] = (phase - w).sin();
        self.y[1] = (phase - w * 2.0).sin();
        self.z = 0;
    }

    #[inline]
    fn get(&mut self) -> f64 {
        let mut s = self.b * self.y[self.z];
        self.z ^= 1;
        s -= self.y[self.z];
        self.y[self.z] = s;
        s
    }
}

/// A pre-delay line of a time in ms: the input comes out late by that much (linear interpolation between the samples);
/// at zero the input passes unchanged
#[derive(Clone, Debug)]
struct PreDelay {
    buf: Vec<f32>,
    mask: usize,
    w: usize,
    max: f32,
    /// the delay now (samples): it slews toward the setting
    cur: f32,
}

impl PreDelay {
    fn new(rate: f64) -> Self {
        let max = (f64::from(PREDELAY_MS) * 0.001 * rate).ceil() as usize + 4;
        let size = max.next_power_of_two();
        Self { buf: vec![0.0; size], mask: size - 1, w: 0, max: (size - 4) as f32, cur: 0.0 }
    }

    /// Starts at a setting (the unit's first sound is not swept to it)
    fn snap(&mut self, d: f32) {
        self.cur = d;
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
    }

    /// `target` samples of delay (clamped to the line), reached at `DELAY_SLEW` a sample
    #[inline]
    fn process(&mut self, x: f32, target: f32) -> f32 {
        self.cur += (target - self.cur).clamp(-DELAY_SLEW, DELAY_SLEW);
        let d = self.cur;
        self.buf[self.w] = x;
        let y = if d <= 0.0 {
            x
        } else {
            let d = d.min(self.max);
            let i = d as usize;
            let f = d - i as f32;
            let a = self.buf[self.w.wrapping_sub(i) & self.mask];
            let b = self.buf[self.w.wrapping_sub(i + 1) & self.mask];
            (1.0 - f) * a + f * b
        };
        self.w = (self.w + 1) & self.mask;
        y
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The Dattorro plate (caps' Reverb.cc: PlateStub, Plate, Plate2x2)

/// The lengths of the tank's lines, in seconds (`PlateStub::init`: `L(i)` is `(int)(l[i] * fs)`), the original's floats
const LINE_S: [f32; 12] = [
    0.004771345048889486,
    0.0035953092974026408,
    0.01273478713752898,
    0.0093074829474816042,
    0.022579886428547427,
    0.030509727495715868,
    0.14962534861059779,
    0.060481838647894894,
    0.12499579987231611,
    0.14169550754342933,
    0.089244313027116023,
    0.10628003091293972,
];
/// The taps of the output's gather, in seconds (`T(i)` is `(int)(t[i] * fs)`)
const TAP_S: [f32; 12] = [
    0.0089378717113000241,
    0.099929437854910791,
    0.064278754074123853,
    0.067067638856221232,
    0.066866032727394914,
    0.006283391015086859,
    0.01186116057928161,
    0.12187090487550822,
    0.041262054366452743,
    0.089815530392123921,
    0.070931756325392295,
    0.011256342192802662,
];
/// The modulation's width (seconds, `(int)(0.00040322707570310132 * fs)`), its LFO's rate
const MOD_WIDTH_S: f64 = 0.00040322707570310132;
const LFO_HZ: f64 = 1.2;
/// The allpass coefficients: the input diffusers (left, right) and the tank's (left, right): `indiff1` and friends are
/// the original's float members, promoted to double on each call
const INDIFF1: f32 = 0.742;
const INDIFF2: f32 = 0.712;
const DEDIFF1: f32 = 0.723;
const DEDIFF2: f32 = 0.729;

struct ModLattice {
    n0: f32,
    width: f32,
    delay: Delay,
    lfo: Sine,
}

impl ModLattice {
    fn new(n: usize, w: usize) -> Self {
        Self { n0: n as f32, width: w as f32, delay: Delay::new(n + w), lfo: Sine::default() }
    }

    /// `ModLattice::process`: the interpolated, modulated read and the allpass around it
    #[inline]
    fn process(&mut self, x: f32, d: f64) -> f32 {
        let pos = (f64::from(self.n0) + f64::from(self.width) * self.lfo.get()) as f32;
        let y = self.delay.get_at(pos);
        let x = (f64::from(x) + d * f64::from(y)) as f32;
        self.delay.put(x);
        (f64::from(y) - d * f64::from(x)) as f32
    }
}

/// `PlateStub`: the input diffusers, the figure-of-eight tank and the twelve taps of the output
struct Tank {
    bandwidth: OnePole,
    input: [Delay; 4],
    tank_mod: [ModLattice; 2],
    tank_lat: [Delay; 2],
    tank_delay: [Delay; 4],
    damping: [OnePole; 2],
    taps: [usize; 12],
}

impl Tank {
    fn new(fs: f64) -> Self {
        let line = |i: usize| (f64::from(LINE_S[i]) * fs) as usize;
        let tap = |i: usize| (f64::from(TAP_S[i]) * fs) as usize;
        let width = (MOD_WIDTH_S * fs) as usize;
        let mut tank = Self {
            bandwidth: OnePole::default(),
            input: [Delay::new(line(0)), Delay::new(line(1)), Delay::new(line(2)), Delay::new(line(3))],
            tank_mod: [ModLattice::new(line(4), width), ModLattice::new(line(5), width)],
            tank_lat: [Delay::new(line(7)), Delay::new(line(10))],
            tank_delay: [Delay::new(line(6)), Delay::new(line(8)), Delay::new(line(9)), Delay::new(line(11))],
            damping: [OnePole::default(), OnePole::default()],
            taps: std::array::from_fn(tap),
        };
        tank.activate(fs);
        tank
    }

    /// `PlateStub::activate`: the lines cleared, the two LFOs started at a quarter cycle apart
    fn activate(&mut self, fs: f64) {
        self.bandwidth.reset();
        for line in self.input.iter_mut().chain(self.tank_lat.iter_mut()).chain(self.tank_delay.iter_mut()) {
            line.reset();
        }
        for m in &mut self.tank_mod {
            m.delay.reset();
        }
        for d in &mut self.damping {
            d.reset();
        }
        self.tank_mod[0].lfo.set_f(LFO_HZ, fs, 0.0);
        self.tank_mod[1].lfo.set_f(LFO_HZ, fs, 0.5 * std::f64::consts::PI);
    }

    /// `PlateStub::process`: one sample, the two sides out
    #[inline]
    fn process(&mut self, x: f32, decay: f32) -> (f32, f32) {
        let mut x = self.bandwidth.process(x);
        // the input diffusers, left then right
        x = lattice(&mut self.input[0], x, f64::from(INDIFF1));
        x = lattice(&mut self.input[1], x, f64::from(INDIFF1));
        x = lattice(&mut self.input[2], x, f64::from(INDIFF2));
        x = lattice(&mut self.input[3], x, f64::from(INDIFF2));
        // the summation point
        let mut xl = x + decay * self.tank_delay[3].get();
        let mut xr = x + decay * self.tank_delay[1].get();
        // the left half
        xl = self.tank_mod[0].process(xl, f64::from(DEDIFF1));
        xl = self.tank_delay[0].putget(xl);
        xl = self.damping[0].process(xl);
        xl *= decay;
        xl = lattice(&mut self.tank_lat[0], xl, f64::from(DEDIFF2));
        self.tank_delay[1].put(xl);
        // the right half
        xr = self.tank_mod[1].process(xr, f64::from(DEDIFF1));
        xr = self.tank_delay[2].putget(xr);
        xr = self.damping[1].process(xr);
        xr *= decay;
        xr = lattice(&mut self.tank_lat[1], xr, f64::from(DEDIFF2));
        self.tank_delay[3].put(xr);
        // the output gather: each step is a float assignment of a double sum
        let t = self.taps;
        let g = |acc: f32, sign: f64, v: f32| (f64::from(acc) + sign * 0.6 * f64::from(v)) as f32;
        let mut ol = (0.6 * f64::from(self.tank_delay[2].at(t[0]))) as f32;
        ol = g(ol, 1.0, self.tank_delay[2].at(t[1]));
        ol = g(ol, -1.0, self.tank_lat[1].at(t[2]));
        ol = g(ol, 1.0, self.tank_delay[3].at(t[3]));
        ol = g(ol, -1.0, self.tank_delay[0].at(t[4]));
        ol = g(ol, 1.0, self.tank_lat[0].at(t[5]));
        let mut or = (0.6 * f64::from(self.tank_delay[0].at(t[6]))) as f32;
        or = g(or, 1.0, self.tank_delay[0].at(t[7]));
        or = g(or, -1.0, self.tank_lat[0].at(t[8]));
        or = g(or, 1.0, self.tank_delay[1].at(t[9]));
        or = g(or, -1.0, self.tank_delay[2].at(t[10]));
        or = g(or, 1.0, self.tank_lat[1].at(t[11]));
        (ol, or)
    }
}

/// The Dattorro's settings, worked out from the knobs: the filters' coefficients in double, as the original sets them
#[derive(Clone, Copy, Debug)]
struct DtSet {
    bandwidth: f64,
    damping: f64,
    decay: f32,
    blend: f32,
    duck: f32,
}

impl DtSet {
    /// The settings at the knobs' values `v` (each in its unit)
    fn of(v: impl Fn(usize) -> f32) -> Self {
        let bandwidth = clamp(v(DT_BANDWIDTH), 0.005, 0.999);
        Self {
            bandwidth: (-std::f64::consts::PI * (1.0 - f64::from(bandwidth))).exp(),
            damping: (-std::f64::consts::PI * f64::from(clamp(v(DT_DAMPING), 0.0005, 1.0))).exp(),
            decay: clamp(v(DT_TAIL), 0.0, 0.749),
            blend: clamp(v(DT_BLEND), 0.0, 1.0),
            duck: clamp(v(DT_DUCK), 0.0, 1.0),
        }
    }

    /// The settings the fraction `t` (0 to 1) of the way from `a` to `b`; equal ends give back the same settings
    fn between(a: &Self, b: &Self, t: f32) -> Self {
        let t64 = f64::from(t);
        Self {
            bandwidth: a.bandwidth + (b.bandwidth - a.bandwidth) * t64,
            damping: a.damping + (b.damping - a.damping) * t64,
            decay: lerp(a.decay, b.decay, t),
            blend: lerp(a.blend, b.blend, t),
            duck: lerp(a.duck, b.duck, t),
        }
    }
}

/// `a` to `b` by `t` (0 to 1); equal ends are exact
#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The Dattorro engine: the Plate (`stereo` false: the dry is the mean of the sides) or the Plate2x2 (`stereo`: the dry
/// keeps each side), with the three twists
struct Dattorro {
    fs: f64,
    stereo: bool,
    normal: f32,
    tank: Tank,
    predelay: PreDelay,
    /// the freeze's fade (0 running, 1 frozen)
    fz: f32,
    fz_coef: f32,
    /// the duck: the detector's level and coefficients, the peak of the reduction since the last frame
    env: f32,
    env_attack: f32,
    env_release: f32,
    duck_peak: f32,
}

impl Dattorro {
    fn new(fs: f64, stereo: bool, k: &Params) -> Self {
        let mut predelay = PreDelay::new(fs);
        predelay.snap(predelay_samples(k.get(DT_PREDELAY), fs));
        Self {
            fs,
            stereo,
            normal: NOISE_FLOOR,
            tank: Tank::new(fs),
            predelay,
            fz: 0.0,
            fz_coef: smoothing(FREEZE_S, fs),
            env: 0.0,
            env_attack: smoothing(DUCK_ATTACK_S, fs),
            env_release: smoothing(DUCK_RELEASE_S, fs),
            duck_peak: 0.0,
        }
    }

    /// A piece: the settings glide from where the last piece ended to now, sample by sample
    fn process(&mut self, frames: &mut [[f32; 2]], k: &Params) {
        let a = DtSet::of(|i| k.ramp(i).from);
        let b = DtSet::of(|i| k.ramp(i).to);
        let target = if k.get(DT_FREEZE) > 0.5 { 1.0 } else { 0.0 };
        let predelay = predelay_samples(k.get(DT_PREDELAY), self.fs);
        let len = frames.len();
        for (n, frame) in frames.iter_mut().enumerate() {
            let s = DtSet::between(&a, &b, Ramp::progress(n, len));
            self.tank.bandwidth.set(s.bandwidth);
            for d in &mut self.tank.damping {
                d.set(s.damping);
            }
            let (l, r) = (frame[0], frame[1]);
            let mean = (l + r) * 0.5;
            // the tank's input: the Plate flips its guard per sample (the Plate2x2 does not)
            let x = if self.stereo {
                (l + r + self.normal) * 0.5
            } else {
                self.normal = -self.normal;
                mean + self.normal
            };
            let x = self.predelay.process(x, predelay);
            // the freeze: the input fades out and the decay goes to 1 (exactly the original's at rest)
            self.fz += (target - self.fz) * self.fz_coef;
            let decay = s.decay + self.fz * (1.0 - s.decay);
            let (xl, xr) = self.tank.process(x * (1.0 - self.fz), decay);
            // the duck: the wet signal turns down while the input is loud
            let coef = if mean.abs() > self.env { self.env_attack } else { self.env_release };
            self.env += (mean.abs() - self.env) * coef;
            let red = s.duck * (self.env / DUCK_FULL).min(1.0);
            self.duck_peak = self.duck_peak.max(red);
            let wet_gain = 1.0 - red;
            let dry = 1.0 - s.blend;
            if self.stereo {
                frame[0] = s.blend * xl * wet_gain + dry * l;
                frame[1] = s.blend * xr * wet_gain + dry * r;
            } else {
                let dry = dry * mean;
                frame[0] = dry + s.blend * xl * wet_gain;
                frame[1] = dry + s.blend * xr * wet_gain;
            }
        }
    }

    fn reset(&mut self) {
        self.tank.activate(self.fs);
        self.predelay.reset();
        self.fz = 0.0;
        self.env = 0.0;
        self.duck_peak = 0.0;
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Freeverb v3 (cmt's wrapper of Jezar's revmodel: comb.*, allpass.*, tuning.h)

const COMB_TUNING: [i32; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNING: [i32; 4] = [556, 441, 341, 225];
const STEREO_SPREAD: i32 = 23;
const FIXED_GAIN: f32 = 0.015;
const SCALE_WET: f32 = 3.0;
const SCALE_DRY: f32 = 2.0;
const SCALE_DAMP: f32 = 0.4;
const SCALE_ROOM: f32 = 0.28;
const OFFSET_ROOM: f32 = 0.7;

/// `revmodel::calcbufferlength`: a tuning scaled to the rate, at least one sample
fn buffer_length(tuning: i32, ratio: f32) -> usize {
    let n = (tuning as f32 * ratio + 0.5) as i32;
    if n == 0 { 1 } else { n as usize }
}

/// `comb`: a feedback comb with a one-pole damper in its loop
#[derive(Clone, Debug)]
struct Comb {
    buf: Vec<f32>,
    idx: usize,
    filterstore: f32,
    damp1: f32,
    damp2: f32,
    feedback: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len], idx: 0, filterstore: 0.0, damp1: 0.0, damp2: 1.0, feedback: 0.0 }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let output = flush(self.buf[self.idx]);
        self.filterstore = flush(output * self.damp2 + self.filterstore * self.damp1);
        self.buf[self.idx] = input + self.filterstore * self.feedback;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        output
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.filterstore = 0.0;
    }
}

/// `allpass`: a feedback allpass with a fixed coefficient of 0.5
#[derive(Clone, Debug)]
struct Allpass {
    buf: Vec<f32>,
    idx: usize,
    feedback: f32,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len], idx: 0, feedback: 0.5 }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let bufout = flush(self.buf[self.idx]);
        let output = -input + bufout;
        self.buf[self.idx] = input + bufout * self.feedback;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        output
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// Freeverb's settings, worked out from the knobs as the model's `update` holds them (the freeze is not in here: it
/// takes the room, the damping and the gain of its own)
#[derive(Clone, Copy, Debug)]
struct FvSet {
    roomsize: f32,
    damp: f32,
    wet1: f32,
    wet2: f32,
    dry: f32,
}

impl FvSet {
    /// The settings at the knobs' values `v` (each in its unit)
    fn of(v: impl Fn(usize) -> f32) -> Self {
        let room = clamp(v(FV_ROOM), 0.0, 1.0);
        let damp = clamp(v(FV_DAMPING), 0.0, 1.0);
        let wet = clamp(v(FV_WET), 0.0, 1.0) * SCALE_WET;
        let dry = clamp(v(FV_DRY), 0.0, 1.0) * SCALE_DRY;
        let width = clamp(v(FV_WIDTH), 0.0, 1.0);
        Self {
            roomsize: room * SCALE_ROOM + OFFSET_ROOM,
            damp: damp * SCALE_DAMP,
            wet1: wet * (width / 2.0 + 0.5),
            wet2: wet * ((1.0 - width) / 2.0),
            dry,
        }
    }

    /// The settings the fraction `t` (0 to 1) of the way from `a` to `b`; equal ends give back the same settings
    fn between(a: &Self, b: &Self, t: f32) -> Self {
        Self {
            roomsize: lerp(a.roomsize, b.roomsize, t),
            damp: lerp(a.damp, b.damp, t),
            wet1: lerp(a.wet1, b.wet1, t),
            wet2: lerp(a.wet2, b.wet2, t),
            dry: lerp(a.dry, b.dry, t),
        }
    }
}

/// The Freeverb engine: `revmodel` with the wrapper's settings
struct Freeverb {
    rate: u32,
    comb_l: Vec<Comb>,
    comb_r: Vec<Comb>,
    allp_l: Vec<Allpass>,
    allp_r: Vec<Allpass>,
    predelay: PreDelay,
    /// the freeze's fade (0 running, 1 frozen), as the Dattorro's
    fz: f32,
    fz_coef: f32,
}

impl Freeverb {
    fn new(rate: u32, k: &Params) -> Self {
        let frozen = k.get(FV_FREEZE) > 0.5;
        let mut predelay = PreDelay::new(f64::from(rate));
        predelay.snap(predelay_samples(k.get(FV_PREDELAY), f64::from(rate)));
        let mut ratio = rate as f32 / 44_100.0;
        if ratio > 1.0 {
            ratio = (ratio + 0.5) as i32 as f32;
        }
        let comb_l: Vec<Comb> = COMB_TUNING.iter().map(|t| Comb::new(buffer_length(*t, ratio))).collect();
        let comb_r: Vec<Comb> =
            COMB_TUNING.iter().map(|t| Comb::new(buffer_length(*t + STEREO_SPREAD, ratio))).collect();
        let allp_l: Vec<Allpass> = ALLPASS_TUNING.iter().map(|t| Allpass::new(buffer_length(*t, ratio))).collect();
        let allp_r: Vec<Allpass> =
            ALLPASS_TUNING.iter().map(|t| Allpass::new(buffer_length(*t + STEREO_SPREAD, ratio))).collect();
        Self {
            rate,
            comb_l,
            comb_r,
            allp_l,
            allp_r,
            predelay,
            fz: if frozen { 1.0 } else { 0.0 },
            fz_coef: smoothing(FREEZE_S, f64::from(rate)),
        }
    }

    /// A piece: the settings glide from where the last piece ended to now, sample by sample. The freeze fades in and out
    /// over `FREEZE_S` (the model's `update` while frozen, the input cut, the rooms at feedback 1, no damping, reached by
    /// the fade's weight, as the Dattorro's freeze is)
    fn process(&mut self, frames: &mut [[f32; 2]], k: &Params) {
        let a = FvSet::of(|i| k.ramp(i).from);
        let b = FvSet::of(|i| k.ramp(i).to);
        let target = if k.get(FV_FREEZE) > 0.5 { 1.0 } else { 0.0 };
        let predelay = predelay_samples(k.get(FV_PREDELAY), f64::from(self.rate));
        let len = frames.len();
        for (n, frame) in frames.iter_mut().enumerate() {
            let s = FvSet::between(&a, &b, Ramp::progress(n, len));
            self.fz += (target - self.fz) * self.fz_coef;
            let roomsize1 = s.roomsize + self.fz * (1.0 - s.roomsize);
            let damp1 = s.damp * (1.0 - self.fz);
            let gain = FIXED_GAIN * (1.0 - self.fz);
            for c in self.comb_l.iter_mut().chain(self.comb_r.iter_mut()) {
                c.feedback = roomsize1;
                c.damp1 = damp1;
                c.damp2 = 1.0 - damp1;
            }
            let (l, r) = (frame[0], frame[1]);
            let input = self.predelay.process((l + r) * gain, predelay);
            let mut out_l = 0.0f32;
            let mut out_r = 0.0f32;
            for i in 0..COMB_TUNING.len() {
                out_l += self.comb_l[i].process(input);
                out_r += self.comb_r[i].process(input);
            }
            for i in 0..ALLPASS_TUNING.len() {
                out_l = self.allp_l[i].process(out_l);
                out_r = self.allp_r[i].process(out_r);
            }
            frame[0] = flush(out_l * s.wet1 + out_r * s.wet2 + l * s.dry);
            frame[1] = flush(out_r * s.wet1 + out_l * s.wet2 + r * s.dry);
        }
    }

    fn reset(&mut self) {
        for c in self.comb_l.iter_mut().chain(self.comb_r.iter_mut()) {
            c.clear();
        }
        for a in self.allp_l.iter_mut().chain(self.allp_r.iter_mut()) {
            a.clear();
        }
        self.predelay.reset();
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The steel plate (swh's plate_1423.c, util/waveguide_nl.h)

/// The waveguides' lengths (samples), their high-frequency coefficients and their dispersion
const WG_SIZE: [usize; 8] = [2389, 4742, 4623, 2142, 5597, 3692, 5611, 3703];
const WG_DISPERSION: [f32; 8] = [0.04, 0.17, 0.52, 0.48, 0.32, 0.89, 0.28, 0.29];
const LP_INNER: f32 = 0.96;
const LP_OUTER: f32 = 0.983;
/// The steel plate's time moves by a crossfade of two engines: the one taking the new time starts from silence on the
/// input and fades in over this stretch while the old one rings out. A length moved while the line runs would warp it
/// (a Doppler shift), which a reverb must not do
const STEEL_FADE_S: f64 = 0.1;

/// `waveguide_nl`: a linear waveguide with a one-pole loss filter and an allpass in its ends
struct Waveguide {
    size: usize,
    buf: [Vec<f32>; 2],
    ptr: usize,
    /// the length of the line (whole samples: the engine's time is set, not moved)
    delay: usize,
    fc: f32,
    lp: [f32; 2],
    a1a: f32,
    zm1: [f32; 2],
}

impl Waveguide {
    fn new(size: usize, fc: f32, da: f32) -> Self {
        Self {
            size,
            buf: [vec![0.0; size], vec![0.0; size]],
            ptr: 0,
            delay: size,
            fc,
            lp: [0.0; 2],
            a1a: (1.0 - da) / (1.0 + da),
            zm1: [0.0; 2],
        }
    }

    fn reset(&mut self) {
        for b in &mut self.buf {
            b.fill(0.0);
        }
        self.lp = [0.0; 2];
        self.zm1 = [0.0; 2];
    }

    /// `waveguide_nl_process_lin`: reads the end of the line, filters and reflects it, writes the input
    #[inline]
    fn process_lin(&mut self, in0: f32, in1: f32) -> (f32, f32) {
        let read = (self.ptr + self.delay) % self.size;
        let mut o0 = self.buf[0][read];
        o0 = self.lp[0] * (self.fc - 1.0) + self.fc * o0;
        self.lp[0] = o0;
        let t0 = o0 * -self.a1a + self.zm1[0];
        self.zm1[0] = t0 * self.a1a + o0;
        let mut o1 = self.buf[1][read];
        o1 = self.lp[1] * (self.fc - 1.0) + self.fc * o1;
        self.lp[1] = o1;
        let t1 = o1 * -self.a1a + self.zm1[1];
        self.zm1[1] = t1 * self.a1a + o1;
        self.buf[0][self.ptr] = in0;
        self.buf[1][self.ptr] = in1;
        self.ptr = if self.ptr == 0 { self.size - 1 } else { self.ptr - 1 };
        (t0, t1)
    }
}

/// The steel plate's settings, worked out from the knobs as the original's run sets them: each waveguide's length
/// (whole samples, as the original's truncation), its loss filter's corner, the wet
#[derive(Clone, Copy, Debug)]
struct SteelSet {
    delay: [f32; 8],
    fc: [f32; 8],
    wet: f32,
}

impl SteelSet {
    /// The settings at the knobs' values `v` (each in its unit)
    fn of(v: impl Fn(usize) -> f32) -> Self {
        let time = clamp(v(PL_TIME), 0.01, 8.5);
        let damping = clamp(v(PL_DAMPING), 0.0, 1.0);
        let scale = (time * 0.117_647).powf(1.34);
        let lpscale = (1.0 - f64::from(damping) * 0.93) as f32;
        Self {
            delay: std::array::from_fn(|i| ((WG_SIZE[i] as f32 * scale) as i64).clamp(1, WG_SIZE[i] as i64) as f32),
            fc: std::array::from_fn(|i| if i < 4 { LP_INNER * lpscale } else { LP_OUTER * lpscale }),
            wet: clamp(v(PL_WET), 0.0, 1.0),
        }
    }

    /// The settings the fraction `t` (0 to 1) of the way from `a` to `b`; equal ends give back the same settings. The
    /// lengths are not glided: they are the time, which the plate takes by a crossfade (see `SteelPlate`)
    fn between(a: &Self, b: &Self, t: f32) -> Self {
        Self {
            delay: b.delay,
            fc: std::array::from_fn(|i| lerp(a.fc[i], b.fc[i], t)),
            wet: lerp(a.wet, b.wet, t),
        }
    }
}

/// One steel plate at one time: eight waveguides and the junction values of their ends
struct SteelBank {
    wg: Vec<Waveguide>,
    out: [f32; 16],
    /// the lengths it was set to (whole samples)
    delay: [f32; 8],
}

impl SteelBank {
    fn new() -> Self {
        let wg = (0..8)
            .map(|i| Waveguide::new(WG_SIZE[i], if i < 4 { LP_INNER } else { LP_OUTER }, WG_DISPERSION[i]))
            .collect();
        Self { wg, out: [0.0; 16], delay: [0.0; 8] }
    }

    /// The lengths of the plate's time, set when the bank takes it
    fn set_time(&mut self, delay: [f32; 8]) {
        for (w, d) in self.wg.iter_mut().zip(delay) {
            w.delay = d as usize;
        }
        self.delay = delay;
    }

    fn reset(&mut self) {
        for w in &mut self.wg {
            w.reset();
        }
        self.out = [0.0; 16];
    }

    /// One sample in, the two sides out
    #[inline]
    fn sample(&mut self, input: f32, fc: &[f32; 8], wet: f32) -> (f32, f32) {
        for (w, f) in self.wg.iter_mut().zip(fc) {
            w.fc = *f;
        }
        // the junction values before this sample (each waveguide reads and writes only its own pair)
        let o = self.out;
        let alpha = (o[0] + o[2] + o[4] + o[6]) * 0.5 + input;
        let beta = (o[1] + o[9] + o[14]) * 0.666_666_666;
        let gamma = (o[3] + o[8] + o[11]) * 0.666_666_666;
        let delta = (o[5] + o[10] + o[13]) * 0.666_666_666;
        let epsilon = (o[7] + o[12] + o[15]) * 0.666_666_666;
        let junctions = [
            (beta, alpha),
            (gamma, alpha),
            (delta, alpha),
            (epsilon, alpha),
            (beta, gamma),
            (gamma, delta),
            (delta, epsilon),
            (epsilon, beta),
        ];
        for (n, (a, b)) in junctions.into_iter().enumerate() {
            let (o0, o1) = self.wg[n].process_lin(a - o[2 * n + 1], b - o[2 * n]);
            self.out[2 * n] = o0;
            self.out[2 * n + 1] = o1;
        }
        (beta * wet + input * (1.0 - wet), gamma * wet + input * (1.0 - wet))
    }
}

/// The steel plate: two engines. The active one takes the time set; when the time changes, the other takes the new time
/// from silence and the two cross over `STEEL_FADE_S` while the old one rings out
struct SteelPlate {
    banks: [SteelBank; 2],
    /// the bank taking the time now
    active: usize,
    /// the fade: the weight of the active bank (0 at its start, 1 at its end), `None` when no fade runs
    fade: Option<f32>,
    /// the fade's step per sample
    step: f32,
}

impl SteelPlate {
    fn new(k: &Params, rate: f64) -> Self {
        let target = SteelSet::of(|i| k.get(i)).delay;
        let mut banks = [SteelBank::new(), SteelBank::new()];
        banks[0].set_time(target);
        banks[1].set_time(target);
        Self { banks, active: 0, fade: None, step: (1.0 / (STEEL_FADE_S * rate)) as f32 }
    }

    /// A piece: the wet and the loss filters glide from where the last piece ended to now. A time that changes during a
    /// fade takes effect once that fade is over.
    fn process(&mut self, frames: &mut [[f32; 2]], k: &Params) {
        let a = SteelSet::of(|i| k.ramp(i).from);
        let b = SteelSet::of(|i| k.ramp(i).to);
        // (the time is the knob's own value, not its glide's: the crossfade to a fresh plate is the glide)
        let time = SteelSet::of(|i| k.target(i)).delay;
        if self.fade.is_none() && self.banks[self.active].delay != time {
            self.active = 1 - self.active;
            self.banks[self.active].reset();
            self.banks[self.active].set_time(time);
            self.fade = Some(0.0);
        }
        let len = frames.len();
        for (n, frame) in frames.iter_mut().enumerate() {
            let s = SteelSet::between(&a, &b, Ramp::progress(n, len));
            let input = (frame[0] + frame[1]) * 0.5;
            let (l, r) = self.banks[self.active].sample(input, &s.fc, s.wet);
            let (l, r) = match self.fade {
                None => (l, r),
                Some(x) => {
                    let x = (x + self.step).min(1.0);
                    if x >= 1.0 {
                        self.fade = None;
                        (l, r)
                    } else {
                        self.fade = Some(x);
                        let (ol, or) = self.banks[1 - self.active].sample(input, &s.fc, s.wet);
                        ((1.0 - x) * ol + x * l, (1.0 - x) * or + x * r)
                    }
                }
            };
            frame[0] = l;
            frame[1] = r;
        }
    }

    fn reset(&mut self) {
        for b in &mut self.banks {
            b.reset();
        }
        self.fade = None;
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The unit

enum Engine {
    Dattorro(Box<Dattorro>),
    Freeverb(Box<Freeverb>),
    Steel(Box<SteelPlate>),
}

impl Engine {
    fn process(&mut self, frames: &mut [[f32; 2]], k: &Params) {
        match self {
            Engine::Dattorro(d) => d.process(frames, k),
            Engine::Freeverb(f) => f.process(frames, k),
            Engine::Steel(s) => s.process(frames, k),
        }
    }

    fn reset(&mut self) {
        match self {
            Engine::Dattorro(d) => d.reset(),
            Engine::Freeverb(f) => f.reset(),
            Engine::Steel(s) => s.reset(),
        }
    }
}

pub struct PlateFamily {
    knobs: Params,
    model: usize,
    rate: u32,
    engine: Engine,
}

impl std::fmt::Debug for PlateFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlateFamily").field("model", &self.model).finish_non_exhaustive()
    }
}

impl PlateFamily {
    fn new(knobs: Params, model: usize, rate: u32) -> Self {
        let fs = f64::from(rate);
        let engine = match model {
            DATTORRO => Engine::Dattorro(Box::new(Dattorro::new(fs, false, &knobs))),
            DATTORRO_STEREO => Engine::Dattorro(Box::new(Dattorro::new(fs, true, &knobs))),
            FREEVERB => Engine::Freeverb(Box::new(Freeverb::new(rate, &knobs))),
            _ => Engine::Steel(Box::new(SteelPlate::new(&knobs, fs))),
        };
        Self { knobs, model, rate, engine }
    }
}

impl Effect for PlateFamily {
    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.engine.process(frames, &self.knobs);
        self.knobs.settle();
    }

    fn reset(&mut self) {
        self.engine.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        if self.model != old.model || self.rate != old.rate {
            return false;
        }
        std::mem::swap(&mut self.engine, &mut old.engine);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let peak = match &mut self.engine {
            Engine::Dattorro(d) => std::mem::take(&mut d.duck_peak),
            _ => 0.0,
        };
        put_f32s(frame, &[peak]);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Params::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let model = view.choice("model", |k| MODEL_KEYS.iter().position(|s| *s == k))?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(PlateFamily::new(knobs, model, rate)))
}
