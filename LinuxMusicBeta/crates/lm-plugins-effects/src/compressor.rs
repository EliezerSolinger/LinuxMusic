//! Compressor (F-FX-009: legacy `plugins/Compressor`, Lost Robot's): a feed-forward or feedback compressor and
//! limiter with knee, hold, range, RMS or peak detection, lookahead, mid/side, balance, tilt of the sidechain,
//! automatic attack, release and make-up, audition, stereo linking, and its own mix.
//!
//! The unit (its rack face: "MODEL 27 LIMITING AMPLIFIER", a studio limiting amplifier of the seventies, a FET cell
//! with an iron output) is the whole signal path of such a box (docs/rack-sound.md): the detector's algorithm is
//! the legacy one, but it sits in a box, and the gain is made by a cell, not by a multiplication:
//! - the input knob pushes an op-amp input amplifier that clips 20 dB over 0 VU (the detector hears what it gives),
//!   with a floor of -98 dBFS before the cell, so that the reduction and the make-up work on it;
//! - the gain cell is a FET as the shunt arm of a divider. Its resistance is set by the gain wanted and also moves
//!   with the voltage across it, so the cell bends the signal more the more it takes away: no bend at all with no
//!   reduction, and a second harmonic of `0.0075 (1 - gain)` times the output's level in 0 VU peaks. Measured, a
//!   limiter holding 1 kHz at +0.7 dB re 0 VU: 0.19 % second harmonic with 2.3 dB of reduction, 0.37 % at 5.3 dB,
//!   0.59 % at 11.3 dB, 0.70 % at 17.3 dB (the third stays under 0.03 %);
//! - the output amplifier: the output knob, the balance, the make-up; its own MIX knob mixes the delayed dry in
//!   here, so the box colors the whole of what leaves it;
//! - the output transformer: its iron clips 22 dB over 0 VU with a third harmonic (0.03 % at 1 kHz and 0 VU, 0.4 %
//!   12 dB hotter), and its flux, which goes with 1 / frequency, loads it more at the lows (the lows are raised
//!   4 times below 80 Hz on the way into the curve and brought back after it: 0.48 % at 50 Hz and 0 VU);
//! - the box's band, 15 Hz (-3 dB) to 22 kHz (-3 dB; 0.3 dB down at 20 kHz), and the output amplifier's floor of
//!   -90 dBFS: -89.5 dBFS in all, 4.6 dB more with 12 dB of output gain. Gain at rest: -0.02 dB at 1 kHz.
//!
//! What the legacy algorithm got wrong, fixed here (each has a test the legacy one fails):
//! - in feedback the detector heard the output after the output knob, the balance and the make-up (12 dB of output
//!   gain moved the output less than 12 dB), skipped the tilt, and in mid/side heard left and right: it now hears
//!   what the cell gave, in the cell's own domain, through the tilt;
//! - the tilt's corner was at two thirds of its knob (a one-pole with 3 where a bilinear transform has 2): now a
//!   prewarped one-pole, whose corner is the knob's;
//! - the lookahead compared the detector's level now with its level one lookahead later, which loses a burst shorter
//!   than the lookahead: it now takes the largest level over the whole stretch (a sliding maximum);
//! - the lookahead's ring was only written while the switch was on, so switching it on played what it held the last
//!   time: it is written always;
//! - the output, input and mix knobs, the balances and the make-up changed at once (a click): they glide in 5 ms;
//! - a reset kept the RMS window, the crest factor, the tilt's memory and the hold, and the feedback's last output;
//!   the output knob's 0.999 (a patch for the feedback bug above) is gone with the bug.
//!
//! Left as it was: the detector (RMS or peak, the automatic attack and release from the crest factor, hold), the
//! gain computer and the knee, the stereo links. The cell runs at the engine's rate: its bend is some tenths of a
//! percent of second harmonic, which folds nothing audible; the stages around it work at twice the rate.
//!
//! State, version 1: the legacy knobs, same ranges and defaults: `threshold` (−60–0 dBFS, −8), `ratio` (1–20, 1.8),
//! `attack` (0.005–250 ms, 10), `release` (1–2500 ms, 100), `knee` (0–96 dB, 12), `hold` (0–500 ms, 0), `range`
//! (−240–0 dB, −240: off), `rmsSize` (0–250 ms, 1), `lookaheadLength` (0–20 ms, 0), `inputBalance` and
//! `outputBalance` (−1–1, 0), `outputGain` and `inputGain` (−60–30 dB, 0), `blend` (0–3, 1), `stereoBalance` (−1–1,
//! 0), `autoAttack` and `autoRelease` (0–100 %, 0), `tilt` (−6–6 dB, 0), `tiltFrequency` (20–20 000 Hz, 150), `mix`
//! (0–100 %, 100); the switches `midSide`, `peakMode`, `limiter`, `autoMakeupGain`, `audition`, `feedback`,
//! `lookahead` (off); field `stereoLink` (`unlinked`, `maximum`, `average`, `minimum`, `blend`; `maximum`).
//!
//! With the lookahead on, the signal is delayed by the lookahead's ring (20 ms and three frames): reported as
//! latency, and asked again when the switch changes. The window's live frame: the input's and the output's peaks of
//! each side since the last frame and the gain applied last to each side (linear), six little-endian `f32`.

