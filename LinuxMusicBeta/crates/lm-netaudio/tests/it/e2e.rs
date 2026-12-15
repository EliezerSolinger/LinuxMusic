#![allow(clippy::print_stdout, clippy::needless_range_loop, clippy::type_complexity)]
//! The whole chain on the loopback with real threads, sockets and time: an engine thread at the server's block size, a
//! client thread at the client card's, the hub and the client in between.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lm_netaudio::inbound::BufferMode;
use lm_netaudio::{AudioClient, ClientConfig, HubConfig, StreamSpec, Transport, audio_hub};

use crate::common;

const RATE: u32 = 48000;

#[derive(Clone)]
struct Rig {
    transport: Transport,
    down: StreamSpec,
    up: StreamSpec,
    secs: f64,
    cable: bool,
    engine_block: usize,
    client_block: usize,
    /// Jitter target of both ends, frames. 30 ms: these tests check what the signal goes through, not how little
    /// delay it has; at 5 ms a machine busy with other work starves the test's own threads
    buffer: u32,
}

impl Rig {
    fn new(transport: Transport, down: StreamSpec, up: StreamSpec) -> Self {
        Self { transport, down, up, secs: 4.0, cable: false, engine_block: 128, client_block: 64, buffer: 1440 }
    }
}

#[allow(dead_code)]
struct Outcome {
    /// What the engine received from the client (channel 0), with the server position of its first frame
    engine_in: Vec<(u64, f32)>,
    client_out: Vec<f32>,
    lags: Vec<Option<i64>>,
    /// For each engine block: its position and the lag measured for it
    raw_lags: Vec<(u64, Option<i64>)>,
    server_down: lm_netaudio::stats::CounterSnapshot,
    server_up: lm_netaudio::stats::CounterSnapshot,
    client_down: lm_netaudio::stats::CounterSnapshot,
    report: lm_netaudio::stats::LatencyReport,
    midi: Vec<(u64, lm_netaudio::inbound::RemoteMidi)>,
    /// The client's playout position at the start of each client block
    client_positions: Vec<Option<u64>>,
}

fn pace(next: &mut Instant, period: Duration) {
    *next += period;
    let now = Instant::now();
    if *next > now {
        std::thread::sleep(*next - now);
    }
}

fn run_rig(
    rig: &Rig,
    engine_out: impl Fn(u64) -> f32 + Send + 'static,
    client_in: impl Fn(u64) -> f32 + Send + 'static,
    mut midi_script: impl FnMut(&mut lm_netaudio::MidiSender, u64) + Send + 'static,
) -> Outcome {
    let mut hub_cfg = HubConfig::new(RATE, 2, 2, "token");
    hub_cfg.bind = "127.0.0.1:0".parse().unwrap();
    hub_cfg.buffer_up = BufferMode::Fixed(rig.buffer);
    let (server, mut device) = audio_hub(hub_cfg).unwrap();
    let mut cfg = ClientConfig::new(server.local_addr(), "token", RATE);
    cfg.transport = rig.transport;
    cfg.down = rig.down;
    cfg.up = rig.up;
    cfg.buffer = BufferMode::Fixed(rig.buffer);
    cfg.in_latency = if rig.cable { rig.client_block as u32 } else { 0 };
    let mut client = AudioClient::connect(cfg).unwrap();
    let mut audio = client.take_audio().unwrap();
    let mut midi = client.take_midi().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let t0 = Instant::now();

    let (stop_e, rigc) = (stop.clone(), rig.clone());
    let engine = std::thread::spawn(move || {
        let block = rigc.engine_block;
        let mut ins = vec![vec![0.0f32; block]; 2];
        let mut outs = vec![vec![0.0f32; block]; 2];
        let mut log = Vec::new();
        let mut lags = Vec::new();
        let mut raw: Vec<(u64, Option<i64>)> = Vec::new();
        let mut midi_log = Vec::new();
        let mut next = Instant::now();
        while !stop_e.load(Ordering::Relaxed) {
            let pos = device.position();
            let mut refs: Vec<&mut [f32]> = ins.iter_mut().map(|v| &mut v[..]).collect();
            let info = device.begin_block(block, &mut refs);
            if info.connected && !info.damaged {
                for (f, x) in ins[0].iter().enumerate() {
                    log.push((pos + f as u64, *x));
                }
            }
            lags.push(info.lag_smooth);
            raw.push((pos, info.lag_frames));
            while let Ok(m) = device.midi().pop() {
                midi_log.push((pos, m));
            }
            for f in 0..block {
                outs[0][f] = engine_out(pos + f as u64);
            }
            let o: Vec<&[f32]> = outs.iter().map(|v| &v[..]).collect();
            device.end_block(block, &o);
            pace(&mut next, Duration::from_secs_f64(block as f64 / f64::from(RATE)));
        }
        (log, lags, midi_log, raw, device)
    });

    let (stop_c, rigc) = (stop.clone(), rig.clone());
    let clock = Instant::now();
    let client_thread = std::thread::spawn(move || {
        let block = rigc.client_block;
        let mut ins = vec![vec![0.0f32; block]; 2];
        let mut outs = vec![vec![0.0f32; block]; 2];
        let mut rec = Vec::new();
        let mut positions = Vec::new();
        let mut next = Instant::now();
        let mut n = 0u64;
        while !stop_c.load(Ordering::Relaxed) {
            if rigc.cable {
                ins[0].copy_from_slice(&outs[0]);
                ins[1].copy_from_slice(&outs[1]);
            } else {
                for f in 0..block {
                    ins[0][f] = client_in(n * block as u64 + f as u64);
                }
            }
            let iref: Vec<&[f32]> = ins.iter().map(|v| &v[..]).collect();
            let mut oref: Vec<&mut [f32]> = outs.iter_mut().map(|v| &mut v[..]).collect();
            let host = clock.elapsed().as_nanos() as u64;
            let info = audio.process_block(&iref, &mut oref, block, host);
            positions.push(info.position);
            rec.extend_from_slice(&outs[0]);
            midi_script(&mut midi, host);
            n += 1;
            pace(&mut next, Duration::from_secs_f64(block as f64 / f64::from(RATE)));
        }
        (rec, positions)
    });

    std::thread::sleep(Duration::from_secs_f64(rig.secs));
    let report = server.latency().report();
    let (sd, su) = (server.down_counters().snapshot(), server.up_counters().snapshot());
    let cd = client.down_counters().snapshot();
    stop.store(true, Ordering::Release);
    let (engine_in, lags, midi_log, raw_lags, _d) = engine.join().unwrap();
    let (client_out, client_positions) = client_thread.join().unwrap();
    let _ = t0;
    drop(client);
    drop(server);
    Outcome {
        engine_in,
        client_out,
        lags,
        raw_lags,
        server_down: sd,
        server_up: su,
        client_down: cd,
        report,
        midi: midi_log,
        client_positions,
    }
}

