//! [`ElementInstrument`]: the native instrument kind built from physical elements (a sibling of
//! [`crate::instrument::Instrument`], docs/lm-modeling-architecture.md 2.3 and 2.5).
//!
//! A per-note [`crate::instrument::Synth`] is a voice pool: every note gets a voice that renders alone into a shared
//! sum. A physical instrument is one coupled system whose elements (strings, keys, pieces) always exist and outlive
//! notes, so this wrapper owns **one** [`ElementSynth`] and forwards the event stream to it, sample accurately.
//! It deliberately has none of the instrument functions (no voice pool, no mono or glide, no generic envelopes or
//! filter): a model owns its envelopes, its pedals and its articulations.
//!
//! What it does for the model:
//!
//! * the block is cut at every event and on a grid of [`crate::instrument::GRID`] frames of the engine's frame count, so the audio is
//!   the same for any block size that is a multiple of it (V3);
//! * every note-on, note-off and **all four note expressions** reach the model: tuning (the MPE bend) *and* pressure
//!   and timbre, which the per-note instruments ignore (`instrument/notes.rs` is untouched and behaves as before);
//! * every other channel message (CCs: articulation lane and pedals; pitch bend; pressure) is forwarded as its bytes;
//! * a note of no length (its off before its on at the same sample, U26) is on-then-off, in that order;
//! * a note-off for a note the model never heard starts is not forwarded (a keyswitch is such a note for the model:
//!   the model consumes it, and the id is simply unknown at its release);
//! * several named outputs: the block's output channels are the ports' channels one after the other, and the model
//!   writes the ones it has ([`ElementOut`]); grouped mic ports are [`crate::Port::grouped`];
//! * adoption: the model takes over what its predecessor keeps ([`ElementSynth::adopt`]), so a re-tuned or edited
//!   instrument carries on the sound of the one it replaces (U32).

use std::any::Any;
use std::fmt;

use lm_base::{Error, Result};
use lm_render::{
    Adopted, ChannelsMut, EventKind, Expression, LookaheadSpec, NoteId, NoteKey, ProcessContext, ProcessSpec,
    Processor, Upcoming,
};
use lm_state::ParamSpec;

use crate::instrument::Glide;
use crate::state::StateView;

/// Notes followed at once: the host's limit, and the limit every model's synth must hold too (a model takes this
/// constant, so the two never disagree). A note beyond it is not started; its off is ignored and it is counted in
/// [`ElementInstrument::dropped`].
pub const MAX_LIVE: usize = 512;

/// A note starting
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementNote {
    /// The host's note id: the same id names its off and its expressions
    pub id: NoteId,
    /// The MPE member channel (0 for a plain channel)
    pub channel: u8,
    /// The key, 0 to 127
    pub key: u8,
    /// 0 to 1, linear (U28)
    pub velocity: f32,
    /// Which note of the track's items this is (item, number, lap), or `None` for a live note. The note is in the
    /// window of [`ElementSynth::upcoming`] under the same key when the synth asked for a lookahead
    pub origin: Option<NoteKey>,
}

/// The output channels of one piece of a block. The channels are the plugin's ports' channels in order (the first
/// port's, then the second's...); the model **adds** into the ones it has
pub struct ElementOut<'a, 'b> {
    outs: &'a mut ChannelsMut<'b>,
    at: usize,
    n: usize,
}

impl fmt::Debug for ElementOut<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElementOut").field("channels", &self.outs.len()).field("frames", &self.n).finish()
    }
}

impl<'b> ElementOut<'_, 'b> {
    /// A part of this piece: `len` frames from `from` (a synth that renders in several parts, cut where its own gestures
    /// are due). Adding into the part adds into the same samples of the piece
    pub fn part(&mut self, from: usize, len: usize) -> ElementOut<'_, 'b> {
        debug_assert!(from + len <= self.n, "a part lies inside its piece");
        ElementOut { outs: &mut *self.outs, at: self.at + from, n: len }
    }
}

impl ElementOut<'_, '_> {
    /// Frames of this piece
    pub fn frames(&self) -> usize {
        self.n
    }

    /// Output channels there are
    pub fn channels(&self) -> usize {
        self.outs.len()
    }

    /// Channel `ch` of this piece
    pub fn channel(&mut self, ch: usize) -> &mut [f32] {
        let (at, n) = (self.at, self.n);
        &mut self.outs.get_mut(ch)[at..at + n]
    }

