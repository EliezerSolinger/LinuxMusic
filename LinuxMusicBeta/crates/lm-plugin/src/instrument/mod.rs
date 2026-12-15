//! The instrument functions every per-note instrument gets (the legacy `InstrumentTrack`, `NotePlayHandle`,
//! `InstrumentSoundShaping`, `InstrumentFunctions` and `MonoMode`, rewritten as one processor around the plugin's
//! voices): pitch and pitch bend (F-IJN-002), mono, legato and glide (F-IJN-014), the note's fade-in and the
//! instrument's release, and the velocity as level (U28). The envelopes and LFOs of the volume, the cutoff and the
//! resonance, with the filter (F-IJN-010, F-IJN-011), are still here but apart, in [`shaping`], until they move to an
//! audio effect. Chords and the arpeggio are not the instrument's: they are note effects that run before it.
//!
//! A plugin implements [`Synth`] (its parameters and how one voice sounds) and builds an [`Instrument`] around it.
//! The instrument functions' fields and parameters are added to its schema by [`add_instrument_functions`].
//!
//! # How a block is played
//!
//! The block is cut into pieces at every event and on a grid of [`GRID`] samples of the engine's frame count. Each
//! piece starts with its events; the LFOs move on by piece (the pitch does not). The grid makes the pieces — and so the audio — the same
//! for any block size that is a multiple of it (V3: 32, 64, 256, 1024...).
//!
//! # Notes
//!
//! A note from the host is a *base* note. It sounds as one *sounding* note, a voice of the pool (lm-render's
//! [`VoicePool`], in `Poly`, with its stealing); in mono and legato only the last base note held sounds. Sounding
//! notes get numbers of their own, above `0x8000_0000`.
//!
//! # Note expressions
//!
//! A `NoteExpression` names a base note and moves the note it sounds (and the mono or legato voice): `Tuning` adds
//! semitones to their pitch before the bend range and glide, `Pan` is a balance (the legacy instrument track's law:
//! the left at 1 − p for p > 0, the right at 1 + p for p < 0), after the velocity's gain. Each goes linearly from
//! where it is to the new value over the event's `ramp` frames (a new event replaces a ramp under way); the pan and the
//! tuning move sample by sample, as the glide: the pitch of each sample is a function of the frames elapsed (the synth
//! is given a frequency per sample while it moves, [`Synth::render_pitched`]). A base starts
//! at 0 and 0; a note released keeps the values it had.

mod notes;
mod schema;
pub mod shaping;
pub mod stream;
#[cfg(test)]
mod stream_tests;
#[cfg(test)]
mod tests;

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use lm_base::{Error, Result};
use lm_dsp::basic_filters::BasicFilter;
use lm_dsp::envelope::LfoShape;
use lm_dsp::sound_shaping::{NotePosition, SoundShaping, SoundShapingSettings};
use lm_render::{
    Adopted, Event, EventKind, NoteId, Policy, ProcessContext, ProcessSpec, Processor, Rng, SampleData, Voice,
    VoiceNote, VoicePool,
};
use lm_state::{ParamSpec, Scale};

pub use schema::{
    SYNC_KEYS, VOICE_MODES, add_instrument_functions, drop_chords_and_arpeggio, instrument_fields, instrument_params,
    p, sync_beats,
};
pub use shaping::{FILTER_KEYS, LFO_SHAPE_FIELDS, LFO_SHAPE_KEYS, LFO_SYNC_FIELDS, LFO_WAVE_FIELDS, TARGETS};

use crate::resources::ResourceView;
use crate::state::StateView;
use notes::{ExpressionRamp, NoteCx, NoteSettings, Run, Sounder, VoiceMode};
use shaping::ShapingKit;
pub use stream::{Stream, StreamInstrument, add_note_functions, note_fields, note_params};

/// The half-life of a voice's level (the peak it is stolen by), ms. The level is a peak that decays sample by sample;
/// the per-sample factor is derived from this and the sample rate ([`level_decay`]), so which voice is stolen does not
/// depend on the rate (the 0.8 ms is the 35 samples at 44.1 kHz the constant was first tuned to)
const LEVEL_HALF_LIFE_MS: f32 = 0.8;

/// The factor a voice's level is multiplied by each sample: half after [`LEVEL_HALF_LIFE_MS`] at any rate
fn level_decay(rate: f32) -> f32 {
    libm::exp2f(-1000.0 / (LEVEL_HALF_LIFE_MS * rate))
}

/// The pieces of a block fall on this grid of the engine's frame count (the same as lm-render's automation grid)
pub const GRID: usize = 32;

/// The sub-chunk grid of a parameter glide, in frames of the absolute time line (a divisor of [`GRID`])
pub const GLIDE_GRID: usize = 16;
/// How long a continuous synth parameter takes to reach a new value (a change during a held note must not click)
pub const GLIDE_MS: f32 = 20.0;

/// The glide of the continuous parameters (the synth's and the instrument functions'): each moves linearly from where
/// it is to its target over [`GLIDE_MS`]. The value is a pure function of the absolute frame (the line from where it
/// was when the change came), so it is the same for any block size and can be read for every sample
/// ([`Glide::value`]: the pitch and the bend range are, sample by sample). The synth's own parameters and the other
/// instrument functions are handed to their owner once per [`GLIDE_GRID`] frames of absolute time ([`Glide::tick`]).
/// Everything is sized at build: nothing allocates on the audio thread
#[derive(Debug)]
pub struct Glide {
    /// The value now when not moving, else unused (the last one handed over)
    current: Box<[f32]>,
    target: Box<[f32]>,
    /// Where each moving parameter started, and at which absolute frame
    from: Box<[f32]>,
    begin: Box<[u64]>,
    moving: Box<[bool]>,
    /// The target has been handed to the owner (the glide's last [`Glide::tick`]); the line still runs to its end
    handed: Box<[bool]>,
    /// Stepped parameters (whole numbers) apply at once
    stepped: Box<[bool]>,
    /// How many parameters are moving
    active: usize,
    /// The frames a glide takes at this rate
    frames: u64,
    /// Whether audio has played: before it, a parameter applies at once (state load, build)
    started: bool,
    /// The frame of the last [`Glide::tick`]
    seen: u64,
}

