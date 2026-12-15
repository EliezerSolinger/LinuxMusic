#![allow(clippy::print_stdout, clippy::needless_range_loop, clippy::type_complexity)]
//! The stream in virtual time (docs/streaming-audio.md, section 11): drift, jitter, loss, reorder, concealment.

use crate::common;
use common::*;
use lm_netaudio::packet::Codec;

fn own_step(freq: f32, amp: f32) -> f32 {
    2.0 * amp * (std::f32::consts::PI * freq / 48000.0).sin()
}

#[test]
fn drift_of_200_ppm_either_way_is_absorbed_without_a_dropout() {
    for (p, c) in
        [(200.0, -200.0), (-200.0, 200.0), (200.0, 0.0), (0.0, -200.0), (200.0, 200.0), (0.0, 0.0), (-200.0, -200.0)]
    {
        let s = Setup {
            producer_ppm: p,
            consumer_ppm: c,
            seconds: 60.0,
            link: Link { jitter_ns: 600_000, ..Link::clean() },
            ..Setup::default()
        };
        let run = simulate(&s, &sine(440.0, 0.5, 48000));
        let tag = format!("producer {p:+} ppm, consumer {c:+} ppm");
        assert_eq!(run.counters_play.underruns, 0, "{tag}: underruns");
        assert_eq!(run.counters_play.skips, 0, "{tag}: skips");
        assert_eq!(run.counters_in.lost_packets, 0, "{tag}: lost");
        assert_eq!(run.counters_in.concealed_frames, 0, "{tag}: concealed");
        // The loop found the drift: the integrator holds (about) the clocks' difference, as the ratio adjustment
        let drift = (p - c) * 1e-6;
        assert!((run.adjustment - drift).abs() < 60e-6, "{tag}: adjustment {} vs drift {}", run.adjustment, drift);
        // No step in the signal after the start
        let tail = &run.left[run.left.len() / 10..];
        let step = max_step(tail);
        assert!(step < own_step(440.0, 0.5) * 1.02, "{tag}: step {step}");
        assert!(tail.iter().fold(0.0f32, |m, x| m.max(x.abs())) < 0.51, "{tag}: amplitude");
        assert!(tail.iter().fold(0.0f32, |m, x| m.max(x.abs())) > 0.49, "{tag}: amplitude low");
    }
}

#[test]
fn heavy_jitter_does_not_break_a_wide_enough_buffer() {
    let s = Setup {
        seconds: 30.0,
        target: 960,
        consumer_ppm: -150.0,
        link: Link { jitter_ns: 8_000_000, ..Link::clean() },
        reorder_wait_ns: 10_000_000,
        ..Setup::default()
    };
    let run = simulate(&s, &sine(440.0, 0.5, 48000));
    assert_eq!(run.counters_play.underruns, 0);
    assert_eq!(run.counters_in.concealed_frames, 0);
    assert!(max_step(&run.left[4800..]) < own_step(440.0, 0.5) * 1.02);
}

#[test]
fn auto_buffer_grows_to_the_jitter_and_survives() {
    let s = Setup {
        seconds: 40.0,
        link: Link { jitter_ns: 6_000_000, ..Link::clean() },
        reorder_wait_ns: 8_000_000,
        auto: Some((240, 2400)),
        ..Setup::default()
    };
    let run = simulate(&s, &sine(440.0, 0.5, 48000));
    assert!(run.target_end >= 288 && run.target_end <= 2400, "target {}", run.target_end);
    // After the buffer adapted (first 10 s), the stream is clean
    let tail = &run.left[480_000..];
    assert!(max_step(tail) < own_step(440.0, 0.5) * 1.05, "step after adapting");
}

#[test]
fn losses_are_concealed_without_clicks() {
    for (loss, burst) in [(0.01, 1u32), (0.05, 1), (0.02, 3), (0.1, 1)] {
        let s = Setup {
            seconds: 30.0,
            target: 480,
            link: Link { loss, burst, jitter_ns: 300_000, ..Link::clean() },
            ..Setup::default()
        };
        let run = simulate(&s, &sine(440.0, 0.5, 48000));
        let tag = format!("loss {loss} burst {burst}");
        assert!(run.counters_in.lost_packets > 0, "{tag}: nothing lost");
        assert!(run.counters_in.concealed_frames > 0, "{tag}");
        assert_eq!(run.counters_play.underruns, 0, "{tag}: underruns");
        let tail = &run.left[4800..];
        assert!(tail.iter().all(|x| x.is_finite() && x.abs() <= 0.55), "{tag}: range");
        let step = max_step(tail);
        // A click is a step far over the sine's own; the concealed stretches follow the tone
        assert!(step < own_step(440.0, 0.5) * 3.0, "{tag}: step {step} vs {}", own_step(440.0, 0.5));
    }
}

