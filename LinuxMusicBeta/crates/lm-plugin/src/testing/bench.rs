//! A host for one processor, outside the renderer: it lays the node's block out as the renderer does, sorts each
//! block's events in the renderer's order (offset, then [`EventKind::rank`], then arrival: U26), keeps the node's
//! random generator across a replacement (as the renderer keeps the node), and runs every `process` and `adopt`
//! under the allocation trap when asked.

use lm_render::{
    Adopted, BlockShape, Buffers, Event, EventKind, HostOutbox, NoteContext, NoteId, NoteKey, NoteOut, ProcessContext,
    ProcessSpec, Processor, Rng, TransportInfo, UpMidi, UpNote, Upcoming,
};
use lm_time::TimeSignature;

/// An event at an absolute sample of the bench's time line
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timed {
    pub at: u64,
    pub kind: EventKind,
}

impl Timed {
    pub fn new(at: u64, kind: EventKind) -> Self {
        Self { at, kind }
    }
}

/// A lookahead window the bench hands the processor with every block (until replaced or cleared), and the origins of
/// its note-ons: what the engine would make from the track's items
#[derive(Clone, Debug, Default)]
pub struct BenchWindow {
    pub behind: Vec<UpNote>,
    pub ahead: Vec<UpNote>,
    pub midi: Vec<UpMidi>,
    pub generation: u32,
    pub truncated: bool,
    pub origins: Vec<(NoteId, NoteKey)>,
}

/// The input an effect hears: a deterministic test signal, per absolute sample and channel
pub type InputFn = fn(u64, usize, u32) -> f32;

/// One processor, driven block by block
pub struct Bench {
    processor: Box<dyn Processor>,
    spec: ProcessSpec,
    shape: BlockShape,
    data: Vec<f32>,
    keyed: Vec<(u64, Event)>,
    events: Vec<Event>,
    rng: Rng,
    outbox: HostOutbox,
    frame: u64,
    bpm: f64,
    ppq: u32,
    /// The tick at frame `tick_from` (the tempo changed there: the tick goes on from it, not back to the start)
    tick_base: f64,
    tick_from: u64,
    playing: bool,
    input: Option<InputFn>,
    /// What an effect with a key input hears there (channel 0 and 1 of the sidechain); `None`: nothing is routed
    key: Option<InputFn>,
    /// The keys of the notes played, mapped (an instrument that sounds on some keys only: a drum kit)
    key_map: Option<fn(u8) -> u8>,
    window: Option<BenchWindow>,
}

impl std::fmt::Debug for Bench {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bench").field("spec", &self.spec).field("frame", &self.frame).finish()
    }
}

/// The trap of `assert_no_alloc` around `f`, or `f` alone
pub(crate) fn trapped<T>(trap: bool, f: impl FnOnce() -> T) -> T {
    if trap { assert_no_alloc::assert_no_alloc(f) } else { f() }
}

impl Bench {
    /// Every note's key mapped by `f` (see [`super::Setup::key_map`])
    #[must_use]
    pub fn with_key_map(mut self, f: Option<fn(u8) -> u8>) -> Self {
        self.key_map = f;
        self
    }

    /// An instrument with `outputs` output channels
    pub fn instrument(processor: Box<dyn Processor>, spec: ProcessSpec, outputs: usize, seed: u64) -> Self {
        Self::new(processor, spec, BlockShape { inputs: 0, outputs, sidechain: 0, in_place: false }, seed, None)
    }

    /// The tempo from the next block on (the tick goes on from where it is: a tempo change moves no tick)
    pub fn set_tempo(&mut self, bpm: f64) {
        let per = self.bpm * f64::from(self.ppq) / (60.0 * f64::from(self.spec.sample_rate));
        self.tick_base += (self.frame - self.tick_from) as f64 * per;
        self.tick_from = self.frame;
        self.bpm = bpm;
    }

    /// The lookahead window every following block carries (`None`: the processor gets none, as a stopped
    /// transport or a processor that did not ask)
    pub fn set_window(&mut self, window: Option<BenchWindow>) {
        self.window = window;
    }

