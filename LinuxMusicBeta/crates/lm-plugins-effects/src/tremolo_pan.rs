//! Tremolo and Autopan: the tremolo and the autopanner of TAP (Tom Szilagyi's LADSPA set), in one unit with a mode
//! and two twists, ported to the program's Rust and proven against the originals (tests/tremolo_pan.rs).
//!
//! Source: `legado/plugins/LadspaEffect/tap/tap-plugins/tap_tremolo.c` and `tap_autopan.c`, "Copyright (C) 2004 Tom
//! Szilagyi", GPL-2.0-or-later. Ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The unit (its rack face: a 60s tube-amp tremolo/vibrato panel, invented maker, docs/rack-faces.md) runs one
//! low-frequency wave on the signal, the cosine of TAP's table (1024 entries, one cycle; the wave is the cosine
//! from the top, so the level starts at its peak):
//! - the level of a side is `gain * (1 - depth/2 + depth/2 * cos)`: the wave takes the level from its peak down to
//!   `1 - depth` and back (the TAP law, sine only: TAP has no triangle);
//! - TREMOLO (TAP Tremolo): both sides follow the same wave; the right side's wave may trail the left's by the
//!   stereo PHASE (0 to 180 degrees, 0 = together). At 180 the sides are antiphase: the classic pan, which is the
//!   next mode, bit for bit;
//! - AUTOPAN (TAP AutoPanner): the right side's wave trails the left's by half a cycle; the image travels between the
//!   two sides. The mode's IMAGE is `lr` (the TAP autopanner, each side's own gain) or `ms` (the twist: the
//!   sum and difference are taken, the mid is left alone and the side is multiplied by the left wave: the sum of the
//!   two outputs does not move, the width breathes instead of the image travelling, and the unit is mono at the
//!   bottom of the wave, 1 at its top). `ms` at depth 0 is `lr` at depth 0 (both are the identity);
//! - SYNC (the twist: tempo-synced rates, rule U37): with a note value chosen the rate is that many cycles per beat
//!   at the host's tempo (the note values of the tremolo unit), and while the transport plays the wave's phase is the
//!   tick's, so two units beat together (the wave glides onto the bar over 50 ms, never a jump: a start, a jump or a
//!   tempo change would click on a loud signal); stopped, it free-runs at that rate. Free: RATE, in Hz.
//!
//! Corrections made to the original (said here and proven by the reference of tests/data/tremolopan/ab/README: the
//! originals are rebuilt from their source with the patch in `fixed-phase.patch` next to it, the same flags as their
//! CMake build, and compared with this unit sample by sample):
//! - the stock code advances the wave by one sample less per block than per sample (it stores the phase of the last
//!   sample, not the one after it), so its rate depends on the host's block size: 3.984 Hz for the renderer's 4 Hz
//!   at 256-frame blocks. Here the phase advances one step per sample, whatever the block;
//! - the stock phase is a float, which over a long run drifts from the sample count; here it is a double, as the
//!   patched reference's is.
//! Everything else is the original's arithmetic: the table, the law of the depth and the gain, the wrap of the
//! phase, the offset of the right side.
//!
//! Gains: the depth, the gain and the stereo phase (the right side's offset) glide over 5 ms (a knob moved: no step in
//! the audio; the original steps once a block); the wave's rate glides over 50 ms when the tempo moves, and the sync's phase correction glides in 50 ms too. The mono channel (a last odd channel) has no sides:
//! the stereo phase stays at 0, and an autopanner there is a fixed level of `1 - depth/2` (it has nothing to pan).
//! Delay: none. The window's live frame: the two sides' level of the wave, 0..1 (the wave, without the gain), two
//! little-endian `f32`.
//!
//! State, version 1: parameters `rate` (0 to 20 Hz, 4), `depth` (0 to 100 %, 50), `gain` (-70 to 20 dB, 0), `phase` (0
//! to 180 degrees, 0); fields `mode` (`tremolo`, `autopan`; `tremolo`), `image` (`lr`, `ms`; `lr`), `sync` (`free`,
//! `whole`, `half`, `quarter`, `triplet`, `eighth`, `sixteenth`; `free`). The defaults are not TAP's (its rate, depth
//! and gain are all 0, which does nothing): the unit is audible at its defaults in both modes.