    /// Two different channels of this piece at once
    pub fn pair(&mut self, a: usize, b: usize) -> (&mut [f32], &mut [f32]) {
        let (at, n) = (self.at, self.n);
        let (x, y) = self.outs.pair_mut(a, b);
        (&mut x[at..at + n], &mut y[at..at + n])
    }
}

/// A whole coupled instrument, driven by [`ElementInstrument`]. Everything is called on the audio thread: no
/// allocation, no lock, no wait
pub trait ElementSynth: Send + 'static {
    /// The synth's own parameters: indices `0..PARAMS` of the plugin's parameters
    const PARAMS: usize;

    /// What the synth wants to see of the track's notes before their time (a performer that plans fingering and
    /// phrasing), asked once when the processor is built. `None` (the default): no window, no cost. See
    /// [`ElementSynth::upcoming`] and `lm_render::lookahead`
    const LOOKAHEAD: Option<LookaheadSpec> = None;

    /// The window of the track's notes for the block about to be processed: the notes that began just before it
    /// (`behind`) and those that begin from its start on (`ahead`), by origin key. Called once per block, **before**
    /// the block's events, while the transport plays and the track's notes reach the synth unchanged (never when a
    /// note effect comes before it). `generation` changes when the music jumped or was edited: what was planned
    /// before is void. A synth that did not ask ([`ElementSynth::LOOKAHEAD`]) is never called
    fn upcoming(&mut self, window: &Upcoming<'_>) {
        let _ = window;
    }
    /// Called instead of [`ElementSynth::upcoming`], once per block before its events, when the synth asked for a window
    /// ([`ElementSynth::LOOKAHEAD`]) and there is none: the transport is stopped, or a note effect comes before the synth.
    /// What the synth planned from an earlier window is void (a stop), and the notes that reach it are live
    fn no_upcoming(&mut self) {}
    /// A parameter changed (a general control, a level)
    fn set_param(&mut self, index: usize, value: f32);
    /// A note starts. The model routes it to an element (its router), picks the articulation and excites. Returns
    /// `false` when the synth has no room for it: the host then does not follow the note (its off is not forwarded)
    /// and counts it as dropped
    fn note_on(&mut self, note: &ElementNote) -> bool;
    /// A note ends
    fn note_off(&mut self, id: NoteId, velocity: f32);
    /// A note expression: `Tuning` is semitones added to the note's pitch, `Pressure` and `Timbre` are 0 to 1 (timbre
    /// 0.5 the middle), `Pan` is -1 to 1; `ramp` frames from now (0: at once)
    fn expression(&mut self, id: NoteId, expression: Expression, value: f32, ramp: u32);
    /// A channel message other than a note, as received: a control change (the articulation lane, CC64, CC66 and
    /// CC67 pedals), pitch bend, channel pressure, program change
    fn midi(&mut self, bytes: [u8; 3]);
    /// Every note to its release (the physical elements go on ringing by their own decay)
    fn release_all(&mut self);
    /// Silence now: transport stop, the panic command
    fn sound_off(&mut self);
    /// Renders the next `out.frames()` frames, adding into the channels
    fn render(&mut self, out: &mut ElementOut<'_, '_>);
    /// Whether this synth can carry on the sound of `old` (the same model, built for the same rate): `false` and the
    /// old instrument plays its tail apart (U32). Most can when they are the same type
    fn can_adopt(&self, old: &Self) -> bool {
        let _ = old;
        true
    }
    /// Takes over what `old` keeps across notes: the elements, the held notes, the pedals. The new synth was built
    /// from the new state (its configuration is the new one); the parameters are set again after this
    fn adopt(&mut self, old: &mut Self);
}

/// The processor of an [`ElementSynth`]
pub struct ElementInstrument<M: ElementSynth> {
    synth: M,
    values: Box<[f32]>,
    ranges: Box<[(f32, f32)]>,
    /// A continuous parameter glides to a new value during audio (see [`Glide`])
    glide: Glide,
    /// The absolute frame of the event being handled (a parameter's glide begins there)
    event_abs: u64,
    sample_rate: u32,
    /// The notes the synth heard start and not end (ids, in order)
    live: Vec<NoteId>,
    /// Note-offs that came before their note-on in a block (a note of no length)
    early_offs: Vec<NoteId>,
    /// Notes refused for lack of room
    dropped: u64,
}

