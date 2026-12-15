//! The performer's audition: the classic bass lines of `bass_audition` played by Baixo LM with each musician profile (exact,
//! studio, live, beginner), planned from the track's window as the program does, to WAV files named
//! `<line>_perf_<profile>.wav`: 24-bit, 48 kHz, stereo, not normalised (the instrument's own level).
//!
//! `cargo run --release -p lm-plugins-modeling --example bass_performer_audition [OUTPUT_DIR]`
//! (default output: /Users/castrot1/Desktop/baixo-lm-audicao/)
//!
//! Each file reports its peak and its tuning: the pitch of the first note held half a second, measured by the
//! autocorrelation of its steady part, in cents against the equal-tempered key. The amount is full (1.0) and the seed 1,
//! so a render is the same every time.

#[path = "bass_audition/lines.rs"]
mod lines;

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use lines::{Line, all};
use lm_plugin::Registry;
use lm_plugin::testing::{Bench, BenchWindow, Timed, note_off, note_on};
use lm_plugins_modeling::bass::{DESCRIPTOR, build_instrument};
use lm_render::{EventKind, NoteId, NoteKey, ProcessSpec, UpMidi, UpNote};
use lm_state::Value;

const DEFAULT_DIR: &str = "/Users/castrot1/Desktop/baixo-lm-audicao";
const RATE: u32 = 48_000;
const SPEC: ProcessSpec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
const BLOCK: usize = 256;
/// Silence before the first note
const LEAD: u64 = 4_800;
/// The profiles, as the plugin's field names them
const PROFILES: [&str; 4] = ["exact", "studio", "live", "beginner"];

fn state(profile: &str) -> Value {
    let registry = Registry::new(&[&DESCRIPTOR]).expect("registry");
    let v = Value::empty_object()
        .with("performer_profile", Value::text(profile))
        .with("performer_amount", Value::real(1.0).unwrap())
        .with("performer_seed", Value::int(1));
    registry.complete("baixo-lm", &v).expect("complete")
}

/// A line as the engine would hand it to the instrument: the window of its notes, the technique lane, and the events
fn track(line: &Line) -> (BenchWindow, Vec<Timed>, usize) {
    let frame = |beats: f64| LEAD + (beats * 60.0 / line.bpm * f64::from(RATE)).round() as u64;
    let beat_len = (60.0 / line.bpm * f64::from(RATE)).round() as u32;
    let mut win = BenchWindow::default();
    let mut ev = Vec::new();
    let mut end = LEAD;
    let mut art = None;
    for (i, n) in line.notes.iter().enumerate() {
        let id = NoteId(i as u32 + 1);
        let origin = NoteKey { item: 1, n: i as u32, lap: 0 };
        let (start, off) = (frame(n.beat), frame(n.beat + n.len));
        if art != Some(n.art) {
            art = Some(n.art);
            let bytes = [0xB0, 32, n.art.cc()];
            ev.push(Timed::new(start, EventKind::Midi { bytes }));
            win.midi.push(UpMidi { at: start as i64, bytes });
        }
        win.ahead.push(UpNote {
            origin,
            start: start as i64,
            len: (off - start) as u32,
            channel: 0,
            key: n.midi,
            velocity: n.vel,
            beat_pos: (n.beat % 4.0) as f32,
            beat_len,
            bar_beats: 4,
            bend: 0,
        });
        win.origins.push((id, origin));
        ev.push(note_on(start, id.0, n.midi, n.vel));
        ev.push(note_off(off, id.0, n.midi));
        end = end.max(off);
    }
    ev.sort_by_key(|t| t.at);
    (win, ev, (end + (line.tail_s * f64::from(RATE)) as u64) as usize)
}

struct Stats {
    seconds: f64,
    peak: f32,
    over: usize,
}

fn write_wav24(path: &Path, channels: &[Vec<f32>]) -> std::io::Result<Stats> {
    let ch = channels.len();
    let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
    let data = (frames * ch * 3) as u32;
    let mut w = BufWriter::new(std::fs::File::create(path)?);
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16_u32.to_le_bytes())?;
    w.write_all(&1_u16.to_le_bytes())?;
    w.write_all(&(ch as u16).to_le_bytes())?;
    w.write_all(&RATE.to_le_bytes())?;
    w.write_all(&(RATE * ch as u32 * 3).to_le_bytes())?;
    w.write_all(&(ch as u16 * 3).to_le_bytes())?;
    w.write_all(&24_u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data.to_le_bytes())?;
    let (mut peak, mut over) = (0.0_f32, 0_usize);
    for i in 0..frames {
        for c in channels {
            let x = c[i];
            peak = peak.max(x.abs());
            if x.abs() > 1.0 {
                over += 1;
            }
            let v = (x.clamp(-1.0, 1.0) as f64 * 8_388_607.0).round() as i32;
            w.write_all(&v.to_le_bytes()[..3])?;
        }
    }
    w.flush()?;
    Ok(Stats { seconds: frames as f64 / f64::from(RATE), peak, over })
}

