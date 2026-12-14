//! Calf Filterclavier: a filter that follows the notes played. The cutoff goes to the pitch of the last note (plus the
//! TRANSPOSE and DETUNE), the resonance to the note's velocity (from the lowest resonance up to MAX. RESONANCE), and, for
//! the band-pass modes, the gain rises with the velocity too; when the note ends the resonance falls back and the gain
//! with it. The filter is one of the 13 RBJ biquad types of Calf's Filter (up to three sections in series), and its
//! cutoff, resonance and gain glide to their new values over PORTAMENTO TIME milliseconds.
//!
//! Ported from the Calf Studio Gear C++ (`legado/plugins/LadspaEffect/calf/veal/src/modules_filter.cpp` and the class
//! `filterclavier_audio_module` in `calf/modules_filter.h`, over the template `filter_module_with_inertia`; the filter
//! module from `calf/audio_fx.h` and `audio_fx.cpp` (`biquad_filter_module`), the biquads from `calf/biquad.h`, the
//! ramps and the countdown from `calf/inertia.h`; the meters from `calf/vumeter.h`). Copyright (C) 2001-2010 Krzysztof
//! Foltman, Markus Schmidt, Thor Harald Johansen and others. The unit is by Hans Baier.
//! LGPL-2.1-or-later, ported to Rust; distributed under the program's GPL-2.0-or-later.
//!
//! The notes: the effect has a MIDI input (`Effect::MIDI`): every MIDI track whose main output goes to the channel that
//! holds the insert plays into it (the notes the track plays into its instrument, live or from its items), so the
//! filter follows the track. It follows the last note started (a note-on sets the cutoff, the resonance and the gain;
//! the note-off of that note, and only of that note, lets them fall; a note-off of another note, held under it, changes
//! nothing), as the original does. Before any note the original's state stands: last note -1, last velocity -1.
//!
//! The signal path, as the original has it: the cutoff and the resonance and the gain are each an exponential ramp
//! (`inertia<exponential_ramp>`) of PORTAMENTO TIME steps, a step each millisecond (counted in the sample rate's
//! thousandth), the filter recalculated at each step from the ramps' values; when no ramp is under way the piece is
//! processed at once; the input gain (metered in), the filter per side (in double, the sections chained, the float
//! result times the output gain, metered out and clip-flagged), the states cleaned at the end of each run of samples.
//!
//! Departure from the original: the host of the original calls `params_changed` at the start of every block, which
//! snaps the gain (set at once from the velocity) at the next block after a note-off cut its fall short, whatever the
//! block size; the port calls it when a parameter changes only, so the gain falls over the whole PORTAMENTO TIME and
//! the sound is the same for any block size. The A/B (the references have no notes: see the test) is not affected.
//! The original also cleans the filter states (zeroing what is under 2^-24) at the end of every run of samples it
//! processes, which follows the host's blocks; the port cleans at the countdown's ticks and every 256 frames of its
//! own count (see `BLOCK`), the renderer's block, so the A/B matches on quiet signals too and the sound does not depend
//! on the block size.
//!
//! NOT PORTED: the bypass switch (the rack's). The frequency-response graph is the window's, not the processor's.
//!
//! State, in Calf's own units and ranges (metadata.cpp): `transpose` (semitones, -48 to 48), `detune` (cents, -100 to
//! 100), `maxres` (linear Q, 0.707 to 32), `inertia` (ms, 1 to 2000), `level_in`, `level_out` (linear gains, 1/64 to 64);
//! the choice field `mode` (the 13 types, in Calf's order, keys as the face derives them from Calf's names). The live
//! frame: eight little-endian `f32`: the peaks since the last frame of the four meters (in L, in R, out L, out R:
//! linear), then their clip flags (0 or 1, in the same order), Calf's order of its outputs; then, for the screen that
//! draws the filter as it is now, its cutoff (Hz), resonance and gain (linear) at the moment of the frame.
//!
//! Latency: none (the original reports none).

use lm_base::Result;
use lm_plugin::{BuildContext, Descriptor, DisplaySpec, PluginKind, StateView, TestHints, Velocity};
use lm_render::Processor;
use lm_state::{FieldSpec, NodeSchema, ParamSpec, Scale, Value};

use crate::calf::primitives::{BiquadFilter, ExpInertia, OncePerN, Vumeter};
use crate::effect::{Effect, EffectProcessor, Knobs, midi_ports, put_f32s};

pub const ID: &str = "calf-filterclavier";
const KEYS: [&str; 6] = ["transpose", "detune", "maxres", "inertia", "level_in", "level_out"];
const TRANSPOSE: usize = 0;
const DETUNE: usize = 1;
const MAXRES: usize = 2;
const INERTIA: usize = 3;
const LEVEL_IN: usize = 4;
const LEVEL_OUT: usize = 5;