use std::sync::OnceLock;

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Value};

use crate::effect::{Effect, EffectProcessor, Knobs, Transport, no_ports, put_f32s};
use crate::tremolo::Sync;

pub const ID: &str = "tremolopan";
const KEYS: [&str; 4] = ["rate", "depth", "gain", "phase"];
const RATE: usize = 0;
const DEPTH: usize = 1;
const GAIN: usize = 2;
const PHASE: usize = 3;

/// The table of TAP's wave: one cycle, the cosine from the top, `TABLE` entries
const TABLE: usize = 1024;
/// Half a cycle, in table entries: the right side of the autopanner
const HALF: f64 = 512.0;
/// How fast the depth and the gain follow their knobs, seconds
const GLIDE_KNOB: f64 = 0.005;
/// How fast the rate follows a tempo change, seconds
const GLIDE_TEMPO: f64 = 0.05;
/// How fast the sync's phase correction pulls the wave onto the bar, seconds
const GLIDE_LOCK: f64 = 0.05;
/// The sync's dead band, of a cycle: the host's ticks are whole (a block starts on a whole tick), so a smaller error is
/// the host's jitter and is left alone, and the sound does not depend on where the blocks fall
const LOCK_BAND: f64 = 0.01;
/// TAP's limits of the rate (Hz) and of the gain (dB)
const MAX_HZ: f32 = 20.0;
const GAIN_DB: (f32, f32) = (-70.0, 20.0);

/// What the unit is: TAP's tremolo or its autopanner
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Tremolo,
    Autopan,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Mode::Tremolo => "tremolo",
            Mode::Autopan => "autopan",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        [Mode::Tremolo, Mode::Autopan].into_iter().find(|m| m.key() == key)
    }
}

/// The autopanner's image: the sides' own gains (`lr`, TAP's) or the width of the mid and the side (`ms`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Image {
    Lr,
    Ms,
}

impl Image {
    pub fn key(self) -> &'static str {
        match self {
            Image::Lr => "lr",
            Image::Ms => "ms",
        }
    }

    pub fn from_key(key: &str) -> Option<Image> {
        [Image::Lr, Image::Ms].into_iter().find(|i| i.key() == key)
    }
}

const MODE_KEYS: [&str; 2] = ["tremolo", "autopan"];
const IMAGE_KEYS: [&str; 2] = ["lr", "ms"];
const SYNC_KEYS: [&str; 7] = ["free", "whole", "half", "quarter", "triplet", "eighth", "sixteenth"];

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.tremolopan.name",
    kind: PluginKind::Effect,
    schemas,
    ports: no_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: 8 }),
    build,
    tests: TestHints::new(),
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:tremolopan", 1)
            .param(ParamSpec::new("rate", 0.0, 20.0, 4.0).unit("Hz"))
            .param(ParamSpec::new("depth", 0.0, 100.0, 50.0).unit("%"))
            .param(ParamSpec::new("gain", -70.0, 20.0, 0.0).unit("dB"))
            .param(ParamSpec::new("phase", 0.0, 180.0, 0.0).unit("°"))
            .field(FieldSpec::choice("mode", &MODE_KEYS, Mode::Tremolo.key()))
            .field(FieldSpec::choice("image", &IMAGE_KEYS, Image::Lr.key()))
            .field(FieldSpec::choice("sync", &SYNC_KEYS, Sync::Free.key())),
    ]
}

