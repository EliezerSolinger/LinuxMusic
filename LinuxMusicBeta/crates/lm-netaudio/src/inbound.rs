//! The receiving half of a stream (docs/streaming-audio.md, sections 2, 5, 6): datagrams in, a continuous `f32`
//! stream out, into a preallocated ring. Sans I/O: [`Inbound::feed`] takes the datagram and the time, so the tests run
//! it on a virtual clock and the network thread only owns the socket.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use lm_base::Result;
use lm_base::ring::Producer;

use crate::conceal::Conceal;
use crate::opuscodec;
use crate::packet::{self, AudioHeader, Codec, Key, Packet, Reject};
use crate::pcm;
use crate::stats::{Counters, LatencyMonitor};

/// Packets held while waiting for a hole to fill
pub const WINDOW: usize = 8;
/// The longest stretch the receiver makes up (more is a new start of the stream), in seconds
const MAX_CONCEAL_SECONDS: u32 = 1;
const MAX_FRAMES: usize = 4096;

/// Where a packet's frames start in the ring's stream, and what they mean (media position, `heard`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub idx: u64,
    pub pos: u64,
    pub heard: i64,
}

/// A MIDI message that came from the other end
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteMidi {
    pub bytes: [u8; 3],
    pub len: u8,
    /// The position (of the stream that goes the other way) the sender heard when it happened, plus the event's offset
    pub heard: i64,
}

/// How the jitter buffer's target is chosen
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BufferMode {
    /// Exactly this many frames
    Fixed(u32),
    /// Follows the arrival jitter, between the two
    Auto { min: u32, max: u32 },
}

impl BufferMode {
    pub fn initial(self) -> u32 {
        match self {
            BufferMode::Fixed(f) => f,
            BufferMode::Auto { min, .. } => min,
        }
    }
}

/// The measured lateness of the packets: the target follows its decaying peak
#[derive(Debug)]
pub struct Jitter {
    rate: f64,
    base: Option<f64>,
    peak: f64,
    last_ns: u64,
}

impl Jitter {
    pub fn new(rate: u32) -> Self {
        Self { rate: f64::from(rate), base: None, peak: 0.0, last_ns: 0 }
    }

    /// `arrival_ns` of a packet whose first frame is at media position `pos`
    pub fn on_packet(&mut self, arrival_ns: u64, pos: u64) {
        let transit = arrival_ns as f64 - pos as f64 * 1e9 / self.rate;
        let base = self.base.get_or_insert(transit);
        // The base follows the earliest transit slowly upward (clock drift), instantly downward
        if transit < *base {
            *base = transit;
        } else {
            *base += (transit - *base) * 1e-4;
        }
        let late = (transit - *base).max(0.0);
        let dt = arrival_ns.saturating_sub(self.last_ns) as f64 / 1e9;
        self.last_ns = arrival_ns;
        // The peak decays with a time constant of 4 s
        self.peak = (self.peak * (-dt / 4.0).exp()).max(late);
    }

    /// The lateness peak, in frames
    pub fn peak_frames(&self) -> f64 {
        self.peak * self.rate / 1e9
    }
}

/// The stream the receiver is made for
#[derive(Clone, Debug)]
pub struct InboundConfig {
    pub session: u32,
    pub key: Key,
    pub rate: u32,
    pub codec: Codec,
    /// Channels on the wire
    pub channels: usize,
    /// Channels per frame in the ring (at least `channels`; the rest is silence)
    pub stride: usize,
    /// How long a hole waits for a late packet, nanoseconds
    pub reorder_wait_ns: u64,
    pub fec: bool,
    pub buffer: BufferMode,
    /// Frames per packet of the stream. The jitter target is never below `target_floor`
    pub packet_frames: usize,
}

