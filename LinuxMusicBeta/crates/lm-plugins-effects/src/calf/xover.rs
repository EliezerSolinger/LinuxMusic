//! Calf X-Over 2, 3 and 4 Band: a crossover that splits the stereo input into 2, 3 or 4 stereo bands, one output pair per
//! band. The three units are one algorithm over a number of bands (`xover_audio_module<xover2/3/4_metadata>`), so they
//! share this file; `xover2band.rs`, `xover3band.rs` and `xover4band.rs` hold what each declares.
//!
//! Ported from the Calf Studio Gear C++ (`legado/plugins/LadspaEffect/calf/veal/src/modules_filter.cpp`, the class
//! `xover_audio_module` in `calf/modules_filter.h`; the crossover itself from `calf/audio_fx.cpp`, `dsp::crossover`,
//! in `primitives.rs`; the meters from `calf/vumeter.h`). Copyright (C) 2001-2010 Krzysztof Foltman, Markus Schmidt,
//! Thor Harald Johansen and others. The unit is by Markus Schmidt.
//! LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The signal path, as the original has it, for each sample:
//! - the input times the input gain (`level`);
//! - the crossover: the Linkwitz-Riley split (LR2: Q 0.5, LR4: Q 0.707, LR8: four sections at Q 0.54 and 1.34) at the
//!   transition frequencies, each band the low-pass of the split above it times the high-pass of the split below,
//!   times the band's gain;
//! - per band: the band's output is silent when the band is not active; it goes through the band's delay (0 to 20 ms,
//!   from a ring the three bands and both sides share, read at the delay rounded down to a whole number of frames) and
//!   is inverted when the band's phase switch is on.
//!
//! **Outputs.** Calf's unit has no main output: its LADSPA ports are the bands. Here the bands are the **extra outputs**
//! of the effect (ports `band1`..`bandN`, stereo each, which the mixer can send to other channels, see
//! `effect.rs`), and the channel's own (main) output is the **sum of the bands** as they come out (the gains, the
//! delays and the phase switches applied): the natural mono-compatible choice, for the Linkwitz-Riley bands add back
//! to the input's magnitude (an all-pass of it). A channel that routes the bands elsewhere and keeps the main output
//! hears them twice: turn the bands' sends off, or the main level down, as with any send.
//!
//! **Departure from the original (a start-up defect).** The original calls `params_changed` at the start of every
//! block, and each call holds a transition between its neighbours as the previous call left them: the transitions
//! of the 4-band unit reach their settings in three calls, so for the first two blocks of the host the first transition
//! is at 10 Hz, whatever its setting and whatever the host's block size. The port repeats the passes until every
//! transition is in place, from the first sample (the A/B inputs start with 256 silent frames, which the original
//! spends on its start-up, and the filters have no memory of silence).
//!
//! The delay ring: the original sizes it `rate / 10 * channels * bands + channels * bands` floats and reads at an
//! unsigned `pos - delay + ptr + size`, which wraps around 2^32 (not the ring's size) while `pos` is still smaller
//! than the delay, so for the first stretch of a run the original reads a place of the ring that is not the one a
//! delay of that many frames means; the port reads the same place (it is the original's, and it only shows in the
//! first milliseconds after a delay is raised from nothing).
//!
//! State, in Calf's own units and ranges (`metadata.cpp`): `level` (linear gain, 1/64 to 64), `freq0`.. (Hz, 10 to
//! 20000), and for each band `level<n>` (gain), `active<n>` (0 or 1), `phase<n>` (0 or 1), `delay<n>` (ms, 0 to 20);
//! the choice field `mode` (`lr2`, `lr4`, `lr8`). The live frame: the peaks since the last frame of the input's two
//! meters (L, R: linear) and then of each band's two (L, R), Calf's order of its outputs (it has no clip lights).
//!
//! Latency: none (the original reports none).

use lm_base::Result;
use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, StateView};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{Crossover, Vumeter};
use crate::effect::{Effect, EffectProcessor, Knobs, put_f32s, starts_step};

/// Calf's filter modes (`crossover_filter_choices`), keys as the face derives them
pub const MODE_KEYS: [&str; 3] = ["lr2", "lr4", "lr8"];
pub const DEFAULT_MODE: &str = "lr4";