impl<M: ElementSynth> fmt::Debug for ElementInstrument<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElementInstrument").field("rate", &self.sample_rate).field("live", &self.live.len()).finish()
    }
}

impl<M: ElementSynth> ElementInstrument<M> {
    /// The instrument for a complete `state` whose parameters are `params` (exactly the synth's `M::PARAMS`). Allocates
    /// everything (U31)
    pub fn new(mut synth: M, state: &StateView<'_>, params: &[ParamSpec], spec: &ProcessSpec) -> Result<Self> {
        if params.len() != M::PARAMS {
            return Err(Error::new("plugin.instrument.params").arg("found", params.len() as i64));
        }
        let mut values = Vec::with_capacity(params.len());
        for p in params {
            values.push(state.param_f32(p.key)?);
        }
        for (i, v) in values.iter().enumerate() {
            synth.set_param(i, *v);
        }
        let ranges = params.iter().map(|p| (p.min as f32, p.max as f32)).collect();
        let stepped = params.iter().map(|p| p.scale == lm_state::Scale::Stepped).collect();
        let glide = Glide::new(&values, stepped, spec.sample_rate as f32);
        Ok(Self {
            synth,
            values: values.into_boxed_slice(),
            ranges,
            glide,
            event_abs: 0,
            sample_rate: spec.sample_rate,
            live: Vec::with_capacity(MAX_LIVE),
            early_offs: Vec::with_capacity(64),
            dropped: 0,
        })
    }

    /// The synth (tests, and a plugin's display)
    pub fn synth(&self) -> &M {
        &self.synth
    }

    /// The synth, mutably (tests)
    pub fn synth_mut(&mut self) -> &mut M {
        &mut self.synth
    }

    /// Notes the synth is following
    pub fn live_notes(&self) -> usize {
        self.live.len()
    }

    /// Notes refused for lack of room since the build
    pub fn dropped(&self) -> u64 {
        self.dropped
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
            self.synth.set_param(i, v);
        }
    }

    fn note_on(&mut self, id: NoteId, channel: u8, key: u8, velocity: f32, origin: Option<NoteKey>) {
        if self.live.contains(&id) {
            return;
        }
        if self.live.len() >= MAX_LIVE {
            self.dropped += 1;
            return;
        }
        let velocity = if velocity.is_finite() { velocity.clamp(0.0, 1.0) } else { 0.0 };
        self.live.push(id);
        if !self.synth.note_on(&ElementNote { id, channel, key: key.min(127), velocity, origin }) {
            self.live.pop();
            self.dropped += 1;
            return;
        }
        if let Some(i) = self.early_offs.iter().position(|n| *n == id) {
            self.early_offs.swap_remove(i);
            self.note_off(id, 0.0);
        }
    }

    fn note_off(&mut self, id: NoteId, velocity: f32) {
        match self.live.iter().position(|n| *n == id) {
            Some(i) => {
                self.live.remove(i);
                self.synth.note_off(id, if velocity.is_finite() { velocity.clamp(0.0, 1.0) } else { 0.0 });
            }
            None => {
                if self.early_offs.len() < self.early_offs.capacity() && !self.early_offs.contains(&id) {
                    self.early_offs.push(id);
                }
            }
        }
    }

    fn event(&mut self, kind: EventKind, origins: &[(NoteId, NoteKey)]) {
        match kind {
            EventKind::NoteOn { note, channel, key, velocity } => {
                // The origins come sorted by note id (the renderer guarantees it, and `process` asserts it per block)
                let origin = origins.binary_search_by_key(&note.0, |(id, _)| id.0).ok().map(|i| origins[i].1);
                self.note_on(note, channel, key, velocity, origin)
            }
            EventKind::NoteOff { note, velocity, .. } => self.note_off(note, velocity),
            EventKind::Param { index, value } => self.set_param(index, value),
            EventKind::Midi { bytes } => match bytes[0] & 0xF0 {
                0xB0 if bytes[1] == 120 => self.sound_off(),
                0xB0 if bytes[1] == 123 => self.release_all(),
                _ => self.synth.midi(bytes),
            },
            EventKind::NoteExpression { note, expression, value, ramp } => {
                // A NaN would reach every phase of the element: refused here, for every model
                if value.is_finite() && self.live.contains(&note) {
                    self.synth.expression(note, expression, value, ramp);
                }
            }
            EventKind::AllNotesRelease => self.release_all(),
            EventKind::AllSoundOff => self.sound_off(),
        }
    }

    fn release_all(&mut self) {
        self.live.clear();
        self.early_offs.clear();
        self.synth.release_all();
    }

    fn sound_off(&mut self) {
        self.live.clear();
        self.early_offs.clear();
        self.synth.sound_off();
    }
}