/// TAP's table: `cos(i * pi / 512)` in single precision, as the original builds it
fn table() -> &'static [f32; TABLE] {
    static TABLE_CELL: OnceLock<[f32; TABLE]> = OnceLock::new();
    TABLE_CELL.get_or_init(|| {
        let mut t = [0.0f32; TABLE];
        for (i, v) in t.iter_mut().enumerate() {
            *v = ((i as f64 * std::f64::consts::PI / 512.0) as f32).cos();
        }
        t
    })
}

/// The phase wrapped into one cycle, `[0, TABLE)`: the index it gives into the table is always in range
fn wrap(x: f64) -> f64 {
    let len = TABLE as f64;
    let r = x.rem_euclid(len);
    if r >= len { 0.0 } else { r }
}

/// TAP's `db2lin`: the linear factor of a level in dB (silent below -90)
fn db2lin(x: f32) -> f32 {
    if x > -90.0 { 10f32.powf(x * 0.05) } else { 0.0 }
}

struct TremoloPan {
    knobs: Knobs<4>,
    mode: Mode,
    image: Image,
    sync: Sync,
    cos: &'static [f32; TABLE],
    /// The sample rate
    rate: f64,
    /// The tempo, beats per minute (from the transport)
    bpm: f64,
    /// While the sync is locked: the bar's phase at the piece's first sample and its step per sample, table entries
    lock: Option<(f64, f64)>,
    /// The wave's phase, in table entries (0 to 1024)
    phase: f64,
    /// The rate now, Hz (gliding to the target)
    hz: f32,
    /// The depth now (0 to 1) and the gain now (linear): gliding to the knobs
    depth: f32,
    gain: f32,
    /// The right side's offset now, in table entries (gliding to the stereo phase or the autopanner's half cycle)
    offset: f64,
    /// The wave of each side at the last sample (display)
    wave: [f32; 2],
}

impl TremoloPan {
    fn new(knobs: Knobs<4>, mode: Mode, image: Image, sync: Sync, rate: f64) -> Self {
        let mut unit = Self {
            knobs,
            mode,
            image,
            sync,
            cos: table(),
            rate,
            bpm: Transport::default().bpm,
            lock: None,
            phase: 0.0,
            hz: 0.0,
            depth: 0.0,
            gain: 1.0,
            offset: 0.0,
            wave: [1.0; 2],
        };
        unit.hz = unit.hz_target();
        unit.depth = unit.depth_target();
        unit.gain = unit.gain_target();
        unit.offset = unit.offset_target();
        unit
    }

    /// The rate the settings ask for: the knob, or the note value at the host's tempo
    fn hz_target(&self) -> f32 {
        let per_beat = self.sync.per_beat();
        let hz = if per_beat > 0.0 {
            (self.bpm.clamp(20.0, 400.0) / 60.0) as f32 * per_beat
        } else {
            self.knobs.get(RATE)
        };
        hz.clamp(0.0, MAX_HZ)
    }

    fn depth_target(&self) -> f32 {
        self.knobs.get(DEPTH).clamp(0.0, 100.0) / 100.0
    }

    fn gain_target(&self) -> f32 {
        db2lin(self.knobs.get(GAIN).clamp(GAIN_DB.0, GAIN_DB.1))
    }

    /// The right side's offset from the left's, in table entries: the autopanner's half cycle, or the stereo phase
    fn offset_target(&self) -> f64 {
        match self.mode {
            Mode::Autopan => HALF,
            Mode::Tremolo => f64::from(self.knobs.get(PHASE).clamp(0.0, 180.0)) / 180.0 * HALF,
        }
    }
}