/// The tuning of `x` against `near_hz`, in cents, by the harmonic sum: the fundamental that, with its first six harmonics,
/// carries the most of the spectrum of the Hann-windowed segment, searched in a cent grid within 100 cents of `near_hz`. A
/// low note's fundamental is weak on a pickup and its second harmonic strong: the sum over the harmonics does not mistake
/// one for the other, as a zero-crossing count or an autocorrelation can
fn tuning_of(x: &[f32], near_hz: f64) -> f64 {
    let fs = f64::from(RATE);
    let n = x.len();
    let win: Vec<f64> =
        (0..n).map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (n - 1) as f64).cos()).collect();
    let mag = |f: f64| {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        let w = std::f64::consts::TAU * f / fs;
        for (i, v) in x.iter().enumerate() {
            let a = w * i as f64;
            re += f64::from(*v) * win[i] * a.cos();
            im -= f64::from(*v) * win[i] * a.sin();
        }
        (re * re + im * im).sqrt()
    };
    let mut best = (f64::MIN, 0.0f64);
    for c in -100..=100 {
        let f = near_hz * 2f64.powf(f64::from(c) / 1200.0);
        let score: f64 = (1..=6).map(|h| mag(f * f64::from(h))).sum();
        if score > best.0 {
            best = (score, f64::from(c));
        }
    }
    best.1
}

/// The tuning of the first note that can be measured: a plucked note (not a ghost) held long enough for its steady sound
/// and not played over by the next, its pitch against the key, cents. Notes of 0.45 s are preferred (a window of 0.3 s
/// after the attack); a line of short notes (the funk line) is measured on 0.2 s ones, by a window of 0.1 s
fn tuning_cents(line: &Line, out: &[f32]) -> Option<f64> {
    let secs = |beats: f64| beats * 60.0 / line.bpm;
    for (need, skip, win) in [(0.45, 0.1, 0.3), (0.2, 0.06, 0.1), (0.1, 0.03, 0.06)] {
        let found = line.notes.iter().enumerate().find(|(i, n)| {
            let gap = line.notes.get(i + 1).map_or(f64::INFINITY, |m| secs(m.beat - n.beat));
            n.vel > 0.3 && secs(n.len) >= need && gap >= need
        });
        let Some((_, n)) = found else { continue };
        let from = LEAD as usize + (secs(n.beat) * f64::from(RATE)).round() as usize + (skip * f64::from(RATE)) as usize;
        let to = from + (win * f64::from(RATE)) as usize;
        let hz = 440.0 * 2f64.powf((f64::from(n.midi) - 69.0) / 12.0);
        if let Some(x) = out.get(from..to) {
            return Some(tuning_of(x, hz));
        }
    }
    None
}

fn main() -> Result<(), String> {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| DEFAULT_DIR.to_owned()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for line in all() {
        let (win, events, total) = track(&line);
        for profile in PROFILES {
            let inst = build_instrument(&state(profile), &SPEC).map_err(|e| format!("build: {e:?}"))?;
            let mut bench = Bench::instrument(Box::new(inst), SPEC, 2, 1);
            bench.set_playing(true);
            bench.set_tempo(line.bpm);
            bench.set_window(Some(win.clone()));
            let out = bench.render(total, BLOCK, &events, false);
            let stem = line.file.trim_end_matches(".wav");
            let path = dir.join(format!("{stem}_perf_{profile}.wav"));
            let stats = write_wav24(&path, &out).map_err(|e| format!("{}: {e}", path.display()))?;
            let tune = tuning_cents(&line, &out[0]).map_or("n/a".to_owned(), |c| format!("{c:+.1} cents"));
            let clip = if stats.over > 0 { format!("CLIPS ({})", stats.over) } else { "no clipping".to_owned() };
            println!(
                "{:<34} {:6.2} s  peak {:7.2} dBFS  {clip}  tuning {tune}",
                path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                stats.seconds,
                20.0 * f64::from(stats.peak).log10(),
            );
        }
    }
    println!("written to {}", dir.display());
    Ok(())
}
