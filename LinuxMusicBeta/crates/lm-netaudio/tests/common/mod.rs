//! A deterministic simulation of a stream: two virtual clocks (producer and consumer, in ppm off nominal), a link
//! with delay, jitter, loss, reordering and duplication, driven in virtual time. No threads, no sockets, no sleeping:
//! 60 seconds of audio take a fraction of a second, and the same seed gives the same run.

#![allow(dead_code)]

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;

use lm_base::ring::ring;
use lm_netaudio::inbound::{BufferMode, Inbound, InboundConfig, Mark};
use lm_netaudio::outbound::{OutboundConfig, OutboundCore, Sink, Wake, WakeMode, pipe};
use lm_netaudio::packet::{Codec, Key};
use lm_netaudio::playout::{Playout, PlayoutConfig};
use lm_netaudio::stats::{CounterSnapshot, Counters, LatencyMonitor};
use lm_sys_samplerate::Quality;

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub base_ns: u64,
    pub jitter_ns: u64,
    pub loss: f64,
    /// Chance that a loss is the start of a burst of this many consecutive packets
    pub burst: u32,
    pub reorder: f64,
    pub duplicate: f64,
}

impl Link {
    pub fn clean() -> Link {
        Link { base_ns: 200_000, jitter_ns: 0, loss: 0.0, burst: 1, reorder: 0.0, duplicate: 0.0 }
    }
}

struct Collect(Vec<Vec<u8>>);

impl Sink for Collect {
    fn send(&mut self, d: &[u8]) -> bool {
        self.0.push(d.to_vec());
        true
    }
}

pub struct Setup {
    pub rate: u32,
    pub channels: usize,
    pub codec: Codec,
    pub packet_frames: usize,
    pub block: usize,
    pub target: u32,
    pub producer_ppm: f64,
    pub consumer_ppm: f64,
    pub link: Link,
    pub seconds: f64,
    pub reorder_wait_ns: u64,
    pub auto: Option<(u32, u32)>,
    pub seed: u64,
    /// Keep what was played (off for the long runs: the record itself would be the growth)
    pub record: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            rate: 48000,
            channels: 2,
            codec: Codec::PcmF32,
            packet_frames: 64,
            block: 128,
            target: 384,
            producer_ppm: 0.0,
            consumer_ppm: 0.0,
            link: Link::clean(),
            seconds: 20.0,
            reorder_wait_ns: 1_000_000,
            auto: None,
            seed: 1,
            record: true,
        }
    }
}

pub struct Run {
    /// What the consumer played, left channel
    pub left: Vec<f32>,
    pub counters_in: CounterSnapshot,
    pub counters_play: CounterSnapshot,
    /// The playout's filtered fill at the end of each consumer block
    pub fill: Vec<f32>,
    pub adjs: Vec<f32>,
    /// For each consumer block: the playout's position and `heard` at its first frame
    pub positions: Vec<(Option<u64>, Option<i64>)>,
    pub target_end: u32,
    pub adjustment: f64,
}

