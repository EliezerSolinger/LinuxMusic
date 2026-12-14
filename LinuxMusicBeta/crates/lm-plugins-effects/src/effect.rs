//! What every effect plugin shares (the legacy effects, ported to `lm-dsp`): the processor around a stereo algorithm.
//!
//! An effect works in place on its channel's channels ([`BuildContext::channels`]): one copy of the algorithm for
//! each pair. A mono channel (a last odd channel) is one signal in and one out: its copy is fed that signal on both
//! sides, its knobs that only set the two sides apart stay at rest ([`Effect::MONO_REST`]: a pan, a spread, a
//! stereo phase), and what comes out is the two sides' mean (the signal itself where the algorithm treats the sides
//! alike; the fold of an algorithm whose sides always differ, such as a reverb's). The block is cut into pieces on
//! a grid of [`GRID`] samples of the engine's frame count, and, unless the effect asks otherwise
//! ([`Effect::CUT_AT_EVENTS`]), at every event: each parameter change takes effect where it falls, and the pieces —
//! so the audio — are the same for any block size that is a multiple of the grid (V3). An effect that ramps a knob
//! does so over the piece in which the knob changed.
//!
//! An effect can have a **key** (sidechain) input: it declares [`Effect::SIDECHAIN`] and the descriptor's ports
//! [`sidechain_ports`] (one stereo port, `"sidechain"`, the key the GUI's sidechain menus send to). Each piece then
//! reaches [`Effect::process_keyed`] with the key's frames, the same frames, at the same place, as the signal's:
//! `Some` when a send is routed to the port (even a silent one), `None` when nothing is, and the effect then works
//! from its own signal, as Calf's "sidechain off" does. Every pair of channels gets the same stereo key (a mono
//! channel's key is read the same way, both sides).
//!
//! An effect can have **extra outputs** (a crossover's bands): it declares [`Effect::EXTRA_OUTPUTS`] and the
//! descriptor's ports [`split_ports`] (one stereo port per output, `"band1"`, `"band2"`...). The channel's chain goes
//! on from the effect's main output, which is what the algorithm leaves in the frames it is given; the extra outputs
//! are written by [`Effect::process_split`] into the frames it is given for each, and each can be routed to another
//! channel (a send of the channel that holds the insert, taken from the port: `source`/`sourcePort`). The extra
//! outputs are the first pair's: a channel wider than two channels runs one copy per pair, but only the first pair's
//! copy has outputs to give.
//!
//! An effect can follow the **notes** of the track that plays into its channel ([`Effect::MIDI`], and the descriptor's
//! ports [`midi_ports`]): every MIDI track one of whose outputs goes to the channel that holds the insert (the tracks
//! the insert hears, not the ones further up the chain) plays into it as it plays into its instrument, the notes reaching [`Effect::note_on`] and
//! [`Effect::note_off`] at their sample (the piece is cut there), every pair getting the same notes. The track's note
//! effects do not apply to it (they are the instrument's chain).
//!
//! A rebuilt effect adopts its predecessor's sound ([`Effect::adopt`]): delay lines, filter memories, envelopes go
//! on where they were, with the new settings.

use std::any::Any;

use lm_base::Result;
use lm_dsp::small_effects::Ramp;
use lm_render::{Adopted, EventKind, PluginRequest, ProcessContext, Processor};
use lm_state::{NodeSchema, Scale, Value};

use lm_plugin::instrument::GRID;
use lm_plugin::{BuildContext, Ports, StateView};

/// Where the music is at the start of a piece: what an effect that follows the host's tempo needs (rule U37). A copy,
/// made without allocating, handed over before each piece is processed
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    /// The tempo, beats (quarter notes) per minute
    pub bpm: f64,
    /// The tick at the start of the piece, with the fraction the piece's offset adds (the grid's pieces start between
    /// the block's ticks)
    pub tick: f64,
    /// Ticks in a quarter note
    pub ppq: u32,
    /// Whether the transport is playing (stopped: the tick does not move)
    pub playing: bool,
    pub sample_rate: u32,
}

impl Default for Transport {
    fn default() -> Self {
        Self { bpm: 120.0, tick: 0.0, ppq: 960, playing: false, sample_rate: 48_000 }
    }
}