impl<M: ElementSynth> Processor for ElementInstrument<M> {
    fn process(&mut self, cx: &mut ProcessContext<'_>) {
        let frames = cx.frames;
        let events = cx.events;
        let origins = cx.origins;
        debug_assert!(
            origins.windows(2).all(|w| w[0].0.0 < w[1].0.0),
            "the renderer's origins must be sorted by note id and unique"
        );
        if let Some(window) = cx.upcoming {
            self.synth.upcoming(window);
        } else if M::LOOKAHEAD.is_some() {
            self.synth.no_upcoming();
        }
        if cx.buffers.outputs() == 0 {
            for e in events {
                self.event_abs = cx.transport.frame + u64::from(e.offset);
                self.event(e.kind, origins);
            }
            return;
        }
        let (_, mut outs, _) = cx.buffers.split();
        let origin = cx.transport.frame;
        let (mut at, mut e) = (0usize, 0usize);
        while at < frames {
            while e < events.len() && (events[e].offset as usize) <= at {
                self.event_abs = origin + u64::from(events[e].offset);
                self.event(events[e].kind, origins);
                e += 1;
            }
            let mut end = frames;
            if e < events.len() {
                end = end.min(events[e].offset as usize);
            }
            let abs = origin + at as u64;
            let Self { glide, synth, .. } = self;
            glide.tick(abs, |i, v| synth.set_param(i, v));
            end = end.min(at + self.glide.piece_len(abs));
            let n = end.saturating_sub(at).max(1).min(frames - at);
            self.synth.render(&mut ElementOut { outs: &mut outs, at, n });
            at += n;
            self.glide.start();
        }
        for ev in &events[e..] {
            self.event_abs = origin + u64::from(ev.offset);
            self.event(ev.kind, origins);
        }
    }

    fn lookahead(&self) -> Option<LookaheadSpec> {
        M::LOOKAHEAD
    }

    fn reset(&mut self) {
        let Self { glide, synth, .. } = self;
        glide.settle(|i, v| synth.set_param(i, v));
        self.sound_off();
    }

    fn adopt(&mut self, old: &mut dyn Processor) -> Adopted {
        let Some(old) = old.as_any_mut().downcast_mut::<Self>() else { return Adopted::No };
        if old.sample_rate != self.sample_rate
            || old.values.len() != self.values.len()
            || !self.synth.can_adopt(&old.synth)
        {
            return Adopted::No;
        }
        self.synth.adopt(&mut old.synth);
        std::mem::swap(&mut self.live, &mut old.live);
        std::mem::swap(&mut self.early_offs, &mut old.early_offs);
        // The values the old one heard last (automation and gestures since the tree was read)
        for i in 0..self.values.len() {
            let v = old.values[i];
            self.set_param(i as u32, v);
        }
        let Self { glide, synth, .. } = self;
        glide.adopt(&old.glide, |i, v| synth.set_param(i, v));
        Adopted::Yes
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Bench, BenchWindow, Timed, note_off, note_on};
    use lm_state::{NodeSchema, ParamSpec, Value};

    /// What the mock synth heard, in order
    #[derive(Clone, Debug, PartialEq)]
    enum Heard {
        On(u32, u8, f32),
        Off(u32),
        Expr(u32, Expression, f32, u32),
        Midi([u8; 3]),
        ReleaseAll,
        SoundOff,
        Param(usize, f32),
    }

    /// Writes the number of notes held into channel 0 and `1 + frame % 7` into channel 1 while any is held, a ramp
    /// of its own frame count into channel 2 (so the test sees which frame each piece starts at)
    struct Mock {
        heard: Vec<Heard>,
        held: usize,
        /// How many notes it has room for at once; a note beyond is refused
        room: usize,
        frame: u64,
        generation: u32,
    }

    impl Mock {
        fn new() -> Self {
            Mock { heard: Vec::with_capacity(4096), held: 0, room: usize::MAX, frame: 0, generation: 0 }
        }
    }

