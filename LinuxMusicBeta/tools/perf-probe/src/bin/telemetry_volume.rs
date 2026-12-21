//! Telemetry volume before/after the meter floor and the quantized `load` (docs/analise-gargalos-motor.md, item 4).
//! One headless Session with N tripleoscillator tracks, stopped (then playing); the same telemetry stream is encoded by
//! the OLD encoder (a copy of the pre-fix `wire::telemetry_to`, below) and by the current `lm_remote::wire`, and the
//! server's rule (`Server::continuous`: stopped and equal body -> not sent, except one frame a second) decides what
//! would be sent at 60 Hz (OLD: byte-equal body; NEW: `wire::telemetry_unchanged`, with the load hysteresis). Bytes are frame payloads (no 5 B frame header).
//! Usage: telemetry_volume [tracks] [seconds]
#![allow(clippy::print_stdout)]
use std::time::{Duration, Instant};

use lm_base::Label;
use lm_port::{METER_CHANNELS, TelemetryView};
use lm_session::{Session, SessionConfig};
use lm_state::{NodeId, ROOT, Value};

const DB_FLOOR: f32 = -120.0;
const DB_RANGE: f32 = 144.0;

fn old_quantize(peak: f32) -> u16 {
    if peak.is_nan() || peak <= 0.0 || !peak.is_finite() {
        return 0;
    }
    let db = (20.0 * peak.log10()).clamp(DB_FLOOR, DB_FLOOR + DB_RANGE);
    ((db - DB_FLOOR) / DB_RANGE * 65534.0).round() as u16 + 1
}

/// The encoder before the fix (raw `load`, floor at -120 dB). 
fn old_telemetry_to(t: &TelemetryView) -> Vec<u8> {
    let mut o: Vec<u8> = Vec::new();
    let p = &t.position;
    o.extend(p.samples.to_le_bytes());
    o.extend(p.host_time.0.to_le_bytes());
    o.extend(p.sample_rate.to_le_bytes());
    o.push(u8::from(p.playing) | (u8::from(p.recording) << 1) | (u8::from(t.counting_in) << 2) | (u8::from(t.pre_roll) << 3));
    o.extend(t.xruns.to_le_bytes());
    let marks = &t.xrun_marks[t.xrun_marks.len().saturating_sub(64)..];
    o.extend((marks.len() as u32).to_le_bytes());
    for m in marks {
        o.extend(m.to_le_bytes());
    }
    o.extend((t.inputs.len().min(256) as u32).to_le_bytes());
    for x in t.inputs.iter().take(256) {
        o.extend(x.to_le_bytes());
    }
    o.push(t.input_devices.len().min(8) as u8);
    for d in t.input_devices.iter().take(8) {
        for text in [&*d.id, d.name.as_str()] {
            let b = &text.as_bytes()[..text.len().min(255)];
            let mut n = b.len();
            while n > 0 && !text.is_char_boundary(n) {
                n -= 1;
            }
            o.push(n as u8);
            o.extend_from_slice(&b[..n]);
        }
        o.extend(d.first.to_le_bytes());
        o.extend(d.channels.to_le_bytes());
        o.extend(d.outputs.to_le_bytes());
        o.push(u8::from(d.connected));
    }
    o.extend(t.load.to_le_bytes());
    let mut meters: Vec<(&NodeId, _)> = t.meters.iter().collect();
    meters.sort_by_key(|(id, _)| **id);
    o.extend((meters.len() as u32).to_le_bytes());
    for (id, m) in meters {
        o.push(id.kind);
        o.extend(id.number.to_le_bytes());
        let ch = (m.channels as usize).min(METER_CHANNELS);
        o.push(ch as u8);
        o.push(u8::from(m.dead));
        for p in &m.peak[..ch] {
            o.extend(old_quantize(*p).to_le_bytes());
        }
        for p in &m.rms[..ch] {
            o.extend(old_quantize(*p).to_le_bytes());
        }
    }
    o
}

/// The server's rule for one client: returns the bytes sent (0 when the frame is skipped)
fn same_frame(last: &[u8], new: &[u8]) -> bool {
    if USE_NEW_RULE.with(|c| c.get()) { lm_remote::wire::telemetry_unchanged(last, new) } else { cut(last) == cut(new) }
}