/// A stereo effect algorithm with its settings
pub trait Effect: Send + 'static {
    /// Whether a parameter change cuts the piece where it falls (`true`), or waits for the next grid point (an
    /// algorithm that must always run whole grid pieces, such as one whose period is the grid)
    const CUT_AT_EVENTS: bool = true;

    /// Whether the effect has a key (sidechain) input: it must then declare [`sidechain_ports`] as its descriptor's
    /// ports (the compiler and the GUI see the port there), and it gets the key in [`Effect::process_keyed`]
    const SIDECHAIN: bool = false;

    /// How many extra stereo outputs the effect has (a crossover's bands): it must then declare [`split_ports`] as its
    /// descriptor's ports (as many ports as this), and gets the outputs in [`Effect::process_split`]. At most
    /// [`MAX_EXTRA_OUTPUTS`]
    const EXTRA_OUTPUTS: usize = 0;

    /// Whether the effect follows the notes of the track that plays into its channel: it must then declare
    /// [`midi_ports`] (or its own ports with a [`lm_plugin::Port::midi`]), and gets the notes in [`Effect::note_on`] and
    /// [`Effect::note_off`]
    const MIDI: bool = false;

    /// The parameters that only set the two sides apart, each with the value at which it does nothing: on a mono
    /// channel they stay there, whatever the state and the events say
    const MONO_REST: &'static [(usize, f32)] = &[];

    /// Parameter `index` (its place in the schema's `params`) takes `value`, in its own unit
    fn set_param(&mut self, index: usize, value: f32);

    /// The transport at the start of the piece about to be processed, called before each [`Effect::process`]. Most
    /// effects do not follow the tempo and keep this default
    fn transport(&mut self, _t: &Transport) {}

    /// Processes a piece of up to [`GRID`] frames in place. Never allocates, locks or blocks
    fn process(&mut self, frames: &mut [[f32; 2]]);

    /// [`Effect::process`] with the key's frames (as many as `frames`, the same stretch of time): `Some` when
    /// something is routed to the sidechain port, `None` when not (then the effect uses its own signal as the key).
    /// Only an effect with [`Effect::SIDECHAIN`] is called with `Some`; the default ignores the key. Never allocates
    /// The frames until a boundary of the unit's own (a block of its own count of frames) that a piece must end at,
    /// so that the next starts on it whatever the host's blocks and the events cut: `usize::MAX` for none
    fn next_cut(&self) -> usize {
        usize::MAX
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], _key: Option<&[[f32; 2]]>) {
        self.process(frames);
    }

    /// [`Effect::process`] for an effect with [`Effect::EXTRA_OUTPUTS`]: `frames` is the main output (the effect works
    /// in place on it, as in `process`) and `outs` are the extra outputs, `EXTRA_OUTPUTS` of them, zeroed, each with room
    /// for `GRID` frames of which the first `frames.len()` are the piece. The default leaves the extras silent. Never
    /// allocates
    fn process_split(&mut self, frames: &mut [[f32; 2]], _outs: &mut [[[f32; 2]; GRID]]) {
        self.process(frames);
    }

    /// A note starts on the track that plays into the channel (only an effect with [`Effect::MIDI`] hears it).
    /// `velocity` is 0 to 1; `key` 0 to 127
    fn note_on(&mut self, _channel: u8, _key: u8, _velocity: f32) {}

    /// The note on `key` ends
    fn note_off(&mut self, _channel: u8, _key: u8, _velocity: f32) {}

    /// Every sounding note goes to its release (stop, locate, a loop wrap): what the effect does for a note-off of the
    /// note it follows
    fn notes_released(&mut self) {}

    /// Forgets the sound (delay lines, filter memories, envelopes): the panic command
    fn reset(&mut self);

    /// Takes over the sound of the effect it replaces (same plugin), keeping its own settings; `false` when it cannot
    /// (the old one then plays its tail elsewhere, U32)
    fn adopt(&mut self, old: &mut Self) -> bool;

    /// Latency in samples
    fn latency(&self) -> u32 {
        0
    }

    /// Fills the plugin window's live frame (its [`lm_plugin::DisplaySpec`]'s bytes, all of them) with what was
    /// measured since the last frame, and starts measuring again. Called once per block, on the first pair, when the
    /// window is open
    fn display(&mut self, frame: &mut [u8]) {
        frame.fill(0);
    }
}

/// Writes @p values into a display frame as little-endian `f32`s, from the start (the rest of the frame is zeroed)
pub fn put_f32s(frame: &mut [u8], values: &[f32]) {
    frame.fill(0);
    for (chunk, v) in frame.as_chunks_mut::<4>().0.iter_mut().zip(values) {
        chunk.copy_from_slice(&v.to_le_bytes());
    }
}

/// The peak of each side of @p frames, raised into @p peaks
pub fn raise_peaks(peaks: &mut [f32; 2], frames: &[[f32; 2]]) {
    for f in frames {
        peaks[0] = peaks[0].max(f[0].abs());
        peaks[1] = peaks[1].max(f[1].abs());
    }
}

/// The steps of a default glide (20 ms) at `rate`
fn glide_steps(rate: u32) -> u16 {
    ((GLIDE_S * f64::from(rate) / STEP as f64).round() as u32).clamp(1, u32::from(u16::MAX)) as u16
}

