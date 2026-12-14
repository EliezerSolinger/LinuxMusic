//! Precision v0: the Precision voice of the library (`lm_modeling::models::precision`, the model of the Baixo LM
//! plugin), for listening and measuring. Per note: pluck exciter (finger / pick / slap / palm-muted) -> waveguide string
//! with the measured inharmonicity and per-partial T60 -> the Precision split-coil magnetic pickup and its volume/tone
//! wiring (`components::PRECISION_RIG`) -> output at the pickup calibration (1 V = 0 dBFS). This file only plays the
//! audition lines through the library's chain and measures them.
//!
//! `cargo run --release -p lm-plugins-modeling --example bass_precision_v0 [OUTPUT_DIR]`
//! (default output: /Users/castrot1/Desktop/baixo-lm-audicao/, files `<name>_precision_v0.wav`)

#[path = "bass_audition/lines.rs"]
mod lines;
/// The one attack estimator, shared with the lab (analysis of IDMT-SMT-Bass recordings and of these renders)
#[path = "../../lm-modeling-lab/src/analysis/attack.rs"]
mod attack_est;


use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use lines::{Art, Line, Note, all};
use lm_modeling::chain::{ChainOps, ChainOut};
use lm_modeling::control::{Vibrato, VibratoKind};
use lm_modeling::models::precision::{self, BassModel, Build, Gauge, PrecisionChain, PrecisionGesture, Style, Technique, Tuning};
use lm_modeling::resonate::TuningGrid;
use lm_modeling::SampleRate;

const RATE: u32 = 48_000;
const LEAD: u64 = 4_800;
/// Open strings E1 A1 D2 G2 (MIDI)
const OPEN: [i32; 4] = precision::OPEN;
/// Measured inharmonicity B per string (IDMT-SMT-Bass medians, docs/baixo-lm-reference-measurements.md)
const B: [f32; 4] = precision::INHARMONICITY;
const MAX_FRET: i32 = precision::MAX_FRET as i32;

thread_local! {
    /// The playing-noise amount of the renders: the default 0.35; `--measure` and `--sweep` set 0 (they measure the
    /// exciters, not the landing and squeak noises)
    static NOISE_AMOUNT: std::cell::Cell<f32> = const { std::cell::Cell::new(0.35) };
    /// The string set of the renders: (flatwound, age `0..=1`). Roundwound new strings by default.
    static STRINGS: std::cell::Cell<(bool, f32)> = const { std::cell::Cell::new((false, 0.0)) };
    /// The gauge and the tuning of the renders (medium and standard by default)
    static GAUGE_TUNING: std::cell::Cell<(Gauge, Tuning)> = const { std::cell::Cell::new((Gauge::Medium, Tuning::Standard)) };
}

/// The build of the renders
fn the_build(flatwound: bool, age: f32) -> Build {
    let (gauge, tuning) = GAUGE_TUNING.with(std::cell::Cell::get);
    Build { flatwound, age, gauge, tuning, ..Build::of(MODEL.with(std::cell::Cell::get)) }
}

thread_local! {
    /// The instrument of the renders (the Precision by default)
    static MODEL: std::cell::Cell<BassModel> = const { std::cell::Cell::new(BassModel::Precision) };
}

/// The strings' pitch (the open string, equal temperament)
fn open_hz(string: usize) -> f32 {
    the_build(false, 0.0).layout().open_hz(string)
}

/// The library's chain for the renders: the string set and the playing noises of the thread's settings, the tone pot at
/// rotation `tone`, a lateral vibrato of `vibrato` or none
fn build(tone: f32, vibrato: Vibrato) -> PrecisionChain {
    let (flatwound, age) = STRINGS.with(std::cell::Cell::get);
    let style = Style { noise_amount: NOISE_AMOUNT.with(std::cell::Cell::get), vibrato, firmness: 1.0, ..Style::default() };
    let mut chain = PrecisionChain::try_build(SampleRate::new(RATE as f32), &the_build(flatwound, age), &style)
        .expect("the Precision builds");
    chain.set_tone(tone);
    chain
}