    /// Whether the transport plays (from the next block on)
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }

    /// An effect working in place on `channels` channels, hearing `input`
    pub fn effect(
        processor: Box<dyn Processor>,
        spec: ProcessSpec,
        channels: usize,
        seed: u64,
        input: InputFn,
    ) -> Self {
        let shape = BlockShape { inputs: channels, outputs: channels, sidechain: 0, in_place: true };
        Self::new(processor, spec, shape, seed, Some(input))
    }

    /// [`Bench::effect`] on an effect with a stereo key input (the `sidechain` port): `key` is what is routed to it
    /// (`None`: the port is there and nothing feeds it)
    pub fn effect_keyed(
        processor: Box<dyn Processor>,
        spec: ProcessSpec,
        channels: usize,
        seed: u64,
        input: InputFn,
        key: Option<InputFn>,
    ) -> Self {
        let shape = BlockShape { inputs: channels, outputs: channels, sidechain: 2, in_place: true };
        let mut bench = Self::new(processor, spec, shape, seed, Some(input));
        bench.key = key;
        bench
    }

    /// An effect with `extras` extra stereo outputs (a crossover's bands), as the compiler lays its node out: not in
    /// place, `channels` inputs and `channels + 2 * extras` outputs, the main output's channels first. Render it with
    /// [`Bench::render`]: every output channel comes back
    pub fn effect_split(
        processor: Box<dyn Processor>,
        spec: ProcessSpec,
        channels: usize,
        extras: usize,
        seed: u64,
        input: InputFn,
    ) -> Self {
        let shape = BlockShape { inputs: channels, outputs: channels + 2 * extras, sidechain: 0, in_place: false };
        Self::new(processor, spec, shape, seed, Some(input))
    }

    fn new(
        processor: Box<dyn Processor>,
        spec: ProcessSpec,
        shape: BlockShape,
        seed: u64,
        input: Option<InputFn>,
    ) -> Self {
        Self {
            processor,
            spec,
            shape,
            data: vec![0.0; shape.len(spec.max_block)],
            keyed: Vec::with_capacity(8192),
            events: Vec::with_capacity(8192),
            rng: Rng::new(seed),
            outbox: HostOutbox::default(),
            frame: 0,
            bpm: 120.0,
            ppq: 960,
            tick_base: 0.0,
            tick_from: 0,
            playing: true,
            input,
            key: None,
            key_map: None,
            window: None,
        }
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    pub fn outputs(&self) -> usize {
        self.shape.outputs
    }

    pub fn processor_mut(&mut self) -> &mut dyn Processor {
        self.processor.as_mut()
    }

    /// Replaces the processor as an install's `replace` does: the new one adopts the old one (under the trap when
    /// asked); the old one comes back
    pub fn replace(&mut self, mut new: Box<dyn Processor>, trap: bool) -> (Adopted, Box<dyn Processor>) {
        let old = &mut self.processor;
        let adopted = trapped(trap, || new.adopt(old.as_mut()));
        let old = std::mem::replace(&mut self.processor, new);
        (adopted, old)
    }

    /// Renders `total` frames in blocks of `block` (at most the spec's), with the events of `events` that fall in
    /// them (the rest are left for a later call), handing each block's output channels to `sink`
    pub fn run(
        &mut self,
        total: usize,
        block: usize,
        events: &[Timed],
        trap: bool,
        sink: &mut dyn FnMut(u64, &[&[f32]]),
    ) {
        let block = block.clamp(1, self.spec.max_block);
        let stride = self.spec.max_block;
        let mut done = 0;
        while done < total {
            let n = block.min(total - done);
            let start = self.frame;
            // The block's events, in the renderer's order
            self.keyed.clear();
            for (i, t) in events.iter().enumerate() {
                if t.at >= start && t.at < start + n as u64 {
                    let offset = (t.at - start) as u32;
                    let kind = match (self.key_map, t.kind) {
                        (Some(f), EventKind::NoteOn { note, channel, key, velocity }) => {
                            EventKind::NoteOn { note, channel, key: f(key), velocity }
                        }
                        (Some(f), EventKind::NoteOff { note, channel, key, velocity }) => {
                            EventKind::NoteOff { note, channel, key: f(key), velocity }
                        }
                        (_, k) => k,
                    };
                    let key = (u64::from(offset) << 32) | (u64::from(t.kind.rank()) << 28) | (i as u64 & 0x0FFF_FFFF);
                    self.keyed.push((key, Event { offset, kind }));
                }
            }
            self.keyed.sort_unstable_by_key(|(k, _)| *k);
            self.events.clear();
            self.events.extend(self.keyed.iter().map(|(_, e)| *e));
            // The outputs zeroed, or holding the input (U23)
            self.data.fill(0.0);
            if let Some(input) = self.input {
                for ch in 0..self.shape.inputs {
                    let o = self.shape.input_offset(ch, stride);
                    for k in 0..n {
                        self.data[o + k] = input(start + k as u64, ch, self.spec.sample_rate);
                    }
                }
            }
            if let Some(key) = self.key {
                for ch in 0..self.shape.sidechain {
                    let o = self.shape.sidechain_offset(ch, stride);
                    for k in 0..n {
                        self.data[o + k] = key(start + k as u64, ch, self.spec.sample_rate);
                    }
                }
            }
            let position = start as i64;
            let ticks_per_sample = self.bpm * f64::from(self.ppq) / (60.0 * f64::from(self.spec.sample_rate));
            let transport = TransportInfo {
                sample_rate: self.spec.sample_rate,
                playing: self.playing,
                recording: false,
                position,
                tick: (self.tick_base + (start - self.tick_from) as f64 * ticks_per_sample).floor() as i64,
                ppq: self.ppq,
                bpm: self.bpm,
                time_signature: TimeSignature::COMMON,
                frame: start,
            };
            {
                let Self { processor, data, events, rng, outbox, shape, key, window, .. } = self;
                let upcoming = window.as_ref().map(|w| Upcoming {
                    block_start: position,
                    behind: &w.behind,
                    ahead: &w.ahead,
                    midi: &w.midi,
                    generation: w.generation,
                    lap: 0,
                    truncated: w.truncated,
                    cut: if w.truncated { lm_render::CUT_NOTES } else { 0 },
                    origins_lost: 0,
                });
                let origins = window.as_ref().map_or(&[][..], |w| &w.origins[..]);
                let buffers = Buffers::from_block(data, stride, n, *shape);
                let buffers = if key.is_none() { buffers.with_sidechain_unfed() } else { buffers };
                let mut cx = ProcessContext {
                    frames: n,
                    buffers,
                    events,
                    transport: &transport,
                    rng,
                    host: outbox,
                    display: None,
                    upcoming: upcoming.as_ref(),
                    origins,
                };
                trapped(trap, || processor.process(&mut cx));
            }
            let mut refs: Vec<&[f32]> = Vec::with_capacity(self.shape.outputs);
            for ch in 0..self.shape.outputs {
                let o = self.shape.output_offset(ch, stride);
                refs.push(&self.data[o..o + n]);
            }
            sink(start, &refs);
            self.frame += n as u64;
            done += n;
        }
    }

    /// [`Bench::run`], keeping every output channel whole
    pub fn render(&mut self, total: usize, block: usize, events: &[Timed], trap: bool) -> Vec<Vec<f32>> {
        let mut out = vec![Vec::with_capacity(total); self.shape.outputs];
        self.run(total, block, events, trap, &mut |_, chans| {
            for (o, c) in out.iter_mut().zip(chans) {
                o.extend_from_slice(c);
            }
        });
        out
    }
}