/// The knobs of each unit, in the schema's order: the input gain, the transition frequencies, then four per band
const KEYS2: [&str; 10] =
    ["level", "freq0", "level1", "active1", "phase1", "delay1", "level2", "active2", "phase2", "delay2"];
const KEYS3: [&str; 15] = [
    "level", "freq0", "freq1", "level1", "active1", "phase1", "delay1", "level2", "active2", "phase2", "delay2",
    "level3", "active3", "phase3", "delay3",
];
const KEYS4: [&str; 20] = [
    "level", "freq0", "freq1", "freq2", "level1", "active1", "phase1", "delay1", "level2", "active2", "phase2",
    "delay2", "level3", "active3", "phase3", "delay3", "level4", "active4", "phase4", "delay4",
];

fn keys(bands: usize) -> &'static [&'static str] {
    match bands {
        2 => &KEYS2,
        3 => &KEYS3,
        _ => &KEYS4,
    }
}

/// The live frame of a unit of `bands` bands: `2 + 2 * bands` `f32`s
pub const fn frame_bytes(bands: usize) -> usize {
    (2 + 2 * bands) * 4
}

/// The schema of a unit: `freqs` are the transitions' defaults (metadata.cpp's)
pub fn schema(type_name: &'static str, freqs: &[f64]) -> Vec<NodeSchema> {
    let bands = freqs.len() + 1;
    let k = keys(bands);
    let gain = |key| ParamSpec::new(key, 0.015_625, 64.0, 1.0);
    let mut s = NodeSchema::new(type_name, 1).param(gain(k[0]));
    for (i, f) in freqs.iter().enumerate() {
        s = s.param(ParamSpec::new(k[1 + i], 10.0, 20_000.0, *f).scale(Scale::Log).unit("Hz"));
    }
    for b in 0..bands {
        let at = bands + 4 * b;
        s = s
            .param(gain(k[at]))
            .param(ParamSpec::new(k[at + 1], 0.0, 1.0, 1.0).scale(Scale::Stepped))
            .param(ParamSpec::new(k[at + 2], 0.0, 1.0, 0.0).scale(Scale::Stepped))
            .param(ParamSpec::new(k[at + 3], 0.0, 20.0, 0.0).unit("ms"));
    }
    vec![s.field(FieldSpec::choice("mode", &MODE_KEYS, DEFAULT_MODE))]
}

/// `fabs` of a float and the integer the original's `int nbuf` makes of the delay in frames, for a ring slot count of
/// `slots` (`bands * channels`): `srate * (|delay| / 1000) * slots`, cut to an integer, then down to a multiple of
/// `slots`
fn delay_slots(rate: u32, delay: f32, slots: usize) -> u32 {
    let n = (rate as f32 * (delay.abs() / 1000.0f32) * slots as f32) as i32;
    (n - n % slots as i32) as u32
}

/// The crossover of `B` bands
struct Xover<const B: usize> {
    knobs: Knobs<20>,
    rate: u32,
    mode: i32,
    crossover: Crossover,
    /// The delay ring: `rate / 10 * channels * bands + channels * bands` floats, `pos` where the next frame goes
    buffer: Vec<f32>,
    pos: u32,
    /// The input's two meters, then each band's two
    meters: [Vumeter; 10],
    peaks: [f32; 10],
}

impl<const B: usize> Xover<B> {
    const SLOTS: usize = B * 2;

    fn new(knobs: Knobs<20>, rate: u32, mode: i32) -> Self {
        let size = (rate / 10) as usize * Self::SLOTS + Self::SLOTS;
        let mut x = Self {
            knobs,
            rate,
            mode,
            crossover: Crossover::with_bands(rate, B),
            buffer: vec![0.0; size],
            pos: 0,
            meters: [Vumeter::new(1.0, f64::from(rate)); 10],
            peaks: [0.0; 10],
        };
        x.params_changed();
        x
    }

    /// `params_changed`: the mode, the transitions (each held between its neighbours), the bands' gain and activity.
    /// The original calls it at the start of every block and each call reads the neighbours as the last one left them,
    /// so a transition held by a neighbour that is not in place yet gets there a block later: here the passes are
    /// repeated until every transition is where its setting puts it (at most one pass per band)
    fn params_changed(&mut self) {
        self.crossover.set_mode(self.mode);
        for _ in 0..B {
            for i in 0..B - 1 {
                self.crossover.set_filter(i, self.knobs.get(1 + i), false);
            }
        }
        for b in 0..B {
            self.crossover.set_level(b, self.knobs.get(Self::band(b, 0)));
        }
    }