/// Calf's filter types, in its order (`biquad_filter_module`'s modes and metadata.cpp's `filter_choices`), the keys as
/// the face derives them (lower case, each run of other characters one `_`)
const MODE_KEYS: [&str; 13] = [
    "12db_oct_lowpass",
    "24db_oct_lowpass",
    "36db_oct_lowpass",
    "12db_oct_highpass",
    "24db_oct_highpass",
    "36db_oct_highpass",
    "6db_oct_bandpass",
    "12db_oct_bandpass",
    "18db_oct_bandpass",
    "6db_oct_bandreject",
    "12db_oct_bandreject",
    "18db_oct_bandreject",
    "allpass",
];
/// Calf's default: the 6 dB/oct band-pass (metadata.cpp's `mode_6db_bp`)
const DEFAULT_MODE: &str = "6db_oct_bandpass";
const MODE_6DB_BP: usize = 6;
const MODE_12DB_BP: usize = 7;
const MODE_18DB_BP: usize = 8;

/// The host block the original's cleaning of the filter states is counted in: the original cleans them (zeroing what is
/// under 2^-24) at the end of each run of samples it processes, that is at each countdown tick while a glide is under
/// way and at the end of each block the host gives. A cleaning that follows the host's blocks would sound different
/// for each block size, and one that follows this program's pieces (32 frames) would not match the original's, so the
/// port cleans at the countdown's ticks and at every 256 frames of its own count (the block of the renderer the
/// references are made with, and a usual one)
const BLOCK: usize = 256;

/// The live frame: eleven `f32`s (the four peaks, the four clip flags, then the filter's cutoff, resonance and gain)
pub const FRAME_BYTES: usize = 11 * 4;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "plugin.calf-filterclavier.name",
    kind: PluginKind::Effect,
    schemas,
    ports: midi_ports,
    velocity: Velocity::Ignored,
    display: Some(DisplaySpec { bytes: FRAME_BYTES }),
    build,
    // the input gain and the output gain (36 dB each), the resonance's peak (32, for a band-pass at 6 dB/oct) and the
    // band-pass gain (up to 32 at full velocity): the knobs can legitimately give 64 x 64 x 32 x 32
    tests: TestHints { max_level: 64.0 * 64.0 * 32.0 * 32.0, ..TestHints::new() },
};

fn schemas() -> Vec<NodeSchema> {
    vec![
        NodeSchema::new("plugin:calf-filterclavier", 1)
            .param(ParamSpec::new("transpose", -48.0, 48.0, 0.0).scale(Scale::Stepped).unit("semitones"))
            .param(ParamSpec::new("detune", -100.0, 100.0, 0.0).scale(Scale::Stepped).unit("cents"))
            .param(ParamSpec::new("maxres", 0.707, 32.0, 32.0))
            .param(ParamSpec::new("inertia", 1.0, 2000.0, 20.0).scale(Scale::Log).unit("ms"))
            .param(ParamSpec::new("level_in", 0.015_625, 64.0, 1.0))
            .param(ParamSpec::new("level_out", 0.015_625, 64.0, 1.0))
            .field(FieldSpec::choice("mode", &MODE_KEYS, DEFAULT_MODE)),
    ]
}

/// `dsp::fastf2i_drm`: the nearest integer, ties to the even one
#[inline]
fn round_drm(v: f32) -> i32 {
    v.round_ties_even() as i32
}

/// The lowest resonance (metadata.cpp's minimum of MAX. RESONANCE), and the gain at rest
const MIN_RESONANCE: f32 = 0.707;
const MIN_GAIN: f32 = 1.0;
/// The band-pass gain at full velocity for the 6 dB/oct type (the others are scaled down from it)
const MAX_GAIN: f32 = 32.0;

/// `note_to_hz(note, detune)`: 440 Hz at note 69, the detune in cents, in double
fn note_to_hz(note: f64, detune_cents: f64) -> f32 {
    (440.0 * 2.0f64.powf((note - 69.0 + detune_cents / 100.0) / 12.0)) as f32
}

/// The resonance a velocity gives: `(velocity / 127) * (maxres - min + 0.001) + min`, the 0.001 being the original's
/// (a MAX. RESONANCE at its minimum would give the velocity no say, and the filter would not snap to rest at a note-off)
fn resonance_of(velocity: i32, maxres: f32) -> f32 {
    ((velocity as f32 as f64) / 127.0 * (f64::from(maxres - MIN_RESONANCE) + 0.001) + f64::from(MIN_RESONANCE)) as f32
}