impl Glide {
    pub fn new(values: &[f32], stepped: Box<[bool]>, rate: f32) -> Self {
        let n = stepped.len();
        debug_assert_eq!(n, values.len());
        Self {
            current: values[..n].into(),
            target: values[..n].into(),
            from: vec![0.0; n].into_boxed_slice(),
            begin: vec![0; n].into_boxed_slice(),
            moving: vec![false; n].into_boxed_slice(),
            handed: vec![false; n].into_boxed_slice(),
            stepped,
            active: 0,
            frames: ((GLIDE_MS / 1000.0) * rate).round().max(1.0) as u64,
            started: false,
            seen: 0,
        }
    }

    /// Whether parameter `i` is gliding (its value is not `kit` or the synth's yet)
    pub fn is_moving(&self, i: usize) -> bool {
        self.moving[i]
    }

    /// Parameter `i`'s value at the absolute frame `abs`: the line from where the glide began to its target
    pub fn value(&self, i: usize, abs: u64) -> f32 {
        if !self.moving[i] {
            return self.current[i];
        }
        let done = abs.saturating_sub(self.begin[i]);
        if done >= self.frames {
            self.target[i]
        } else {
            self.from[i] + (self.target[i] - self.from[i]) * done as f32 / self.frames as f32
        }
    }

    /// `v` is the parameter `i`'s new target, set at the absolute frame `abs`: the value to put in at once, if any (a
    /// stepped parameter, a value before any audio, or no change), else the glide to it begins
    pub fn set_at(&mut self, i: usize, v: f32, abs: u64) -> Option<f32> {
        let was = self.moving[i];
        let here = self.value(i, abs);
        let now = self.started && !self.stepped[i] && v != here;
        if now {
            self.from[i] = here;
            self.target[i] = v;
            self.begin[i] = abs;
            self.moving[i] = true;
            self.handed[i] = false;
            if !was {
                self.active += 1;
            }
            return None;
        }
        if was {
            self.moving[i] = false;
            self.handed[i] = false;
            self.active -= 1;
        }
        self.target[i] = v;
        self.current[i] = v;
        Some(v)
    }

    /// [`Glide::set_at`] for a caller that does not know the event's frame: the glide begins at the last piece start
    /// [`Glide::tick`] saw, rounded down to the grid (before the event by less than one piece: the same for any block
    /// cut, since pieces never span a grid boundary). New code passes the frame
    pub fn set(&mut self, i: usize, v: f32) -> Option<f32> {
        let abs = self.seen - self.seen % GLIDE_GRID as u64;
        self.set_at(i, v, abs)
    }

    /// The grid in use: the finer one while a parameter glides
    pub fn cut(&self) -> usize {
        if self.active > 0 { GLIDE_GRID } else { GRID }
    }

    /// The length of a piece from the absolute frame `abs`, at most to the next boundary of the grid in use (the
    /// finer one while a parameter glides)
    pub fn piece_len(&self, abs: u64) -> usize {
        let cut = self.cut();
        cut - (abs % cut as u64) as usize
    }

    /// At the absolute frame `abs`, on a [`GLIDE_GRID`] boundary, every glide under way hands its value to `put`: the
    /// line's value at the end of the stretch to the next boundary, which the owner holds meanwhile
    pub fn tick(&mut self, abs: u64, mut put: impl FnMut(usize, f32)) {
        self.seen = abs;
        if self.active == 0 || abs % GLIDE_GRID as u64 != 0 {
            return;
        }
        for i in 0..self.moving.len() {
            if !self.moving[i] {
                continue;
            }
            // (the value the line has at the end of the stretch the owner holds it for: the first one is a step in)
            if self.handed[i] {
                // (the target went out at the last tick; the line itself runs to its end for the per-sample readers)
                if abs.saturating_sub(self.begin[i]) >= self.frames {
                    self.moving[i] = false;
                    self.handed[i] = false;
                    self.active -= 1;
                }
                continue;
            }
            let end = abs + GLIDE_GRID as u64;
            let v = self.value(i, end);
            self.current[i] = v;
            if end.saturating_sub(self.begin[i]) >= self.frames {
                self.handed[i] = true;
            }
            put(i, v);
        }
    }

    /// Every glide ends now
    pub fn settle(&mut self, mut put: impl FnMut(usize, f32)) {
        if self.active == 0 {
            return;
        }
        for i in 0..self.moving.len() {
            if self.moving[i] {
                self.moving[i] = false;
                self.handed[i] = false;
                self.current[i] = self.target[i];
                put(i, self.current[i]);
            }
        }
        self.active = 0;
    }

    /// Takes over the glides under way of `old` (the same parameters), and whether audio has played
    pub fn adopt(&mut self, old: &Glide, mut put: impl FnMut(usize, f32)) {
        self.started = old.started;
        for i in 0..self.moving.len() {
            if old.moving[i] {
                self.current[i] = old.current[i];
                self.from[i] = old.from[i];
                self.begin[i] = old.begin[i];
                self.target[i] = old.target[i];
                self.moving[i] = true;
                self.handed[i] = old.handed[i];
                self.active += 1;
                put(i, old.current[i]);
            }
        }
    }

    /// Audio has played: a parameter now glides
    pub fn start(&mut self) {
        self.started = true;
    }
}
/// Base notes held at once (more are ignored, as the held stack of U27)
pub const MAX_BASES: usize = 128;
/// Sounding notes followed at once (chords, arpeggio steps)
pub const MAX_SOUNDING: usize = 1024;
/// The fade of a stolen voice, ms
const STEAL_FADE_MS: f32 = 5.0;
/// The first number of a sounding note
const SOUNDING_IDS: u32 = 0x8000_0000;
/// The crossfade from the old synth to the new one when a field changes while notes sound, ms
pub const CROSSFADE_MS: f32 = 10.0;