thread_local! {
    /// `--dump` plays each note on a chosen string (the dataset's string index) instead of the lowest fret
    static FORCE_STRING: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// The string and fret of a key: the lowest fret in 0..=20 over the four strings
fn string_fret(midi: i32) -> Option<(usize, i32)> {
    let mut best: Option<(usize, i32)> = None;
    let forced = FORCE_STRING.with(std::cell::Cell::get);
    let layout = the_build(false, 0.0).layout();
    for (s, &o) in layout.open[..layout.count].iter().enumerate() {
        if forced.is_some_and(|f| f != s) {
            continue;
        }
        let fret = midi - o;
        if (0..=i32::from(layout.frets)).contains(&fret) && best.is_none_or(|(_, f)| fret < f) {
            best = Some((s, fret));
        }
    }
    best
}


enum Ev {
    On(usize),
    Off(usize),
    /// The left-hand finger stops the string (the damper of the resonator) before the next note on it
    Stop(usize),
    /// The string is retuned a few ms before the strike, while it is damped or silent (see the README: a slap right
    /// after a pitch change on a string is far too loud otherwise)
    Retune(usize),
}

const RETUNE_LEAD_S: f64 = 0.008;

/// How long before the next note on a string the left hand stops the old one, seconds
const STOP_LEAD_S: f64 = 0.04;

/// Render `out` through the chain (it runs the fretting hands in blocks of 64 frames itself)
fn render_blocks(chain: &mut PrecisionChain, out: &mut [f32]) {
    chain.render(&mut ChainOut { pickup: out, mics: &mut [] });
}

/// How the right hand plays the non-slap notes
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tech {
    Finger,
    Pick,
    /// every note a slap (`one_note` only: the lines carry their own slaps)
    Slap,
}

/// Render a line: the pickup voltage, one channel
fn render(line: &Line, tone: f32, tech: Tech) -> Vec<f32> {
    let frame = |beats: f64| LEAD + (beats * 60.0 / line.bpm * f64::from(RATE)).round() as u64;
    let mut ev: Vec<(u64, u8, Ev)> = Vec::new();
    let mut end = LEAD;
    let strings: Vec<Option<usize>> = line.notes.iter().map(|n| string_fret(i32::from(n.midi)).map(|x| x.0)).collect();
    for (i, n) in line.notes.iter().enumerate() {
        let off = frame(n.beat + n.len);
        // the next note on the same string, if it starts before this one has been let go for long
        let next = (0..line.notes.len())
            .filter(|&j| j != i && strings[j] == strings[i] && line.notes[j].beat >= n.beat + 1e-9)
            .map(|j| frame(line.notes[j].beat))
            .min();
        ev.push((frame(n.beat), 2, Ev::On(i)));
        ev.push((frame(n.beat).saturating_sub((RETUNE_LEAD_S * f64::from(RATE)) as u64), 0, Ev::Retune(i)));
        match next {
            Some(nx) if nx <= off + (0.06 * f64::from(RATE)) as u64 => {
                let stop = nx.saturating_sub((STOP_LEAD_S * f64::from(RATE)) as u64).max(frame(n.beat) + 1);
                ev.push((stop, 0, Ev::Stop(i)));
            }
            _ => ev.push((off, 1, Ev::Off(i))),
        }
        end = end.max(off);
    }
    ev.sort_by_key(|e| (e.0, e.1));
    let total = (end + (line.tail_s * f64::from(RATE)) as u64) as usize;
    // the ballad's gentle lateral vibrato on the long notes: about 20 cents, 5 Hz, starting after 0.4 s
    let vibrato = if line.file == "ballad_whole_notes.wav" {
        Vibrato { kind: VibratoKind::Lateral, depth: 20.0, rate_hz: 5.0, onset_s: 0.4, ramp_s: 0.5, jitter: 0.1 }
    } else {
        Vibrato::NONE
    };
    let mut chain = build(tone, vibrato);
    let grid = TuningGrid::equal(440.0);
    let mut out = vec![0.0f32; total];
    let mut current: [Option<usize>; 6] = [None; 6];
    let mut pos = 0usize;
    for (at, _, e) in ev {
        let at = (at as usize).min(total);
        if at > pos {
            render_blocks(&mut chain, &mut out[pos..at]);
            pos = at;
        }
        match e {
            Ev::On(i) => {
                let n: &Note = &line.notes[i];
                let Some((s, fret)) = string_fret(i32::from(n.midi)) else {
                    eprintln!("note {} is outside the four strings", n.midi);
                    continue;
                };
                chain.damp(s, 0.0);
                current[s] = Some(i);
                let hz = grid.key_hz(i32::from(n.midi)) as f32;
                let technique = match n.art {
                    Art::Muted => Technique::Muted,
                    Art::Slap => Technique::Slap,
                    Art::Fingerstyle if tech == Tech::Pick => Technique::Pick,
                    Art::Fingerstyle => Technique::Finger,
                };
                chain.note_on(s, hz, &PrecisionGesture { technique, velocity: n.vel, fret: fret as u8 });
            }
            Ev::Retune(i) => {
                let n: &Note = &line.notes[i];
                if let Some((s, _)) = string_fret(i32::from(n.midi)) {
                    // the early-pitch workaround, through the hand: it applies the pitch at its next block
                    chain.set_pitch(s, grid.key_hz(i32::from(n.midi)) as f32);
                }
            }
            Ev::Stop(i) => {
                let Some((s, _)) = string_fret(i32::from(line.notes[i].midi)) else { continue };
                if current[s] == Some(i) {
                    chain.note_off(s, 0.3);
                    // the left hand stops the string whatever the right hand played
                    if let Some(w) = chain.string_mut(s) {
                        lm_modeling::Resonator::damp(w, 1.0);
                    }
                }
            }
            Ev::Off(i) => {
                let Some((s, _)) = string_fret(i32::from(line.notes[i].midi)) else { continue };
                if current[s] == Some(i) {
                    chain.note_off(s, 0.3);
                    // (the library damps the pick and the slap itself: the hand rests on the string)
                    chain.damp(s, 1.0);
                    current[s] = None;
                }
            }
        }
    }
    if pos < total {
        render_blocks(&mut chain, &mut out[pos..total]);
    }
    out
}

// ---- slides: the fretting hand moves along the string while the note rings ----

/// A pluck of the slides line: string, fret, velocity, start and note-off times (seconds)
struct SlidePluck {
    s: usize,
    fret: u8,
    vel: f32,
    on: f64,
    off: f64,
}

/// A slide: string, start time, duration, fret from, fret to (fractional frets: the hand's position)
struct SlideMove {
    s: usize,
    t0: f64,
    dur: f64,
    from: f32,
    to: f32,
}

/// Slides between frets on every string: E1 string fret 5 (A1) up to fret 10 (D2) in 300 ms, a long slide down from
/// fret 12 to 3 on the A string, a there-and-back on D, a quick and a long slide on G. The hand drives the string's pitch
/// every block (`FrettingHand::set_pitch`) and the noise controller (`NoiseController::slide`): the squeak at
/// speed over the winding pitch and a click at every fret crossed.
fn slides_plan() -> (Vec<SlidePluck>, Vec<SlideMove>, f64) {
    let plucks = vec![
        SlidePluck { s: 0, fret: 5, vel: 0.8, on: 0.2, off: 1.9 },
        SlidePluck { s: 1, fret: 12, vel: 0.8, on: 2.2, off: 4.7 },
        SlidePluck { s: 2, fret: 5, vel: 0.8, on: 5.0, off: 6.6 },
        SlidePluck { s: 3, fret: 3, vel: 0.8, on: 7.0, off: 9.0 },
    ];
    let moves = vec![
        SlideMove { s: 0, t0: 0.9, dur: 0.30, from: 5.0, to: 10.0 },
        SlideMove { s: 1, t0: 2.8, dur: 1.40, from: 12.0, to: 3.0 },
        SlideMove { s: 2, t0: 5.4, dur: 0.15, from: 5.0, to: 9.0 },
        SlideMove { s: 2, t0: 5.8, dur: 0.15, from: 9.0, to: 5.0 },
        SlideMove { s: 3, t0: 7.4, dur: 0.08, from: 3.0, to: 5.0 },
        SlideMove { s: 3, t0: 7.9, dur: 0.50, from: 5.0, to: 12.0 },
    ];
    (plucks, moves, 2.5)
}

/// Render the slides line; returns the samples and, per slide, the frame its motion ended at
fn render_slides(tone: f32) -> (Vec<f32>, Vec<usize>) {
    let (plucks, moves, tail) = slides_plan();
    let rate = f64::from(RATE);
    let mut chain = build(tone, Vibrato::NONE);
    let last = plucks.iter().map(|p| p.off).fold(0.0, f64::max);
    let total = LEAD as usize + ((last + tail) * rate) as usize;
    let mut out = vec![0.0f32; total];
    let (mut started, mut stopped) = (vec![false; plucks.len()], vec![false; plucks.len()]);
    let mut done = vec![0u8; moves.len()];
    let block = 64usize;
    let mut pos = 0usize;
    while pos < total {
        let n = block.min(total - pos);
        let t = (pos as f64 - LEAD as f64) / rate;
        for (i, p) in plucks.iter().enumerate() {
            let (s, hz) = (p.s, open_hz(p.s) * 2f32.powf(f32::from(p.fret) / 12.0));
            if !started[i] && t >= p.on {
                started[i] = true;
                chain.damp(s, 0.0);
                chain.note_on(
                    s,
                    hz,
                    &PrecisionGesture { technique: Technique::Finger, velocity: p.vel, fret: p.fret },
                );
            }
            if started[i] && !stopped[i] && t >= p.off {
                stopped[i] = true;
                chain.note_off(s, 0.3);
            }
        }
        for (i, m) in moves.iter().enumerate() {
            if done[i] >= 2 || t < m.t0 {
                continue;
            }
            let u = ((t - m.t0) / m.dur).clamp(0.0, 1.0) as f32;
            let fret = m.from + (m.to - m.from) * u * u * (3.0 - 2.0 * u);
            chain.slide_to(m.s, fret, n as f32 / RATE as f32);
            if t >= m.t0 + m.dur {
                // the next call is at the same fret: speed 0, the squeak stops
                done[i] += 1;
            }
        }
        render_blocks(&mut chain, &mut out[pos..pos + n]);
        pos += n;
    }
    let ends = moves.iter().map(|m| LEAD as usize + ((m.t0 + m.dur) * rate) as usize).collect();
    (out, ends)
}


/// Pitch (Hz) of the strongest line within `+-50` cents of `expect` over `[from, from + len)` samples
fn pitch_near(x: &[f32], from: usize, len: usize, expect: f64) -> f64 {
    let w = &x[from.min(x.len())..(from + len).min(x.len())];
    let nn = w.len() as f64;
    let (mut best, mut hz) = (0.0f64, expect);
    for k in -500..=500 {
        let f = expect * 2f64.powf(f64::from(k) / 10_000.0);
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in w.iter().enumerate() {
            let h = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / nn).cos();
            let ph = 2.0 * std::f64::consts::PI * f * i as f64 / f64::from(RATE);
            re += h * f64::from(*v) * ph.cos();
            im += h * f64::from(*v) * ph.sin();
        }
        if re * re + im * im > best {
            best = re * re + im * im;
            hz = f;
        }
    }
    hz
}

