#![allow(clippy::print_stdout, clippy::needless_range_loop, clippy::type_complexity)]
//! Nothing grows without bound (docs/streaming-audio.md, section 11): the process's resident memory is read while the stream
//! runs for minutes of virtual time with loss, reordering and jitter, and while clients come and go; and the per-packet
//! paths run under the allocation trap (any allocation panics).

mod common;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use common::*;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

/// Resident memory of the process in kilobytes: `/proc` on Linux, `ps` elsewhere
fn peak() -> i64 {
    if let Ok(s) = std::fs::read_to_string("/proc/self/statm") {
        let pages: i64 = s.split_whitespace().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
        return pages * 4;
    }
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout).trim().parse().expect("rss")
}

/// The tests share the process's peak: one at a time
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn minutes_of_a_lossy_stream_do_not_grow_the_process() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let setup = |secs: f64| Setup {
        seconds: secs,
        record: false,
        target: 960,
        producer_ppm: 150.0,
        consumer_ppm: -120.0,
        link: Link { loss: 0.03, burst: 2, reorder: 0.05, duplicate: 0.02, jitter_ns: 1_500_000, ..Link::clean() },
        reorder_wait_ns: 3_000_000,
        ..Setup::default()
    };
    let sig = sine(440.0, 0.5, 48000);
    let run = simulate(&setup(30.0), &sig);
    assert!(
        run.counters_in.lost_packets > 100 && run.counters_in.concealed_frames > 1000,
        "the link should lose packets"
    );
    let short = peak();
    // Fifty times as long: 25 minutes, 1.1 million packets, tens of thousands lost
    let run = simulate(&setup(1500.0), &sig);
    assert!(run.counters_in.lost_packets > 20_000);
    let long = peak();
    println!("resident memory after 30 s: {short} KB, after 1500 s: {long} KB");
    // Two bytes kept per packet would add up to more than 2 MB over this run; the allocator's own fluctuation between
    // runs (seen: about 1 MB either way) is under that
    assert!(long - short <= 2048, "the process grew with time: {short} KB -> {long} KB");
}

#[test]
fn the_per_packet_paths_allocate_nothing() {
    use lm_base::ring::ring;
    use lm_netaudio::inbound::{BufferMode, Inbound, InboundConfig, Mark};
    use lm_netaudio::outbound::{OutboundConfig, OutboundCore, Sink, Wake, WakeMode, pipe};
    use lm_netaudio::packet::{Codec, Key};
    use lm_netaudio::stats::{Counters, LatencyMonitor};
    use std::sync::Arc;
    use std::sync::atomic::AtomicU32;

    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    struct Slots(Vec<Vec<u8>>, usize);
    impl Sink for Slots {
        fn send(&mut self, d: &[u8]) -> bool {
            let n = self.0.len();
            let slot = &mut self.0[self.1 % n];
            slot.clear();
            slot.extend_from_slice(d);
            self.1 += 1;
            true
        }
    }
    let mut codecs = vec![Codec::PcmF32, Codec::PcmS24, Codec::PcmS16, Codec::Lossless];
    if cfg!(feature = "opus") {
        codecs.push(Codec::Opus);
    }
    for codec in codecs {
        let key = Key::derive("m", &[1; 16], &[2; 16]);
        let counters = Arc::new(Counters::default());
        let wake = Wake::new(WakeMode::Poll(std::time::Duration::from_millis(1)));
        let frames = if codec == Codec::Opus { 120 } else { 64 };
        let (mut push, _m, mut pp) = pipe(2, 48000, wake, counters.clone(), frames);
        let mut core = OutboundCore::new(
            OutboundConfig {
                session: 1,
                key: key.clone(),
                rate: 48000,
                codec,
                channels: 2,
                stride: 2,
                packet_frames: frames,
                bitrate: 128_000,
                fec: false,
                ping_every_ns: Some(1_000_000_000),
            },
            counters.clone(),
        )
        .unwrap();
        let (rp, mut rc) = ring::<f32>(48000 * 2);
        let (mp, mut mc) = ring::<Mark>(8192);
        let mut inbound = Inbound::new(
            InboundConfig {
                session: 1,
                key,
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
            Arc::new(AtomicU32::new(0)),
        )
        .unwrap();
        // (`vec![v; 4]` would clone the first and lose its capacity)
        let mut sink = Slots((0..4).map(|_| Vec::with_capacity(1300)).collect(), 0);
        let sig = sine(440.0, 0.4, 48000);
        let mut block = vec![vec![0.0f32; frames]; 2];
        let mut now = 0u64;
        let mut fed = 0;
        for k in 0..6000u64 {
            for f in 0..frames {
                for (c, v) in block.iter_mut().enumerate() {
                    v[f] = sig(k * frames as u64 + f as u64, c);
                }
            }
            let refs: Vec<&[f32]> = block.iter().map(|v| &v[..]).collect();
            now += 1_333_333;
            let lost = k % 7 == 3;
            let at = sink.1 % 4;
            // The sender and the receiver, under the trap: a datagram in, a datagram out, a loss concealed
            assert_no_alloc(|| {
                push.push(&refs, frames, i64::MIN);
                core.pump(&mut pp, &mut sink, now);
                if !lost {
                    inbound.feed(&sink.0[at], now, &mut |_| {});
                }
                inbound.tick(now);
            });
            fed += 1;
            let n = rc.slots();
            if let Ok(ch) = rc.read_chunk(n) {
                ch.commit_all();
            }
            while mc.pop().is_ok() {}
        }
        assert_eq!(fed, 6000);
        let s = counters.snapshot();
        assert!(
            s.lost_packets > 500 && s.concealed_frames > 10_000,
            "{codec:?}: the losses were not concealed ({s:?})"
        );
    }
}