/// A fingerprint of a state (its stable JSON hashed)
fn fingerprint(state: &lm_state::Value) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    lm_state::to_json(state).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// What a voice is started with
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteStart {
    pub key: u8,
    /// 0 to 1, linear (U28)
    pub velocity: f32,
    /// Hz, the pitch at the start (with pitch, bend and glide)
    pub freq: f32,
}

/// A per-note instrument's own sound, around which [`Instrument`] does the rest
pub trait Synth: Clone + Send + 'static {
    /// One note's state (allocated in the build, for every voice of the pool). `clone_from` runs on the audio thread
    /// (the crossfade of a change, see [`Instrument`]'s `adopt`) and must not allocate
    type Voice: Clone + Send + 'static;
    /// The synth's own parameters: indices `0..PARAMS` of the plugin's parameters; the instrument functions' follow
    const PARAMS: usize;
    /// Whether the velocity is the note's level (the instrument multiplies by it; [`crate::Velocity::Level`]).
    /// `false`: the synth uses it itself ([`crate::Velocity::Timbre`] or [`crate::Velocity::Ignored`])
    const VELOCITY_IS_LEVEL: bool = true;

    /// A voice, in the build
    fn voice(&self) -> Self::Voice;
    /// A parameter changed (audio thread: no allocation)
    fn set_param(&mut self, index: usize, value: f32);
    /// A note starts on `voice`; `rng` is the node's (seed the voice's noise from it)
    fn start(&self, voice: &mut Self::Voice, note: &NoteStart, rng: &mut Rng);
    /// Writes the voice's next `left.len()` samples (both slices have that length), at `freq` Hz
    fn render(&self, voice: &mut Self::Voice, freq: f32, left: &mut [f32], right: &mut [f32]);
    /// Writes the voice's next `freqs.len()` samples (all three slices have that length) with the pitch of each
    /// sample: what the instrument calls while the pitch moves (a glide, a tuning ramp), so that it moves sample by
    /// sample and not in steps. The default renders each run of equal frequencies with [`Synth::render`] (a synth
    /// must give the same audio for any cut of its calls, as the instrument cuts at events); a synth that can
    /// follow a pitch per sample more cheaply overrides it
    fn render_pitched(&self, voice: &mut Self::Voice, freqs: &[f32], left: &mut [f32], right: &mut [f32]) {
        let mut i = 0;
        while i < freqs.len() {
            let f = freqs[i];
            let mut j = i + 1;
            while j < freqs.len() && freqs[j] == f {
                j += 1;
            }
            self.render(voice, f, &mut left[i..j], &mut right[i..j]);
            i = j;
        }
    }
    /// Whether the voice has ended on its own (a one-shot sample played to its end, a drum's decay past): checked
    /// after each piece, the voice is then freed without waiting for its note-off. Most synths sound until released
    fn finished(&self, voice: &Self::Voice) -> bool {
        let _ = voice;
        false
    }
    /// The note is let go: its release starts at the start of the piece about to be rendered (after
    /// [`Synth::start`] when the note starts in the same piece). A synth whose voice has a release of its own (an
    /// emulated chip's gate) starts it here; the others need nothing (the instrument's release shapes their sound)
    fn release(&self, voice: &mut Self::Voice) {
        let _ = voice;
    }
    /// The release the synth wants even without a volume envelope, ms (legacy `desiredReleaseTimeMs`)
    fn release_ms(&self) -> f32 {
        0.0
    }
    /// Whether the instrument fades a released voice out over [`Synth::release_ms`] (legacy `applyRelease`).
    /// `false` for a synth whose voice fades itself (its own envelopes): the voice is only kept that long
    const RELEASE_FADE: bool = true;
    /// Whether the synth has envelopes of its own (an ADSR, a chip's gate, a physical model's decay). Then the
    /// generic sound shaping (the envelopes and filter of [`shaping`]) is not applied unless the project set it
    /// (it is in use: an imported project keeps its sound), so a note never goes through two envelopes. Must agree
    /// with `lm_port::envelopes::own_envelopes` (a test in lm-session checks it)
    const OWN_ENVELOPES: bool = false;
    /// The song's tempo, BPM: before the first piece and whenever it changes (a synth with tempo-synced knobs, legacy
    /// `TempoSyncKnob`, works out their values from it). Most synths ignore it
    fn set_tempo(&mut self, bpm: f64) {
        let _ = bpm;
    }
    /// Takes over what the old synth keeps across notes (most keep nothing: their voices carry the sound)
    fn adopt(&mut self, old: &mut Self) {
        let _ = old;
    }
    /// Whether this synth can play on the old one's voices (an adopting instrument keeps the old pool): `false` when
    /// they lack what its notes need (room for longer strings than they were made for); the old instrument then plays
    /// its tail apart (U32). Most synths can
    fn can_adopt(&self, old: &Self) -> bool {
        let _ = old;
        true
    }
    /// Whether this synth's sounding voices can be copied on the audio thread (`clone_from` into a voice made in the
    /// build), for the crossfade of a change: `false` when a voice holds state that cannot be copied without
    /// allocating (a C library's converter). A changed instrument whose old synth says `false` is not adopted: the old
    /// one plays its tail apart (U32). The same state is still adopted (no crossfade, nothing copied)
    fn copies_voices(&self) -> bool {
        true
    }
    /// Fills the plugin window's live frame (its [`crate::DisplaySpec`]'s bytes, all of them), once per block, when the
    /// window is open. What the synth shows must not depend on the block size
    fn display(&self, frame: &mut [u8]) {
        frame.fill(0);
    }
}

#[derive(Clone, Debug)]
struct Kit {
    params: [f32; p::COUNT],
    shaping: ShapingKit,
    mode: VoiceMode,
}

