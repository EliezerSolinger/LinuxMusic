//! The sending half of a stream (docs/streaming-audio.md, sections 2 and 0): the audio callback only copies its
//! frames into a preallocated ring ([`OutPush::push`]); a thread of the program (normal priority) cuts packets,
//! encodes, signs and sends ([`OutboundCore::pump`]). A full ring drops frames on this side and counts them: the callback never waits,
//! never locks and never grows with the network's health.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::Thread;
use std::time::Duration;

use lm_base::Result;
use lm_base::ring::{Consumer, Producer, ring};

use crate::opuscodec;
use crate::packet::{self, AudioHeader, Codec, Key, MAX_PAYLOAD, MidiEvent, NO_HEARD};
use crate::pcm;
use crate::stats::Counters;

/// A frame group's meaning in the stream: where it starts in the ring's stream, its media position and `heard`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutMark {
    pub idx: u64,
    pub pos: u64,
    pub heard: i64,
}

/// A MIDI message to send
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiOut {
    pub bytes: [u8; 3],
    pub len: u8,
    pub heard: i64,
}

/// How the producer side wakes the sender thread
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeMode {
    /// `Thread::unpark` after a push: a futex wake that never waits, the lowest latency (the client's uplink)
    Unpark,
    /// No call at all from the audio thread: the sender looks at the ring every so often (the server's downlink:
    /// the engine's callback makes no system call for the client)
    Poll(Duration),
}

/// Where the sender thread sleeps and how it is woken
#[derive(Debug)]
pub struct Wake {
    thread: OnceLock<Thread>,
    pub mode: WakeMode,
}

impl Wake {
    pub fn new(mode: WakeMode) -> Arc<Self> {
        Arc::new(Self { thread: OnceLock::new(), mode })
    }

    /// Real-time safe: an atomic load, and for `Unpark` one futex wake
    pub fn notify(&self) {
        if self.mode == WakeMode::Unpark
            && let Some(t) = self.thread.get()
        {
            t.unpark();
        }
    }
}

/// The audio thread's side: copies frames in
pub struct OutPush {
    ring: Producer<f32>,
    marks: Producer<OutMark>,
    stride: usize,
    /// Media position of the next frame (counts dropped frames too)
    counter: u64,
    stream_idx: u64,
    wake: Arc<Wake>,
    counters: Arc<Counters>,
    wake_every: usize,
    since_wake: usize,
}

impl std::fmt::Debug for OutPush {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutPush").field("counter", &self.counter).finish()
    }
}

impl OutPush {
    /// Position of the next frame to push
    pub fn position(&self) -> u64 {
        self.counter
    }

    /// Adds `frames` of `channels[c][..frames]` (missing channels are silence). Never blocks: when the ring has no
    /// room the frames are dropped and counted. `heard` is the downlink position heard at the first frame (the
    /// uplink; `NO_HEARD` otherwise). Returns false when dropped
    pub fn push(&mut self, channels: &[&[f32]], frames: usize, heard: i64) -> bool {
        let stride = self.stride;
        let pos = self.counter;
        self.counter += frames as u64;
        let need = frames * stride;
        let Ok(chunk) = self.ring.write_chunk_uninit(need) else {
            Counters::add(&self.counters.dropped_frames, frames as u64);
            return false;
        };
        let used = channels.len().min(stride);
        chunk.fill_from_iter(
            (0..frames).flat_map(|f| (0..stride).map(move |c| (f, c))).map(
                |(f, c)| {
                    if c < used { channels[c][f] } else { 0.0 }
                },
            ),
        );
        let _ = self.marks.push(OutMark { idx: self.stream_idx, pos, heard });
        self.stream_idx += frames as u64;
        self.since_wake += frames;
        if self.since_wake >= self.wake_every {
            self.since_wake = 0;
            self.wake.notify();
        }
        true
    }
}

/// A MIDI queue's producer (any thread, one at a time)
pub struct MidiPush {
    ring: Producer<MidiOut>,
    wake: Arc<Wake>,
}