/// The most events kept waiting for the next grid cell (more than that are applied at once)
const PENDING: usize = 1024;

/// A glide moves in steps of this many frames (the pieces are cut at them while a knob glides): small enough for
/// the staircase to be inaudible, and it divides the grid
const STEP: usize = 4;
/// The length of a knob's glide, in seconds
const GLIDE_S: f64 = 0.020;

thread_local! {
    /// The wrapper is processing (outside it an effect driven by hand has no time line: its knobs do not glide)
    static IN_WRAPPER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The glide step (engine frame count over [`STEP`]) of the piece being processed, and of the last one
    static ABS_STEP: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    /// The step by which the glides started since the wrapper last looked are over
    static GLIDE_END: std::cell::Cell<i64> = const { std::cell::Cell::new(i64::MIN) };
    /// The steps of a default glide at the rate being processed
    static GLIDE_STEPS: std::cell::Cell<u16> = const { std::cell::Cell::new(240) };
    /// Whether the piece being processed ends a glide step; true outside the wrapper
    static ENDS_STEP: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// The piece being processed is in a cell cut at the glide's steps (see [`unit_offset`])
    static STEP_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the piece being processed ends a grid cell (see [`Knobs::settle`]); true outside the wrapper
    static ENDS_CELL: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Whether the piece being processed starts a grid cell (see [`starts_cell`]); true outside the wrapper
    static STARTS_CELL: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// How far into its grid cell the piece being processed starts (see [`cell_offset`]); 0 outside the wrapper
    static CELL_OFFSET: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many frames into its grid cell the piece being processed starts (0 for a piece that starts a cell, and outside
/// the wrapper). A position within the cell (a phase counted from the cell's start) is this plus the frame's index in
/// the piece.
pub fn cell_offset() -> usize {
    CELL_OFFSET.with(std::cell::Cell::get)
}

/// Whether the piece being processed starts a grid cell (a cell of [`GRID`] frames of the engine's frame count). What
/// an effect works out once per piece (a control rate: filter bands from an LFO, a coefficient from a knob) must be
/// worked out only when this is true, and kept for the pieces that go on with the cell: the host cuts its blocks
/// where it likes, and a decision taken at the start of every piece would depend on where. True outside the wrapper
/// (an effect driven by hand: every call is a cell).
pub fn starts_cell() -> bool {
    STARTS_CELL.with(std::cell::Cell::get)
}

/// Whether the piece being processed starts a glide step (a few frames of the engine's frame count: [`STEP`]). While
/// a knob glides, what an effect works out once per piece from it (coefficients) is worked out when this is true,
/// and kept for the pieces that go on with the step: a host's block may end inside a step. True outside the wrapper.
pub fn starts_step() -> bool {
    !IN_WRAPPER.with(std::cell::Cell::get) || cell_offset() % STEP == 0
}

/// The pieces of a cell in which a knob glides are cut at the glide's steps ([`STEP`] frames); the other cells are
/// cut at the grid. What an effect advances once per piece (a phase) is advanced by the unit of the cells it is in:
/// these tell the unit's length, the piece's place in it and whether the piece ends it, as `cell_offset`, `ends_cell`
/// and `cell_frames` do for the grid cell.
pub fn unit_len() -> usize {
    if STEP_MODE.with(std::cell::Cell::get) { STEP } else { GRID }
}

/// How many frames into its unit (see [`unit_len`]) the piece starts
pub fn unit_offset() -> usize {
    cell_offset() % unit_len()
}

/// Whether the piece ends its unit
pub fn ends_unit() -> bool {
    if STEP_MODE.with(std::cell::Cell::get) { ENDS_STEP.with(std::cell::Cell::get) } else { ends_cell() }
}

/// The frames the piece's unit has: `n` when the piece is the whole of it (or no wrapper drives the effect), else
/// the unit's length
pub fn unit_frames(n: usize) -> usize {
    if !IN_WRAPPER.with(std::cell::Cell::get) || (unit_offset() == 0 && ends_unit()) { n } else { unit_len() }
}

/// A ramp's value in the middle of its glide step (the ramp itself when it holds)
pub fn mid(r: Ramp) -> f32 {
    if r.from == r.to { r.to } else { r.from + (r.to - r.from) * 0.5 }
}

/// Whether the piece being processed ends a grid cell: what an effect advances once per piece (a phase by the
/// piece's frames, a beat counter) is advanced when this is true, by [`cell_frames`], and not in every piece
pub fn ends_cell() -> bool {
    ENDS_CELL.with(std::cell::Cell::get)
}

/// The frames the piece's cell has: `n` (the piece's own) when the piece is the whole cell, or when no wrapper drives
/// the effect (every call is a cell), else [`GRID`]. A control that moves by the frames of its cell (a glide's share,
/// a phase advance) moves by this, once, at the cell's start or end, so it does not depend on how the host cut its
/// blocks.
pub fn cell_frames(n: usize) -> usize {
    if starts_cell() && ends_cell() { n } else { GRID }
}

/// The most extra outputs an effect can have
pub const MAX_EXTRA_OUTPUTS: usize = 8;

/// The processor of an effect: one algorithm per pair of channels
pub struct EffectProcessor<E: Effect> {
    pairs: Vec<E>,
    channels: usize,
    /// The latency the host knows (read at the build, or asked for again since)
    latency: u32,
    piece: [[f32; 2]; GRID],
    /// The key's frames of the piece
    key: [[f32; 2]; GRID],
    /// The extra outputs' frames of the piece (the first `E::EXTRA_OUTPUTS` are used)
    extra: Vec<[[f32; 2]; GRID]>,
    /// Parameter events that fell in a grid cell the host's block ended in: they take effect at the next cell's start
    /// (the absolute frame they fell on, the event), so where the host cuts its blocks never moves them
    pending: Vec<(u64, EventKind)>,
    /// The step the knobs' glides are over by: until then the pieces are cut at the glide's steps
    glide_until: i64,
    /// The glide's default length in steps at this rate
    steps: u16,
    /// The glide step after the last frame this instance processed (its own time line: an adopting instance
    /// starts the glides from it, never from what another instance left in the thread's state)
    last_step: i64,
}

impl<E: Effect> std::fmt::Debug for EffectProcessor<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EffectProcessor").field("channels", &self.channels).finish_non_exhaustive()
    }
}