/// One note effect, driven block by block: it hears the events of a script and gives back what it emits, at absolute
/// samples of the bench's time line, in the order the renderer would hand them on (offset, then rank, then arrival)
pub struct NoteBench {
    processor: Box<dyn Processor>,
    spec: ProcessSpec,
    keyed: Vec<(u64, Event)>,
    events: Vec<Event>,
    out: NoteOut,
    rng: Rng,
    outbox: HostOutbox,
    frame: u64,
    bpm: f64,
    ppq: u32,
}

impl std::fmt::Debug for NoteBench {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoteBench").field("spec", &self.spec).field("frame", &self.frame).finish()
    }
}

impl NoteBench {
    pub fn new(processor: Box<dyn Processor>, spec: ProcessSpec, seed: u64) -> Self {
        Self {
            processor,
            spec,
            keyed: Vec::with_capacity(8192),
            events: Vec::with_capacity(8192),
            out: NoteOut::with_capacity(8192),
            rng: Rng::new(seed),
            outbox: HostOutbox::default(),
            frame: 0,
            bpm: 120.0,
            ppq: 960,
        }
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// The tempo of the next blocks
    pub fn set_bpm(&mut self, bpm: f64) {
        self.bpm = bpm;
    }

    /// Replaces the processor as an install's `replace` does (see [`Bench::replace`])
    pub fn replace(&mut self, mut new: Box<dyn Processor>, trap: bool) -> (Adopted, Box<dyn Processor>) {
        let old = &mut self.processor;
        let adopted = trapped(trap, || new.adopt(old.as_mut()));
        let old = std::mem::replace(&mut self.processor, new);
        (adopted, old)
    }

    /// Resets the processor (the panic command)
    pub fn reset(&mut self) {
        self.processor.reset();
    }

    /// Renders `total` frames in blocks of `block`, with the events of `events` that fall in them, and returns what
    /// the effect emitted
    pub fn run(&mut self, total: usize, block: usize, events: &[Timed], trap: bool) -> Vec<Timed> {
        let block = block.clamp(1, self.spec.max_block);
        let mut result = Vec::new();
        let mut done = 0;
        while done < total {
            let n = block.min(total - done);
            let start = self.frame;
            self.keyed.clear();
            for (i, t) in events.iter().enumerate() {
                if t.at >= start && t.at < start + n as u64 {
                    let offset = (t.at - start) as u32;
                    let key = (u64::from(offset) << 32) | (u64::from(t.kind.rank()) << 28) | (i as u64 & 0x0FFF_FFFF);
                    self.keyed.push((key, Event { offset, kind: t.kind }));
                }
            }
            self.keyed.sort_unstable_by_key(|(k, _)| *k);
            self.events.clear();
            self.events.extend(self.keyed.iter().map(|(_, e)| *e));
            let position = start as i64;
            let ticks_per_sample = self.bpm * f64::from(self.ppq) / (60.0 * f64::from(self.spec.sample_rate));
            let transport = TransportInfo {
                sample_rate: self.spec.sample_rate,
                playing: true,
                recording: false,
                position,
                tick: (position as f64 * ticks_per_sample).floor() as i64,
                ppq: self.ppq,
                bpm: self.bpm,
                time_signature: TimeSignature::COMMON,
                frame: start,
            };
            self.out.clear();
            {
                let Self { processor, events, rng, outbox, out, .. } = self;
                let mut cx = NoteContext { frames: n, events, transport: &transport, rng, out, host: outbox };
                trapped(trap, || processor.process_notes(&mut cx));
            }
            for e in self.out.as_slice() {
                assert!((e.offset as usize) < n, "an event at offset {} of a block of {n} frames", e.offset);
                result.push(Timed::new(start + u64::from(e.offset), e.kind));
            }
            self.frame += n as u64;
            done += n;
        }
        result
    }
}

/// The events of a stream in the order a host would hand them to the next stage: by time, then rank, then arrival
pub fn in_host_order(events: &[Timed]) -> Vec<Timed> {
    let mut keyed: Vec<(u64, u64, Timed)> =
        events.iter().enumerate().map(|(i, t)| ((t.at << 8) | u64::from(t.kind.rank()), i as u64, *t)).collect();
    keyed.sort_by_key(|(k, i, _)| (*k, *i));
    keyed.into_iter().map(|(_, _, t)| t).collect()
}