impl std::fmt::Debug for MidiPush {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MidiPush")
    }
}

impl MidiPush {
    pub fn push(&mut self, m: MidiOut) -> bool {
        let ok = self.ring.push(m).is_ok();
        self.wake.notify();
        ok
    }
}

/// What the sender thread reads
pub struct OutPipe {
    pub ring: Consumer<f32>,
    pub marks: Consumer<OutMark>,
    pub midi: Consumer<MidiOut>,
    /// Frames consumed from the ring so far
    pub idx: u64,
    pub stride: usize,
}

impl std::fmt::Debug for OutPipe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OutPipe")
    }
}

impl OutPipe {
    /// Forgets what is waiting (a new session starts from now)
    pub fn flush(&mut self) {
        let n = self.ring.slots() / self.stride * self.stride;
        if let Ok(c) = self.ring.read_chunk(n) {
            c.commit_all();
            self.idx += (n / self.stride) as u64;
        }
        while self.marks.pop().is_ok() {}
        while self.midi.pop().is_ok() {}
    }
}

/// The producer's handles and the thread's pipe for a ring of `ring_frames` frames of `stride` channels
pub fn pipe(
    stride: usize,
    ring_frames: usize,
    wake: Arc<Wake>,
    counters: Arc<Counters>,
    wake_frames: usize,
) -> (OutPush, MidiPush, OutPipe) {
    let (ring_p, ring_c) = ring::<f32>(ring_frames * stride);
    let (marks_p, marks_c) = ring::<OutMark>(8192);
    let (midi_p, midi_c) = ring::<MidiOut>(1024);
    (
        OutPush {
            ring: ring_p,
            marks: marks_p,
            stride,
            counter: 0,
            stream_idx: 0,
            wake: wake.clone(),
            counters,
            wake_every: wake_frames.max(1),
            since_wake: 0,
        },
        MidiPush { ring: midi_p, wake },
        OutPipe { ring: ring_c, marks: marks_c, midi: midi_c, idx: 0, stride },
    )
}

/// Where the datagrams go
pub trait Sink: Send {
    /// Sends the datagram or drops it; false when dropped (the network is not taking it)
    fn send(&mut self, datagram: &[u8]) -> bool;
}

#[derive(Clone, Debug)]
pub struct OutboundConfig {
    pub session: u32,
    pub key: Key,
    pub rate: u32,
    pub codec: Codec,
    /// Channels on the wire
    pub channels: usize,
    /// Channels per frame in the ring
    pub stride: usize,
    pub packet_frames: usize,
    pub bitrate: i32,
    pub fec: bool,
    /// Send a ping this often (the end that measures the round trip)
    pub ping_every_ns: Option<u64>,
}

pub struct OutboundCore {
    cfg: OutboundConfig,
    seq: u32,
    ping_seq: u32,
    last_ping_ns: Option<u64>,
    midi_seq: u32,
    cur: Option<OutMark>,
    buf: Vec<f32>,
    wire: Vec<f32>,
    payload: Vec<u8>,
    out: Vec<u8>,
    enc: Option<opuscodec::Enc>,
    lossless: crate::lossless::Encoder,
    counters: Arc<Counters>,
}

impl std::fmt::Debug for OutboundCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutboundCore").field("seq", &self.seq).finish()
    }
}

impl OutboundCore {
    pub fn new(cfg: OutboundConfig, counters: Arc<Counters>) -> Result<Self> {
        let enc = if cfg.codec == Codec::Opus {
            if !opuscodec::valid_frame(cfg.rate, cfg.packet_frames) {
                return Err(lm_base::Error::new("netaudio.opus.frame").arg("frames", cfg.packet_frames as i64));
            }
            Some(opuscodec::Enc::new(cfg.rate, cfg.channels, cfg.bitrate, cfg.fec)?)
        } else {
            None
        };
        let max = cfg.packet_frames * cfg.stride.max(cfg.channels);
        Ok(Self {
            seq: 0,
            ping_seq: 0,
            last_ping_ns: None,
            midi_seq: 0,
            cur: None,
            buf: vec![0.0; max],
            wire: vec![0.0; cfg.packet_frames * cfg.channels],
            payload: Vec::with_capacity(1300),
            out: Vec::with_capacity(1300),
            enc,
            lossless: crate::lossless::Encoder::new(),
            counters,
            cfg,
        })
    }