    /// The index of band `b`'s knob `k` (0 gain, 1 active, 2 phase, 3 delay)
    fn band(b: usize, k: usize) -> usize {
        B + 4 * b + k
    }
}

impl<const B: usize> Effect for Xover<B> {
    const EXTRA_OUTPUTS: usize = B;

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
        self.params_changed();
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let mut outs = [[[0.0; 2]; GRID]; B];
        self.process_split(frames, &mut outs);
    }

    fn process_split(&mut self, frames: &mut [[f32; 2]], outs: &mut [[[f32; 2]; GRID]]) {
        // (what the settings derive follows the glided knobs)
        if self.knobs.any_moving() && starts_step() {
            self.params_changed();
        }
        let size = self.buffer.len() as u32;
        let slots = Self::SLOTS as u32;
        for (i, frame) in frames.iter_mut().enumerate() {
            let level = self.knobs.get(0);
            let input = [frame[0] * level, frame[1] * level];
            self.crossover.process(input);
            let mut values = [0.0f32; 10];
            let mut sum = [0.0f32; 2];
            for b in 0..B {
                let delay = self.knobs.get(Self::band(b, 3));
                let active = self.knobs.get(Self::band(b, 1)) > 0.5;
                let phase = self.knobs.get(Self::band(b, 2)) > 0.5;
                let nbuf = if delay != 0.0 { delay_slots(self.rate, delay, Self::SLOTS) } else { 0 };
                for c in 0..2 {
                    let ptr = (b * 2 + c) as u32;
                    let mut x = if active { self.crossover.out[c][b] } else { 0.0 };
                    self.buffer[(self.pos + ptr) as usize] = x;
                    if delay != 0.0 {
                        // (unsigned, as the original: it wraps at 2^32, not at the ring's size)
                        let at = self.pos.wrapping_sub(nbuf).wrapping_add(ptr).wrapping_add(size) % size;
                        x = self.buffer[at as usize];
                    }
                    let out = if phase { x * -1.0 } else { x };
                    outs[b][i][c] = out;
                    values[2 + b * 2 + c] = out;
                    sum[c] += out;
                }
            }
            values[0] = frame[0];
            values[1] = frame[1];
            for (m, v) in self.meters[..2 + 2 * B].iter_mut().zip(values) {
                m.process(v);
            }
            for (p, m) in self.peaks[..2 + 2 * B].iter_mut().zip(&self.meters) {
                *p = p.max(m.level);
            }
            // the main output: the sum of the bands
            *frame = sum;
            self.pos = (self.pos + slots) % size;
        }
        for m in &mut self.meters[..2 + 2 * B] {
            m.fall(frames.len());
        }
    }

    fn reset(&mut self) {
        self.crossover.clear_states();
        self.buffer.fill(0.0);
        self.pos = 0;
        for m in &mut self.meters {
            m.level = 0.0;
            m.clip = 0.0;
            m.count_over = 0;
        }
        self.peaks = [0.0; 10];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        // the sound: the filters' states, the delay ring, the meters; the settings are this one's
        let (lp, hp, out) = (old.crossover.lp, old.crossover.hp, old.crossover.out);
        self.crossover.lp = lp;
        self.crossover.hp = hp;
        self.crossover.out = out;
        if self.buffer.len() == old.buffer.len() {
            self.buffer.copy_from_slice(&old.buffer);
            self.pos = old.pos;
        }
        self.meters = old.meters;
        // (a mode that moved sets the filters again, keeping the states)
        self.params_changed();
        true
    }

    fn display(&mut self, frame: &mut [u8]) {
        let n = 2 + 2 * B;
        put_f32s(frame, &self.peaks[..n]);
        self.peaks = [0.0; 10];
    }
}

/// Builds the processor of a unit of `B` bands
pub fn build<const B: usize>(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let view = StateView::new(state);
    let mut values = [0.0f32; 20];
    for (v, key) in values.iter_mut().zip(keys(B)) {
        *v = view.param_f32(key)?;
    }
    let knobs = Knobs::from_values(values).all_continuous();
    let mode = view.choice("mode", |k| MODE_KEYS.iter().position(|x| *x == k))? as i32;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Xover::<B>::new(knobs, rate, mode)))
}