/// Pitch of the first note by autocorrelation (0.5 s after the attack), cents from equal temperament
fn pitch_cents(x: &[f32], line: &Line) -> (f64, f64, f64) {
    let n = line.notes[0];
    let expect = 440.0 * 2f64.powf((f64::from(n.midi) - 69.0) / 12.0);
    let from = LEAD as usize + 4_800;
    let len = (RATE as usize).min(((n.len * 60.0 / line.bpm) * f64::from(RATE)) as usize - 4_800);
    let w = &x[from..(from + len).min(x.len())];
    // the fundamental's spectral peak (Hann window, 0.1-cent grid over +-60 cents): the autocorrelation of an
    // inharmonic string is pulled sharp by its stretched upper partials, the fundamental is not
    let nn = w.len() as f64;
    let (mut best, mut hz) = (0.0f64, expect);
    for k in -600..=600 {
        let f = expect * 2f64.powf(f64::from(k) / 12_000.0);
        let (mut re, mut im) = (0.0, 0.0);
        for (i, x) in w.iter().enumerate() {
            let h = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / nn).cos();
            let ph = 2.0 * std::f64::consts::PI * f * i as f64 / f64::from(RATE);
            re += h * f64::from(*x) * ph.cos();
            im += h * f64::from(*x) * ph.sin();
        }
        if re * re + im * im > best {
            best = re * re + im * im;
            hz = f;
        }
    }
    (expect, hz, 1200.0 * (hz / expect).log2())
}