impl Kit {
    fn read(state: &StateView<'_>) -> Result<Self> {
        let mut params = [0.0f32; p::COUNT];
        for (i, spec) in instrument_params().iter().enumerate() {
            params[i] = state.param_f32(spec.key)?;
        }
        Ok(Self { params, shaping: ShapingKit::read(state)?, mode: state.choice("voiceMode", VoiceMode::from_key)? })
    }

    /// The sound shaping's settings now (see [`shaping`])
    fn shaping_settings(&self, bpm: f64) -> SoundShapingSettings {
        self.shaping.settings(&self.params[p::SHAPING..p::SHAPING + shaping::s::COUNT], bpm)
    }

    /// What the notes read now
    fn notes(&self) -> NoteSettings {
        NoteSettings { glide: self.params[p::GLIDE], mode: self.mode }
    }
}

/// A voice of the pool: the synth's voice and what the instrument functions keep per note
pub struct KitVoice<V> {
    inner: V,
    /// The voice as the old synth plays it, during a crossfade
    ghost: V,
    ghost_on: bool,
    note: NoteId,
    key: u8,
    velocity: f32,
    /// Frames played since the note started
    frame: i32,
    started: bool,
    release_pending: bool,
    released: bool,
    release_begin: i32,
    release_end: i32,
    finished: bool,
    /// The fade-in's length, frames (legacy `m_fadeInLength`); 0 before the first piece
    fade_in: f32,
    /// Its zero crossings so far per side, and the last sample of each
    fade_crossings: [i32; 2],
    fade_last: [f32; 2],
    /// Glide: semitones from the key at the start, the frames it takes, the frames left, the offset now
    glide_from: f32,
    glide_frames: i32,
    glide_left: i32,
    glide_offset: f32,
    filter: BasicFilter,
    level: f32,
    /// The note expressions it sounds with, as its base had them at the last piece (kept once the base lets go)
    tuning: f32,
    pan: f32,
}

impl<V> fmt::Debug for KitVoice<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KitVoice").field("key", &self.key).field("frame", &self.frame).finish_non_exhaustive()
    }
}

impl<V> KitVoice<V> {
    fn new(inner: V, ghost: V, rate: f32) -> Self {
        Self {
            inner,
            ghost,
            ghost_on: false,
            note: NoteId(0),
            key: 0,
            velocity: 0.0,
            frame: 0,
            started: false,
            release_pending: false,
            released: false,
            release_begin: 0,
            release_end: 0,
            finished: true,
            fade_in: 0.0,
            fade_crossings: [0; 2],
            fade_last: [0.0; 2],
            glide_from: 0.0,
            glide_frames: 0,
            glide_left: 0,
            glide_offset: 0.0,
            filter: BasicFilter::new(rate),
            level: 0.0,
            tuning: 0.0,
            pan: 0.0,
        }
    }

    /// The pitch it sounds now, in keys
    fn pitch(&self) -> f32 {
        f32::from(self.key) + self.glide_offset
    }

    /// Glides from `from_pitch` (keys) to its key over `frames`
    fn glide_from_pitch(&mut self, from_pitch: f32, frames: i32) {
        if frames <= 0 {
            self.glide_left = 0;
            self.glide_offset = 0.0;
            return;
        }
        self.glide_from = from_pitch - f32::from(self.key);
        self.glide_frames = frames;
        self.glide_left = frames;
        self.glide_offset = self.glide_from;
    }
}

impl<V: Send> Voice for KitVoice<V> {
    fn start(&mut self, note: VoiceNote) {
        self.note = note.note;
        self.key = note.key;
        self.velocity = note.velocity;
        self.frame = 0;
        self.started = false;
        self.release_pending = false;
        self.released = false;
        self.release_begin = 0;
        self.release_end = 0;
        self.finished = false;
        self.fade_in = 0.0;
        self.glide_left = 0;
        self.glide_offset = 0.0;
        self.filter.clear_history();
        self.level = note.velocity;
        self.ghost_on = false;
        self.tuning = 0.0;
        self.pan = 0.0;
    }

    fn glide(&mut self, note: VoiceNote) {
        // (the pool is always Poly here: legato is the instrument's, by base note)
        let from = self.pitch();
        self.note = note.note;
        self.key = note.key;
        self.glide_from_pitch(from, 0);
    }

    fn release(&mut self) {
        if !self.released {
            self.release_pending = true;
        }
    }

    fn level(&self) -> f32 {
        self.level
    }

    fn is_finished(&self) -> bool {
        self.finished
    }

    fn kill(&mut self) {
        self.finished = true;
        self.started = false;
        self.release_pending = false;
        self.released = false;
        self.level = 0.0;
    }
}

/// The voice pool as the notes' [`Sounder`]
struct Pool<'a, V: Send>(&'a mut VoicePool<KitVoice<V>>);

impl<V: Send> Sounder for Pool<'_, V> {
    fn on(&mut self, note: VoiceNote) {
        self.0.note_on(note);
    }

    fn glide(&mut self, id: NoteId, from: f32, frames: i32) {
        for (v, _) in self.0.voices_mut() {
            if v.note == id {
                v.glide_from_pitch(from, frames);
            }
        }
    }

    fn off(&mut self, id: NoteId) {
        self.0.note_off(id);
    }

    fn pitch(&mut self, id: NoteId) -> Option<f32> {
        self.0.voices_mut().find(|(v, _)| v.note == id).map(|(v, _)| v.pitch())
    }

    fn retarget(&mut self, id: NoteId, key: u8, frames: i32) {
        for (v, _) in self.0.voices_mut() {
            if v.note == id {
                let pitch = v.pitch();
                v.key = key;
                v.glide_from_pitch(pitch, frames);
            }
        }
    }

    fn release_all(&mut self) {
        self.0.release_all();
    }

    fn kill_all(&mut self) {
        self.0.kill_all();
    }
}

/// The scratch of one piece
struct Scratch {
    left: Box<[f32]>,
    right: Box<[f32]>,
    ghost_left: Box<[f32]>,
    ghost_right: Box<[f32]>,
    frames: Box<[[f32; 2]]>,
    /// The pitch of each sample of the piece while it moves
    freqs: Box<[f32]>,
}

