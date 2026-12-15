//! What the client costs, per second of 48 kHz stereo in and out, and how well the lossless codec packs real audio.
//!
//! `cargo run --release -p lm-netaudio --example client_cost` (a release build: the numbers are for the shipped code).
//! The Bobcat figures in docs/streaming-audio.md are these times scaled by the stated factor: this prints the
//! measurement, the document gives the estimate.

#![allow(clippy::print_stdout)]

use std::net::UdpSocket;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::Instant;

use lm_base::ring::ring;
use lm_netaudio::inbound::{BufferMode, Inbound, InboundConfig, Mark};
use lm_netaudio::lossless;
use lm_netaudio::outbound::{OutboundConfig, OutboundCore, Sink, Wake, WakeMode, pipe};
use lm_netaudio::packet::{Codec, Key};
use lm_netaudio::playout::{Playout, PlayoutConfig};
use lm_netaudio::stats::{Counters, LatencyMonitor};
use lm_sys_samplerate::Quality;

/// 16 or 24-bit PCM wav to floats, per channel
fn read_wav(path: &str) -> Option<(Vec<Vec<f32>>, u32)> {
    let b = std::fs::read(path).ok()?;
    let (mut at, mut ch, mut bits, mut rate) = (12usize, 0usize, 0usize, 0u32);
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let len = u32::from_le_bytes(b[at + 4..at + 8].try_into().ok()?) as usize;
        if id == b"fmt " {
            ch = usize::from(u16::from_le_bytes([b[at + 10], b[at + 11]]));
            rate = u32::from_le_bytes(b[at + 12..at + 16].try_into().ok()?);
            bits = usize::from(u16::from_le_bytes([b[at + 22], b[at + 23]]));
        } else if id == b"data" {
            let data = &b[at + 8..(at + 8 + len).min(b.len())];
            let w = bits / 8;
            let frames = data.len() / (w * ch);
            let mut out = vec![Vec::with_capacity(frames); ch];
            for f in 0..frames {
                for (c, o) in out.iter_mut().enumerate() {
                    let s = &data[(f * ch + c) * w..(f * ch + c + 1) * w];
                    o.push(match bits {
                        16 => f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0,
                        24 => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
                        _ => return None,
                    });
                }
            }
            return Some((out, rate));
        }
        at += 8 + len + (len & 1);
    }
    None
}

fn stereo_from(path: &str, seconds: usize) -> Option<Vec<f32>> {
    let (c, _) = read_wav(path)?;
    let n = (48000 * seconds).min(c[0].len() * 8);
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        let l = c[0][i % c[0].len()];
        let r = c.get(1).map_or(c[0][i % c[0].len()] * 0.8, |r| r[i % r.len()]);
        out.push(l);
        out.push(r);
    }
    Some(out)
}

struct Cap(Vec<Vec<u8>>);
impl Sink for Cap {
    fn send(&mut self, d: &[u8]) -> bool {
        self.0.push(d.to_vec());
        true
    }
}

struct Null;
impl Sink for Null {
    fn send(&mut self, _: &[u8]) -> bool {
        true
    }
}

fn ratio(name: &str, x: &[f32], block: usize) {
    let (mut enc, mut bytes) = (lossless::Encoder::new(), Vec::new());
    let (mut total, mut raw) = (0usize, 0usize);
    for chunk in x.chunks_exact(block * 2) {
        enc.encode(chunk, block, 2, &mut bytes);
        total += bytes.len();
        raw += block * 2 * 3;
    }
    println!("  lossless {name:<34} block {block:>3}: {:5.1} % of 24-bit PCM", 100.0 * total as f64 / raw as f64);
}