fn write_wav24(path: &Path, mono: &[f32]) -> std::io::Result<(f32, usize)> {
    let frames = mono.len();
    let data = (frames * 2 * 3) as u32;
    let mut w = BufWriter::new(std::fs::File::create(path)?);
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16_u32.to_le_bytes())?;
    w.write_all(&1_u16.to_le_bytes())?;
    w.write_all(&2_u16.to_le_bytes())?;
    w.write_all(&RATE.to_le_bytes())?;
    w.write_all(&(RATE * 6).to_le_bytes())?;
    w.write_all(&6_u16.to_le_bytes())?;
    w.write_all(&24_u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data.to_le_bytes())?;
    let (mut peak, mut over) = (0.0f32, 0usize);
    for &x in mono {
        peak = peak.max(x.abs());
        if x.abs() > 1.0 {
            over += 1;
        }
        let v = (f64::from(x.clamp(-1.0, 1.0)) * 8_388_607.0).round() as i32;
        for _ in 0..2 {
            w.write_all(&v.to_le_bytes()[..3])?;
        }
    }
    w.flush()?;
    Ok((peak, over))
}

/// One note of a technique at a velocity, the pickup voltage: LEAD of silence, then `len_s` seconds of note
fn one_note(tech: Tech, midi: u8, vel: f32, len_s: f64) -> Vec<f32> {
    let line = Line {
        file: "",
        title: "",
        bpm: 60.0,
        notes: vec![Note { midi, beat: 0.0, len: len_s, vel, art: if tech == Tech::Slap { Art::Slap } else { Art::Fingerstyle } }],
        tail_s: 0.3,
        listen: "",
    };
    render(&line, 1.0, tech)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

/// `--calibrate`: the pickup's peak voltage per string and velocity, finger and pick
fn calibrate() {
    println!("peak pickup voltage (V), open strings E1 A1 D2 G2");
    for (name, tech) in [("finger", Tech::Finger), ("pick", Tech::Pick)] {
        for vel in [0.3f32, 0.5, 0.7, 0.9, 1.0] {
            let v: Vec<String> =
                OPEN.iter().map(|&m| format!("{:.3}", peak(&one_note(tech, m as u8, vel, 1.0)))).collect();
            println!("{name:<7} vel {vel:.1}: {}", v.join("  "));
        }
    }
}

/// `--dump DIR`: every open string and fret 0 to 12, finger and pick, at velocity `vel`, as `DIR/PS/{FS,PK}/` files
/// named like the IDMT-SMT-Bass notes (`BS_1_EQ_1_FS_NO_<string 1-4>_<fret>.wav`) so that the lab's
/// `bass_reference` analysis reads them like the recordings
fn dump(dir: &Path, vel: f32) -> Result<(), String> {
    for (code, tech) in [("FS", Tech::Finger), ("PK", Tech::Pick)] {
        let d = dir.join("PS").join(code);
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        for s in 0..4 {
            FORCE_STRING.with(|f| f.set(Some(s)));
            for fret in 0..=12 {
                let x = one_note(tech, (OPEN[s] + fret) as u8, vel, 4.0);
                let name = format!("BS_1_EQ_1_{code}_NO_{}_{fret}.wav", s + 1);
                write_wav24(&d.join(name), &x).map_err(|e| e.to_string())?;
            }
        }
    }
    FORCE_STRING.with(|f| f.set(None));
    STRINGS.with(|c| c.set((false, 0.0)));
    // the slides line
    {
        let t0 = std::time::Instant::now();
        let (out, ends) = render_slides(1.0);
        let (peak, over) = write_wav24(&dir.join("slides_precision_v0.wav"), &out).map_err(|e| e.to_string())?;
        let (_, moves, _) = slides_plan();
        let checks: Vec<String> = moves
            .iter()
            .zip(&ends)
            .map(|(m, &end)| {
                // the pitch 60 to 260 ms after the slide ends against the target fret (plus the hand's 3 cents of tension)
                let expect = f64::from(open_hz(m.s)) * 2f64.powf(f64::from(m.to) / 12.0);
                let hz = pitch_near(&out, end + (0.06 * f64::from(RATE)) as usize, (0.2 * f64::from(RATE)) as usize, expect);
                format!("{:+.1}", 1200.0 * (hz / expect).log2())
            })
            .collect();
        println!(
            "{:<44} {:6.2} s  peak {:6.2} dBFS ({:.4} V){}  pitch after each slide vs target (cents): {}  [{:.1} s to render]",
            "slides_precision_v0.wav",
            out.len() as f64 / f64::from(RATE),
            20.0 * f64::from(peak).log10(),
            peak,
            if over > 0 { format!(" CLIPS {over}") } else { String::new() },
            checks.join(" "),
            t0.elapsed().as_secs_f64()
        );
    }
    Ok(())
}

/// `--partials`: the first harmonics' levels (dB re the fundamental, 30 to 230 ms after the onset) of an open-string
/// note, finger and pick
fn partials(midi: u8, vel: f32) {
    let s = OPEN.iter().position(|&o| o == i32::from(midi)).unwrap_or(0);
    let f0 = f64::from(open_hz(s));
    let b = f64::from(B[s]);
    for (name, tech) in [("finger", Tech::Finger), ("pick", Tech::Pick)] {
        let x = one_note(tech, midi, vel, 1.5);
        let from = LEAD as usize + (0.03 * f64::from(RATE)) as usize;
        let n = (0.2 * f64::from(RATE)) as usize;
        let amp = |f: f64| -> f64 {
            let (mut best, mut fb) = (0.0f64, f);
            for k in -40..=40 {
                let ff = f * (1.0 + f64::from(k) * 0.0004);
                let (mut re, mut im) = (0.0, 0.0);
                for i in 0..n {
                    let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos();
                    let ph = 2.0 * std::f64::consts::PI * ff * i as f64 / f64::from(RATE);
                    re += w * f64::from(x[from + i]) * ph.cos();
                    im += w * f64::from(x[from + i]) * ph.sin();
                }
                if re * re + im * im > best {
                    best = re * re + im * im;
                    fb = ff;
                }
            }
            let _ = fb;
            best.sqrt()
        };
        let a1 = amp(f0);
        let row: Vec<String> = (1..=24)
            .map(|k| format!("{:.0}", 20.0 * (amp(f0 * k as f64 * (1.0 + b * (k * k) as f64).sqrt()) / a1).log10()))
            .collect();
        println!("{name:<6} n=1..24 dB re fundamental: {}", row.join(" "));
    }
}

// ---- the attack measurements (`--measure`): the same functions on renders and on IDMT-SMT-Bass recordings ----

/// The high-frequency attack level in dB: the energy of 1 to 10 kHz in the 50 ms after `onset` (Hann window, 20 Hz
/// bins) over the energy of a window of the same length and shape at 0.2 s after the onset (the sustained note:
/// equal loudness, mostly the fundamental).
fn hf_level(x: &[f32], rate: f64, onset: usize) -> Option<f64> {
    let n = (rate / 20.0).round() as usize; // 50 ms
    let sus_at = onset + (0.2 * rate) as usize;
    if sus_at + n > x.len() {
        return None;
    }
    let hann: Vec<f64> = (0..n).map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos()).collect();
    let band_energy = |at: usize| -> f64 {
        let seg: Vec<f64> = (0..n).map(|i| f64::from(x[at + i]) * hann[i]).collect();
        let mut e = 0.0;
        for k in 50..500 {
            // bin k of an n-point DFT is k * rate / n = k * 20 Hz
            let (mut re, mut im) = (0.0f64, 0.0f64);
            let (wi, wr) = (2.0 * std::f64::consts::PI * k as f64 / n as f64).sin_cos();
            let (mut cr, mut ci) = (1.0f64, 0.0f64);
            for v in &seg {
                re += v * cr;
                im -= v * ci;
                // rotate (cos, sin) by the bin angle
                (cr, ci) = (cr * wr - ci * wi, ci * wr + cr * wi);
            }
            e += re * re + im * im;
        }
        2.0 * e / n as f64
    };
    let whole = |at: usize| -> f64 { (0..n).map(|i| (f64::from(x[at + i]) * hann[i]).powi(2)).sum::<f64>() };
    let hf = band_energy(onset);
    let sus = whole(sus_at);
    if sus <= 0.0 || hf <= 0.0 {
        return None;
    }
    Some(10.0 * (hf / sus).log10())
}