/// Puts a value into the synth or the instrument functions at once
fn apply<S: Synth>(synth: &mut S, kit: &mut Kit, dirty: &mut bool, i: usize, v: f32) {
    if i < S::PARAMS {
        synth.set_param(i, v);
        return;
    }
    let k = i - S::PARAMS;
    kit.params[k] = v;
    if (p::SHAPING..p::GLIDE).contains(&k) {
        *dirty = true;
    }
}

/// A per-note instrument: the plugin's [`Synth`] with the instrument functions around it
pub struct Instrument<S: Synth> {
    synth: S,
    kit: Kit,
    /// Every parameter's value now (the synth's, then the instrument functions'), and its range
    values: Box<[f32]>,
    ranges: Box<[(f32, f32)]>,
    rate: f32,
    sample_rate: u32,
    lfo_waves: [Option<Arc<SampleData>>; 3],
    shaping: SoundShaping,
    settings: SoundShapingSettings,
    dirty: bool,
    glide: Glide,
    bpm: f64,
    /// The tempo the synths were last told ([`Synth::set_tempo`]); 0 before the first piece
    synth_bpm: f64,
    pool: VoicePool<KitVoice<S::Voice>>,
    run: Run,
    scratch: Scratch,
    /// The per-sample factor of the voices' stealing level ([`level_decay`])
    level_decay: f32,
    /// The absolute frame of the event being handled (a parameter's glide begins there)
    event_abs: u64,
    previous_piece: usize,
    /// No piece has played since the start or a reset
    first_piece: bool,
    /// A change that is not a parameter's crossfades from the old synth to the new: the old one plays the copies of
    /// the voices (`ghost`) for `fade_len` frames. `fading` is a spare synth swapped with the old processor's
    fading: S,
    fade_left: u32,
    fade_len: u32,
    /// A fingerprint of the state it was built from: the same state adopted needs no crossfade
    fingerprint: u64,
}

impl<S: Synth> fmt::Debug for Instrument<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Instrument").field("rate", &self.sample_rate).field("voices", &self.pool.active()).finish()
    }
}

impl<S: Synth> Instrument<S> {
    /// The instrument for a complete `state` whose schema is `params` (all of the plugin's parameters: the synth's
    /// `S::PARAMS` first, then the instrument functions'), with `voices` voices. Allocates everything (U31)
    pub fn new(
        synth: S,
        state: &StateView<'_>,
        params: &[ParamSpec],
        spec: &ProcessSpec,
        resources: &ResourceView,
        voices: usize,
    ) -> Result<Self> {
        if params.len() != S::PARAMS + p::COUNT {
            return Err(Error::new("plugin.instrument.params").arg("found", params.len() as i64));
        }
        let kit = Kit::read(state)?;
        let mut values = Vec::with_capacity(params.len());
        for spec in params {
            values.push(state.param_f32(spec.key)?);
        }
        let stepped: Box<[bool]> = params.iter().map(|p| p.scale == Scale::Stepped).collect();
        let ranges: Box<[(f32, f32)]> = params.iter().map(|p| (p.min as f32, p.max as f32)).collect();
        let mut lfo_waves: [Option<Arc<SampleData>>; 3] = [None, None, None];
        for (t, key) in LFO_WAVE_FIELDS.iter().enumerate() {
            if let Some(r) = state.resource(key)? {
                // (a missing wave matters only if the LFO plays it, as the legacy program)
                match resources.audio(r) {
                    Ok(a) if a.frames() > 0 => lfo_waves[t] = Some(a),
                    Ok(_) => {}
                    Err(e) if kit.shaping.lfo_shape[t] == LfoShape::UserDefined => return Err(e),
                    Err(_) => {}
                }
            }
        }
        let rate = spec.sample_rate as f32;
        let mut synth = synth;
        for (i, v) in values.iter().take(S::PARAMS).enumerate() {
            synth.set_param(i, *v);
        }
        let glide = Glide::new(&values, stepped, rate);
        let fade = ((STEAL_FADE_MS / 1000.0) * rate) as u32;
        let pool =
            VoicePool::new(Policy::Poly, voices.max(1), fade, || KitVoice::new(synth.voice(), synth.voice(), rate));
        let fading = synth.clone();
        let settings = kit.shaping_settings(120.0);
        let mut shaping = SoundShaping::new(rate, GRID, 0x5eed_1f05);
        shaping.set(&settings, GRID);
        Ok(Self {
            synth,
            kit,
            values: values.into_boxed_slice(),
            ranges,
            rate,
            sample_rate: spec.sample_rate,
            lfo_waves,
            shaping,
            settings,
            dirty: true,
            glide,
            bpm: 0.0,
            synth_bpm: 0.0,
            pool,
            run: Run::new(),
            scratch: Scratch {
                left: vec![0.0; GRID].into_boxed_slice(),
                right: vec![0.0; GRID].into_boxed_slice(),
                ghost_left: vec![0.0; GRID].into_boxed_slice(),
                ghost_right: vec![0.0; GRID].into_boxed_slice(),
                frames: vec![[0.0; 2]; GRID].into_boxed_slice(),
                freqs: vec![0.0; GRID].into_boxed_slice(),
            },
            level_decay: level_decay(rate),
            event_abs: 0,
            previous_piece: 0,
            first_piece: true,
            fading,
            fade_left: 0,
            fade_len: ((CROSSFADE_MS / 1000.0) * rate) as u32,
            fingerprint: fingerprint(state.value()),
        })
    }

    /// Voices sounding (fading ones included)
    pub fn active_voices(&self) -> usize {
        self.pool.active()
    }

    /// What the notes are played with now
    fn note_cx(&self) -> NoteCx {
        NoteCx { ns: self.kit.notes(), rate: self.rate }
    }