impl InboundConfig {
    /// The smallest target this stream can run with, in frames: a lost packet is noticed when the next one arrives (a
    /// packet period later) and then waits `reorder_wait`, and the concealment must be ready before the buffer is
    /// empty, so two packets and the wait
    pub fn target_floor(&self) -> u32 {
        (2 * self.packet_frames) as u32 + (self.reorder_wait_ns * u64::from(self.rate) / 1_000_000_000) as u32
    }
}

#[derive(Clone)]
struct Held {
    used: bool,
    header: Option<AudioHeader>,
    len: usize,
    data: Vec<u8>,
    arrived_ns: u64,
}

pub struct Inbound {
    cfg: InboundConfig,
    ring: Producer<f32>,
    marks: Producer<Mark>,
    midi: Option<Producer<RemoteMidi>>,
    counters: Arc<Counters>,
    latency: Arc<LatencyMonitor>,
    target: Arc<AtomicU32>,
    jitter: Jitter,
    conceal: Conceal,
    dec: Option<opuscodec::Dec>,
    lossless: crate::lossless::Decoder,
    held: Vec<Held>,
    held_count: usize,
    synced: bool,
    next_seq: u32,
    next_pos: u64,
    stream_idx: u64,
    scratch: Vec<f32>,
    scratch2: Vec<f32>,
    pong: Vec<u8>,
    opus_frame: usize,
    /// The ring overflowed: the next packet starts a new run (a mark is always written, so nothing else to do)
    last_target_update_ns: u64,
}

impl std::fmt::Debug for Inbound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inbound").field("synced", &self.synced).field("next_pos", &self.next_pos).finish()
    }
}

impl Inbound {
    pub fn new(
        cfg: InboundConfig,
        ring: Producer<f32>,
        marks: Producer<Mark>,
        midi: Option<Producer<RemoteMidi>>,
        counters: Arc<Counters>,
        latency: Arc<LatencyMonitor>,
        target: Arc<AtomicU32>,
    ) -> Result<Self> {
        let dec = if cfg.codec == Codec::Opus { Some(opuscodec::Dec::new(cfg.rate, cfg.channels)?) } else { None };
        target.store(cfg.buffer.initial().max(cfg.target_floor()), Ordering::Relaxed);
        Ok(Self {
            conceal: Conceal::new(cfg.channels, cfg.rate),
            jitter: Jitter::new(cfg.rate),
            held: vec![Held { used: false, header: None, len: 0, data: vec![0; 1280], arrived_ns: 0 }; WINDOW],
            scratch: vec![0.0; MAX_FRAMES * cfg.channels],
            scratch2: vec![0.0; MAX_FRAMES * cfg.channels],
            pong: Vec::with_capacity(64),
            cfg,
            ring,
            marks,
            midi,
            counters,
            latency,
            target,
            dec,
            lossless: crate::lossless::Decoder::new(),
            held_count: 0,
            synced: false,
            next_seq: 0,
            next_pos: 0,
            stream_idx: 0,
            opus_frame: 0,
            last_target_update_ns: 0,
        })
    }

    /// Gives the rings back (the session is over): the next session writes into the same ones
    pub fn into_parts(self) -> (Producer<f32>, Producer<Mark>, Option<Producer<RemoteMidi>>) {
        (self.ring, self.marks, self.midi)
    }

    /// The stream's position of the next frame to be written
    pub fn next_pos(&self) -> u64 {
        self.next_pos
    }