impl<E: Effect> EffectProcessor<E> {
    /// Builds one algorithm per pair of the channel's channels with `make` (in the build, never on the audio thread)
    pub fn build(cx: &BuildContext<'_>, mut make: impl FnMut() -> Result<E>) -> Result<Box<dyn Processor>> {
        let channels = usize::from(cx.channels).max(1);
        let mut pairs = (0..channels.div_ceil(2)).map(|_| make()).collect::<Result<Vec<E>>>()?;
        if channels % 2 == 1
            && let Some(mono) = pairs.last_mut()
        {
            for (index, rest) in E::MONO_REST {
                mono.set_param(*index, *rest);
            }
            // (a silent piece, so that the knobs that ramp start at rest, not on their way there)
            if !E::MONO_REST.is_empty() {
                mono.process(&mut [[0.0; 2]; GRID]);
                mono.reset();
            }
        }
        let latency = pairs[0].latency();
        assert!(E::EXTRA_OUTPUTS <= MAX_EXTRA_OUTPUTS, "an effect has at most {MAX_EXTRA_OUTPUTS} extra outputs");
        Ok(Box::new(Self {
            pairs,
            channels,
            latency,
            piece: [[0.0; 2]; GRID],
            key: [[0.0; 2]; GRID],
            extra: vec![[[0.0; 2]; GRID]; E::EXTRA_OUTPUTS],
            pending: Vec::with_capacity(PENDING),
            glide_until: i64::MIN,
            steps: glide_steps(cx.spec.sample_rate),
            last_step: 0,
        }))
    }

    /// The algorithm of the first pair (tests)
    pub fn first(&self) -> &E {
        &self.pairs[0]
    }