    fn set_param(&mut self, index: u32, value: f32) {
        let i = index as usize;
        let Some(&(lo, hi)) = self.ranges.get(i) else { return };
        if !value.is_finite() {
            return;
        }
        let v = value.clamp(lo, hi);
        self.values[i] = v;
        if let Some(v) = self.glide.set_at(i, v, self.event_abs) {
            self.apply_param(i, v);
        }
    }

    /// Puts a value into the synth or the instrument functions at once
    fn apply_param(&mut self, i: usize, v: f32) {
        apply(&mut self.synth, &mut self.kit, &mut self.dirty, i, v);
    }

    fn sound_off(&mut self) {
        self.run.sound_off(&mut Pool(&mut self.pool));
    }

    fn event(&mut self, kind: EventKind) {
        let cx = self.note_cx();
        let out = &mut Pool(&mut self.pool);
        match kind {
            EventKind::NoteOn { note, channel, key, velocity } => {
                self.run.note_on(&cx, out, note, channel, key.min(127), clean_velocity(velocity));
            }
            EventKind::NoteOff { note, .. } => self.run.note_off(&cx, out, note),
            EventKind::Param { index, value } => self.set_param(index, value),
            EventKind::Midi { bytes } => match bytes[0] & 0xF0 {
                0xE0 => self.run.set_bend(bytes),
                0xB0 => match bytes[1] {
                    64 => self.run.pedal(&cx, out, bytes[2] >= 64),
                    120 => self.run.sound_off(out),
                    123 => self.run.release_all(out),
                    _ => {}
                },
                _ => {}
            },
            EventKind::AllNotesRelease => self.run.release_all(out),
            EventKind::AllSoundOff => self.run.sound_off(out),
            EventKind::NoteExpression { note, expression, value, ramp } => {
                self.run.express(note, expression, value, ramp)
            }
        }
    }

    // ---- playing ----

    /// Lets go the voices whose synth is done (before the events of the piece about to start: a voice that finished
    /// can be taken by a note at once). Done only where a piece starts anew, never where a host block cut one short: the
    /// frame a voice is let go at (and with it what it would still have rung) must not depend on where the blocks end
    fn finish_voices(&mut self) {
        let Self { synth, pool, .. } = self;
        let mut any = false;
        for (v, _) in pool.voices_mut() {
            if v.started && !v.finished && synth.finished(&v.inner) {
                v.finished = true;
                any = true;
            }
        }
        if any {
            pool.advance(0);
        }
    }

