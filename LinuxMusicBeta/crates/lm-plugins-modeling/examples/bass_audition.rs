//! The bass audition: renders our own bass lines through the physical-modelling instrument to WAV files, without the
//! program. Each file is 24-bit, 48 kHz, stereo, not normalised (the instrument's own level).
//!
//! `cargo run --release -p lm-plugins-modeling --example bass_audition [OUTPUT_DIR]`
//! (default output: /Users/castrot1/Desktop/baixo-lm-audicao/)
//!
//! The instrument is the `modeling-test` plugin on its `test-sine` model, the only model there is until the Precision
//! bass model lands. The way it is driven is the one of the path tests (`tests/path.rs`): the registry completes the
//! state, `build_instrument` makes the processor, and `lm_plugin::testing::Bench` runs it block by block with the
//! note events at their exact frames.

#[path = "bass_audition/lines.rs"]
mod lines;

use std::fmt::Write as _;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use lines::{Line, all};
use lm_plugin::Registry;
use lm_plugin::testing::{Bench, Timed, note_off, note_on};
use lm_plugins_modeling::{DESCRIPTOR, build_instrument};
use lm_render::{EventKind, Expression, NoteId, ProcessSpec};
use lm_state::Value;

const DEFAULT_DIR: &str = "/Users/castrot1/Desktop/baixo-lm-audicao";
const RATE: u32 = 48_000;
const SPEC: ProcessSpec = ProcessSpec { sample_rate: RATE, max_block: 1024 };
const MODEL: &str = "test-sine";
const BLOCK: usize = 256;
/// Silence before the first note, so the first event is never at frame 0
const LEAD: u64 = 4_800;
/// The lowest key of the test model's keyboard (keys below it are the keyswitches or nothing)
const LOWEST_KEY: u8 = 36;

/// The state of the instrument: the registry's completed state with the test model
fn state() -> Value {
    let registry = Registry::new(&[&DESCRIPTOR]).expect("registry");
    registry
        .complete("modeling-test", &Value::empty_object().with("model", Value::text(MODEL)))
        .expect("complete")
}

/// The note events of a line at their exact frames, and the frame the render ends at (the last note-off and the tail).
/// A note below the test keyboard is played on the key an octave up, bent down by the MPE tuning of the note: the
/// instrument's own tuning path, not a shift of the output
fn events(line: &Line) -> (Vec<Timed>, usize) {
    let frame = |beats: f64| LEAD + (beats * 60.0 / line.bpm * f64::from(RATE)).round() as u64;
    let mut ev = Vec::with_capacity(line.notes.len() * 4);
    let mut end = LEAD;
    for (i, n) in line.notes.iter().enumerate() {
        let id = i as u32 + 1;
        let at = frame(n.beat);
        let off = frame(n.beat + n.len);
        let (key, bend) = if n.midi >= LOWEST_KEY { (n.midi, 0.0) } else { (n.midi + 12, -12.0) };
        // the articulation lane first, then the note, then its tuning (the renderer's order at one frame)
        ev.push(Timed::new(at, EventKind::Midi { bytes: [0xB0, 32, n.art.cc()] }));
        ev.push(note_on(at, id, key, n.vel));
        if bend != 0.0 {
            ev.push(Timed::new(
                at,
                EventKind::NoteExpression { note: NoteId(id), expression: Expression::Tuning, value: bend, ramp: 0 },
            ));
        }
        ev.push(note_off(off, id, key));
        end = end.max(off);
    }
    ev.sort_by_key(|t| t.at);
    let total = end + (line.tail_s * f64::from(RATE)) as u64;
    (ev, total as usize)
}

/// What a file holds, measured on the samples as written
struct Stats {
    frames: usize,
    peak: f32,
    over: usize,
}

impl Stats {
    fn dbfs(&self) -> f64 {
        20.0 * f64::from(self.peak).log10()
    }
    fn seconds(&self) -> f64 {
        self.frames as f64 / f64::from(RATE)
    }
}

/// Writes the channels as one 24-bit PCM WAV (interleaved, little endian), at the rate of the render. Samples beyond
/// full scale are clamped by the 24-bit format and counted
fn write_wav24(path: &Path, channels: &[Vec<f32>]) -> std::io::Result<Stats> {
    let ch = channels.len();
    let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
    let data = (frames * ch * 3) as u32;
    let mut w = BufWriter::new(std::fs::File::create(path)?);
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16_u32.to_le_bytes())?;
    w.write_all(&1_u16.to_le_bytes())?; // PCM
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
    Ok(Stats { frames, peak, over })
}