    impl ElementSynth for Mock {
        const PARAMS: usize = 1;
        fn set_param(&mut self, i: usize, v: f32) {
            self.heard.push(Heard::Param(i, v));
        }
        fn note_on(&mut self, n: &ElementNote) -> bool {
            if self.held >= self.room {
                return false;
            }
            self.held += 1;
            self.heard.push(Heard::On(n.id.0, n.key, n.velocity));
            true
        }
        fn note_off(&mut self, id: NoteId, _: f32) {
            self.held -= 1;
            self.heard.push(Heard::Off(id.0));
        }
        fn expression(&mut self, id: NoteId, e: Expression, v: f32, ramp: u32) {
            self.heard.push(Heard::Expr(id.0, e, v, ramp));
        }
        fn midi(&mut self, b: [u8; 3]) {
            self.heard.push(Heard::Midi(b));
        }
        fn release_all(&mut self) {
            self.held = 0;
            self.heard.push(Heard::ReleaseAll);
        }
        fn sound_off(&mut self) {
            self.held = 0;
            self.heard.push(Heard::SoundOff);
        }
        fn render(&mut self, out: &mut ElementOut<'_, '_>) {
            let n = out.frames();
            let (held, frame) = (self.held, self.frame);
            for (i, x) in out.channel(0).iter_mut().enumerate() {
                *x += held as f32;
                let _ = i;
            }
            let (a, b) = out.pair(1, 2);
            for i in 0..n {
                a[i] += (frame + i as u64) as f32;
                b[i] += 0.5;
            }
            self.frame += n as u64;
        }
        fn adopt(&mut self, old: &mut Self) {
            std::mem::swap(&mut self.held, &mut old.held);
            std::mem::swap(&mut self.frame, &mut old.frame);
            self.generation = old.generation + 1;
        }
    }

    fn schema() -> NodeSchema {
        NodeSchema::new("plugin:mock", 1).param(ParamSpec::new("level", 0.0, 1.0, 0.5))
    }

    fn state() -> Value {
        Value::empty_object().with(lm_state::PARAMS_KEY, Value::empty_object().with("level", Value::real(0.5).unwrap()))
    }

    const RATE: u32 = 48_000;

    fn make() -> ElementInstrument<Mock> {
        let state = state();
        let view = StateView::new(&state);
        ElementInstrument::new(
            Mock::new(),
            &view,
            &schema().params,
            &ProcessSpec { sample_rate: RATE, max_block: 1024 },
        )
        .expect("build")
    }

    fn bench(i: ElementInstrument<Mock>) -> Bench {
        Bench::instrument(Box::new(i), ProcessSpec { sample_rate: RATE, max_block: 1024 }, 3, 1)
    }

    fn heard(b: &mut Bench) -> Vec<Heard> {
        b.processor_mut().as_any_mut().downcast_mut::<ElementInstrument<Mock>>().unwrap().synth().heard.clone()
    }

    /// A synth that asks for the lookahead and writes down the windows and the origins it is given
    struct Looking {
        log: Vec<String>,
    }

    impl ElementSynth for Looking {
        const PARAMS: usize = 1;
        const LOOKAHEAD: Option<LookaheadSpec> =
            Some(LookaheadSpec { ahead_ms: 1000, behind_ms: 500, max_notes: 8, max_midi: 4 });
        fn upcoming(&mut self, w: &Upcoming<'_>) {
            self.log.push(format!("window ahead={} behind={} gen={}", w.ahead.len(), w.behind.len(), w.generation));
        }
        fn set_param(&mut self, _: usize, _: f32) {}
        fn note_on(&mut self, n: &ElementNote) -> bool {
            self.log.push(format!("on {} {:?}", n.id.0, n.origin.map(|k| (k.item, k.n, k.lap))));
            true
        }
        fn note_off(&mut self, _: NoteId, _: f32) {}
        fn expression(&mut self, _: NoteId, _: Expression, _: f32, _: u32) {}
        fn midi(&mut self, _: [u8; 3]) {}
        fn release_all(&mut self) {}
        fn sound_off(&mut self) {}
        fn render(&mut self, _: &mut ElementOut<'_, '_>) {}
        fn adopt(&mut self, _: &mut Self) {}
    }