    /// Plays every voice for `n` frames into `left`/`right` from `at`
    ///
    /// The pitch (glide, tuning) is a function of the frames elapsed, evaluated for each sample of the piece, so it
    /// moves smoothly and is the same wherever the host cuts its blocks
    fn piece(&mut self, at: usize, n: usize, abs: u64, left: &mut [f32], right: &mut [f32], rng: &mut Rng) {
        let rate = self.rate;
        // The pitch knob and the bend range glide too: read for each sample of the piece, from the line they follow
        let (ip, ib) = (S::PARAMS + p::PITCH, S::PARAMS + p::BEND_RANGE);
        let pitch_moving = self.glide.is_moving(ip) || self.glide.is_moving(ib);
        let (knob, range, bend) = (self.kit.params[p::PITCH], self.kit.params[p::BEND_RANGE], self.run.bend);
        let glide = &self.glide;
        let pitch_at = |i: usize| {
            if pitch_moving {
                let a = abs + i as u64;
                glide.value(ip, a) / 100.0 + bend * glide.value(ib, a)
            } else {
                knob / 100.0 + bend * range
            }
        };
        let desired = (self.synth.release_ms() * rate / 1000.0).ceil() as i32;
        let (fade_left, fade_len) = (self.fade_left, self.fade_len.max(1));
        let Self { synth, pool, shaping, settings, scratch, fading, run, level_decay, .. } = self;
        let level_decay = *level_decay;
        // A synth with envelopes of its own is shaped only when the shaping is in use (see `Synth::OWN_ENVELOPES`)
        let shaped = !S::OWN_ENVELOPES
            || settings.filter_enabled
            || shaping.volume.is_used()
            || shaping.cutoff.is_used()
            || shaping.resonance.is_used();
        for (v, gain) in pool.voices_mut() {
            if v.finished {
                continue;
            }
            // The note expressions of its base, while it has one (a released note keeps the last ones)
            let mut pan_ramp = ExpressionRamp { value: v.pan, target: v.pan, ..ExpressionRamp::default() };
            let mut tuning_ramp = ExpressionRamp { value: v.tuning, target: v.tuning, ..ExpressionRamp::default() };
            if let Some(base) = run.sounding.iter().find(|s| s.id == v.note).map(|s| s.base)
                && let Some(b) = run.bases.iter().find(|b| b.id == base)
            {
                tuning_ramp = b.tuning;
                pan_ramp = b.pan;
            }
            let mut releasing = false;
            if v.release_pending && !v.released {
                v.released = true;
                v.release_pending = false;
                v.release_begin = v.frame;
                let frames =
                    if shaped { shaping.release_frames(desired, false).max(desired).max(1) } else { desired.max(1) };
                v.release_end = v.release_begin.saturating_add(frames);
                releasing = true;
            }
            let m = if v.released { n.min((v.release_end - v.frame).max(0) as usize) } else { n };
            if m == 0 {
                v.finished = true;
                continue;
            }
            // The glide's offset `i` frames into the piece: linear in the frames left, 0 at its end
            let (glide_left, glide_from, glide_frames) = (v.glide_left, v.glide_from, v.glide_frames);
            let glide_at = |i: usize| {
                if glide_left > i as i32 {
                    glide_from * (glide_left - i as i32) as f32 / glide_frames as f32
                } else {
                    0.0
                }
            };
            v.glide_left = glide_left.saturating_sub(n as i32).max(0);
            let moving = glide_left > 0 || tuning_ramp.left > 0 || pitch_moving;
            let key = f32::from(v.key) - 69.0;
            let freq_at =
                |i: usize| 440.0 * libm::exp2f((key + glide_at(i) + pitch_at(i) + tuning_ramp.at(i as u32)) / 12.0);
            let freq = freq_at(0);
            if moving {
                for (i, f) in scratch.freqs[..m].iter_mut().enumerate() {
                    *f = freq_at(i);
                }
            }
            v.glide_offset = glide_at(n);
            v.tuning = tuning_ramp.at(n as u32);
            if !v.started {
                v.started = true;
                synth.start(&mut v.inner, &NoteStart { key: v.key, velocity: v.velocity, freq }, rng);
            }
            if releasing {
                synth.release(&mut v.inner);
                if v.ghost_on {
                    fading.release(&mut v.ghost);
                }
            }
            let (l, r) = (&mut scratch.left[..m], &mut scratch.right[..m]);
            l.fill(0.0);
            r.fill(0.0);
            if moving {
                synth.render_pitched(&mut v.inner, &scratch.freqs[..m], l, r);
            } else {
                synth.render(&mut v.inner, freq, l, r);
            }
            if v.ghost_on && fade_left > 0 {
                let (gl, gr) = (&mut scratch.ghost_left[..m], &mut scratch.ghost_right[..m]);
                gl.fill(0.0);
                gr.fill(0.0);
                if moving {
                    fading.render_pitched(&mut v.ghost, &scratch.freqs[..m], gl, gr);
                } else {
                    fading.render(&mut v.ghost, freq, gl, gr);
                }
                for i in 0..m {
                    let x = (1.0 - fade_left.saturating_sub(i as u32) as f32 / fade_len as f32).clamp(0.0, 1.0);
                    l[i] = gl[i] + (l[i] - gl[i]) * x;
                    r[i] = gr[i] + (r[i] - gr[i]) * x;
                }
            }
            let buf = &mut scratch.frames[..m];
            for (i, f) in buf.iter_mut().enumerate() {
                *f = [l[i], r[i]];
            }
            fade_in(v, buf, rate);
            if S::RELEASE_FADE && v.released && desired > 0 {
                for (i, f) in buf.iter_mut().enumerate() {
                    let left_frames = v.release_end - (v.frame + i as i32);
                    if left_frames <= desired {
                        let fac = left_frames as f32 / desired as f32;
                        f[0] *= fac;
                        f[1] *= fac;
                    }
                }
            }
            let release_begin = if v.released { v.release_begin } else { i32::MAX };
            if shaped {
                shaping.process(buf, &mut v.filter, NotePosition { frame: v.frame, release_begin }, settings);
            }
            let velocity = if S::VELOCITY_IS_LEVEL { v.velocity } else { 1.0 };
            // (the level the pool steals by: a peak that decays sample by sample, so it is the same wherever the
            // host cuts its blocks; a maximum over each piece would depend on the pieces)
            let mut level = v.level;
            let decay = level_decay;
            let panned = pan_ramp.value != 0.0 || pan_ramp.target != 0.0;
            for (i, f) in buf.iter().enumerate() {
                let g = velocity * gain.at(i);
                let (mut a, mut b) = (f[0] * g, f[1] * g);
                if panned {
                    let p = pan_ramp.at(i as u32);
                    a *= if p > 0.0 { 1.0 - p } else { 1.0 };
                    b *= if p < 0.0 { 1.0 + p } else { 1.0 };
                }
                left[at + i] += a;
                right[at + i] += b;
                level = (level * decay).max(a.abs()).max(b.abs());
            }
            v.level = level;
            v.pan = pan_ramp.at(m as u32);
            v.frame = v.frame.saturating_add(m as i32);
            // (a synth that is done is noticed at the start of the next piece that starts at an event or on the
            // grid, see `Instrument::finish_voices`: its voice is let go at the same frame for any block size)
            if v.released && v.frame >= v.release_end {
                v.finished = true;
            }
        }
        for b in &mut self.run.bases {
            b.tuning.advance(n as u32);
            b.pan.advance(n as u32);
        }
        self.pool.advance(n);
        self.run.frame += n as u64;
        self.fade_left = self.fade_left.saturating_sub(n as u32);
    }
}

/// The legacy `Instrument::applyFadeIn`: at most 85 frames at 44.1 kHz (about 2 ms), shorter the more often the note
/// crosses zero (counted per 128 frames at 44.1 kHz). The legacy counted the crossings of each piece it was handed, so
/// the fade depended on where the pieces were cut; here they are counted from the note's first frame on, sample by
/// sample, over at least [`GRID`] frames, and the length follows the count: the same for any cut
fn fade_in<V>(v: &mut KitVoice<V>, buf: &mut [[f32; 2]], rate: f32) {
    let rate_factor = rate / 44100.0;
    let max_length = 85.0 * rate_factor;
    let block = 128.0 * rate_factor;
    let pi = std::f32::consts::PI;
    for (f, frame) in buf.iter_mut().enumerate() {
        let t = v.frame + f as i32;
        if t == 0 {
            v.fade_in = max_length;
            v.fade_crossings = [0; 2];
        } else if v.fade_in <= 0.0 {
            return;
        }
        let mut most = 0;
        for ch in 0..2 {
            let (a, b) = (v.fade_last[ch], frame[ch]);
            if t > 0 && ((a <= 0.0 && b > 0.0) || (a >= 0.0 && b < 0.0)) {
                v.fade_crossings[ch] += 1;
            }
            most = most.max(v.fade_crossings[ch]);
            v.fade_last[ch] = b;
        }
        let seen = ((t + 1) as f32).max(GRID as f32);
        let length = (max_length / (most as f32 / (seen / block) + 1.0)).trunc();
        if t as f32 >= length {
            v.fade_in = 0.0;
            return;
        }
        v.fade_in = length;
        let g = 0.5 - 0.5 * libm::cosf(pi * t as f32 / length);
        frame[0] *= g;
        frame[1] *= g;
    }
}

