#![allow(clippy::print_stdout, clippy::needless_range_loop, clippy::type_complexity)]
//! Real sockets on the loopback: what is sent is what arrives, bit for bit, over UDP and over TCP, for every codec
//! that promises it.

use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lm_base::ring::ring;
use lm_netaudio::inbound::{BufferMode, Inbound, InboundConfig, Mark};
use lm_netaudio::link::{Clock, Source, TcpSink, TcpSource, UdpSink, UdpSource, spawn_inbound};
use lm_netaudio::outbound::{OutSession, OutboundConfig, OutboundCore, Sink, Slot, Wake, WakeMode, pipe, spawn_sender};
use lm_netaudio::packet::{Codec, Key};
use lm_netaudio::stats::{Counters, LatencyMonitor};

fn grid(i: u64, c: usize) -> f32 {
    // Music-like on the 24-bit grid: two tones and a little noise
    let t = i as f64 / 48000.0;
    let v = 0.3 * (2.0 * std::f64::consts::PI * (220.0 + c as f64) * t).sin()
        + 0.1 * (2.0 * std::f64::consts::PI * 1700.0 * t).sin()
        + 0.0003 * (((i.wrapping_mul(2654435761) >> 7) & 0xffff) as f64 / 32768.0 - 1.0);
    ((v * 8_388_608.0).round() / 8_388_608.0) as f32
}

fn run(codec: Codec, tcp: bool) {
    let key = Key::derive("net", &[5; 16], &[6; 16]);
    let ch = 2;
    let packet_frames = 96;
    let total_blocks = 600usize;
    let block = 96;
    let counters_out = Arc::new(Counters::default());
    let counters_in = Arc::new(Counters::default());
    let wake = Wake::new(WakeMode::Unpark);
    let (mut push, _m, out_pipe) = pipe(ch, 48000, wake.clone(), counters_out.clone(), block);
    let slot: Slot = Arc::new(Mutex::new(None));
    let stop = Arc::new(AtomicBool::new(false));
    let ended = Arc::new(AtomicBool::new(false));
    let clock = Clock::new();

    let (sink, source): (Box<dyn Sink>, Box<dyn Source>) = if tcp {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let (s, _) = l.accept().unwrap();
        let _ = c.set_nodelay(true);
        (Box::new(TcpSink::new(c, 1 << 20, Duration::from_secs(5), ended.clone())), Box::new(TcpSource::new(s)))
    } else {
        let a = Arc::new(UdpSocket::bind("127.0.0.1:0").unwrap());
        let b = Arc::new(UdpSocket::bind("127.0.0.1:0").unwrap());
        b.set_read_timeout(Some(Duration::from_millis(2))).unwrap();
        let (pa, pb) = (a.local_addr().unwrap(), b.local_addr().unwrap());
        (Box::new(UdpSink { socket: a, peer: pb }), Box::new(UdpSource { socket: b, peer: pa }))
    };
    let core = OutboundCore::new(
        OutboundConfig {
            session: 9,
            key: key.clone(),
            rate: 48000,
            codec,
            channels: ch,
            stride: ch,
            packet_frames,
            bitrate: 128_000,
            fec: false,
            ping_every_ns: None,
        },
        counters_out.clone(),
    )
    .unwrap();
    *slot.lock().unwrap() = Some(OutSession { core, sink });
    let sender_stop = Arc::new(AtomicBool::new(false));
    let sender = spawn_sender("t-send", out_pipe, slot, wake, sender_stop.clone(), clock).unwrap();

    let (rp, mut rc) = ring::<f32>(48000 * ch);
    let (mp, _mc) = ring::<Mark>(8192);
    let inbound = Inbound::new(
        InboundConfig {
            session: 9,
            key,
            rate: 48000,
            codec,
            channels: ch,
            stride: ch,
            reorder_wait_ns: 2_000_000,
            fec: false,
            buffer: BufferMode::Fixed(480),
            packet_frames,
        },
        rp,
        mp,
        None,
        counters_in.clone(),
        Arc::new(LatencyMonitor::default()),
        Arc::new(AtomicU32::new(0)),
    )
    .unwrap();
    let reply: Box<dyn Sink> = Box::new(Null);
    let rx = spawn_inbound("t-recv", inbound, source, reply, clock, stop.clone(), ended, 100_000).unwrap();

    let mut got: Vec<f32> = Vec::new();
    let start = Instant::now();
    let mut block_buf = vec![vec![0.0f32; block]; ch];
    for b in 0..total_blocks {
        for (c, v) in block_buf.iter_mut().enumerate() {
            for (f, x) in v.iter_mut().enumerate() {
                *x = grid((b * block + f) as u64, c);
            }
        }
        let refs: Vec<&[f32]> = block_buf.iter().map(|v| &v[..]).collect();
        assert!(push.push(&refs, block, i64::MIN), "the ring had no room");
        // About 3x real time, which the loopback keeps up with
        std::thread::sleep(Duration::from_micros(600));
        let n = rc.slots();
        if let Ok(chunk) = rc.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            got.extend_from_slice(a);
            got.extend_from_slice(b);
            chunk.commit_all();
        }
    }
    let want = total_blocks * block * ch;
    while got.len() < want && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(2));
        let n = rc.slots();
        if let Ok(chunk) = rc.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            got.extend_from_slice(a);
            got.extend_from_slice(b);
            chunk.commit_all();
        }
    }
    stop.store(true, Ordering::Release);
    sender_stop.store(true, Ordering::Release);
    let _ = rx.join();
    let _ = sender.join();
    let snap = counters_in.snapshot();
    assert_eq!(snap.lost_packets, 0, "{codec:?} tcp={tcp}: lost {snap:?}");
    assert_eq!(snap.rejected, 0, "{codec:?} tcp={tcp}: rejected");
    assert_eq!(got.len(), want, "{codec:?} tcp={tcp}: length");
    for i in 0..want {
        let (f, c) = (i / ch, i % ch);
        assert_eq!(got[i].to_bits(), grid(f as u64, c).to_bits(), "{codec:?} tcp={tcp}: sample {i}");
    }
}

struct Null;
impl Sink for Null {
    fn send(&mut self, _: &[u8]) -> bool {
        true
    }
}

#[test]
fn udp_is_bit_exact_for_every_lossless_codec() {
    for codec in [Codec::PcmF32, Codec::PcmS24, Codec::Lossless] {
        run(codec, false);
    }
}

#[test]
fn tcp_is_bit_exact_for_every_lossless_codec() {
    for codec in [Codec::PcmF32, Codec::PcmS24, Codec::Lossless] {
        run(codec, true);
    }
}