/// A run in which nothing starved: on a machine so busy that the test's own threads miss their deadlines, the audio
/// chain does what it is designed to do (fades, re-primes) and the exact-signal checks do not apply to that run. A
/// fault in the code repeats in every attempt, a busy machine does not
fn clean(o: &Outcome) -> bool {
    o.client_down.underruns == 0 && o.server_up.underruns == 0 && o.client_down.skips == 0 && o.server_up.skips == 0
}

const ATTEMPTS: usize = 4;

fn tone(f: f64, amp: f64) -> impl Fn(u64) -> f32 + Send + 'static {
    move |i| {
        (amp * (2.0 * std::f64::consts::PI * f * (i % (u64::from(RATE) * 100)) as f64 / f64::from(RATE)).sin()) as f32
    }
}

fn own_step(f: f32, amp: f32) -> f32 {
    2.0 * amp * (std::f32::consts::PI * f / RATE as f32).sin()
}

fn check_tone(name: &str, x: &[f32], f: f32, amp: f32) {
    let tail = &x[x.len() / 3..];
    assert!(tail.len() > 10000, "{name}: only {} samples", tail.len());
    let step = common::max_step(tail);
    let peak = tail.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(step <= own_step(f, amp) * 1.03, "{name}: step {step} vs {}", own_step(f, amp));
    assert!((peak - amp).abs() < 0.01, "{name}: peak {peak}");
}

#[test]
fn audio_goes_both_ways_over_every_transport_and_codec() {
    let mut cases: Vec<(&str, Transport, StreamSpec, StreamSpec)> = vec![
        ("udp pcm24", Transport::Udp, StreamSpec::pcm24(64), StreamSpec::pcm24(64)),
        ("udp f32", Transport::Udp, StreamSpec::f32(64), StreamSpec::f32(64)),
        ("udp lossless", Transport::Udp, StreamSpec::lossless(64), StreamSpec::lossless(64)),
        ("tcp lossless", Transport::Tcp, StreamSpec::lossless(128), StreamSpec::lossless(64)),
    ];
    if cfg!(feature = "opus") {
        cases.push(("tcp opus", Transport::Tcp, StreamSpec::opus(128_000, 240), StreamSpec::opus(128_000, 120)));
    }
    for (name, transport, down, up) in cases {
        let mut run = None;
        for _ in 0..ATTEMPTS {
            let o = run_rig(&Rig::new(transport, down, up), tone(440.0, 0.5), tone(1000.0, 0.4), |_, _| {});
            if clean(&o) {
                run = Some(o);
                break;
            }
        }
        let o = run.unwrap_or_else(|| panic!("{name}: every attempt starved"));
        check_tone(&format!("{name} downlink"), &o.client_out, 440.0, 0.5);
        let upl: Vec<f32> = o.engine_in.iter().map(|x| x.1).collect();
        check_tone(&format!("{name} uplink"), &upl, 1000.0, 0.4);
        assert_eq!(o.client_down.lost_packets, 0, "{name}: downlink lost packets");
        assert_eq!(o.server_up.lost_packets, 0, "{name}: uplink lost packets");
        assert!(o.server_down.sent_packets > 100, "{name}");
        assert_eq!(o.server_down.dropped_frames, 0, "{name}");
    }
}