    fn up_note(item: u64, n: u32, start: i64) -> lm_render::UpNote {
        lm_render::UpNote {
            origin: NoteKey { item, n, lap: 0 },
            start,
            len: 100,
            channel: 0,
            key: 40,
            velocity: 0.5,
            beat_pos: 0.0,
            beat_len: 24_000,
            bar_beats: 4,
            bend: 0,
        }
    }

    #[test]
    fn a_synth_that_asked_gets_the_window_before_the_events_and_the_origin_of_the_notes_from_the_items() {
        let state = state();
        let view = StateView::new(&state);
        let looking = ElementInstrument::new(
            Looking { log: Vec::new() },
            &view,
            &schema().params,
            &ProcessSpec { sample_rate: RATE, max_block: 1024 },
        )
        .expect("build");
        assert_eq!(looking.lookahead(), Looking::LOOKAHEAD);
        let mut b = Bench::instrument(Box::new(looking), ProcessSpec { sample_rate: RATE, max_block: 1024 }, 3, 1);
        // The track's note 7 (id 1) and a live note (id 2) in the same block
        b.set_window(Some(BenchWindow {
            ahead: vec![up_note(5, 7, 0), up_note(5, 8, 24_000)],
            generation: 9,
            origins: vec![(NoteId(1), NoteKey { item: 5, n: 7, lap: 2 })],
            ..BenchWindow::default()
        }));
        // (the recording synth formats strings: no allocation trap)
        b.render(128, 128, &[note_on(10, 1, 60, 0.8), note_on(20, 2, 61, 0.8)], false);
        let log =
            b.processor_mut().as_any_mut().downcast_mut::<ElementInstrument<Looking>>().unwrap().synth().log.clone();
        assert_eq!(log, ["window ahead=2 behind=0 gen=9", "on 1 Some((5, 7, 2))", "on 2 None"]);
        // No window (stopped): the synth is not called for one, and the notes are live
        b.set_window(None);
        b.render(128, 128, &[note_on(138, 3, 62, 0.8)], false);
        let log =
            b.processor_mut().as_any_mut().downcast_mut::<ElementInstrument<Looking>>().unwrap().synth().log.clone();
        assert_eq!(&log[3..], ["on 3 None"]);
    }

    #[test]
    fn a_block_of_many_note_ons_finds_every_origin_by_its_note_id() {
        // 1024 note-ons in one block (each releasing the previous one, so the live set stays small), every one of
        // them an item's note with its own origin; one live note at the end has none. The origins are the renderer's
        // list: sorted by note id, so the lookup is a binary search (not a scan per note-on)
        let mut events = Vec::with_capacity(2048);
        for k in 0..1024u32 {
            events.push(note_on(u64::from(k), k + 1, 40 + (k % 50) as u8, 0.5));
            if k > 0 {
                events.push(note_off(u64::from(k), k, 40 + ((k - 1) % 50) as u8));
            }
        }
        events.push(note_on(1023, 5000, 90, 0.5));
        let origins: Vec<(NoteId, NoteKey)> =
            (0..1024u32).map(|k| (NoteId(k + 1), NoteKey { item: 5, n: k, lap: 0 })).collect();
        let mut b = Bench::instrument(
            Box::new(
                ElementInstrument::new(
                    Looking { log: Vec::new() },
                    &StateView::new(&state()),
                    &schema().params,
                    &ProcessSpec { sample_rate: RATE, max_block: 1024 },
                )
                .expect("build"),
            ),
            ProcessSpec { sample_rate: RATE, max_block: 1024 },
            3,
            1,
        );
        b.set_window(Some(BenchWindow { origins, generation: 1, ..BenchWindow::default() }));
        b.render(1024, 1024, &events, false);
        let log =
            b.processor_mut().as_any_mut().downcast_mut::<ElementInstrument<Looking>>().unwrap().synth().log.clone();
        let ons: Vec<&String> = log.iter().filter(|l| l.starts_with("on ")).collect();
        assert_eq!(ons.len(), 1025);
        for k in 0..1024u32 {
            assert_eq!(ons[k as usize], &format!("on {} Some((5, {}, 0))", k + 1, k), "note {k}");
        }
        assert_eq!(ons[1024], "on 5000 None");
    }

    #[test]
    fn a_synth_that_did_not_ask_has_no_lookahead() {
        assert_eq!(make().lookahead(), None);
    }