thread_local! {
    static USE_NEW_RULE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The frame without its host time (the old server rule compared bodies byte for byte)
fn cut(b: &[u8]) -> Vec<u8> {
    let r = lm_remote::wire::TELEMETRY_HOST_TIME;
    b[..r.start].iter().chain(&b[r.end..]).copied().collect()
}

struct Sender {
    new_rule: bool,
    last: Option<(Vec<u8>, Instant)>,
    bytes: u64,
    frames: u64,
}

impl Sender {
    fn offer(&mut self, payload: &[u8]) {
        USE_NEW_RULE.with(|c| c.set(self.new_rule));
        let playing = payload[lm_remote::wire::TELEMETRY_FLAGS] & 1 != 0;
        let same = !playing && self.last.as_ref().is_some_and(|(l, at)| at.elapsed() < Duration::from_secs(1) && same_frame(l, payload));
        if !same {
            self.last = Some((payload.to_vec(), Instant::now()));
            self.bytes += payload.len() as u64;
            self.frames += 1;
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let tracks: usize = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(8);
    let secs: f64 = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(5.0);
    let dir = std::env::temp_dir().join(format!("perf-probe-tv-{}-{}", std::process::id(), tracks));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new(SessionConfig::headless(dir.join("untitled")).unwrap()).unwrap();
    s.create(dir.join("song")).unwrap();
    for i in 0..tracks {
        let n = s.document().root().get("tracks").map_or(0, Value::len);
        let mut tid = None;
        s.document_mut()
            .transact(Label::new("probe.track"), |e| {
                let instrument = Value::object([
                    ("plugin", Value::text("tripleoscillator")),
                    ("version", Value::int(2)),
                    ("state", Value::empty_object()),
                ]);
                tid = Some(e.insert(
                    ROOT,
                    "tracks",
                    n,
                    Value::object([("name", Value::text(format!("T{i}"))), ("instrument", instrument)]),
                )?);
                Ok(())
            })
            .unwrap();
        let track = tid.unwrap();
        s.document_mut()
            .transact(Label::new("probe.item"), |e| {
                let it = e.insert(
                    track,
                    "items",
                    0,
                    Value::object([("kind", Value::text("midi")), ("start", Value::int(0)), ("length", Value::int(3840))]),
                )?;
                for (key, start, length) in [(60i64, 0i64, 960i64), (64, 480, 960), (67, 960, 960), (48, 0, 1920)] {
                    e.add_note(
                        it,
                        Value::object([
                            ("key", Value::int(key)),
                            ("start", Value::int(start)),
                            ("length", Value::int(length)),
                            ("velocity", Value::real(0.8)?),
                        ]),
                    )?;
                }
                Ok(())
            })
            .unwrap();
    }
    s.settle(Duration::from_secs(120));
    for playing in [false, true] {
        if playing {
            s.play();
        }
        let (mut old, mut new) =
            (Sender { new_rule: false, last: None, bytes: 0, frames: 0 }, Sender { new_rule: true, last: None, bytes: 0, frames: 0 });
        let (mut loads_raw, mut min_db) = (Vec::new(), 0f32);
        let mut prev_new: Option<Vec<u8>> = None;
        let mut offs: std::collections::BTreeMap<usize, u32> = std::collections::BTreeMap::new();
        let period = Duration::from_secs_f64(1.0 / 60.0);
        let start = Instant::now();
        let mut next = start;
        while start.elapsed().as_secs_f64() < secs {
            s.pump();
            if Instant::now() >= next {
                next += period;
                let t = s.telemetry();
                old.offer(&old_telemetry_to(t));
                let nb = lm_remote::wire::telemetry_to(t, None);
                if let Some(p) = &prev_new {
                    for (i, (x, y)) in p.iter().zip(&nb).enumerate() {
                        if x != y && !lm_remote::wire::TELEMETRY_HOST_TIME.contains(&i) {
                            *offs.entry(i).or_insert(0) += 1;
                        }
                    }
                }
                new.offer(&nb);
                prev_new = Some(nb);
                loads_raw.push(t.load);
                for m in t.meters.values() {
                    for p in &m.peak[..(m.channels as usize).min(METER_CHANNELS)] {
                        if *p > 0.0 {
                            min_db = min_db.min(20.0 * p.log10());
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let t = s.telemetry();
        let dt = start.elapsed().as_secs_f64();
        println!("  inputs={} devices={} frame_len={} differing byte offsets (offset: count): {:?}", t.inputs.len(), t.input_devices.len(), prev_new.as_ref().map_or(0, Vec::len), offs.iter().take(24).collect::<Vec<_>>());
        loads_raw.sort_by(|a, b| a.partial_cmp(b).unwrap());
        loads_raw.dedup();
        println!(
            "tracks={tracks} {}: meters={} | OLD {:.0} B/s ({} frames) | NEW {:.0} B/s ({} frames) | distinct raw loads={} | lowest peak seen {:.1} dB",
            if playing { "playing" } else { "stopped" },
            t.meters.len(),
            old.bytes as f64 / dt,
            old.frames,
            new.bytes as f64 / dt,
            new.frames,
            loads_raw.len(),
            min_db
        );
    }
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}