    /// A datagram arrived at `now_ns`. Datagrams to send back (a pong) go to `reply`
    pub fn feed(&mut self, datagram: &[u8], now_ns: u64, reply: &mut dyn FnMut(&[u8])) {
        let parsed = packet::parse(&self.cfg.key, self.cfg.session, datagram);
        match parsed {
            Err(_) => Counters::add(&self.counters.rejected, 1),
            Ok(Packet::Audio { header, payload }) => {
                Counters::add(&self.counters.packets, 1);
                Counters::add(&self.counters.bytes, datagram.len() as u64);
                self.on_audio(header, payload, now_ns);
            }
            Ok(Packet::Midi { heard, events, count, .. }) => {
                if let Some(m) = self.midi.as_mut() {
                    for e in &events[..count] {
                        let _ = m.push(RemoteMidi {
                            bytes: e.bytes,
                            len: e.len,
                            heard: heard.saturating_add(i64::from(e.delta)),
                        });
                    }
                }
            }
            Ok(Packet::Ping { seq, t_sender }) => {
                packet::write_pong(&self.cfg.key, self.cfg.session, seq, t_sender, now_ns, &mut self.pong);
                reply(&self.pong);
            }
            Ok(Packet::Pong { t_echo, .. }) => {
                let rtt = now_ns.saturating_sub(t_echo);
                let old = self.latency.rtt_ns();
                // The smallest of recent samples: the least queued one, decaying up slowly
                let v = if old == 0 || rtt < old { rtt } else { old + (rtt - old) / 16 };
                self.latency.set_rtt_ns(v.max(1));
            }
        }
        self.after(now_ns);
    }

    /// Time passes with no datagram: a hole may be declared lost
    pub fn tick(&mut self, now_ns: u64) {
        self.after(now_ns);
    }

    fn after(&mut self, now_ns: u64) {
        while self.held_count > 0 {
            let oldest = self.held.iter().filter(|h| h.used).map(|h| h.arrived_ns).min().unwrap_or(now_ns);
            if self.held_count >= WINDOW - 1 || now_ns.saturating_sub(oldest) >= self.cfg.reorder_wait_ns {
                self.declare_lost();
                self.drain();
            } else {
                break;
            }
        }
    }

    fn on_audio(&mut self, h: AudioHeader, payload: &[u8], now_ns: u64) {
        if h.codec != self.cfg.codec
            || usize::from(h.channels) != self.cfg.channels
            || usize::from(h.frames) > MAX_FRAMES
        {
            Counters::add(&self.counters.rejected, 1);
            return;
        }
        self.jitter.on_packet(now_ns, h.pos);
        if let BufferMode::Auto { min, max } = self.cfg.buffer {
            let floor = self.cfg.target_floor();
            self.adapt(now_ns, min.max(floor), max.max(floor), u32::from(h.frames));
        }
        if !self.synced {
            self.synced = true;
            self.next_seq = h.seq;
            self.next_pos = h.pos;
            self.mark_resync();
        }
        let d = h.seq.wrapping_sub(self.next_seq) as i32;
        if d < 0 {
            Counters::add(&self.counters.late, 1);
        } else if d == 0 {
            self.deliver(&h, payload);
            self.next_seq = self.next_seq.wrapping_add(1);
            self.drain();
        } else if (d as usize) < WINDOW {
            let slot = &mut self.held[h.seq as usize % WINDOW];
            if slot.used {
                Counters::add(&self.counters.late, 1);
                return;
            }
            slot.used = true;
            slot.header = Some(h);
            slot.len = payload.len().min(slot.data.len());
            slot.data[..slot.len].copy_from_slice(&payload[..slot.len]);
            slot.arrived_ns = now_ns;
            self.held_count += 1;
        } else {
            // Far ahead: the stream started again
            self.clear_held();
            self.next_seq = h.seq;
            self.next_pos = h.pos;
            self.mark_resync();
            self.deliver(&h, payload);
            self.next_seq = self.next_seq.wrapping_add(1);
        }
    }

    fn mark_resync(&mut self) {
        Counters::add(&self.counters.resyncs, 1);
    }

    fn clear_held(&mut self) {
        for h in &mut self.held {
            h.used = false;
        }
        self.held_count = 0;
    }

    fn adapt(&mut self, now_ns: u64, min: u32, max: u32, packet_frames: u32) {
        // Grows at once, shrinks by one frame per second
        let want = (self.jitter.peak_frames().ceil() as u32 + packet_frames + (self.cfg.rate / 1000)).clamp(min, max);
        let cur = self.target.load(Ordering::Relaxed);
        if want > cur {
            self.target.store(want, Ordering::Relaxed);
            self.last_target_update_ns = now_ns;
        } else if want < cur && now_ns.saturating_sub(self.last_target_update_ns) >= 1_000_000_000 {
            self.target.store(cur - 1, Ordering::Relaxed);
            self.last_target_update_ns = now_ns;
        }
    }