#[test]
fn reordered_and_duplicated_packets_cost_nothing() {
    let s = Setup {
        seconds: 15.0,
        target: 480,
        link: Link { reorder: 0.1, duplicate: 0.05, jitter_ns: 200_000, ..Link::clean() },
        reorder_wait_ns: 3_000_000,
        ..Setup::default()
    };
    let run = simulate(&s, &sine(440.0, 0.5, 48000));
    assert_eq!(run.counters_in.lost_packets, 0);
    assert_eq!(run.counters_in.concealed_frames, 0);
    assert!(run.counters_in.late > 0, "duplicates should be counted late");
    assert!(max_step(&run.left[4800..]) < own_step(440.0, 0.5) * 1.02);
}

#[test]
fn lossless_codec_streams_like_pcm() {
    let s =
        Setup { codec: Codec::Lossless, packet_frames: 128, seconds: 10.0, consumer_ppm: 100.0, ..Setup::default() };
    let run = simulate(&s, &sine(440.0, 0.5, 48000));
    assert_eq!(run.counters_play.underruns, 0);
    assert!(max_step(&run.left[4800..]) < own_step(440.0, 0.5) * 1.02);
}

#[cfg(feature = "opus")]
#[test]
fn opus_streams_and_conceals_loss() {
    for (loss, frames) in [(0.0, 120usize), (0.0, 240), (0.0, 480), (0.03, 240)] {
        let s = Setup {
            codec: Codec::Opus,
            packet_frames: frames,
            seconds: 10.0,
            target: 480,
            link: Link { loss, ..Link::clean() },
            ..Setup::default()
        };
        let run = simulate(&s, &sine(440.0, 0.5, 48000));
        let tail = &run.left[9600..];
        assert!(tail.iter().all(|x| x.is_finite()));
        assert_eq!(run.counters_play.underruns, 0, "opus {frames} loss {loss}");
        // The tone survives: its level within 1 dB, and no step beyond a small factor
        let rms = (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt();
        assert!((rms - 0.5 / 2f32.sqrt()).abs() < 0.05, "rms {rms}");
        assert!(
            max_step(tail) < own_step(440.0, 0.5) * if loss > 0.0 { 6.0 } else { 2.0 },
            "opus {frames} loss {loss} step {}",
            max_step(tail)
        );
    }
}

#[test]
fn the_playout_knows_the_position_and_the_heard_stamp_of_every_frame() {
    // An impulse at a known position goes through the whole chain (packets, ring, resampler under drift): where it comes
    // out, the playout's position is where it went in, and `heard` carries the stamp the sender gave
    for (p, c) in [(0.0, 0.0), (200.0, -200.0), (-200.0, 200.0)] {
        for pulse in [60_000u64, 61_234, 190_007] {
            let s = Setup { seconds: 6.0, producer_ppm: p, consumer_ppm: c, ..Setup::default() };
            let run = simulate(&s, &|i, ch| if i == pulse && ch == 0 { 1.0 } else { 0.0 });
            let k = run
                .left
                .iter()
                .enumerate()
                .fold((0usize, 0.0f32), |m, (i, x)| if x.abs() > m.1 { (i, x.abs()) } else { m })
                .0;
            let (blk, off) = (k / 128, (k % 128) as u64);
            let (pos, heard) = run.positions[blk];
            let (pos, heard) = (pos.unwrap(), heard.unwrap());
            let at = (pos + off) as i64;
            assert!((at - pulse as i64).abs() <= 2, "drift {p}/{c}: the pulse of {pulse} came out at position {at}");
            assert!(
                (heard + off as i64 - (pulse as i64 - 1000)).abs() <= 2,
                "drift {p}/{c}: heard {} for {pulse}",
                heard + off as i64
            );
        }
    }
}