/// Runs the stream. `signal(frame_index, channel)` is the producer's signal at its own sample counter
pub fn simulate(s: &Setup, signal: &dyn Fn(u64, usize) -> f32) -> Run {
    let key = Key::derive("sim", &[3; 16], &[4; 16]);
    let out_counters = Arc::new(Counters::default());
    let in_counters = Arc::new(Counters::default());
    let play_counters = Arc::new(Counters::default());
    let latency = Arc::new(LatencyMonitor::default());
    let wake = Wake::new(WakeMode::Poll(std::time::Duration::from_millis(1)));
    let (mut push, _midi, mut pp) = pipe(s.channels, 48000, wake, out_counters.clone(), 64);
    let mut core = OutboundCore::new(
        OutboundConfig {
            session: 1,
            key: key.clone(),
            rate: s.rate,
            codec: s.codec,
            channels: s.channels,
            stride: s.channels,
            packet_frames: s.packet_frames,
            bitrate: 128_000,
            fec: false,
            ping_every_ns: None,
        },
        out_counters,
    )
    .unwrap();
    let (rp, rc) = ring::<f32>(48000 * s.channels);
    let (mp, mc) = ring::<Mark>(8192);
    let target = Arc::new(AtomicU32::new(s.auto.map_or(s.target, |a| a.0)));
    let mut inbound = Inbound::new(
        InboundConfig {
            session: 1,
            key,
            rate: s.rate,
            codec: s.codec,
            channels: s.channels,
            stride: s.channels,
            reorder_wait_ns: s.reorder_wait_ns,
            fec: false,
            buffer: match s.auto {
                Some((min, max)) => BufferMode::Auto { min, max },
                None => BufferMode::Fixed(s.target),
            },
            packet_frames: s.packet_frames,
        },
        rp,
        mp,
        None,
        in_counters.clone(),
        latency.clone(),
        target.clone(),
    )
    .unwrap();
    let mut playout = Playout::new(
        PlayoutConfig {
            rate: s.rate,
            channels: s.channels,
            max_block: s.block,
            quality: Quality::Fastest,
            target: target.clone(),
            overrun: s.rate / 20,
            auto_max: s.auto.map(|a| a.1),
        },
        rc,
        mc,
        play_counters.clone(),
        latency,
        Arc::new(AtomicU32::new(0)),
    )
    .unwrap();

    let mut rng = Rng(s.seed.max(1));
    let fp = f64::from(s.rate) * (1.0 + s.producer_ppm * 1e-6);
    let fc = f64::from(s.rate) * (1.0 + s.consumer_ppm * 1e-6);
    let pblock = s.block;
    let cblock = s.block;
    let total_ns = (s.seconds * 1e9) as u64;
    let mut kp = 0u64;
    let mut kc = 0u64;
    let mut heap: BinaryHeap<Reverse<(u64, u64, Vec<u8>)>> = BinaryHeap::new();
    let mut order = 0u64;
    let mut burst_left = 0u32;
    let mut left = Vec::new();
    let mut fill = Vec::new();
    let mut adjs: Vec<f32> = Vec::new();
    let mut positions = Vec::new();
    let mut tmp = vec![vec![0.0f32; cblock]; s.channels];
    let mut inbuf = vec![vec![0.0f32; pblock]; s.channels];
    loop {
        let tp = (kp as f64 * pblock as f64 / fp * 1e9) as u64;
        let tc = (kc as f64 * cblock as f64 / fc * 1e9) as u64 + 3_000_000;
        let now = tp.min(tc);
        if now > total_ns {
            break;
        }
        // Deliveries due
        while let Some(Reverse((t, _, _))) = heap.peek() {
            if *t > now {
                break;
            }
            let Some(Reverse((t, _, d))) = heap.pop() else { break };
            inbound.feed(&d, t, &mut |_| {});
        }
        inbound.tick(now);
        if tp <= tc {
            for f in 0..pblock {
                for c in 0..s.channels {
                    inbuf[c][f] = signal(kp * pblock as u64 + f as u64, c);
                }
            }
            let refs: Vec<&[f32]> = inbuf.iter().map(|v| &v[..]).collect();
            push.push(&refs, pblock, (kp * pblock as u64) as i64 - 1000);
            let mut sink = Collect(Vec::new());
            core.pump(&mut pp, &mut sink, tp);
            for d in sink.0 {
                if burst_left > 0 {
                    burst_left -= 1;
                    continue;
                }
                if rng.unit() < s.link.loss {
                    burst_left = s.link.burst.saturating_sub(1);
                    continue;
                }
                let mut delay = s.link.base_ns + (rng.unit() * s.link.jitter_ns as f64) as u64;
                if rng.unit() < s.link.reorder {
                    delay += 700_000;
                }
                order += 1;
                if rng.unit() < s.link.duplicate {
                    order += 1;
                    heap.push(Reverse((tp + delay + 100_000, order, d.clone())));
                }
                heap.push(Reverse((tp + delay, order, d)));
            }
            kp += 1;
        } else {
            let mut outs: Vec<&mut [f32]> = tmp.iter_mut().map(|v| &mut v[..]).collect();
            let info = playout.pull(&mut outs, cblock);
            if s.record {
                positions.push((info.position, info.heard));
            }
            if s.record {
                left.extend_from_slice(&tmp[0][..cblock]);
                fill.push(playout.fill_frames() as f32);
                adjs.push(playout.last_adjustment() as f32);
            }
            kc += 1;
        }
    }
    let _ = &mut fill;
    Run {
        left,
        counters_in: in_counters.snapshot(),
        counters_play: play_counters.snapshot(),
        fill,
        adjs,
        positions,
        target_end: target.load(std::sync::atomic::Ordering::Relaxed),
        adjustment: playout.adjustment(),
    }
}

pub fn sine(freq: f32, amp: f32, rate: u32) -> impl Fn(u64, usize) -> f32 {
    move |i, c| {
        let f = f64::from(freq) * (1.0 + 0.01 * c as f64);
        (f64::from(amp)
            * (2.0 * std::f64::consts::PI * f * (i % (u64::from(rate) * 100)) as f64 / f64::from(rate)).sin())
            as f32
    }
}

/// The largest sample-to-sample step of `x[from..]` and how many samples are exactly zero in a row at most
pub fn max_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}