impl Effect for TremoloPan {
    const MONO_REST: &'static [(usize, f32)] = &[(PHASE, 0.0)];

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
    }

    /// With a note value chosen and the transport playing, the wave glides onto the bar's phase: `process` pulls the
    /// phase toward the tick's, per sample, with a 50 ms time constant (from the piece's first tick and the tempo's
    /// step), while it is more than `LOCK_BAND` of a cycle off. A start, a jump or a tempo change never moves the wave
    /// by a jump, whatever the level of the signal. A
    /// non-finite tempo or tick from the host is ignored (the last good tempo holds). Stopped, it free-runs
    fn transport(&mut self, t: &Transport) {
        if t.bpm.is_finite() {
            self.bpm = t.bpm;
        }
        let per_beat = self.sync.per_beat();
        let locked = per_beat > 0.0 && t.playing && t.ppq > 0 && t.tick.is_finite();
        self.lock = locked.then(|| {
            let len = TABLE as f64;
            let target = wrap((t.tick / f64::from(t.ppq) * f64::from(per_beat)).rem_euclid(1.0) * len);
            // the tick's own tempo (not the wave's clamped one), so the target does not depend on the pieces; bounded so
            // that the steps stay finite
            let step = len * self.bpm.clamp(-1e6, 1e6) / 60.0 * f64::from(per_beat) / f64::from(self.rate);
            (target, step)
        });
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let hz_target = self.hz_target();
        let depth_target = self.depth_target();
        let gain_target = self.gain_target();
        let offset_target = self.offset_target();
        let k_knob = (1.0 - (-1.0 / (GLIDE_KNOB * self.rate)).exp()) as f32;
        let k_offset = 1.0 - (-1.0 / (GLIDE_KNOB * self.rate)).exp();
        let k_hz = (1.0 - (-1.0 / (GLIDE_TEMPO * self.rate)).exp()) as f32;
        let k_lock = 1.0 - (-1.0 / (GLIDE_LOCK * self.rate)).exp();
        let len = TABLE as f64;
        let cos = self.cos;
        let ms = self.mode == Mode::Autopan && self.image == Image::Ms;
        for (i, frame) in frames.iter_mut().enumerate() {
            self.hz += (hz_target - self.hz) * k_hz;
            self.depth += (depth_target - self.depth) * k_knob;
            self.gain += (gain_target - self.gain) * k_knob;
            if let Some((target, step)) = self.lock {
                let error = (wrap(target + i as f64 * step) - self.phase + HALF).rem_euclid(len) - HALF;
                if error.abs() > LOCK_BAND * len {
                    self.phase = wrap(self.phase + k_lock * error);
                }
            }
            self.offset += (offset_target - self.offset) * k_offset;
            let left = self.phase as usize;
            let mut right_phase = self.phase + self.offset;
            if right_phase >= TABLE as f64 {
                right_phase -= TABLE as f64;
            }
            let right = right_phase as usize;
            let d = self.depth;
            let wl = 1.0 - 0.5 * d + 0.5 * d * cos[left];
            let wr = 1.0 - 0.5 * d + 0.5 * d * cos[right];
            let g = self.gain;
            if ms {
                let (m, s) = (0.5 * (frame[0] + frame[1]), 0.5 * (frame[0] - frame[1]));
                frame[0] = g * (m + wl * s);
                frame[1] = g * (m - wl * s);
                self.wave = [wl, wl];
            } else {
                frame[0] = frame[0] * g * wl;
                frame[1] = frame[1] * g * wr;
                self.wave = [wl, wr];
            }
            // one step per sample, whatever the block (the stock code takes one less per block)
            self.phase += TABLE as f64 * f64::from(self.hz) / self.rate;
            if self.phase >= TABLE as f64 {
                self.phase -= TABLE as f64;
            }
        }
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.wave = [1.0; 2];
        // at rest at once (a mono channel's rest is set after the build, and its warm-up piece is shorter than the glide)
        self.offset = self.offset_target();
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        self.phase = old.phase;
        self.bpm = old.bpm;
        self.hz = old.hz;
        self.depth = old.depth;
        self.gain = old.gain;
        self.offset = old.offset;
        self.wave = old.wave;
        self.knobs.adopt(&old.knobs);
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        put_f32s(frame, &self.wave);
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", Mode::from_key)?;
    let image = view.choice("image", Image::from_key)?;
    let sync = view.choice("sync", Sync::from_key)?;
    let rate = f64::from(cx.spec.sample_rate);
    EffectProcessor::build(cx, || Ok(TremoloPan::new(knobs, mode, image, sync, rate)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(sync: Sync, rate_hz: f32) -> TremoloPan {
        let knobs = Knobs::from_values([rate_hz, 50.0, 0.0, 0.0]);
        TremoloPan::new(knobs, Mode::Tremolo, Image::Lr, sync, 48_000.0)
    }

    /// With a note value and the transport playing, the wave glides onto the bar: a quarter at 120 bpm is 2 Hz, and a
    /// wave starting half a beat off the bar is pulled onto it with no jump (each sample's correction is a small part
    /// of a cycle; a snap would be half a cycle at once), and it is on the bar (within the band) within half a second
    #[test]
    fn the_wave_locks_to_the_bar() {
        let mut u = unit(Sync::Quarter, 4.0);
        assert!((u.hz_target() - 2.0).abs() < 1e-6, "{}", u.hz_target());
        let (ppq, rate) = (960u32, 48_000u32);
        let len = TABLE as f64;
        let tick_at = |n: u64| 480.0 + n as f64 * f64::from(ppq) * 120.0 / (60.0 * f64::from(rate));
        let inc = len * 2.0 / f64::from(rate);
        let mut worst = 0.0f64;
        let mut last = 0u64;
        for n in 0..u64::from(rate / 2) {
            u.transport(&Transport { bpm: 120.0, tick: tick_at(n), ppq, playing: true, sample_rate: rate });
            let before = u.phase;
            u.process(&mut [[0.0; 2]]);
            let correction = (u.phase - before - inc + HALF).rem_euclid(len) - HALF;
            worst = worst.max(correction.abs());
            last = n;
        }
        assert!(worst < 0.01 * len, "the correction jumped by {worst} table entries");
        let target = (tick_at(last) / f64::from(ppq)).rem_euclid(1.0) * len;
        let error = (target - u.phase + HALF).rem_euclid(len) - HALF;
        assert!(error.abs() < 2.0 * LOCK_BAND * len, "still {error} table entries off the bar");
        // stopped: it free-runs and keeps its phase
        let before = u.phase;
        u.transport(&Transport { bpm: 120.0, tick: 0.0, ppq, playing: false, sample_rate: rate });
        u.process(&mut [[0.0; 2]]);
        assert!((u.phase - before - inc).abs() < 1e-9, "{}", u.phase - before);
    }

    /// A non-finite tempo or tick from the host is ignored: the last good tempo holds, and the wave stays finite
    #[test]
    fn a_non_finite_tempo_is_ignored() {
        let mut u = unit(Sync::Quarter, 4.0);
        u.transport(&Transport { bpm: 90.0, tick: 0.0, ppq: 960, playing: true, sample_rate: 48_000 });
        u.transport(&Transport { bpm: f64::NAN, tick: 0.0, ppq: 960, playing: true, sample_rate: 48_000 });
        assert_eq!(u.bpm, 90.0);
        u.transport(&Transport { bpm: f64::INFINITY, tick: f64::NAN, ppq: 960, playing: true, sample_rate: 48_000 });
        assert_eq!(u.bpm, 90.0);
        let mut frames = [[0.5f32; 2]; 256];
        u.process(&mut frames);
        assert!(u.phase.is_finite() && (0.0..TABLE as f64).contains(&u.phase), "{}", u.phase);
        assert!(u.hz.is_finite());
        assert!(frames.iter().flatten().all(|x| x.is_finite()));
    }

    /// The tempo sets the rate: 90 bpm, sixteenths (4 cycles a beat) are 6 Hz, capped at TAP's 20 Hz
    #[test]
    fn the_tempo_sets_the_rate() {
        let mut u = unit(Sync::Sixteenth, 4.0);
        u.bpm = 90.0;
        assert!((u.hz_target() - 6.0).abs() < 1e-6);
        u.bpm = 400.0;
        assert_eq!(u.hz_target(), MAX_HZ);
    }
}