fn read_wav_mono(path: &Path) -> Option<(Vec<f32>, f64)> {
    let b = std::fs::read(path).ok()?;
    if b.len() < 44 || &b[..4] != b"RIFF" {
        return None;
    }
    let (mut pos, mut rate, mut bits, mut ch) = (12usize, 0u32, 0u16, 1usize);
    while pos + 8 <= b.len() {
        let id = &b[pos..pos + 4];
        let size = u32::from_le_bytes(b[pos + 4..pos + 8].try_into().ok()?) as usize;
        let body = pos + 8;
        if id == b"fmt " {
            ch = u16::from_le_bytes(b[body + 2..body + 4].try_into().ok()?) as usize;
            rate = u32::from_le_bytes(b[body + 4..body + 8].try_into().ok()?);
            bits = u16::from_le_bytes(b[body + 14..body + 16].try_into().ok()?);
        } else if id == b"data" {
            let end = (body + size).min(b.len());
            let bytes = usize::from(bits / 8);
            if bytes == 0 || ch == 0 {
                return None;
            }
            let x: Vec<f32> = b[body..end]
                .chunks_exact(bytes * ch)
                .map(|f| {
                    let v = match bytes {
                        2 => i32::from(i16::from_le_bytes([f[0], f[1]])) as f64 / 32768.0,
                        3 => (i32::from_le_bytes([0, f[0], f[1], f[2]]) >> 8) as f64 / 8_388_608.0,
                        _ => 0.0,
                    };
                    v as f32
                })
                .collect();
            return Some((x, f64::from(rate)));
        }
        pos = body + size + (size & 1);
    }
    None
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    if v.is_empty() { f64::NAN } else { v[v.len() / 2] }
}

/// The partials' brightness of a note: mean level of partials 8 to 20 minus the mean of partials 1 to 3, dB, from
/// 30 to 230 ms after the onset (Hann window; each partial is the largest DFT line within 0.6 % of
/// `n f0 sqrt(1 + B n^2)`, `f0` found within 70 cents of the nominal pitch). This is the noise-robust version of
/// the high-frequency level: only the string's partials count, not the recording's noise or the fret noise.
fn brightness(x: &[f32], rate: f64, onset: usize, nominal: f64, b: f64) -> Option<f64> {
    let from = onset + (0.03 * rate) as usize;
    let n = (0.2 * rate) as usize;
    if from + n > x.len() {
        return None;
    }
    let seg: Vec<f64> = (0..n)
        .map(|i| f64::from(x[from + i]) * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos()))
        .collect();
    let line = |f: f64| -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        let (wi, wr) = (2.0 * std::f64::consts::PI * f / rate).sin_cos();
        let (mut cr, mut ci) = (1.0f64, 0.0f64);
        for v in &seg {
            re += v * cr;
            im += v * ci;
            (cr, ci) = (cr * wr - ci * wi, ci * wr + cr * wi);
        }
        (re * re + im * im).sqrt()
    };
    let (mut f0, mut best) = (nominal, 0.0);
    for c in -35..=35 {
        let f = nominal * 2f64.powf(f64::from(c * 2) / 1200.0);
        let a = line(f);
        if a > best {
            best = a;
            f0 = f;
        }
    }
    let centre = f0;
    for c in -10..=10 {
        let f = centre * 2f64.powf(f64::from(c) * 0.2 / 1200.0);
        let a = line(f);
        if a > best {
            best = a;
            f0 = f;
        }
    }
    let partial = |k: usize| -> f64 {
        let fk = f0 * k as f64 * (1.0 + b * (k * k) as f64).sqrt();
        if fk > 0.45 * rate {
            return 0.0;
        }
        (-6..=6).map(|j| line(fk * (1.0 + f64::from(j) * 0.001))).fold(0.0, f64::max)
    };
    let mean_db = |r: std::ops::RangeInclusive<usize>| -> f64 {
        let v: Vec<f64> = r.map(|k| 20.0 * partial(k).max(1e-12).log10()).collect();
        v.iter().sum::<f64>() / v.len() as f64
    };
    Some(mean_db(8..=20) - mean_db(1..=3))
}