struct Filterclavier {
    knobs: Knobs<6>,
    rate: u32,
    mode: usize,
    last_note: i32,
    last_velocity: i32,
    cutoff: ExpInertia,
    resonance: ExpInertia,
    gain: ExpInertia,
    filter: BiquadFilter,
    /// The countdown to the next recalculation: a thousandth of the sample rate
    timer: OncePerN,
    /// Frames since the last multiple of [`BLOCK`] (the cadence of the states' cleaning, see `process`)
    block_pos: usize,
    meters: [Vumeter; 4],
    peaks: [f32; 4],
    clips: [bool; 4],
}

impl Filterclavier {
    fn new(knobs: Knobs<6>, rate: u32, mode: usize) -> Self {
        let mut f = Filterclavier {
            knobs,
            rate,
            mode,
            last_note: -1,
            last_velocity: -1,
            // the constructor's ramps: 128 steps, starting at 20 (the cutoff and the resonance) and 1 (the gain)
            cutoff: ExpInertia::new(128, 20.0),
            resonance: ExpInertia::new(128, 20.0),
            gain: ExpInertia::new(128, 1.0),
            filter: BiquadFilter::default(),
            timer: OncePerN::new(rate / 1000),
            block_pos: 0,
            meters: [Vumeter::new(1.0, f64::from(rate)); 4],
            peaks: [0.0; 4],
            clips: [false; 4],
        };
        // `activate`: the settings, the states cleared, the countdown started
        f.params_changed(false);
        f.filter.reset();
        f.timer = OncePerN::new(rate / 1000);
        f.timer.start();
        f
    }

    fn target_cutoff(&self, note: i32) -> f32 {
        note_to_hz(f64::from(note as f32 + self.knobs.get(TRANSPOSE)), f64::from(self.knobs.get(DETUNE)))
    }

    /// `filterclavier_audio_module::params_changed`: the cutoff and the resonance glide to the last note's, the gain is
    /// set at once (or glides, when a rebuilt effect takes over the sound), the filter is recalculated
    fn params_changed(&mut self, glide: bool) {
        let hz = self.target_cutoff(self.last_note);
        self.cutoff.set_inertia(hz);
        self.resonance.set_inertia(resonance_of(self.last_velocity, self.knobs.get(MAXRES)));
        self.adjust_gain(self.last_velocity, glide);
        self.calculate_filter();
    }

    /// `adjust_gain_according_to_filter_mode` (at once, as the original; `glide` for an adoption): for the band-passes the gain goes from 1 at velocity 0 to a mode's
    /// maximum at 127 (32 for 6 dB/oct, a sixth of it for 12, a tenth and a half of it for 18); other modes keep 1
    fn adjust_gain(&mut self, velocity: i32, glide: bool) {
        let target = self.gain_for(velocity);
        if glide {
            self.gain.set_inertia(target);
        } else {
            self.gain.set_now(target);
        }
    }

    /// The gain a velocity gives in the mode
    fn gain_for(&self, velocity: i32) -> f32 {
        if (MODE_6DB_BP..=MODE_18DB_BP).contains(&self.mode) {
            let mut max = MAX_GAIN;
            if self.mode == MODE_12DB_BP {
                max = (f64::from(max) / 6.0) as f32;
            }
            if self.mode == MODE_18DB_BP {
                max = (f64::from(max) / 10.5) as f32;
            }
            ((velocity as f32 as f64) / 127.0 * f64::from(max - MIN_GAIN) + f64::from(MIN_GAIN)) as f32
        } else {
            MIN_GAIN
        }
    }

    /// `filter_module_with_inertia::calculate_filter`: the filter from the ramps' current values, their length set to
    /// the portamento time (in steps of a millisecond)
    fn calculate_filter(&mut self) {
        let inertia = round_drm(self.knobs.get(INERTIA));
        if inertia != self.cutoff.length() {
            self.cutoff.set_length(inertia);
            self.resonance.set_length(inertia);
            self.gain.set_length(inertia);
        }
        self.filter.calculate_filter(self.cutoff.value, self.resonance.value, self.mode, self.rate, self.gain.value);
    }

    /// `on_timer`: one step of each ramp, then the filter from them
    fn on_timer(&mut self) {
        self.cutoff.step();
        self.resonance.step();
        self.gain.step();
        self.calculate_filter();
    }

    fn active(&self) -> bool {
        self.cutoff.active() || self.resonance.active() || self.gain.active()
    }
}

impl Effect for Filterclavier {
    const MIDI: bool = true;

    fn set_param(&mut self, index: usize, value: f32) {
        self.knobs.set(index, value);
        self.params_changed(false);
    }