    fn run_piece(&mut self, cx: &mut ProcessContext<'_>, at: usize, n: usize) {
        let channels = self.channels;
        let tp = cx.transport;
        let ticks_per_sample = tp.bpm * f64::from(tp.ppq) / (60.0 * f64::from(tp.sample_rate.max(1)));
        let transport = Transport {
            bpm: tp.bpm,
            tick: tp.tick as f64 + if tp.playing { at as f64 * ticks_per_sample } else { 0.0 },
            ppq: tp.ppq,
            playing: tp.playing,
            sample_rate: tp.sample_rate,
        };
        // The key of the piece, when the effect has one and a send is routed to it (a mono key feeds both sides)
        let keyed = E::SIDECHAIN && cx.buffers.sidechain_fed();
        if keyed {
            let key = &mut self.key[..n];
            let side = cx.buffers.sidechains();
            for s in 0..2 {
                let from = cx.buffers.sidechain(s.min(side - 1)).map_or(&[][..], |c| &c[at..at + n]);
                for (frame, x) in key.iter_mut().zip(from) {
                    frame[s] = *x;
                }
            }
        }
        // On a node that is not in place (an effect with extra outputs) the signal is in the inputs and the outputs
        // start silent; in place, the outputs hold the signal
        let in_place = cx.buffers.is_in_place();
        let extras_there = cx.buffers.outputs() >= channels + 2 * E::EXTRA_OUTPUTS;
        for (p, fx) in self.pairs.iter_mut().enumerate() {
            fx.transport(&transport);
            let (l, r) = (2 * p, (2 * p + 1).min(channels - 1));
            let piece = &mut self.piece[..n];
            for (side, ch) in [(0, l), (1, r)] {
                let from = if in_place { &cx.buffers.in_out(ch)[at..at + n] } else { &cx.buffers.input(ch)[at..at + n] };
                for (frame, x) in piece.iter_mut().zip(from) {
                    // A sample that is not a number (or is infinite) is silence: it never reaches the effect's memories
                    frame[side] = if x.is_finite() { *x } else { 0.0 };
                }
            }
            if E::EXTRA_OUTPUTS > 0 {
                for out in &mut self.extra {
                    out[..n].fill([0.0; 2]);
                }
                fx.process_split(piece, &mut self.extra);
            } else {
                fx.process_keyed(piece, keyed.then(|| &self.key[..n]));
            }
            if r == l {
                // a mono channel: one signal out, the mean of the sides
                let left = &mut cx.buffers.in_out(l)[at..at + n];
                for (x, frame) in left.iter_mut().zip(piece.iter()) {
                    *x = 0.5 * (frame[0] + frame[1]);
                }
            } else {
                let left = &mut cx.buffers.in_out(l)[at..at + n];
                for (x, frame) in left.iter_mut().zip(piece.iter()) {
                    *x = frame[0];
                }
                let right = &mut cx.buffers.in_out(r)[at..at + n];
                for (x, frame) in right.iter_mut().zip(piece.iter()) {
                    *x = frame[1];
                }
            }
            // The extra outputs: the first pair's, after the channel's own, a stereo pair each
            if E::EXTRA_OUTPUTS > 0 && p == 0 && extras_there {
                for (k, out) in self.extra.iter().enumerate() {
                    for side in 0..2 {
                        let to = &mut cx.buffers.output(channels + 2 * k + side)[at..at + n];
                        for (x, frame) in to.iter_mut().zip(&out[..n]) {
                            *x = frame[side];
                        }
                    }
                }
            }
        }
    }

    fn event(&mut self, kind: EventKind) {
        match kind {
            EventKind::Param { index, value } => {
                // A NaN would stay in the feedback paths and filter memories until the next reset
                if !value.is_finite() {
                    return;
                }
                let mono = (self.channels % 2 == 1).then(|| self.pairs.len() - 1);
                for (p, fx) in self.pairs.iter_mut().enumerate() {
                    // (a mono channel's copy keeps what sets the sides apart at rest)
                    if mono == Some(p) && E::MONO_REST.iter().any(|(i, _)| *i == index as usize) {
                        continue;
                    }
                    fx.set_param(index as usize, value);
                }
            }
            EventKind::AllSoundOff => {
                for fx in &mut self.pairs {
                    fx.reset();
                }
            }
            EventKind::NoteOn { channel, key, velocity, .. } if E::MIDI => {
                for fx in &mut self.pairs {
                    fx.note_on(channel, key, velocity);
                }
            }
            EventKind::NoteOff { channel, key, velocity, .. } if E::MIDI => {
                for fx in &mut self.pairs {
                    fx.note_off(channel, key, velocity);
                }
            }
            EventKind::AllNotesRelease if E::MIDI => {
                for fx in &mut self.pairs {
                    fx.notes_released();
                }
            }
            _ => {}
        }
    }
}