impl<S: Synth> Processor for Instrument<S> {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let frames = cx.frames;
        let events: &[Event] = cx.events;
        let transport = cx.transport;
        let rng = &mut *cx.rng;
        let outputs = cx.buffers.outputs();
        if outputs == 0 {
            for e in events {
                self.event_abs = transport.frame + u64::from(e.offset);
                self.event(e.kind);
            }
            return;
        }
        let (_, mut outs, _) = cx.buffers.split();
        let (left, right): (&mut [f32], &mut [f32]) = if outputs >= 2 {
            outs.pair_mut(0, 1)
        } else {
            // (a mono output: both sides summed into it below)
            let l = outs.get_mut(0);
            (l, &mut [])
        };
        let mono = outputs < 2;
        let mut e = 0;
        let mut at = 0;
        let grid_origin = transport.frame;
        while at < frames {
            // A piece starts here at an event or on the grid, or goes on from the one a block's end cut short
            let abs = grid_origin + at as u64;
            if at > 0
                || self.first_piece
                || (e < events.len() && events[e].offset as usize <= at)
                || abs % self.glide.cut() as u64 == 0
            {
                self.finish_voices();
            }
            let first_event = e;
            while e < events.len() && (events[e].offset as usize) <= at {
                self.event_abs = grid_origin + u64::from(events[e].offset);
                self.event(events[e].kind);
                e += 1;
            }
            let mut end = frames;
            if e < events.len() {
                end = end.min(events[e].offset as usize);
            }
            // (while a parameter glides, pieces are cut on the finer grid, and every boundary moves it a step)
            let abs = grid_origin + at as u64;
            // (a piece starts anew at an event or on the grid in use; at the start of a block it may only go on)
            let fresh = self.first_piece || e > first_event || self.glide.piece_len(abs) == self.glide.cut();
            self.first_piece = false;
            let Self { glide, synth, kit, dirty, .. } = self;
            glide.tick(abs, |i, v| apply(synth, kit, dirty, i, v));
            let grid = self.glide.piece_len(abs);
            end = end.min(at + grid);
            let n = end.saturating_sub(at).max(1).min(frames - at);
            self.lfos(n, at, fresh, transport);
            if mono {
                // Render into the scratch of a second side: the left output gets the average
                let mut tmp_l = [0.0f32; GRID];
                let mut tmp_r = [0.0f32; GRID];
                self.piece(0, n, abs, &mut tmp_l, &mut tmp_r, rng);
                for i in 0..n {
                    left[at + i] += 0.5 * (tmp_l[i] + tmp_r[i]);
                }
            } else {
                self.piece(at, n, abs, left, right, rng);
            }
            at += n;
            self.glide.start();
        }
        for ev in &events[e..] {
            self.event_abs = grid_origin + u64::from(ev.offset);
            self.event(ev.kind);
        }
        if let Some(writer) = cx.display.as_mut() {
            writer.write(|frame| self.synth.display(frame));
        }
    }

    fn reset(&mut self) {
        self.sound_off();
        for env in [&mut self.shaping.volume, &mut self.shaping.cutoff, &mut self.shaping.resonance] {
            env.reset_lfo(None, GRID);
        }
        let Self { glide, synth, kit, dirty, .. } = self;
        glide.settle(|i, v| apply(synth, kit, dirty, i, v));
        self.dirty = true;
        self.previous_piece = 0;
        self.first_piece = true;
    }

    /// Takes over the voices, the notes, the LFOs and the current parameter values of the processor it replaces, when
    /// that is the same instrument at the same rate (R18)
    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.sample_rate != self.sample_rate
            || old.values.len() != self.values.len()
            || !self.synth.can_adopt(&old.synth)
            || (old.fingerprint != self.fingerprint && !old.synth.copies_voices())
        {
            return Adopted::No;
        }
        std::mem::swap(&mut self.pool, &mut old.pool);
        std::mem::swap(&mut self.run, &mut old.run);
        std::mem::swap(&mut self.shaping, &mut old.shaping);
        self.previous_piece = old.previous_piece;
        self.first_piece = old.first_piece;
        self.bpm = old.bpm;
        // The values the old one heard last (automation and gestures since the tree was read)
        for i in 0..self.values.len() {
            let v = old.values[i];
            self.set_param(i as u32, v);
        }
        // A glide under way goes on from where it is
        let Self { glide, synth, kit, dirty, .. } = self;
        glide.adopt(&old.glide, |i, v| apply(synth, kit, dirty, i, v));
        self.synth.adopt(&mut old.synth);
        if old.fingerprint != self.fingerprint {
            // The old synth plays copies of the voices while the new one fades in
            std::mem::swap(&mut self.fading, &mut old.synth);
            for (v, _) in self.pool.voices_mut() {
                v.ghost_on = v.started && !v.finished;
                if v.ghost_on {
                    v.ghost.clone_from(&v.inner);
                }
            }
            self.fade_left = self.fade_len;
        }
        // A change between poly, mono and legato: the notes go on sounding; in mono and legato the last base held is
        // the one that sounds from now on (the others end at their note-off)
        if old.kit.mode != self.kit.mode {
            self.run.mode_changed(self.kit.mode);
        }
        self.dirty = true;
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// A velocity inside 0 to 1 (`f32::clamp` hands NaN on: a NaN velocity is silence)
pub(crate) fn clean_velocity(velocity: f32) -> f32 {
    if velocity.is_finite() { velocity.clamp(0.0, 1.0) } else { 0.0 }
}

#[cfg(test)]
mod velocity_tests {
    use super::clean_velocity;

    #[test]
    fn a_velocity_is_always_a_number_in_range() {
        assert_eq!(clean_velocity(f32::NAN), 0.0);
        assert_eq!(clean_velocity(f32::INFINITY), 0.0);
        assert_eq!(clean_velocity(7.0), 1.0);
        assert_eq!(clean_velocity(-1.0), 0.0);
        assert_eq!(clean_velocity(0.5), 0.5);
    }
}