fn quartiles(v: &mut [f64]) -> (f64, f64, f64) {
    v.sort_by(|a, b| a.total_cmp(b));
    let g = |i: usize| v.get(i).copied().unwrap_or(f64::NAN);
    (g(v.len() / 2), g(v.len() / 4), g(3 * v.len() / 4))
}

/// One note's numbers: 10-90 % rise, time to the envelope peak, 1-10 kHz attack level, partial brightness
#[derive(Clone, Copy, Debug)]
struct Metrics {
    rise: f64,
    to_peak: f64,
    hf: f64,
    bright: f64,
}

/// The attack and brightness of a note on string `s`, fret `fret`
fn note_metrics(x: &[f32], rate: f64, s: usize, fret: i32) -> Option<Metrics> {
    let a = attack_est::attack(x, rate)?;
    let hf = hf_level(x, rate, a.onset)?;
    let nominal = f64::from(open_hz(s)) * 2f64.powf(f64::from(fret) / 12.0);
    Some(Metrics { rise: a.rise_ms, to_peak: a.to_peak_ms, hf, bright: brightness(x, rate, a.onset, nominal, f64::from(B[s]))? })
}

fn show(label: &str, v: &[Metrics]) {
    let col = |f: fn(&Metrics) -> f64| quartiles(&mut v.iter().map(f).collect::<Vec<_>>());
    let (r, t, h, b) = (col(|m| m.rise), col(|m| m.to_peak), col(|m| m.hf), col(|m| m.bright));
    println!(
        "  {label:<22} n={:<3} rise {:5.1} [{:.1}, {:.1}] ms  to-peak {:5.1} [{:.1}, {:.1}] ms  HF {:6.1} [{:.1}, {:.1}] dB  bright {:6.1} [{:.1}, {:.1}] dB",
        v.len(), r.0, r.1, r.2, t.0, t.1, t.2, h.0, h.1, h.2, b.0, b.1, b.2
    );
}

/// The renders of a technique on strings `0..strings`, frets 0 to 12, at velocity `vel`
fn rendered_set(tech: Tech, strings: std::ops::Range<usize>, vel: f32) -> Vec<Metrics> {
    let mut v = Vec::new();
    for s in strings {
        FORCE_STRING.with(|f| f.set(Some(s)));
        for fret in 0..=12 {
            let x = one_note(tech, (OPEN[s] + fret) as u8, vel, 2.0);
            if let Some(m) = note_metrics(&x, f64::from(RATE), s, fret) {
                v.push(m);
            }
        }
    }
    FORCE_STRING.with(|f| f.set(None));
    v
}