impl<E: Effect> Processor for EffectProcessor<E> {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let frames = cx.frames;
        let events = cx.events;
        let origin = cx.transport.frame;
        let mut e = 0;
        let mut at = 0;
        GLIDE_STEPS.with(|c| c.set(self.steps));
        IN_WRAPPER.with(|c| c.set(true));
        while at < frames {
            let abs = origin + at as u64;
            ABS_STEP.with(|c| c.set((abs / STEP as u64) as i64));
            let cell_start = abs % GRID as u64 == 0;
            if E::CUT_AT_EVENTS {
                while e < events.len() && (events[e].offset as usize) <= at {
                    self.event(events[e].kind);
                    e += 1;
                }
            } else if cell_start {
                // The events due: only at a cell's start, whichever way the host cut its blocks
                if !self.pending.is_empty() {
                    let mut pending = std::mem::take(&mut self.pending);
                    for (_, kind) in pending.drain(..) {
                        self.event(kind);
                    }
                    self.pending = pending;
                }
                while e < events.len() && (events[e].offset as usize) <= at {
                    self.event(events[e].kind);
                    e += 1;
                }
            }
            // (while a knob glides, the pieces are cut at the glide's steps: the glide is smooth to a few frames)
            let ended = GLIDE_END.with(|c| c.replace(i64::MIN));
            // (a glide is over at a cell's end: the cells it is in are cut at its steps from their start)
            let cells = (GRID / STEP) as i64;
            self.glide_until = self.glide_until.max((ended + cells - 1).div_euclid(cells) * cells);
            let step_mode = ((abs / STEP as u64) as i64) < self.glide_until;
            let unit = if step_mode { STEP } else { GRID };
            let grid = unit - (abs % unit as u64) as usize;
            let mut end = (at + grid).min(frames);
            if E::CUT_AT_EVENTS && e < events.len() {
                end = end.min(events[e].offset as usize).max(at + 1);
            }
            let cut = self.pairs.iter().map(E::next_cut).min().unwrap_or(usize::MAX);
            end = end.min(at.saturating_add(cut.max(1)));
            ENDS_CELL.with(|c| c.set((abs + (end - at) as u64) % GRID as u64 == 0));
            ENDS_STEP.with(|c| c.set((abs + (end - at) as u64) % STEP as u64 == 0));
            STEP_MODE.with(|c| c.set(step_mode));
            STARTS_CELL.with(|c| c.set(cell_start));
            lm_dsp::small_effects::set_ramp_window((abs % STEP as u64) as usize, STEP);
            CELL_OFFSET.with(|c| c.set((abs % GRID as u64) as usize));
            self.run_piece(cx, at, end - at);
            lm_dsp::small_effects::set_ramp_window(0, 0);
            ENDS_STEP.with(|c| c.set(true));
            STEP_MODE.with(|c| c.set(false));
            ENDS_CELL.with(|c| c.set(true));
            STARTS_CELL.with(|c| c.set(true));
            CELL_OFFSET.with(|c| c.set(0));
            at = end;
        }
        self.last_step = ((origin + frames as u64) / STEP as u64) as i64;
        IN_WRAPPER.with(|c| c.set(false));
        // The events the last cell's end has not reached yet wait for the next cell's start (in the next block)
        if frames == 0 {
            // (no cell to wait for: an empty block's events count at once)
            let mut pending = std::mem::take(&mut self.pending);
            for (_, kind) in pending.drain(..) {
                self.event(kind);
            }
            self.pending = pending;
        }
        for ev in &events[e..] {
            if self.pending.len() < PENDING && frames > 0 {
                self.pending.push((origin + u64::from(ev.offset), ev.kind));
            } else {
                self.event(ev.kind);
            }
        }
        // A knob that changes the latency (a lookahead switched on): the host asks again and compensates (U23)
        let latency = self.pairs[0].latency();
        if latency != self.latency && cx.host.request(PluginRequest::LatencyChanged) {
            self.latency = latency;
        }
        if let Some(writer) = cx.display.as_mut() {
            let fx = &mut self.pairs[0];
            writer.write(|frame| fx.display(frame));
        }
    }

    fn reset(&mut self) {
        for fx in &mut self.pairs {
            fx.reset();
        }
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.pairs.len() != self.pairs.len() {
            return Adopted::No;
        }
        // (the thread's state is this pair's own while they adopt: the old instance's time line and this one's glide)
        ABS_STEP.with(|c| c.set(old.last_step));
        GLIDE_STEPS.with(|c| c.set(self.steps));
        GLIDE_END.with(|c| c.set(i64::MIN));
        for (new, old) in self.pairs.iter_mut().zip(old.pairs.iter_mut()) {
            if !new.adopt(old) {
                return Adopted::No;
            }
        }
        self.last_step = old.last_step;
        self.pending.append(&mut old.pending);
        self.glide_until = self.glide_until.max(GLIDE_END.with(|c| c.replace(i64::MIN)));
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// A list of reals of a complete state (a drawn curve, a graph); a missing field is `plugin.state.missing`
pub fn reals(state: &Value, key: &str) -> Result<Vec<f64>> {
    let list = state.get(key).ok_or_else(|| lm_base::Error::new("plugin.state.missing").arg("key", key))?;
    Ok(list.items().map(|v| v.as_real().unwrap_or(0.0)).collect())
}

/// An effect's ports: none (it works in place on its channel's channels)
pub fn no_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: Vec::new() }
}

/// The ports of an effect with a key input ([`Effect::SIDECHAIN`]): it works in place on its channel's channels, and
/// has one stereo sidechain input, `"sidechain"` (the key the mixer's sidechain menus send to)
pub fn sidechain_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: vec![lm_plugin::Port::new("sidechain", 2)] }
}