    /// Delivers the held packets that follow `next_seq`
    fn drain(&mut self) {
        while self.held_count > 0 {
            let at = self.next_seq as usize % WINDOW;
            let slot = &mut self.held[at];
            if !slot.used || slot.header.is_none_or(|h| h.seq != self.next_seq) {
                break;
            }
            slot.used = false;
            self.held_count -= 1;
            let (Some(h), len) = (slot.header, slot.len) else { break };
            // The held bytes move out of the slot for the call and back (a `take` leaves an empty vector: no allocation)
            let data = std::mem::take(&mut slot.data);
            self.deliver(&h, &data[..len]);
            self.held[at].data = data;
            self.next_seq = self.next_seq.wrapping_add(1);
        }
    }

    /// The head hole is not coming: conceal it and move on to the first held packet
    fn declare_lost(&mut self) {
        let mut first: Option<(u32, AudioHeader)> = None;
        for h in self.held.iter().filter(|h| h.used) {
            if let Some(hh) = h.header {
                let d = hh.seq.wrapping_sub(self.next_seq);
                if first.is_none_or(|(fd, _)| d < fd) {
                    first = Some((d, hh));
                }
            }
        }
        let Some((missing, next)) = first else { return };
        Counters::add(&self.counters.lost_packets, u64::from(missing));
        let gap = next.pos.saturating_sub(self.next_pos) as usize;
        if self.cfg.fec && self.cfg.codec == Codec::Opus && missing == 1 {
            let at = next.seq as usize % WINDOW;
            let len = self.held[at].len;
            let hold = std::mem::take(&mut self.held[at].data);
            let ok = self.recover_fec(&hold[..len], usize::from(next.frames));
            self.held[at].data = hold;
            if ok {
                self.next_seq = next.seq;
                return;
            }
        }
        self.conceal_gap(gap, usize::from(next.frames));
        self.next_seq = next.seq;
    }

    fn recover_fec(&mut self, packet: &[u8], frames: usize) -> bool {
        let ch = self.cfg.channels;
        let Some(dec) = self.dec.as_mut() else { return false };
        if dec.decode(packet, &mut self.scratch2[..frames * ch], frames, true).ok() != Some(frames) {
            return false;
        }
        Counters::add(&self.counters.concealed_frames, frames as u64);
        let data = std::mem::take(&mut self.scratch2);
        self.write(&data[..frames * ch], frames, None);
        self.scratch2 = data;
        self.next_pos += frames as u64;
        true
    }

    /// Makes up `gap` frames of the stream (in packets of `unit` frames for Opus)
    fn conceal_gap(&mut self, gap: usize, unit: usize) {
        let ch = self.cfg.channels;
        if gap == 0 {
            return;
        }
        if gap > (self.cfg.rate * MAX_CONCEAL_SECONDS) as usize {
            self.next_pos += gap as u64;
            self.mark_resync();
            return;
        }
        Counters::add(&self.counters.concealed_frames, gap as u64);
        let mut left = gap;
        while left > 0 {
            let n = if self.dec.is_some() { unit.min(left).max(1) } else { left.min(MAX_FRAMES) };
            let mut made = false;
            if let Some(dec) = self.dec.as_mut()
                && crate::opuscodec::valid_frame(self.cfg.rate, n)
            {
                made = dec.lost(&mut self.scratch[..n * ch], n).ok() == Some(n);
            }
            if !made {
                self.conceal.fill(&mut self.scratch[..n * ch], n);
            }
            let data = std::mem::take(&mut self.scratch);
            self.write(&data[..n * ch], n, None);
            self.scratch = data;
            self.next_pos += n as u64;
            left -= n;
        }
    }