    #[test]
    fn notes_and_every_expression_reach_the_synth_in_order() {
        let mut b = bench(make());
        let ev = |at, kind| Timed::new(at, kind);
        let events = [
            note_on(10, 7, 60, 0.8),
            ev(
                10,
                EventKind::NoteExpression { note: NoteId(7), expression: Expression::Pressure, value: 0.6, ramp: 0 },
            ),
            ev(20, EventKind::NoteExpression { note: NoteId(7), expression: Expression::Timbre, value: 0.9, ramp: 32 }),
            ev(
                30,
                EventKind::NoteExpression { note: NoteId(7), expression: Expression::Tuning, value: -1.5, ramp: 64 },
            ),
            ev(31, EventKind::NoteExpression { note: NoteId(7), expression: Expression::Pan, value: 0.25, ramp: 0 }),
            ev(40, EventKind::Midi { bytes: [0xB0, 32, 99] }),
            ev(41, EventKind::Midi { bytes: [0xE0, 0, 64] }),
            note_off(50, 7, 60),
        ];
        b.render(256, 64, &events, true);
        let h = heard(&mut b);
        let h: Vec<_> = h.into_iter().filter(|x| !matches!(x, Heard::Param(..))).collect();
        assert_eq!(
            h,
            vec![
                Heard::On(7, 60, 0.8),
                Heard::Expr(7, Expression::Pressure, 0.6, 0),
                Heard::Expr(7, Expression::Timbre, 0.9, 32),
                Heard::Expr(7, Expression::Tuning, -1.5, 64),
                Heard::Expr(7, Expression::Pan, 0.25, 0),
                Heard::Midi([0xB0, 32, 99]),
                Heard::Midi([0xE0, 0, 64]),
                Heard::Off(7),
            ]
        );
    }

    #[test]
    fn a_note_the_synth_has_no_room_for_is_dropped_and_its_off_is_not_forwarded() {
        let mut inst = make();
        inst.synth_mut().room = 2;
        let mut b = bench(inst);
        let events = [note_on(0, 1, 60, 1.0), note_on(0, 2, 62, 1.0), note_on(0, 3, 64, 1.0), note_off(20, 3, 64)];
        b.render(64, 32, &events, true);
        let h: Vec<_> = heard(&mut b).into_iter().filter(|x| !matches!(x, Heard::Param(..))).collect();
        assert!(!h.iter().any(|x| matches!(x, Heard::On(3, ..) | Heard::Off(3))), "refused, never followed");
        let i = b.processor_mut().as_any_mut().downcast_mut::<ElementInstrument<Mock>>().unwrap();
        assert_eq!((i.dropped(), i.live_notes()), (1, 2));
    }

    #[test]
    fn the_host_holds_at_most_max_live_notes_and_counts_the_rest() {
        let mut b = bench(make());
        let events: Vec<_> = (1..=MAX_LIVE as u32 + 1).map(|id| note_on(0, id, 60, 1.0)).collect();
        b.render(64, 64, &events, true);
        let i = b.processor_mut().as_any_mut().downcast_mut::<ElementInstrument<Mock>>().unwrap();
        assert_eq!((i.live_notes(), i.dropped()), (MAX_LIVE, 1));
    }

    #[test]
    fn a_note_of_no_length_is_on_then_off_and_unknown_ones_are_not_forwarded() {
        let mut b = bench(make());
        let nan =
            EventKind::NoteExpression { note: NoteId(2), expression: Expression::Pressure, value: f32::NAN, ramp: 0 };
        // (the bench orders note-off before note-on at the same sample, as the renderer does)
        let events = [
            note_on(100, 1, 64, 0.5),
            note_off(100, 1, 64),
            note_off(150, 99, 64),
            note_on(200, 2, 65, 0.5),
            Timed::new(201, nan),
            Timed::new(
                202,
                EventKind::NoteExpression { note: NoteId(55), expression: Expression::Timbre, value: 0.1, ramp: 0 },
            ),
        ];
        b.render(300, 64, &events, true);
        let h: Vec<_> = heard(&mut b).into_iter().filter(|x| !matches!(x, Heard::Param(..))).collect();
        assert_eq!(h, vec![Heard::On(1, 64, 0.5), Heard::Off(1), Heard::On(2, 65, 0.5)]);
    }