/// The ports of an effect with extra outputs ([`Effect::EXTRA_OUTPUTS`] = `N`): the extras are stereo ports named
/// `"band1"`..`"bandN"` (the main output is the channel's own and is not a port)
pub fn split_ports<const N: usize>(_: &Value) -> Ports {
    Ports { outputs: (1..=N).map(|i| lm_plugin::Port::new(&format!("band{i}"), 2)).collect(), sidechains: Vec::new() }
}

/// The ports of an effect that follows the notes ([`Effect::MIDI`]): one MIDI input, `"notes"`
pub fn midi_ports(_: &Value) -> Ports {
    Ports { outputs: Vec::new(), sidechains: vec![lm_plugin::Port::midi("notes")] }
}

/// A line over a grid cell (see [`Knobs::cell_ramp`])
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellRamp {
    pub from: f32,
    pub to: f32,
}

impl CellRamp {
    pub fn constant(value: f32) -> Self {
        Self { from: value, to: value }
    }

    /// The same line through a function of the value (a unit conversion, a clamp)
    pub fn map(self, f: impl Fn(f32) -> f32) -> Self {
        Self { from: f(self.from), to: f(self.to) }
    }

    /// The value `pos` frames into the cell (`cell_offset() + the frame's index in the piece`): the line of the glide
    /// step the frame is in (a piece does not cross a step while a knob glides)
    #[inline]
    pub fn at(&self, pos: usize) -> f32 {
        if self.from == self.to {
            self.to
        } else {
            self.from + (self.to - self.from) * ((pos % STEP) as f32 / STEP as f32)
        }
    }
}

/// An effect's parameters, in the order of its schema's `params`: their values now (what the knob was turned to), and
/// the values the effect works from (what [`Knobs::ramp`] gives).
///
/// A knob turned does not jump, and does not glide within a piece (a glide whose length depended on the piece the
/// host's block left would depend on the block): the value the effect works from moves to the new one in
/// 20 ms of steps of a few frames each, so the glide is on the engine's frame count, the same for any block size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knobs<const N: usize> {
    /// What the knob was turned to
    now: [f32; N],
    /// Where its glide started (the value it had when it was turned), and at which glide step of the engine's
    /// frame count, and its length in steps (0: no glide)
    from: [f32; N],
    t0: [i64; N],
    len: [u16; N],
    /// The steps a turned knob takes to get there (0: the default, 20 ms at the rate)
    cells: u16,
    keys: [&'static str; N],
    /// Read through the glide by `get`
    smooth: [bool; N],
}