/// The pitch of a window of the signal from its rising zero crossings, interpolated to sub-sample times: the cycles
/// between the first and the last crossing over their time
fn measured_hz(x: &[f32], from: usize, to: usize) -> f64 {
    let mut times = Vec::new();
    for i in from..to.min(x.len()).saturating_sub(1) {
        let (a, b) = (f64::from(x[i]), f64::from(x[i + 1]));
        if a <= 0.0 && b > 0.0 {
            times.push(i as f64 + (-a) / (b - a));
        }
    }
    match (times.first(), times.last()) {
        (Some(first), Some(last)) if times.len() > 1 => (times.len() - 1) as f64 * f64::from(RATE) / (last - first),
        _ => 0.0,
    }
}

/// The first note held at least half a second, and its measured and equal-tempered pitch (its window is the note
/// itself, past the attack: the short notes of a groove are no measure)
fn pitch_check(line: &Line, out: &[f32]) -> Option<(f64, f64)> {
    let n = line.notes.iter().find(|n| n.len * 60.0 / line.bpm >= 0.5)?;
    let start = LEAD as usize + (n.beat * 60.0 / line.bpm * f64::from(RATE)).round() as usize;
    let end = LEAD as usize + ((n.beat + n.len) * 60.0 / line.bpm * f64::from(RATE)).round() as usize;
    let from = start + RATE as usize / 20;
    let to = end.min(start + RATE as usize * 3 / 2);
    let expect = 440.0 * 2f64.powf((f64::from(n.midi) - 69.0) / 12.0);
    Some((measured_hz(out, from, to), expect))
}

fn render(line: &Line) -> Result<(Vec<Vec<f32>>, Option<(f64, f64)>), String> {
    let st = state();
    let channels: usize = (DESCRIPTOR.ports)(&st).outputs.iter().map(|p| p.channels as usize).sum();
    let (events, total) = events(line);
    let inst = build_instrument(&st, &SPEC).map_err(|e| format!("build: {e:?}"))?;
    let mut bench = Bench::instrument(Box::new(inst), SPEC, channels, 1);
    bench.set_tempo(line.bpm);
    let out = bench.render(total, BLOCK, &events, false);
    let check = pitch_check(line, &out[0]);
    Ok((out, check))
}

fn main() -> Result<(), String> {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| DEFAULT_DIR.to_owned()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut readme = String::new();
    let _ = writeln!(readme, "Baixo LM audition (physical-modelling bass, rendered offline)\n");
    let _ = writeln!(
        readme,
        "Instrument: the modeling-test plugin, model \"{MODEL}\". This is the framework's TEST model: a decaying sine\n\
         per key (keys 36 to 96), not a bass sound. Its articulations scale the strike (fingerstyle 1, slap 0.5, muted\n\
         0.25) and its pitch follows the key. It is here to prove the path; the Precision bass model replaces it when it\n\
         exists (docs/baixo-lm-precision.md). Nothing here is the final bass sound.\n"
    );
    let _ = writeln!(
        readme,
        "Format: 24-bit PCM, 48 kHz, stereo, not normalised (the instrument's own level). Notes below E1's test keyboard\n\
         (E1 to B1) play an octave up with a -12 semitone MPE tuning. Re-render with:\n  \
         cargo run --release -p lm-plugins-modeling --example bass_audition [OUTPUT_DIR]\n"
    );
    for line in all() {
        let (out, check) = render(&line)?;
        let path = dir.join(line.file);
        let stats = write_wav24(&path, &out).map_err(|e| format!("{}: {e}", path.display()))?;
        let clip = if stats.over > 0 { format!("CLIPS ({} samples over full scale)", stats.over) } else { "no clipping".into() };
        let pitch = match check {
            Some((hz, expect)) => format!("pitch check {hz:.2} Hz (expected {expect:.2})"),
            None => "pitch check n/a".into(),
        };
        println!(
            "{:<24} {:6.2} s  peak {:7.2} dBFS  {clip}  {pitch}",
            line.file,
            stats.seconds(),
            stats.dbfs(),
        );
        let _ = writeln!(
            readme,
            "{}\n  {}\n  tempo {} bpm, duration {:.1} s, peak {:.2} dBFS{}\n  listen: {}\n",
            line.file,
            line.title,
            line.bpm,
            stats.seconds(),
            stats.dbfs(),
            if stats.over > 0 { " (CLIPS)" } else { "" },
            line.listen
        );
    }
    std::fs::write(dir.join("README.txt"), readme).map_err(|e| format!("README: {e}"))?;
    println!("written to {}", dir.display());
    Ok(())
}