    #[test]
    fn releases_and_sound_off_end_the_notes_and_forget_them() {
        let mut b = bench(make());
        let events = [
            note_on(0, 1, 60, 1.0),
            note_on(0, 2, 62, 1.0),
            Timed::new(64, EventKind::AllNotesRelease),
            note_off(80, 1, 60),
            note_on(100, 3, 64, 1.0),
            Timed::new(128, EventKind::Midi { bytes: [0xB0, 120, 0] }),
            Timed::new(160, EventKind::Midi { bytes: [0xB0, 123, 0] }),
        ];
        let out = b.render(192, 32, &events, true);
        assert_eq!(out[0][10], 2.0);
        assert_eq!(out[0][70], 0.0, "released");
        assert_eq!(out[0][110], 1.0);
        assert_eq!(out[0][140], 0.0, "all sound off");
        let h: Vec<_> = heard(&mut b).into_iter().filter(|x| !matches!(x, Heard::Param(..))).collect();
        assert!(h.contains(&Heard::SoundOff) && h.contains(&Heard::ReleaseAll));
        assert!(!h.contains(&Heard::Off(1)), "its note-off came after the release: the synth never hears it twice");
        assert!(!h.iter().any(|x| matches!(x, Heard::Midi([0xB0, 120 | 123, _]))), "the panic CCs are the wrapper's");
    }

    #[test]
    fn it_is_sample_accurate_and_independent_of_the_block_size() {
        let events = [note_on(37, 1, 60, 1.0), note_off(170, 1, 60), note_on(171, 2, 61, 1.0)];
        let reference = bench(make()).render(512, 32, &events, true);
        for block in [64, 256, 1024] {
            let out = bench(make()).render(512, block, &events, true);
            assert_eq!(out, reference, "block {block}");
        }
        assert_eq!(reference[0][36], 0.0);
        assert_eq!(reference[0][37], 1.0, "the note sounds from its own sample");
        assert_eq!(reference[0][169], 1.0);
        assert_eq!(reference[0][170], 0.0);
        assert_eq!(reference[0][171], 1.0);
        // every channel of every port, in order
        assert_eq!(reference[1][300], 300.0);
        assert_eq!(reference[2][300], 0.5);
    }

    #[test]
    fn params_are_clamped_and_non_finite_ones_refused() {
        let mut b = bench(make());
        let p = |at, value| Timed::new(at, EventKind::Param { index: 0, value });
        let events = [p(0, 7.0), p(1, f32::NAN), p(2, -3.0), Timed::new(3, EventKind::Param { index: 5, value: 1.0 })];
        // (the first value is applied at once, before any audio; the next glides, so the synth hears it in steps)
        b.render(2000, 8, &events, true);
        let h = heard(&mut b);
        assert_eq!(h[..2], [Heard::Param(0, 0.5), Heard::Param(0, 1.0)]);
        assert_eq!(h.last(), Some(&Heard::Param(0, 0.0)), "it arrives at the clamped value");
        let steps: Vec<f32> = h[1..].iter().map(|x| if let Heard::Param(_, v) = x { *v } else { f32::NAN }).collect();
        assert!(steps.windows(2).all(|w| w[1] <= w[0]), "and gets there without overshoot: {steps:?}");
    }

    #[test]
    fn adoption_carries_the_notes_over_and_refuses_another_rate() {
        let mut b = bench(make());
        b.render(64, 64, &[note_on(0, 1, 60, 1.0)], true);
        let (adopted, old) = b.replace(Box::new(make()), true);
        assert_eq!(adopted, Adopted::Yes);
        drop(old);
        let out = b.render(64, 64, &[note_off(74, 1, 60)], true);
        assert_eq!(out[0][5], 1.0, "the held note went on in the new instrument");
        assert_eq!(out[0][20], 0.0, "and its note-off reached the synth that took it over");
        let state = state();
        let view = StateView::new(&state);
        let other = ElementInstrument::new(
            Mock::new(),
            &view,
            &schema().params,
            &ProcessSpec { sample_rate: 44_100, max_block: 1024 },
        )
        .unwrap();
        let (adopted, _) = b.replace(Box::new(other), true);
        assert_eq!(adopted, Adopted::No);
    }

    #[test]
    fn wrong_parameter_count_is_refused() {
        let state = state();
        let view = StateView::new(&state);
        let r = ElementInstrument::new(Mock::new(), &view, &[], &ProcessSpec { sample_rate: RATE, max_block: 64 });
        assert!(r.is_err());
    }
}