impl<const N: usize> Knobs<N> {
    /// From a complete state
    pub fn from_state(state: &Value, keys: &[&'static str; N]) -> Result<Self> {
        let view = StateView::new(state);
        let mut now = [0.0; N];
        for (v, key) in now.iter_mut().zip(keys) {
            *v = view.param_f32(key)?;
        }
        let mut knobs = Self::from_values(now);
        knobs.keys = *keys;
        Ok(knobs)
    }

    /// Every continuous parameter of the unit's schema (not a stepped one) is read through its glide by
    /// [`Knobs::get`]: the unit reads the value the knob has glided to, so what it works out from it moves smoothly
    /// to the new value and does not step. (A stepped parameter, a choice or a switch, is read as it was set.)
    #[must_use]
    pub fn continuous(mut self, schemas: &[NodeSchema]) -> Self {
        if let Some(first) = schemas.first() {
            for (smooth, key) in self.smooth.iter_mut().zip(&self.keys) {
                *smooth = first.params.iter().any(|p| p.key == *key && p.scale != Scale::Stepped);
            }
        }
        self
    }

    /// From the values themselves (tests)
    pub fn from_values(now: [f32; N]) -> Self {
        Self { now, from: now, t0: [0; N], len: [0; N], cells: 0, keys: [""; N], smooth: [false; N] }
    }

    /// How many glide steps (of a few frames) a turned knob takes to get to its new value (default: 20 ms at the
    /// rate). Only a unit whose own glide is longer, or that must not glide, sets this.
    #[must_use]
    pub fn glide_steps(mut self, steps: u16) -> Self {
        self.cells = steps.max(1);
        self
    }

    fn steps(&self) -> u16 {
        if self.cells == 0 { GLIDE_STEPS.with(std::cell::Cell::get) } else { self.cells }
    }

    /// The glide's value at glide step `k` of the engine's frame count: a line from where the knob was when it was
    /// turned to where it was turned to, a pure function of the time, so the same for any way the host cut its blocks
    fn at_step(&self, index: usize, k: i64) -> f32 {
        let len = i64::from(self.len[index]);
        if len == 0 {
            return self.now[index];
        }
        let e = k - self.t0[index];
        if e <= 0 {
            self.from[index]
        } else if e >= len {
            self.now[index]
        } else {
            self.from[index] + (self.now[index] - self.from[index]) * (e as f32 / len as f32)
        }
    }

    /// The value the effect works from now (the knob's own outside the wrapper, which has no time line)
    fn cur(&self, index: usize) -> f32 {
        if IN_WRAPPER.with(std::cell::Cell::get) { self.at_step(index, ABS_STEP.with(std::cell::Cell::get)) } else { self.now[index] }
    }

    fn next(&self, index: usize) -> f32 {
        if IN_WRAPPER.with(std::cell::Cell::get) { self.at_step(index, ABS_STEP.with(std::cell::Cell::get) + 1) } else { self.now[index] }
    }

    /// A parameter event; an index past the parameters is ignored
    pub fn set(&mut self, index: usize, value: f32) {
        if index >= N || !value.is_finite() {
            return;
        }
        if IN_WRAPPER.with(std::cell::Cell::get) {
            let k = ABS_STEP.with(std::cell::Cell::get);
            let here = self.at_step(index, k);
            self.now[index] = value;
            self.from[index] = here;
            self.t0[index] = k;
            if here == value {
                self.len[index] = 0;
            } else {
                self.len[index] = self.steps();
                GLIDE_END.with(|c| c.set(c.get().max(k + i64::from(self.len[index]))));
            }
        } else {
            self.now[index] = value;
            self.from[index] = value;
            self.len[index] = 0;
        }
    }

    /// The parameter's value (for a continuous one of a unit that asked for it with [`Knobs::continuous`]: where its
    /// glide has got to)
    pub fn get(&self, index: usize) -> f32 {
        if self.smooth[index] { self.cur(index) } else { self.now[index] }
    }

    /// The value the knob was turned to, whatever its glide
    pub fn target(&self, index: usize) -> f32 {
        self.now[index]
    }

    /// Whether the parameter is on (a switch: a stepped parameter of 0 to 1)
    pub fn on(&self, index: usize) -> bool {
        self.now[index] >= 0.5
    }

    /// A knob's glide for `lm-dsp`: the line from where it is to where the next glide step reaches, over the step
    /// (the wrapper tells `lm-dsp` where in the step a piece is, [`lm_dsp::small_effects::set_ramp_window`]), so the
    /// output is the same for any way the host cut its blocks, and smooth to the sample
    pub fn ramp(&self, index: usize) -> Ramp {
        Ramp { from: self.cur(index), to: self.next(index) }
    }

    /// The same line for an effect that works the knob into its own per-sample maths, read at a position in the
    /// cell ([`CellRamp::at`])
    pub fn cell_ramp(&self, index: usize) -> CellRamp {
        CellRamp { from: self.cur(index), to: self.next(index) }
    }

    /// Whether the knob's glide is on (from its first step to the one that reaches the value): what an effect keeps
    /// from a knob (coefficients, a table) is made again while this is true, and not otherwise
    pub fn moving(&self, index: usize) -> bool {
        if !IN_WRAPPER.with(std::cell::Cell::get) || self.len[index] == 0 {
            return false;
        }
        let e = ABS_STEP.with(std::cell::Cell::get) - self.t0[index];
        (0..=i64::from(self.len[index])).contains(&e)
    }

    /// Whether any knob's glide is on
    pub fn any_moving(&self) -> bool {
        (0..N).any(|i| self.moving(i))
    }

    /// Every parameter is read through its glide (a unit whose parameters are all continuous and built from values)
    #[must_use]
    pub fn all_continuous(mut self) -> Self {
        self.smooth = [true; N];
        self
    }

    /// The glide is a function of the time, nothing is stepped: kept for the units that called it after a piece
    pub fn settle(&mut self) {}

    /// Adopting: the glides start where the old effect's were, so a changed knob glides instead of jumping
    pub fn adopt(&mut self, old: &Self) {
        let k = ABS_STEP.with(std::cell::Cell::get);
        for i in 0..N {
            let here = old.at_step(i, k);
            self.from[i] = here;
            self.t0[i] = k;
            if here == self.now[i] {
                self.len[i] = 0;
            } else {
                self.len[i] = self.steps();
                GLIDE_END.with(|c| c.set(c.get().max(k + i64::from(self.len[i]))));
            }
        }
    }
}

#[cfg(test)]
mod finite_tests {
    use super::*;

    #[test]
    fn a_non_finite_knob_value_is_ignored() {
        let mut k = Knobs::from_values([0.5, 0.25]);
        k.set(0, f32::NAN);
        k.set(1, f32::INFINITY);
        assert_eq!(k.get(0), 0.5);
        assert_eq!(k.get(1), 0.25);
        k.set(0, 0.75);
        assert_eq!(k.get(0), 0.75);
    }
}