    /// The codec's own delay in frames
    pub fn codec_delay(&self) -> usize {
        self.enc.as_ref().map_or(0, opuscodec::Enc::lookahead)
    }

    /// Frames per packet that keep a PCM datagram within the size limit
    pub fn max_pcm_frames(codec: Codec, channels: usize) -> usize {
        MAX_PAYLOAD / (codec.sample_bytes().unwrap_or(4) * channels.max(1))
    }

    /// Sends what is ready: whole packets of frames, MIDI, a ping when due. Returns whether it did anything
    pub fn pump(&mut self, pipe: &mut OutPipe, sink: &mut dyn Sink, now_ns: u64) -> bool {
        let mut worked = false;
        let stride = self.cfg.stride;
        let ch = self.cfg.channels;
        let n_max = self.cfg.packet_frames;
        while pipe.ring.slots() / stride >= n_max {
            // The mark in force at the packet's first frame
            while let Ok(m) = pipe.marks.peek() {
                if m.idx <= pipe.idx {
                    self.cur = Some(*m);
                    let _ = pipe.marks.pop();
                } else {
                    break;
                }
            }
            let Some(cur) = self.cur else {
                // Frames without a mark cannot happen (a push writes both); skip them rather than stall
                if let Ok(c) = pipe.ring.read_chunk(n_max * stride) {
                    c.commit_all();
                }
                pipe.idx += n_max as u64;
                continue;
            };
            let first = pipe.idx;
            let pos = cur.pos + (first - cur.idx);
            let heard =
                if cur.heard == NO_HEARD { NO_HEARD } else { cur.heard.saturating_add((first - cur.idx) as i64) };
            // A packet stops where the position jumps (frames were dropped), except Opus, whose frame is whole
            let mut n = n_max;
            if self.enc.is_none() {
                while let Ok(m) = pipe.marks.peek() {
                    if m.idx >= first + n as u64 {
                        break;
                    }
                    let expected = cur.pos + (m.idx - cur.idx);
                    if m.pos == expected {
                        // Contiguous: the later mark adds nothing; consume it into the current one
                        self.cur = Some(*m);
                        let _ = pipe.marks.pop();
                    } else {
                        n = (m.idx - first) as usize;
                        break;
                    }
                }
            }
            if n == 0 {
                // The jump is right at the start: take its mark
                if let Ok(m) = pipe.marks.pop() {
                    self.cur = Some(m);
                }
                continue;
            }
            let Ok(chunk) = pipe.ring.read_chunk(n * stride) else { break };
            let (a, b) = chunk.as_slices();
            let dst = &mut self.buf[..n * stride];
            dst[..a.len()].copy_from_slice(a);
            dst[a.len()..].copy_from_slice(b);
            chunk.commit_all();
            pipe.idx += n as u64;
            for f in 0..n {
                for c in 0..ch {
                    self.wire[f * ch + c] = self.buf[f * stride + c];
                }
            }
            self.payload.clear();
            match self.cfg.codec {
                Codec::Opus => {
                    self.payload.resize(1276, 0);
                    let Some(enc) = self.enc.as_mut() else { continue };
                    match enc.encode(&self.wire[..n * ch], n, &mut self.payload) {
                        Ok(len) => self.payload.truncate(len),
                        Err(_) => continue,
                    }
                }
                Codec::Lossless => self.lossless.encode(&self.wire[..n * ch], n, ch, &mut self.payload),
                c => pcm::encode(c, &self.wire[..n * ch], &mut self.payload),
            }
            let h =
                AudioHeader { seq: self.seq, pos, heard, frames: n as u16, channels: ch as u8, codec: self.cfg.codec };
            packet::write_audio(&self.cfg.key, self.cfg.session, &h, &self.payload, &mut self.out);
            self.seq = self.seq.wrapping_add(1);
            if sink.send(&self.out) {
                Counters::add(&self.counters.sent_packets, 1);
            } else {
                Counters::add(&self.counters.unsent_packets, 1);
            }
            worked = true;
        }
        worked |= self.pump_midi(pipe, sink);
        if let Some(every) = self.cfg.ping_every_ns
            && self.last_ping_ns.is_none_or(|l| now_ns.saturating_sub(l) >= every)
        {
            self.last_ping_ns = Some(now_ns);
            self.ping_seq = self.ping_seq.wrapping_add(1);
            packet::write_ping(&self.cfg.key, self.cfg.session, self.ping_seq, now_ns, &mut self.out);
            let _ = sink.send(&self.out);
            worked = true;
        }
        worked
    }