fn main() {
    let seconds = 20;
    let drums = stereo_from("crates/lm-dsp/ab/data/drums.wav", seconds);
    let bass = stereo_from("../refs/datasets/IDMT-SMT-Bass/extracted/PS/SP/BS_3_EQ_2_SP_NO_3_7.wav", seconds)
        .or_else(|| stereo_from("../../refs/datasets/IDMT-SMT-Bass/extracted/PS/SP/BS_3_EQ_2_SP_NO_3_7.wav", seconds));
    // The test signal for the CPU: the bass recording (24-bit, every bit in use), or a synthetic mix
    let mut x: Vec<f32> = bass.clone().unwrap_or_else(|| {
        (0..48000 * seconds * 2)
            .map(|i| (((i / 2) as f32) * 0.03).sin() * 0.3 + (((i / 2) as f32) * 0.31).sin() * 0.05)
            .collect()
    });
    for v in &mut x {
        *v = (*v * 8_388_608.0).round() / 8_388_608.0;
    }
    println!("Lossless ratio on audio (the share of the raw 24-bit PCM that is sent):");
    if let Some(d) = &drums {
        let d: Vec<f32> = d.iter().map(|v| (*v * 8_388_608.0).round() / 8_388_608.0).collect();
        for b in [64, 128, 192] {
            ratio("drums (a 16-bit file in 24 bits: kind)", &d, b);
        }
    }
    for b in [64, 128, 192] {
        ratio("bass guitar, 24-bit recording", &x, b);
    }
    let mut s = 1u64;
    let noise: Vec<f32> = (0..48000 * 2 * 4)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (((s >> 8) as i32 % 8_000_000) as f32) / 8_388_608.0
        })
        .collect();
    ratio("white noise (worst case)", &noise, 128);

    println!(
        "\nClient CPU per second of 48 kHz stereo, in and out (this machine, one core; the stages of the client):"
    );
    let socket_a = UdpSocket::bind("127.0.0.1:0").unwrap();
    let socket_b = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket_b.set_read_timeout(Some(std::time::Duration::from_millis(100))).unwrap();
    let dest = socket_b.local_addr().unwrap();
    let payload = [0u8; 400];
    let mut buf = [0u8; 2048];
    let n = 30000;
    let t = Instant::now();
    for _ in 0..n {
        socket_a.send_to(&payload, dest).unwrap();
        socket_b.recv_from(&mut buf).unwrap();
    }
    let per_pair = t.elapsed().as_secs_f64() / f64::from(n);
    println!(
        "  one datagram sent and received on the loopback: {:.1} us (both sides; a half each way)",
        per_pair * 1e6
    );

    let mut cases = vec![
        (Codec::PcmF32, 64, Quality::Fastest),
        (Codec::PcmS24, 64, Quality::Fastest),
        (Codec::Lossless, 64, Quality::Fastest),
        (Codec::Lossless, 128, Quality::Fastest),
    ];
    cases.push((Codec::PcmS24, 64, Quality::Medium));
    #[cfg(feature = "opus")]
    cases.push((Codec::Opus, 120, Quality::Fastest));
    println!(
        "  {:<22} {:>9} {:>9} {:>9} {:>9} {:>9} {:>9}",
        "codec / packet / resampler", "down MAC+dec", "pull", "up enc+MAC", "syscalls", "total", "% of core"
    );
    for (codec, frames, quality) in cases {
        let key = Key::derive("c", &[1; 16], &[2; 16]);
        let counters = Arc::new(Counters::default());
        // The datagrams of `seconds` of audio, made once
        let wake = Wake::new(WakeMode::Poll(std::time::Duration::from_millis(1)));
        let (mut push, _m, mut pp) = pipe(2, 48000, wake, counters.clone(), frames);
        let mk = || OutboundConfig {
            session: 1,
            key: key.clone(),
            rate: 48000,
            codec,
            channels: 2,
            stride: 2,
            packet_frames: frames,
            bitrate: 128_000,
            fec: false,
            ping_every_ns: None,
        };
        let mut core = OutboundCore::new(mk(), counters.clone()).unwrap();
        let mut cap = Cap(Vec::new());
        let blocks = x.len() / 2 / frames;
        let mut up_time = 0.0;
        let mut block = vec![vec![0.0f32; frames]; 2];
        for k in 0..blocks {
            for f in 0..frames {
                block[0][f] = x[(k * frames + f) * 2];
                block[1][f] = x[(k * frames + f) * 2 + 1];
            }
            let refs: Vec<&[f32]> = block.iter().map(|v| &v[..]).collect();
            let t = Instant::now();
            push.push(&refs, frames, 0);
            if k % 2 == 0 {
                core.pump(&mut pp, &mut Null, 0);
            } else {
                core.pump(&mut pp, &mut cap, 0);
            }
            up_time += t.elapsed().as_secs_f64();
        }
        // Remake the datagrams cleanly (every packet captured) for the downlink
        let (mut push2, _m2, mut pp2) =
            pipe(2, 48000, Wake::new(WakeMode::Poll(std::time::Duration::from_millis(1))), counters.clone(), frames);
        let mut core2 = OutboundCore::new(mk(), counters.clone()).unwrap();
        let mut cap2 = Cap(Vec::new());
        for k in 0..blocks {
            for f in 0..frames {
                block[0][f] = x[(k * frames + f) * 2];
                block[1][f] = x[(k * frames + f) * 2 + 1];
            }
            let refs: Vec<&[f32]> = block.iter().map(|v| &v[..]).collect();
            push2.push(&refs, frames, 0);
            core2.pump(&mut pp2, &mut cap2, 0);
        }
        let (rp, rc) = ring::<f32>(48000 * 2);
        let (mp, mc) = ring::<Mark>(8192);
        let target = Arc::new(AtomicU32::new(0));
        let mut inbound = Inbound::new(
            InboundConfig {
                session: 1,
                key: key.clone(),
                rate: 48000,
                codec,
                channels: 2,
                stride: 2,
                reorder_wait_ns: 1_000_000,
                fec: false,
                buffer: BufferMode::Fixed(480),
                packet_frames: frames,
            },
            rp,
            mp,
            None,
            counters.clone(),
            Arc::new(LatencyMonitor::default()),
            target.clone(),
        )
        .unwrap();
        let mut playout = Playout::new(
            PlayoutConfig { rate: 48000, channels: 2, max_block: 256, quality, target, overrun: 2400, auto_max: None },
            rc,
            mc,
            counters.clone(),
            Arc::new(LatencyMonitor::default()),
            Arc::new(AtomicU32::new(0)),
        )
        .unwrap();
        let (mut feed_time, mut pull_time) = (0.0, 0.0);
        let mut out = vec![vec![0.0f32; 64]; 2];
        let mut now = 0u64;
        let mut pulled = 0usize;
        for d in &cap2.0 {
            now += 1_333_333;
            let t = Instant::now();
            inbound.feed(d, now, &mut |_| {});
            feed_time += t.elapsed().as_secs_f64();
            // The consumer's blocks of 64 for the frames that arrived
            while pulled + 64 <= (now as f64 / 1e9 * 48000.0) as usize * frames / frames {
                let mut o: Vec<&mut [f32]> = out.iter_mut().map(|v| &mut v[..]).collect();
                let t = Instant::now();
                playout.pull(&mut o, 64);
                pull_time += t.elapsed().as_secs_f64();
                pulled += 64;
            }
        }
        let audio_seconds = (cap2.0.len() * frames) as f64 / 48000.0;
        let packets_per_s = 48000.0 / frames as f64;
        let sys = packets_per_s * per_pair; // one send and one receive per packet pair, each direction
        let (down, pull, up) =
            (feed_time / audio_seconds, pull_time / audio_seconds, up_time / (blocks * frames) as f64 * 48000.0);
        let total = down + pull + up + sys;
        println!(
            "  {:<22} {:>9.2} ms {:>6.2} ms {:>8.2} ms {:>6.2} ms {:>6.2} ms {:>8.2} %",
            format!("{codec:?} / {frames} / {quality:?}"),
            down * 1e3,
            pull * 1e3,
            up * 1e3,
            sys * 1e3,
            total * 1e3,
            total * 100.0
        );
    }
    println!("  (ms of CPU per second of audio; % is of one core of this machine)");
}