use std::sync::LazyLock;

use lm_base::Result;
use lm_dsp::character::{Band, Colour, Hiss, NOMINAL, Stage};
use lm_dsp::compressor::StereoLink;
use lm_dsp::math::{amp_to_dbfs, dbfs_to_amp};
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, no_ports, put_f32s, raise_peaks};

pub const ID: &str = "compressor";

/// The parameters: key, min, max, default, scale, unit
const PARAMS: [(&str, f64, f64, f64, Scale, &str); 27] = [
    ("threshold", -60.0, 0.0, -8.0, Scale::Linear, "dBFS"),
    ("ratio", 1.0, 20.0, 1.8, Scale::Log, ""),
    ("attack", 0.005, 250.0, 10.0, Scale::Log, "ms"),
    ("release", 1.0, 2500.0, 100.0, Scale::Log, "ms"),
    ("knee", 0.0, 96.0, 12.0, Scale::Linear, "dB"),
    ("hold", 0.0, 500.0, 0.0, Scale::Linear, "ms"),
    ("range", -240.0, 0.0, -240.0, Scale::Linear, "dB"),
    ("rmsSize", 0.0, 250.0, 1.0, Scale::Linear, "ms"),
    ("midSide", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("peakMode", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("lookaheadLength", 0.0, 20.0, 0.0, Scale::Linear, "ms"),
    ("inputBalance", -1.0, 1.0, 0.0, Scale::Linear, ""),
    ("outputBalance", -1.0, 1.0, 0.0, Scale::Linear, ""),
    ("limiter", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("outputGain", -60.0, 30.0, 0.0, Scale::Linear, "dB"),
    ("inputGain", -60.0, 30.0, 0.0, Scale::Linear, "dB"),
    ("blend", 0.0, 3.0, 1.0, Scale::Linear, ""),
    ("stereoBalance", -1.0, 1.0, 0.0, Scale::Linear, ""),
    ("autoMakeupGain", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("audition", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("feedback", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("autoAttack", 0.0, 100.0, 0.0, Scale::Linear, "%"),
    ("autoRelease", 0.0, 100.0, 0.0, Scale::Linear, "%"),
    ("lookahead", 0.0, 1.0, 0.0, Scale::Stepped, ""),
    ("tilt", -6.0, 6.0, 0.0, Scale::Linear, "dB"),
    ("tiltFrequency", 20.0, 20_000.0, 150.0, Scale::Log, "Hz"),
    ("mix", 0.0, 100.0, 100.0, Scale::Linear, "%"),
];
const KEYS: [&str; 27] = {
    let mut keys = [""; 27];
    let mut i = 0;
    while i < 27 {
        keys[i] = PARAMS[i].0;
        i += 1;
    }
    keys
};

static LINK_KEYS: LazyLock<Box<[&'static str]>> = LazyLock::new(|| StereoLink::ALL.iter().map(|l| l.key()).collect());

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.compressor.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 24 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    let mut s = NodeSchema::new("plugin:compressor", 1);
    for (key, min, max, def, scale, unit) in PARAMS {
        let mut p = ParamSpec::new(key, min, max, def).scale(scale);
        if !unit.is_empty() {
            p = p.unit(unit);
        }
        s = s.param(p);
    }
    vec![s.field(FieldSpec::choice("stereoLink", &LINK_KEYS, StereoLink::Maximum.key()))]
}


/// The frames the path works on at a time (the stages run on a slice; nothing is allocated for it)
const CHUNK: usize = 64;
/// -120 dBFS: the floor of the detector's levels
const NOISE_FLOOR: f32 = 0.000_001;
/// How long the lookahead's ring is, ms (the knob's top)
const LOOK_MS: f32 = 20.0;
/// How fast the gains the knobs set follow them, ms
const GLIDE_MS: f32 = 5.0;

/// The input amplifier clips this far over 0 VU, dB
const INPUT_HEADROOM: f32 = 20.0;
/// The output transformer's iron clips this far over 0 VU, dB
const IRON_HEADROOM: f32 = 22.0;
/// The gain cell's nonlinearity, 1 / the signal (in units of the peak of 0 VU) that doubles the cell's resistance
const CELL_KNEE: f32 = 0.015;
/// How much more the lows load the iron than the mids (the flux of a transformer goes with 1 / frequency)
const FLUX: f32 = 4.0;
/// Below this frequency, Hz, the iron's flux is raised
const FLUX_HZ: f32 = 80.0;
/// The floor of the input amplifier (before the cell: the reduction and the make-up work on it) and of the output
/// amplifier, dBFS
const HISS_INPUT: f32 = -98.0;
const HISS_OUTPUT: f32 = -90.0;
/// The box's band, Hz: the coupling and the transformer's lows, the output stage's highs
const BAND_LOW: f32 = 15.0;
const BAND_HIGH: f32 = 22_000.0;

/// What the knobs mean, worked out again for each piece
struct Set {
    attack_ms: f32,
    release_ms: f32,
    att_coeff: f32,
    rel_coeff: f32,
    hold_length: i32,
    threshold: f32,
    /// Half the knee, dB
    knee: f32,
    /// 1 / ratio
    ratio: f32,
    range: f32,
    rms_coeff: f32,
    auto_att: f32,
    auto_rel: f32,
    lookahead_length: usize,
    tilt: f32,
    lgain: f32,
    hgain: f32,
    tilt_g: f32,
    mid_side: bool,
    peak_mode: bool,
    limiter: bool,
    audition: bool,
    feedback: bool,
    lookahead: bool,
    link: StereoLink,
    blend: f32,
    stereo_balance: f32,
    /// What the gains that glide are heading for: input, input balance (2), output, make-up, output balance (2), mix
    target: [f32; 8],
}

/// The attack or the release time to a one-pole coefficient (to 90 % in `ms`)
fn coeff(ms: f32, rate: f32) -> f32 {
    (-2.2 / (rate * 0.001 * ms.max(1e-4))).exp()
}

/// A sliding maximum over the last values pushed (a monotonic queue: constant time per value)
#[derive(Clone, Debug)]
struct Window {
    value: Vec<f32>,
    at: Vec<i64>,
    head: usize,
    len: usize,
}

impl Window {
    fn new(capacity: usize) -> Self {
        Self { value: vec![0.0; capacity], at: vec![0; capacity], head: 0, len: 0 }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    fn push(&mut self, time: i64, x: f32) {
        let cap = self.value.len();
        while self.len > 0 && self.value[(self.head + self.len - 1) % cap] <= x {
            self.len -= 1;
        }
        let place = (self.head + self.len) % cap;
        self.value[place] = x;
        self.at[place] = time;
        self.len += 1;
    }

    /// Drops what is older than `oldest`, and gives the largest of what is left
    fn max_from(&mut self, oldest: i64) -> f32 {
        let cap = self.value.len();
        while self.len > 1 && self.at[self.head] < oldest {
            self.head = (self.head + 1) % cap;
            self.len -= 1;
        }
        self.value[self.head]
    }
}

/// The gain cell: a FET as the shunt arm of a divider (the 1176's). Its resistance, set by the gain wanted, also
/// rises with the voltage across it, so the cell bends the signal more the more it takes away: with `g` the gain and
/// `u` the signal in units of the peak of 0 VU, the output is the root of `r k y^2 + (1 + r - r k u) y - r u = 0`
/// (`r = g / (1 - g)`), which has no bend at `g = 1` and a second harmonic of `k (1 - g) y / 2` of what comes out
#[inline]
fn cell(x: f32, g: f32) -> f32 {
    if g >= 0.99999 {
        return x;
    }
    let r = g.max(0.0) / (1.0 - g);
    let u = x * (1.0 / NOMINAL);
    let a = r * CELL_KNEE;
    let b = 1.0 + r - a * u;
    let s = (b * b + 4.0 * a * r * u).max(0.0).sqrt();
    let d = b + s;
    if d <= 1e-20 { 0.0 } else { 2.0 * r * u / d * NOMINAL }
}

/// All the sound of the unit: what a rebuilt effect takes over from the old one
struct Path {
    rate: f32,
    fresh: bool,
    glide: f32,
    /// The gains that glide (see [`Set::target`])
    gains: [f32; 8],
    crest_coeff: f32,
    // the detector, per side
    level: [f32; 2],
    hold_timer: [i32; 2],
    rms: [f32; 2],
    crest_peak: [f32; 2],
    crest_rms: [f32; 2],
    tilt_state: [f32; 2],
    /// What the cell gave last (what a feedback detector hears)
    cell_out: [f32; 2],
    /// The gain applied last, per side
    gain: [f32; 2],
    // the lookahead: the signal, the dry and the detector's level, as they were, and the sliding maximum of the level
    ring_signal: Vec<[f32; 2]>,
    ring_dry: Vec<[f32; 2]>,
    ring_level: Vec<[f32; 2]>,
    write: usize,
    clock: i64,
    window: [Window; 2],
    window_length: usize,
    // the box
    input: Stage,
    iron: Stage,
    flux_in: [f32; 2],
    flux_out: [f32; 2],
    flux_coeff: f32,
    band: Band,
    hiss_input: Hiss,
    hiss_output: Hiss,
}

impl Path {
    fn new(rate: f32, seed: u64) -> Self {
        let n = (LOOK_MS * 0.001 * rate).ceil() as usize + 2;
        Self {
            rate,
            fresh: true,
            glide: 1.0 - (-1.0 / (GLIDE_MS * 0.001 * rate)).exp(),
            gains: [1.0; 8],
            crest_coeff: (-1.0 / (0.2 * rate)).exp(),
            level: [NOISE_FLOOR; 2],
            hold_timer: [0; 2],
            rms: [0.0; 2],
            crest_peak: [0.0; 2],
            crest_rms: [0.0; 2],
            tilt_state: [0.0; 2],
            cell_out: [0.0; 2],
            gain: [1.0; 2],
            ring_signal: vec![[0.0; 2]; n + 1],
            ring_dry: vec![[0.0; 2]; n + 1],
            ring_level: vec![[NOISE_FLOOR; 2]; n + 1],
            write: 0,
            clock: 0,
            window: [Window::new(n + 2), Window::new(n + 2)],
            window_length: usize::MAX,
            input: Stage::new(Colour::OpAmp, INPUT_HEADROOM, rate),
            iron: Stage::new(Colour::Transformer, IRON_HEADROOM, rate),
            flux_in: [0.0; 2],
            flux_out: [0.0; 2],
            flux_coeff: 1.0 - (-std::f32::consts::TAU * FLUX_HZ / rate).exp(),
            band: Band::new(BAND_LOW, BAND_HIGH, rate),
            hiss_input: Hiss::new(seed),
            hiss_output: Hiss::new(seed ^ 0x9e37_79b9),
        }
    }

    /// The frames the lookahead delays the signal by
    fn delay(&self) -> usize {
        self.ring_signal.len() - 1
    }

    fn reset(&mut self) {
        self.fresh = true;
        self.level = [NOISE_FLOOR; 2];
        self.hold_timer = [0; 2];
        self.rms = [0.0; 2];
        self.crest_peak = [0.0; 2];
        self.crest_rms = [0.0; 2];
        self.tilt_state = [0.0; 2];
        self.cell_out = [0.0; 2];
        self.gain = [1.0; 2];
        self.ring_signal.fill([0.0; 2]);
        self.ring_dry.fill([0.0; 2]);
        self.ring_level.fill([NOISE_FLOOR; 2]);
        self.window.iter_mut().for_each(Window::clear);
        self.window_length = usize::MAX;
        self.input.reset();
        self.iron.reset();
        self.flux_in = [0.0; 2];
        self.flux_out = [0.0; 2];
        self.band.reset();
    }

    /// The tilt of the detector's hearing: a one-pole split at the knob's frequency, its lows and its highs each
    /// given their own gain (the corner is where the knob says: the legacy filter's was at two thirds of it)
    #[inline]
    fn tilt(&mut self, x: f32, ch: usize, s: &Set) -> f32 {
        let v = (x - self.tilt_state[ch]) * s.tilt_g;
        let low = v + self.tilt_state[ch];
        self.tilt_state[ch] = low + v;
        if self.tilt_state[ch].abs() < 1e-20 {
            self.tilt_state[ch] = 0.0;
        }
        x + s.lgain * low + s.hgain * (x - low)
    }

    /// The detector's level of one side: RMS or peak, with its attack, release and hold (and the automatic ones,
    /// which follow the crest factor)
    #[inline]
    fn detect(&mut self, ch: usize, x: f32, s: &Set) -> f32 {
        let squared = x * x;
        let c = self.crest_coeff;
        self.crest_peak[ch] = NOISE_FLOOR.max(squared).max(c * self.crest_peak[ch] + (1.0 - c) * squared);
        self.crest_rms[ch] = NOISE_FLOOR.max(c * self.crest_rms[ch] + (1.0 - c) * squared);
        let crest = self.crest_peak[ch] / self.crest_rms[ch];
        self.rms[ch] = (s.rms_coeff * self.rms[ch] + (1.0 - s.rms_coeff) * squared).max(1e-20);
        let t = NOISE_FLOOR.max(if s.peak_mode { x.abs() } else { self.rms[ch].sqrt() });
        let y = &mut self.level[ch];
        if t > *y {
            // (the crest factor rests at 2 with a sine: pulled to 0, scaled by the automatic amount, put back)
            let att = if s.auto_att != 0.0 {
                coeff(2.0 * s.attack_ms / ((crest - 2.0) * s.auto_att + 2.0).max(1e-3), self.rate)
            } else {
                s.att_coeff
            };
            *y = *y * att + (1.0 - att) * t;
            self.hold_timer[ch] = s.hold_length;
        } else if self.hold_timer[ch] != 0 {
            self.hold_timer[ch] -= 1;
        } else {
            let rel = if s.auto_rel != 0.0 {
                coeff(2.0 * s.release_ms / ((crest - 2.0) * s.auto_rel + 2.0).max(1e-3), self.rate)
            } else {
                s.rel_coeff
            };
            *y = *y * rel + (1.0 - rel) * t;
        }
        *y = y.max(NOISE_FLOOR);
        *y
    }

    /// The gain the level asks for, linear
    #[inline]
    fn gain_for(level: f32, s: &Set) -> f32 {
        let db = amp_to_dbfs(level);
        let over = db - s.threshold;
        let ratio = if s.limiter { 0.0 } else { s.ratio };
        let out = if over < -s.knee {
            db
        } else if over < s.knee {
            let t = over + s.knee;
            db + (ratio - 1.0) * t * t / (4.0 * s.knee)
        } else if s.limiter {
            s.threshold
        } else {
            s.threshold + over * ratio
        };
        s.range.max(dbfs_to_amp(out) / level).min(1.0)
    }

    fn run(&mut self, chunk: &mut [[f32; 2]], s: &Set) {
        let n = chunk.len();
        let mut dry = [[0.0f32; 2]; CHUNK];
        let mut pre = [[0.0f32; 2]; CHUNK];
        let mut out = [[0.0f32; 2]; CHUNK];
        dry[..n].copy_from_slice(chunk);
        if self.fresh {
            self.gains = s.target;
            self.fresh = false;
        }
        let glide = self.glide;
        // the input amplifier: the input knob pushes it, and it clips as an op-amp does
        for i in 0..n {
            self.gains[0] += (s.target[0] - self.gains[0]) * glide;
            pre[i] = [dry[i][0] * self.gains[0], dry[i][1] * self.gains[0]];
        }
        self.input.process(&mut pre[..n], 1.0);
        self.hiss_input.add(&mut pre[..n], HISS_INPUT);

        if s.lookahead_length != self.window_length {
            self.window_length = s.lookahead_length;
            self.window.iter_mut().for_each(Window::clear);
        }
        let m = self.ring_signal.len();
        let delay = m - 1;
        for i in 0..n {
            for k in 1..8 {
                self.gains[k] += (s.target[k] - self.gains[k]) * glide;
            }
            let g = self.gains;
            let mut e = pre[i];
            if s.mid_side {
                e = [(e[0] + e[1]) * 0.5, e[0] - e[1]];
            }
            e = [e[0] * g[1], e[1] * g[2]];

            // the detector: it hears the input, or (feedback) what the cell gave
            let heard = if s.feedback && !s.lookahead { self.cell_out } else { e };
            let mut level = [0.0f32; 2];
            for ch in 0..2 {
                let x = if s.tilt != 0.0 { self.tilt(heard[ch], ch, s) } else { heard[ch] };
                level[ch] = self.detect(ch, x, s);
            }

            let w = self.write;
            self.ring_signal[w] = e;
            self.ring_dry[w] = dry[i];
            self.ring_level[w] = level;
            let oldest = (w + 1) % m;
            let (signal, dry_now) = if s.lookahead { (self.ring_signal[oldest], self.ring_dry[oldest]) } else { (e, dry[i]) };

            let mut gain = [1.0f32; 2];
            for ch in 0..2 {
                let sc = if s.lookahead {
                    // the largest level from the signal's moment to the lookahead's length after it
                    let back = delay - s.lookahead_length;
                    let seen = self.ring_level[(w + m - back) % m][ch];
                    self.window[ch].push(self.clock - back as i64, seen);
                    self.window[ch].max_from(self.clock - delay as i64)
                } else {
                    level[ch]
                };
                gain[ch] = Self::gain_for(sc, s);
            }
            self.write = oldest;
            self.clock += 1;

            match s.link {
                StereoLink::Unlinked => {}
                StereoLink::Maximum => gain = [gain[0].min(gain[1]); 2],
                StereoLink::Average => gain = [(gain[0] + gain[1]) * 0.5; 2],
                StereoLink::Minimum => gain = [gain[0].max(gain[1]); 2],
                StereoLink::Blend => {
                    let blend = s.blend;
                    // 0 is unlinked: to the lower gain, to the average, to the higher gain
                    if blend > 0.0 {
                        let low = gain[0].min(gain[1]);
                        let average = (gain[0] + gain[1]) * 0.5;
                        let high = gain[0].max(gain[1]);
                        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
                        gain = if blend <= 1.0 {
                            [lerp(gain[0], low, blend), lerp(gain[1], low, blend)]
                        } else if blend <= 2.0 {
                            [lerp(low, average, blend - 1.0); 2]
                        } else {
                            [lerp(average, high, blend - 2.0); 2]
                        };
                    }
                }
            }
            // compression biased to the left or the right (or the mid or the side)
            let b = s.stereo_balance;
            if b != 0.0 {
                gain[0] = 1.0 - (1.0 - gain[0]) * if b > 0.0 { 1.0 - b } else { 1.0 };
                gain[1] = 1.0 - (1.0 - gain[1]) * if b < 0.0 { 1.0 + b } else { 1.0 };
            }
            self.gain = gain;

            // the gain cell, then the output amplifier's level, balance and the matrix back
            let c = [cell(signal[0], gain[0]), cell(signal[1], gain[1])];
            self.cell_out = c;
            let mut wet = [c[0] * g[5], c[1] * g[6]];
            let mut reference = [signal[0] * g[5], signal[1] * g[6]];
            if s.mid_side {
                wet = [wet[0] + wet[1] * 0.5, wet[0] - wet[1] * 0.5];
                reference = [reference[0] + reference[1] * 0.5, reference[0] - reference[1] * 0.5];
            }
            let mut x = [0.0f32; 2];
            for ch in 0..2 {
                // (audition: what the compression takes away)
                x[ch] = if s.audition { (reference[ch] - wet[ch]) * g[3] } else { wet[ch] * g[3] * g[4] };
                // its own MIX knob: the dry, in step with the delayed signal, against the processed
                out[i][ch] = (1.0 - g[7]) * dry_now[ch] + g[7] * x[ch];
            }
        }

        // the output transformer: the iron's flux is greater in the lows, so they are raised on the way into the
        // curve and brought back after it
        let a = self.flux_coeff;
        for frame in out[..n].iter_mut() {
            for ch in 0..2 {
                self.flux_in[ch] += (frame[ch] - self.flux_in[ch]) * a;
                frame[ch] += (FLUX - 1.0) * self.flux_in[ch];
            }
        }
        self.iron.process(&mut out[..n], 1.0);
        for frame in out[..n].iter_mut() {
            for ch in 0..2 {
                let z = (frame[ch] - (FLUX - 1.0) * (1.0 - a) * self.flux_out[ch]) / (1.0 + (FLUX - 1.0) * a);
                self.flux_out[ch] += (z - self.flux_out[ch]) * a;
                frame[ch] = z;
            }
        }
        self.band.process(&mut out[..n]);
        self.hiss_output.add(&mut out[..n], HISS_OUTPUT);
        chunk.copy_from_slice(&out[..n]);
    }
}

struct Compress {
    knobs: Knobs<27>,
    link: StereoLink,
    path: Path,
    /// Input and output peaks since the window's last frame
    peaks: [[f32; 2]; 2],
}

impl Compress {
    fn set(&self) -> Set {
        let k = &self.knobs;
        let rate = self.path.rate;
        let (threshold, knee, ratio) = (k.get(0), k.get(4) * 0.5, 1.0 / k.get(1));
        let limiter = k.on(13);
        let auto_makeup = {
            // an estimate of a good make-up from the threshold, the ratio and the knee
            let ratio = if limiter { 0.0 } else { ratio };
            let gain = if -threshold < knee {
                let t = -threshold + knee;
                (ratio - 1.0) * t * t / (4.0 * knee)
            } else if limiter {
                threshold
            } else {
                threshold - threshold * ratio
            };
            1.0 / dbfs_to_amp(gain)
        };
        let audition = k.on(19);
        let tilt = k.get(24);
        let (g1, g2) = if tilt > 0.0 { (-5.0 * tilt, tilt) } else { (-tilt, 5.0 * tilt) };
        let tilt_g = (std::f32::consts::PI * (k.get(25) / rate).clamp(1e-5, 0.49)).tan();
        let balance = |b: f32| (if b > 0.0 { 1.0 - b } else { 1.0 }, if b < 0.0 { 1.0 + b } else { 1.0 });
        let (ib, ob) = (balance(k.get(11)), balance(k.get(12)));
        let look = (((k.get(10) * 0.001 * rate).ceil()) as usize).min(self.path.delay() - 2);
        Set {
            attack_ms: k.get(2),
            release_ms: k.get(3),
            att_coeff: coeff(k.get(2), rate),
            rel_coeff: coeff(k.get(3), rate),
            hold_length: (k.get(5) * 0.001 * rate) as i32,
            threshold,
            knee,
            ratio,
            range: if k.get(6) > -240.0 { dbfs_to_amp(k.get(6)) } else { 0.0 },
            rms_coeff: if k.get(7) > 0.0 { (-1.0 / (k.get(7) * 0.001 * rate)).exp() } else { 0.0 },
            auto_att: k.get(21) * 0.01,
            auto_rel: k.get(22) * 0.01,
            lookahead_length: look,
            tilt,
            lgain: dbfs_to_amp(g1) - 1.0,
            hgain: dbfs_to_amp(g2) - 1.0,
            tilt_g: tilt_g / (1.0 + tilt_g),
            mid_side: k.on(8),
            peak_mode: k.on(9),
            limiter,
            audition,
            feedback: k.on(20),
            lookahead: k.on(23),
            link: self.link,
            blend: k.get(16),
            stereo_balance: k.get(17),
            target: [
                dbfs_to_amp(k.get(15)),
                ib.0,
                ib.1,
                dbfs_to_amp(k.get(14)),
                if k.on(18) && !audition { auto_makeup } else { 1.0 },
                ob.0,
                ob.1,
                k.get(26) * 0.01,
            ],
        }
    }
}

impl Effect for Compress {
    // mid/side and the balances (input, output, of the detection)
    const MONO_REST: &'static [(usize, f32)] = &[(8, 0.0), (11, 0.0), (12, 0.0), (17, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        raise_peaks(&mut self.peaks[0], frames);
        let s = self.set();
        for chunk in frames.chunks_mut(CHUNK) {
            self.path.run(chunk, &s);
        }
        raise_peaks(&mut self.peaks[1], frames);
    }

    fn reset(&mut self) {
        self.path.reset();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        std::mem::swap(&mut self.path, &mut old.path);
        self.knobs.adopt(&old.knobs);
        true
    }

    fn latency(&self) -> u32 {
        // (without the lookahead, the delay of the stages around the cell: 8 samples, measured)
        if self.knobs.on(23) { self.path.delay() as u32 } else { 8 }
    }

    fn display(&mut self, frame: &mut [u8]) {
        let [input, output] = self.peaks;
        let gains = self.path.gain;
        put_f32s(frame, &[input[0], input[1], output[0], output[1], gains[0], gains[1]]);
        self.peaks = [[0.0; 2]; 2];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let link = StateView::new(state).choice("stereoLink", StereoLink::from_key)?;
    let rate = cx.spec.sample_rate as f32;
    // (each pair of a wide channel has its own noise)
    let mut seed = 0x0c07_5517u64;
    EffectProcessor::build(cx, || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        Ok(Compress { knobs, link, path: Path::new(rate, seed), peaks: [[0.0; 2]; 2] })
    })
}