/// `--measure [IDMT_DIR] [VEL...]`: the attack estimator of the lab (`analysis::attack`) on the renders at each
/// velocity (default 0.7; all four strings) and on the IDMT-SMT-Bass recordings of finger, pick and slap
/// (all four strings, frets 0 to 12, three basses and three pickup settings)
fn measure(idmt: &Path, vels: &[f32]) {
    NOISE_AMOUNT.with(|n| n.set(0.0));
    println!("Attack of rendered notes and of IDMT-SMT-Bass recordings, strings E1 A1 D2 G2, frets 0 to 12");
    println!("rise = 10-90 % of the analytic-signal envelope (1 ms mean: floor 0.8 ms); to-peak = from the 10 % point to the peak;");
    println!("HF = 1-10 kHz energy of the first 50 ms re the sustained note (dB, noise-limited in the recordings);");
    println!("bright = partials 8-20 minus partials 1-3, 30-230 ms after the onset (dB)");
    println!("\nrendered:");
    let mut at_07: std::collections::BTreeMap<&str, Vec<Metrics>> = Default::default();
    for (name, tech) in [("finger", Tech::Finger), ("pick", Tech::Pick), ("slap", Tech::Slap)] {
        for &vel in vels {
            let v = rendered_set(tech, 0..4, vel);
            show(&format!("{name} vel {vel:.2}"), &v);
            if (vel - 0.7).abs() < 1e-6 {
                for st in 0..4 {
                    show(&format!("  {name} {} vel 0.7", ["E1", "A1", "D2", "G2"][st]), &rendered_set(tech, st..st + 1, vel));
                }
            }
            if (vel - 0.7).abs() < 1e-6 {
                at_07.insert(name, v);
            }
        }
    }
    let mut recorded: std::collections::BTreeMap<String, [Option<Metrics>; 3]> = Default::default();
    for (ti, dir) in ["FS", "PK", "ST"].iter().enumerate() {
        let folder = idmt.join("PS").join(dir);
        let Ok(rd) = std::fs::read_dir(&folder) else {
            println!("no folder {}", folder.display());
            continue;
        };
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        files.sort();
        for f in files {
            let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let part: Vec<&str> = stem.split('_').collect();
            let (Some(Ok(snum)), Some(Ok(fret))) = (part.get(6).map(|v| v.parse::<usize>()), part.get(7).map(|v| v.parse::<i32>()))
            else {
                continue;
            };
            if part.len() != 8 || !(1..=4).contains(&snum) {
                continue;
            }
            let Some((x, rate)) = read_wav_mono(&f) else { continue };
            if let Some(m) = note_metrics(&x, rate, snum - 1, fret) {
                recorded.entry(format!("{}_{}_{}_{}", part[1], part[3], snum, fret)).or_default()[ti] = Some(m);
            }
        }
    }
    println!("IDMT recordings (all strings):");
    for (ti, name) in ["fingerstyle", "picked", "slap-thumb"].iter().enumerate() {
        let v: Vec<Metrics> = recorded.values().filter_map(|p| p[ti]).collect();
        show(name, &v);
    }
    println!("IDMT recordings per string:");
    for (ti, name) in ["FS", "PK", "ST"].iter().enumerate() {
        for st in 1..=4 {
            let v: Vec<Metrics> = recorded.iter().filter(|(k, _)| k.split('_').nth(2) == Some(&st.to_string())).filter_map(|(_, p)| p[ti]).collect();
            show(&format!("{name} {}", ["E1", "A1", "D2", "G2"][st - 1]), &v);
        }
    }
    // the same strings and frets only: E1 and A1 (the older bench's set)
    println!("IDMT recordings, E1 and A1 only:");
    for (ti, name) in ["fingerstyle", "picked", "slap-thumb"].iter().enumerate() {
        let v: Vec<Metrics> =
            recorded.iter().filter(|(k, _)| matches!(k.split('_').nth(2), Some("1" | "2"))).filter_map(|(_, p)| p[ti]).collect();
        show(name, &v);
    }
    let mut d: Vec<f64> = recorded.values().filter_map(|p| Some(p[0]?.bright - p[1]?.bright)).collect();
    let darker = d.iter().filter(|&&x| x < 0.0).count();
    let (m, lo, hi) = quartiles(&mut d);
    println!("  paired (same bass, pickup, string, fret) finger minus pick, bright: {m:+.1} [{lo:+.1}, {hi:+.1}] dB, finger darker in {darker} of {} pairs", d.len());
    if let (Some(f), Some(p)) = (at_07.get("finger"), at_07.get("pick")) {
        let med = |v: &[Metrics], g: fn(&Metrics) -> f64| quartiles(&mut v.iter().map(g).collect::<Vec<_>>()).0;
        println!(
            "rendered (vel 0.7) finger minus pick: bright {:+.1} dB, HF {:+.1} dB, rise {:+.1} ms",
            med(f, |m| m.bright) - med(p, |m| m.bright),
            med(f, |m| m.hf) - med(p, |m| m.hf),
            med(f, |m| m.rise) - med(p, |m| m.rise)
        );
    }
}