    fn pump_midi(&mut self, pipe: &mut OutPipe, sink: &mut dyn Sink) -> bool {
        let mut events = [MidiEvent { delta: 0, len: 0, bytes: [0; 3] }; packet::MAX_MIDI_EVENTS];
        let mut worked = false;
        loop {
            let mut count = 0;
            let mut base = None;
            while count < events.len() {
                let Ok(m) = pipe.midi.peek() else { break };
                let b = *base.get_or_insert(m.heard);
                let d = m.heard.saturating_sub(b);
                if !(0..=i64::from(u16::MAX)).contains(&d) {
                    break;
                }
                events[count] = MidiEvent { delta: d as u16, len: m.len.clamp(1, 3), bytes: m.bytes };
                count += 1;
                let _ = pipe.midi.pop();
            }
            let Some(base) = base else { break };
            self.midi_seq = self.midi_seq.wrapping_add(1);
            packet::write_midi(&self.cfg.key, self.cfg.session, self.midi_seq, base, &events[..count], &mut self.out);
            let _ = sink.send(&self.out);
            worked = true;
        }
        worked
    }
}

/// A session's sending state in the sender thread
pub struct OutSession {
    pub core: OutboundCore,
    pub sink: Box<dyn Sink>,
}

impl std::fmt::Debug for OutSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OutSession")
    }
}

/// The slot a sender thread serves; swapped by the session code, locked only by that code and the thread
pub type Slot = Arc<Mutex<Option<OutSession>>>;

/// The sender thread: pumps the slot's session until `stop`. Normal priority; sleeps when idle
pub fn spawn_sender(
    name: &str,
    mut pipe: OutPipe,
    slot: Slot,
    wake: Arc<Wake>,
    stop: Arc<AtomicBool>,
    clock: crate::link::Clock,
) -> std::io::Result<std::thread::JoinHandle<OutPipe>> {
    let w = wake.clone();
    let h = std::thread::Builder::new().name(name.to_owned()).spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let worked = {
                let mut g = slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                match g.as_mut() {
                    Some(s) => s.core.pump(&mut pipe, s.sink.as_mut(), clock.now_ns()),
                    None => {
                        // Nobody to send to: what is waiting is of no use
                        pipe.flush();
                        false
                    }
                }
            };
            if !worked {
                match w.mode {
                    WakeMode::Unpark => std::thread::park_timeout(Duration::from_millis(2)),
                    WakeMode::Poll(d) => std::thread::sleep(d),
                }
            }
        }
        pipe
    })?;
    let _ = wake.thread.set(h.thread().clone());
    Ok(h)
}

/// Frames per packet allowed on the wire for this codec and channels, never above `want`
pub fn packet_frames_for(codec: Codec, channels: usize, want: usize) -> usize {
    match codec {
        Codec::Opus => want,
        Codec::Lossless => want.min(crate::lossless::max_frames(channels, MAX_PAYLOAD)).max(1),
        c => want.min(OutboundCore::max_pcm_frames(c, channels)).max(1),
    }
}