    /// `note_on`: the cutoff and the resonance glide to the note's, the gain is set at once to the velocity's
    fn note_on(&mut self, _channel: u8, key: u8, velocity: f32) {
        let vel = ((velocity * 127.0).round() as i32).clamp(0, 127);
        let note = i32::from(key);
        self.last_note = note;
        self.last_velocity = vel;
        let hz = self.target_cutoff(note);
        self.cutoff.set_inertia(hz);
        self.resonance.set_inertia(resonance_of(vel, self.knobs.get(MAXRES)));
        self.adjust_gain(vel, false);
        self.calculate_filter();
    }

    /// `note_off`: only the last note's end counts: the resonance and the gain glide back to rest
    fn note_off(&mut self, _channel: u8, key: u8, _velocity: f32) {
        if i32::from(key) == self.last_note {
            self.resonance.set_inertia(MIN_RESONANCE);
            self.gain.set_inertia(MIN_GAIN);
            self.calculate_filter();
            self.last_velocity = 0;
        }
    }

    /// Every note released (stop, locate): the last note ends
    fn notes_released(&mut self) {
        if self.last_note >= 0 {
            let note = self.last_note as u8;
            self.note_off(0, note, 0.0);
        }
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        let total = frames.len();
        let mut offset = 0;
        while offset < total {
            let mut numnow = (total - offset).min(BLOCK - self.block_pos);
            // while a ramp is under way, the piece ends where the countdown does
            if self.active() {
                numnow = self.timer.get(numnow as u32) as usize;
            }
            let lvl_in = self.knobs.get(LEVEL_IN);
            let lvl_out = self.knobs.get(LEVEL_OUT);
            for frame in &mut frames[offset..offset + numnow] {
                let in_l = frame[0] * lvl_in;
                let in_r = frame[1] * lvl_in;
                let out_l = self.filter.process(0, frame[0], lvl_in, lvl_out);
                let out_r = self.filter.process(1, frame[1], lvl_in, lvl_out);
                frame[0] = out_l;
                frame[1] = out_r;
                let measured = [in_l, in_r, out_l, out_r];
                for (i, v) in measured.iter().enumerate() {
                    self.meters[i].process(*v);
                    if self.meters[i].level > self.peaks[i] {
                        self.peaks[i] = self.meters[i].level;
                    }
                    if self.meters[i].clip > 0.0 {
                        self.clips[i] = true;
                    }
                }
            }
            self.block_pos += numnow;
            // the end of a run of samples: the states are cleaned
            let tick = self.timer.elapsed();
            if tick || self.block_pos >= BLOCK {
                self.filter.sanitize();
            }
            if self.block_pos >= BLOCK {
                self.block_pos = 0;
            }
            if tick {
                self.on_timer();
            }
            offset += numnow;
        }
        for m in &mut self.meters {
            m.fall(total);
        }
    }

    fn reset(&mut self) {
        self.filter.reset();
        for m in &mut self.meters {
            m.level = 0.0;
            m.clip = 0.0;
            m.count_over = 0;
        }
        self.peaks = [0.0; 4];
        self.clips = [false; 4];
    }

    fn adopt(&mut self, old: &mut Self) -> bool {
        // the sound: the states, the ramps where they are, the note followed, the countdown and the meters; the
        // settings are this one's
        self.filter.take_states(&old.filter);
        self.cutoff = old.cutoff;
        self.resonance = old.resonance;
        self.gain = old.gain;
        self.last_note = old.last_note;
        self.last_velocity = old.last_velocity;
        self.timer = old.timer;
        self.block_pos = old.block_pos;
        self.meters = old.meters;
        // a setting that moved starts its glide from where the sound is now (the gain too: a mode that changes the
        // band-pass gain glides to it instead of stepping)
        self.params_changed(true);
        true
    }

    /// The live frame: the peaks in (L, R) and out (L, R) since the last frame, then the clip flags in the same order,
    /// then the filter's cutoff, resonance and gain now
    fn display(&mut self, frame: &mut [u8]) {
        let values = [
            self.peaks[0],
            self.peaks[1],
            self.peaks[2],
            self.peaks[3],
            f32::from(u8::from(self.clips[0])),
            f32::from(u8::from(self.clips[1])),
            f32::from(u8::from(self.clips[2])),
            f32::from(u8::from(self.clips[3])),
            self.cutoff.value,
            self.resonance.value,
            self.gain.value,
        ];
        put_f32s(frame, &values);
        self.peaks = [0.0; 4];
        self.clips = [false; 4];
    }
}

fn build(state: &Value, cx: &BuildContext<'_>) -> Result<Box<dyn Processor>> {
    let knobs = Knobs::from_state(state, &KEYS)?.continuous(&schemas());
    let view = StateView::new(state);
    let mode = view.choice("mode", |k| MODE_KEYS.iter().position(|x| *x == k))?;
    let rate = cx.spec.sample_rate;
    EffectProcessor::build(cx, || Ok(Filterclavier::new(knobs, rate, mode)))
}