/// `--sweep finger|pick|slap [VEL...]`: the renders only (no recordings), with the FP_* / PK_* overrides of
/// `voice_params`: the rise, the attack level and the brightness, and the pickup peak of the open strings
fn sweep(tech: Tech, vels: &[f32]) {
    NOISE_AMOUNT.with(|n| n.set(0.0));
    for &vel in vels {
        let v = rendered_set(tech, 0..4, vel);
        let pk: Vec<f32> = OPEN.iter().map(|&m| peak(&one_note(tech, m as u8, vel, 1.0))).collect();
        show(&format!("vel {vel:.2}"), &v);
        println!("      peak V (E1 A1 D2 G2): {:.3} {:.3} {:.3} {:.3}", pk[0], pk[1], pk[2], pk[3]);
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--calibrate") {
        calibrate();
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--partials") {
        partials(args.get(1).and_then(|v| v.parse().ok()).unwrap_or(28), args.get(2).and_then(|v| v.parse().ok()).unwrap_or(0.7));
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--dump") {
        let d = args.get(1).ok_or("--dump DIR [VELOCITY]")?;
        let v = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(0.7);
        return dump(Path::new(d), v);
    }
    if args.first().map(String::as_str) == Some("--sweep") {
        let tech = match args.get(1).map(String::as_str) {
            Some("pick") => Tech::Pick,
            Some("slap") => Tech::Slap,
            _ => Tech::Finger,
        };
        let vels: Vec<f32> = args.iter().skip(2).filter_map(|v| v.parse().ok()).collect();
        sweep(tech, &if vels.is_empty() { vec![0.3, 0.7, 1.0] } else { vels });
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--measure") {
        let numeric = |v: &String| v.parse::<f32>().is_ok();
        let d = args.get(1).filter(|v| !numeric(v)).cloned().unwrap_or_else(|| {
            "/Users/castrot1/Desktop/LinuxMusic/refs/datasets/IDMT-SMT-Bass/extracted".into()
        });
        let vels: Vec<f32> = args.iter().skip(1).filter(|v| numeric(v)).filter_map(|v| v.parse().ok()).collect();
        measure(Path::new(&d), &if vels.is_empty() { vec![0.7] } else { vels });
        return Ok(());
    }
    let dir = PathBuf::from(args.first().cloned().unwrap_or_else(|| "/Users/castrot1/Desktop/baixo-lm-audicao".into()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut jobs: Vec<(String, Line, f32, Tech)> = Vec::new();
    for l in all() {
        let name = l.file.trim_end_matches(".wav").to_owned();
        let again = |f: &str| all().into_iter().find(|x| x.file == f).expect("line");
        if name == "single_notes" {
            jobs.push(("single_notes_tone3_precision_v0.wav".into(), again("single_notes.wav"), 0.3, Tech::Finger));
        } else if name == "walking_blues_E" {
            // the same line with the pick, to compare with the finger
            jobs.push(("walking_blues_E_pick_precision_v0.wav".into(), again("walking_blues_E.wav"), 1.0, Tech::Pick));
        }
        jobs.push((format!("{name}_precision_v0.wav"), l, 1.0, Tech::Finger));
    }
    // the strings' age and the flatwound set, on the ballad (the sustained notes show them best)
    let ballad = || all().into_iter().find(|x| x.file == "ballad_whole_notes.wav").expect("ballad");
    let mut sets: Vec<(String, (bool, f32))> = Vec::new();
    sets.push(("ballad_age05_precision_v0.wav".into(), (false, 0.5)));
    sets.push(("ballad_age1_precision_v0.wav".into(), (false, 1.0)));
    sets.push(("ballad_flatwound_precision_v0.wav".into(), (true, 0.0)));
    let mut jobs: Vec<(String, Line, f32, Tech, (bool, f32))> = jobs.into_iter().map(|(f, l, t, k)| (f, l, t, k, (false, 0.0))).collect();
    for (f, set) in sets {
        jobs.push((f, ballad(), 1.0, Tech::Finger, set));
    }
    // the gauge and the tuning: the walking line in drop D, the single notes with the heavy set
    let mut gt: Vec<(String, Line, (Gauge, Tuning))> = Vec::new();
    let line_of = |f: &str| all().into_iter().find(|x| x.file == f).expect("line");
    gt.push(("walking_blues_E_drop_d_precision_v0.wav".into(), line_of("walking_blues_E.wav"), (Gauge::Medium, Tuning::DropD)));
    gt.push(("single_notes_heavy_precision_v0.wav".into(), line_of("single_notes.wav"), (Gauge::Heavy, Tuning::Standard)));
    let mut jobs: Vec<(String, Line, f32, Tech, (bool, f32), (Gauge, Tuning), BassModel)> = jobs
        .into_iter()
        .map(|(f, l, t, k, set)| (f, l, t, k, set, (Gauge::Medium, Tuning::Standard), BassModel::Precision))
        .collect();
    for (f, l, g) in gt {
        jobs.push((f, l, 1.0, Tech::Finger, (false, 0.0), g, BassModel::Precision));
    }
    // the five- and six-string models on the walking line and the single notes
    for (suffix, model) in [
        ("jazz_v", BassModel::JazzV),
        ("sr506", BassModel::Sr506),
        ("jazz", BassModel::Jazz),
        ("stingray", BassModel::StingRay),
        ("hofner", BassModel::Hofner),
    ] {
        for base in ["walking_blues_E", "single_notes"] {
            jobs.push((
                format!("{base}_{suffix}.wav"),
                line_of(&format!("{base}.wav")),
                1.0,
                Tech::Finger,
                (false, 0.0),
                (Gauge::Medium, Tuning::Standard),
                model,
            ));
        }
    }
    // BASS_AUDITION_ONLY=jazz,stingray,hofner renders only the files with those suffixes (and no slides line)
    let only: Option<Vec<String>> = std::env::var("BASS_AUDITION_ONLY").ok().map(|v| v.split(',').map(str::to_owned).collect());
    for (file, line, tone, tech, set, gauge_tuning, model) in jobs {
        if let Some(keys) = &only {
            if !keys.iter().any(|k| file.ends_with(&format!("_{k}.wav"))) {
                continue;
            }
        }
        MODEL.with(|c| c.set(model));
        GAUGE_TUNING.with(|c| c.set(gauge_tuning));
        STRINGS.with(|c| c.set(set));
        let t0 = std::time::Instant::now();
        let out = render(&line, tone, tech);
        let (peak, over) = write_wav24(&dir.join(&file), &out).map_err(|e| e.to_string())?;
        // the pitch of the line's first note, played alone for 1.5 s (a short first note has no resolution)
        let first = Line {
            file: "",
            title: "",
            bpm: 60.0,
            notes: vec![Note { beat: 0.0, len: 1.5, ..line.notes[0] }],
            tail_s: 0.3,
            listen: "",
        };
        let solo = render(&first, tone, tech);
        let (expect, hz, cents) = pitch_cents(&solo, &first);
        println!(
            "{file:<44} {:6.2} s  peak {:6.2} dBFS ({:.4} V){}  first note {hz:.2} Hz vs {expect:.2}: {cents:+.1} cents  [{:.1} s to render]",
            out.len() as f64 / f64::from(RATE),
            20.0 * f64::from(peak).log10(),
            peak,
            if over > 0 { format!(" CLIPS {over}") } else { String::new() },
            t0.elapsed().as_secs_f64()
        );
    }
    STRINGS.with(|c| c.set((false, 0.0)));
    if only.is_some() {
        return Ok(());
    }
    // the slides line
    {
        let t0 = std::time::Instant::now();
        let (out, ends) = render_slides(1.0);
        let (peak, over) = write_wav24(&dir.join("slides_precision_v0.wav"), &out).map_err(|e| e.to_string())?;
        let (_, moves, _) = slides_plan();
        let checks: Vec<String> = moves
            .iter()
            .zip(&ends)
            .map(|(m, &end)| {
                // the pitch 60 to 260 ms after the slide ends against the target fret (plus the hand's 3 cents of tension)
                let expect = f64::from(open_hz(m.s)) * 2f64.powf(f64::from(m.to) / 12.0);
                let hz = pitch_near(&out, end + (0.06 * f64::from(RATE)) as usize, (0.2 * f64::from(RATE)) as usize, expect);
                format!("{:+.1}", 1200.0 * (hz / expect).log2())
            })
            .collect();
        println!(
            "{:<44} {:6.2} s  peak {:6.2} dBFS ({:.4} V){}  pitch after each slide vs target (cents): {}  [{:.1} s to render]",
            "slides_precision_v0.wav",
            out.len() as f64 / f64::from(RATE),
            20.0 * f64::from(peak).log10(),
            peak,
            if over > 0 { format!(" CLIPS {over}") } else { String::new() },
            checks.join(" "),
            t0.elapsed().as_secs_f64()
        );
    }
    Ok(())
}