    fn deliver(&mut self, h: &AudioHeader, payload: &[u8]) {
        let frames = usize::from(h.frames);
        let mut pos = h.pos;
        // A jump in position with consecutive sequence numbers: the sender dropped frames
        if pos > self.next_pos {
            let unit = if self.dec.is_some() { frames } else { 0 };
            self.conceal_gap((pos - self.next_pos) as usize, unit);
        } else if pos < self.next_pos {
            let over = (self.next_pos - pos) as usize;
            if over >= frames {
                Counters::add(&self.counters.late, 1);
                return;
            }
            // Decode whole, drop the overlap
            pos = self.next_pos;
            self.decode_into_scratch(h, payload);
            self.finish_real(h, pos, over, frames - over);
            return;
        }
        self.decode_into_scratch(h, payload);
        self.finish_real(h, pos, 0, frames);
    }

    fn decode_into_scratch(&mut self, h: &AudioHeader, payload: &[u8]) {
        let ch = self.cfg.channels;
        let frames = usize::from(h.frames);
        let ok = match h.codec {
            Codec::Opus => match self.dec.as_mut() {
                Some(d) => {
                    self.opus_frame = frames;
                    d.decode(payload, &mut self.scratch[..frames * ch], frames, false).ok() == Some(frames)
                }
                None => false,
            },
            Codec::Lossless => self.lossless.decode(payload, frames, ch, &mut self.scratch[..frames * ch]),
            c => pcm::decode(c, payload, &mut self.scratch[..frames * ch]),
        };
        if !ok {
            Counters::add(&self.counters.rejected, 1);
            self.scratch[..frames * ch].fill(0.0);
        }
    }

    /// The decoded frames are in `scratch`, the first `skip` of them already played (an overlap)
    fn finish_real(&mut self, h: &AudioHeader, pos: u64, skip: usize, frames: usize) {
        let ch = self.cfg.channels;
        let mut buf = std::mem::take(&mut self.scratch);
        let data = &mut buf[skip * ch..(skip + frames) * ch];
        if self.dec.is_none() {
            self.conceal.blend_in(data);
        }
        let heard = if h.heard == packet::NO_HEARD { h.heard } else { h.heard.saturating_add((pos - h.pos) as i64) };
        self.write(data, frames, Some(Mark { idx: 0, pos, heard }));
        self.scratch = buf;
        self.next_pos = pos + frames as u64;
    }

    /// Writes `frames` frames of the wire's channels into the ring (padded to the stride); a mark for real data
    fn write(&mut self, data: &[f32], frames: usize, mark: Option<Mark>) {
        let (ch, stride) = (self.cfg.channels, self.cfg.stride);
        // Everything that goes out (real signal and concealment alike: the history must not have holes) feeds the
        // history of the loss concealment; a loss in progress continues from its own frozen tail
        self.conceal.push_real(&data[..frames * ch]);
        let need = frames * stride;
        let Ok(chunk) = self.ring.write_chunk_uninit(need) else {
            Counters::add(&self.counters.overflow_frames, frames as u64);
            return;
        };
        if let Some(mut m) = mark {
            m.idx = self.stream_idx;
            if self.marks.push(m).is_err() {
                // The marks ring is sized for far more than the sample ring holds; losing one only loses `heard`
            }
        }
        if stride == ch {
            chunk.fill_from_iter(data[..frames * ch].iter().copied());
        } else {
            chunk.fill_from_iter(
                (0..frames)
                    .flat_map(|f| (0..stride).map(move |c| (f, c)))
                    .map(|(f, c)| if c < ch { data[f * ch + c] } else { 0.0 }),
            );
        }
        self.stream_idx += frames as u64;
    }

    /// Why a datagram was refused (for tests and the control thread)
    pub fn check(&self, datagram: &[u8]) -> std::result::Result<(), Reject> {
        packet::parse(&self.cfg.key, self.cfg.session, datagram).map(|_| ())
    }
}