#[test]
fn the_measured_lag_places_an_input_where_the_musician_heard_it() {
    // A cable from the client's output to its input (one client block of device latency, which the configuration
    // declares), a pulse sent down at position P: the input that carries it reaches the engine at S1, and
    // `S1 - lag` must be P
    let mut rig = Rig::new(Transport::Udp, StreamSpec::f32(64), StreamSpec::f32(64));
    rig.cable = true;
    rig.secs = 6.0;
    let pulse_at = 4 * u64::from(RATE) / 128 * 128 + 10;
    let mut run = None;
    for _ in 0..ATTEMPTS {
        let o = run_rig(&rig, move |i| if i == pulse_at { 1.0 } else { 0.0 }, |_| 0.0, |_, _| {});
        if clean(&o) {
            run = Some(o);
            break;
        }
    }
    let o = run.expect("every attempt starved");
    // The pulse's arrival at the engine: the strongest sample after the pulse was sent
    let (s1, peak) = o
        .engine_in
        .iter()
        .filter(|(p, _)| *p > pulse_at)
        .fold((0u64, 0.0f32), |m, (p, x)| if x.abs() > m.1 { (*p, x.abs()) } else { m });
    assert!(peak > 0.3, "the pulse never came back (peak {peak})");
    // On the downlink: the pulse comes out of the client in a block whose position says where it was sent
    let k = o.client_out.iter().position(|x| x.abs() > 0.3).expect("the pulse never reached the client's output");
    let (blk, off) = (k / 64, k % 64);
    let p_client = o.client_positions[blk].expect("no position") + off as u64;
    println!("client output got the pulse at sample {k}: position {p_client} vs sent {pulse_at}");
    assert!((p_client as i64 - pulse_at as i64).abs() <= 3, "the client's position for the pulse is {p_client}");
    // The lag measured for the very block the pulse arrived in (the smoothed value follows the buffers' fill, which
    // moves when the machine is busy; the per-block one is exact for its block)
    let lag =
        o.raw_lags.iter().rev().find(|(p, _)| *p <= s1).and_then(|(_, l)| *l).expect("no lag measured at the pulse");
    let placed = s1 as i64 - lag;
    println!(
        "pulse sent at {pulse_at}, back at {s1} (round trip {} frames = {:.1} ms), lag {lag}, placed at {placed}; report {:?}",
        s1 - pulse_at,
        (s1 - pulse_at) as f64 * 1000.0 / f64::from(RATE),
        o.report
    );
    assert!((placed - pulse_at as i64).abs() <= 16, "placed at {placed}, the pulse was at {pulse_at}");
    let rt_ms = (s1 - pulse_at) as f64 * 1000.0 / f64::from(RATE);
    // The display's figure (the lag it measures plus the engine's block) agrees with the round trip the pulse took
    let shown = o.report.monitor_round_trip_ms.expect("no monitor round trip");
    assert!(
        (shown - rt_ms - 128.0 * 1000.0 / 48000.0).abs() < 6.0,
        "the monitor shows {shown} ms, the pulse took {rt_ms} ms"
    );
    assert!(o.report.network_rtt_ms.is_some(), "no ping answered");
}

#[test]
fn midi_arrives_stamped_with_what_the_musician_heard() {
    let rig = Rig::new(Transport::Udp, StreamSpec::pcm24(64), StreamSpec::pcm24(64));
    let mut run = None;
    for _ in 0..ATTEMPTS {
        let mut sent = 0;
        let o = run_rig(
            &rig,
            tone(440.0, 0.3),
            |_| 0.0,
            move |m, host| {
                // One note every 200 ms of the client's clock, after a second
                if host > 1_000_000_000 + sent * 200_000_000 && sent < 8 {
                    assert!(m.send(&[0x90, 60 + sent as u8, 100], host));
                    sent += 1;
                }
            },
        );
        if clean(&o) {
            run = Some(o);
            break;
        }
    }
    let o = run.expect("every attempt starved");
    assert_eq!(o.midi.len(), 8, "events: {:?}", o.midi.len());
    for (i, (_, m)) in o.midi.iter().enumerate() {
        assert_eq!(m.bytes, [0x90, 60 + i as u8, 100]);
    }
    // Successive notes are 200 ms of the client's clock apart: that many frames of what was heard, give or take a block
    for w in o.midi.windows(2) {
        let d = w[1].1.heard - w[0].1.heard;
        assert!((d - 9600).abs() <= 130, "heard differs by {d}");
    }
    // What was heard is in the past of the server's position at arrival
    for (s, m) in &o.midi {
        assert!((*s as i64) > m.heard, "heard {} is not before the server's position {s}", m.heard);
    }
}
