//! Precision v0: a provisional bass voice built directly from lm-modeling's real stages (no preset, no body), for
//! listening. Per note: pluck exciter (finger / picked-style / slap / palm-muted) -> waveguide string with the measured
//! inharmonicity and per-partial T60 -> the Precision split-coil magnetic pickup and its volume/tone wiring
//! (`components::PRECISION_RIG`, `pickup::adapter`) -> output at the pickup calibration (1 V = 0 dBFS).
//!
//! `cargo run --release -p lm-plugins-modeling --example bass_precision_v0 [OUTPUT_DIR]`
//! (default output: /Users/castrot1/Desktop/baixo-lm-audicao/, files `<name>_precision_v0.wav`)

#[path = "bass_audition/lines.rs"]
mod lines;

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use lines::{Art, Line, Note, all};
use lm_modeling::control::{FrettingConfig, FrettingHand, Vibrato, VibratoKind};
use lm_modeling::chain::{Chain, ChainOps, ChainOut, ChainParams};
use lm_modeling::components::{PRECISION_RIG, ROUNDWOUND_NICKEL_045_105};
use lm_modeling::excite::{Pick, PickHit, PickParams, Pluck, PluckGesture, PluckParams, Slap, SlapHit, SlapParams};
use lm_modeling::pickup::presets::BASS_SCALE_M;
use lm_modeling::pickup::{Load, MagneticControls, MagneticPickup, WiringControls, magnetic_params};
use lm_modeling::resonate::{StringParams, T60Curve, TuningGrid, Waveguide};
use lm_modeling::stage::{ContinuousControl, Exciter, Feedback, NoAcoustic, NoBody, NoParams, Stage, SumCoupling, SumParams};
use lm_modeling::stage::Pickup;
use lm_modeling::Resolve;
use lm_modeling::{Resonator, SampleRate};

const RATE: u32 = 48_000;
const LEAD: u64 = 4_800;
/// Open strings E1 A1 D2 G2 (MIDI)
const OPEN: [i32; 4] = [28, 33, 38, 43];
/// Measured inharmonicity B per string (IDMT-SMT-Bass medians, docs/baixo-lm-reference-measurements.md)
const B: [f32; 4] = [1.2e-4, 1.4e-4, 9.5e-5, 5.4e-5];
/// Measured finger-style T60 by partial order (pooled): order -> seconds
const T60_FS: [(f32, f32); 6] = [(1.0, 15.0), (2.0, 11.0), (3.0, 8.7), (5.0, 5.3), (10.0, 2.69), (20.0, 2.31)];
const BETA_FINGER: f32 = 0.09;
const BETA_MUTED: f32 = 0.175;
const MAX_FRET: i32 = 20;
/// Pick angle `0..=1` (0 flat and bright, 1 angled and mellow): a medium pick held angled **[guess]**
const PICK_ANGLE: f32 = 0.6;
/// Slap thumb speed range (default 0.8 to 4 m/s: lowered so a slap stays near the pickup's calibration)
const THUMB_V: (f32, f32) = (0.2, 0.55);

// ---- the exciter that holds the techniques: finger, pick, slap ----

#[derive(Clone, Copy, Debug)]
struct VoiceParams {
    finger: PluckParams,
    pick: PickParams,
    slap: SlapParams,
}

#[derive(Clone, Copy, Debug)]
enum Gesture {
    Finger(PluckGesture),
    Pick(PickHit),
    Slap(SlapHit),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Finger,
    Pick,
    Slap,
}

#[derive(Debug)]
struct Voice {
    finger: Pluck,
    pick: Pick,
    slap: Slap,
    mode: Mode,
}

impl Stage for Voice {
    type Params = VoiceParams;
    fn new(p: &VoiceParams, rate: SampleRate) -> Self {
        Self {
            finger: Pluck::new(&p.finger, rate),
            pick: Pick::new(&p.pick, rate),
            slap: Slap::new(&p.slap, rate),
            mode: Mode::Finger,
        }
    }
    fn retune(&mut self, p: &VoiceParams, rate: SampleRate) {
        self.finger.retune(&p.finger, rate);
        self.pick.retune(&p.pick, rate);
        self.slap.retune(&p.slap, rate);
    }
    fn reset(&mut self) {
        self.finger.reset();
        self.pick.reset();
        self.slap.reset();
    }
    fn is_quiet(&self) -> bool {
        self.finger.is_quiet() && self.slap.is_quiet()
    }
}

impl Exciter for Voice {
    type Gesture = Gesture;
    fn trigger(&mut self, g: &Gesture) {
        match g {
            Gesture::Finger(p) => {
                self.mode = Mode::Finger;
                self.finger.trigger(p);
            }
            Gesture::Pick(p) => {
                self.mode = Mode::Pick;
                self.pick.trigger(p);
            }
            Gesture::Slap(s) => {
                self.mode = Mode::Slap;
                self.slap.trigger(s);
            }
        }
    }
    fn release(&mut self, v: f32) {
        self.finger.release(v);
        self.pick.release(v);
        self.slap.release(v);
    }
    fn control(&mut self, c: &ContinuousControl) {
        self.finger.control(c);
        self.pick.control(c);
    }
    fn force(&mut self, fb: &Feedback) -> f32 {
        // every sub-exciter runs every sample (their dashpots and pulses keep time); only the active one's force
        // reaches the string, plus the finger dashpot of a released previous note
        let f = self.finger.force(fb);
        let p = self.pick.force(fb);
        let s = self.slap.force(fb);
        match self.mode {
            Mode::Finger => f,
            Mode::Pick => p,
            Mode::Slap => s,
        }
    }
}

type BassChain = Chain<Voice, Waveguide, SumCoupling, NoBody, MagneticPickup, NoAcoustic>;

/// The strings' pitch (the open string, equal temperament)
fn open_hz(string: usize) -> f32 {
    TuningGrid::EQUAL.key_hz(OPEN[string]) as f32
}

fn string_params(string: usize) -> StringParams {
    let f1 = open_hz(string);
    let pts: Vec<(f32, f32)> = T60_FS.iter().map(|&(n, t)| (n * f1, t)).collect();
    StringParams {
        pitch_hz: f1,
        inharmonicity: B[string],
        sections: 4,
        t60: T60Curve::from_points(&pts),
        damped_t60_s: 0.08,
        excite_pos: BETA_FINGER,
        min_pitch_hz: 30.0,
        length_m: BASS_SCALE_M,
        tuning: TuningGrid::equal(440.0),
        ..StringParams::default()
    }
}

/// The exciters of a string: the impedance `Z = sqrt(T mu)` comes from the string set (`StringSet::impedance_at`)
/// and goes to every exciter that plays the string
fn voice_params(string: usize) -> VoiceParams {
    let z = ROUNDWOUND_NICKEL_045_105.try_resolve().expect("string set").impedance_at(BASS_SCALE_M, open_hz(string));
    let finger = PluckParams::fingertip().with_scale_length(BASS_SCALE_M).with_impedance(z);
    let pick = PickParams::bass_pick().with_impedance(z);
    let mut slap = SlapParams::default();
    slap.thumb.v_min = THUMB_V.0;
    slap.thumb.v_max = THUMB_V.1;
    slap.thumb.string_impedance = z;
    slap.hook.string_impedance = z;
    slap.fret.string_impedance = z;
    VoiceParams { finger, pick, slap }
}

fn build(tone: f32) -> BassChain {
    let rate = SampleRate::new(RATE as f32);
    let magnetic = magnetic_params(&PRECISION_RIG, BASS_SCALE_M, 4, Load::STANDARD).expect("precision rig");
    let params = ChainParams {
        elements: 4,
        exciter: voice_params(0),
        resonator: string_params(0),
        coupling: SumParams { weight: 1.0, feedback_gain: 0.0 },
        body: NoParams,
        pickup: magnetic,
        acoustic: NoParams,
    };
    // each string has its own exciter impedance, B and T60
    let per: Vec<(VoiceParams, StringParams)> = (0..4).map(|s| (voice_params(s), string_params(s))).collect();
    let mut chain = BassChain::with_elements(&params, &per, rate);
    chain.pickup_mut().set_controls(&MagneticControls {
        wiring: WiringControls { volume: [1.0; 4], tone: [tone; 4], ..WiringControls::default() },
        ..MagneticControls::default()
    });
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
    for (s, &o) in OPEN.iter().enumerate() {
        if forced.is_some_and(|f| f != s) {
            continue;
        }
        let fret = midi - o;
        if (0..=MAX_FRET).contains(&fret) && best.is_none_or(|(_, f)| fret < f) {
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

/// Render `out` in blocks of at most 64 frames, the fretting hands driving their strings before each block
fn render_blocks(chain: &mut BassChain, hands: &mut [FrettingHand], out: &mut [f32]) {
    for block in out.chunks_mut(64) {
        for (s, hand) in hands.iter_mut().enumerate() {
            if let Some(el) = chain.bank_mut().get_mut(s) {
                hand.drive(&mut el.resonator, block.len());
            }
        }
        chain.render(&mut ChainOut { pickup: block, mics: &mut [] });
    }
}

/// How the right hand plays the non-slap notes
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tech {
    Finger,
    Pick,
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
    let mut chain = build(tone);
    // one fretting hand per string: it sets the string's pitch (fretted pitch, tension, vibrato) and its fretted end
    let vibrato = if line.file == "ballad_whole_notes.wav" {
        // a gentle lateral vibrato on the long notes: about 20 cents, 5 Hz, starting after 0.4 s
        Vibrato { kind: VibratoKind::Lateral, depth: 20.0, rate_hz: 5.0, onset_s: 0.4, ramp_s: 0.5, jitter: 0.1 }
    } else {
        Vibrato::NONE
    };
    let mut hands: Vec<FrettingHand> = (0..4)
        .map(|s| {
            FrettingHand::new(FrettingConfig { open_hz: open_hz(s), vibrato, tension_cents: 3.0, ..FrettingConfig::default() }, RATE as f32)
        })
        .collect();
    let grid = TuningGrid::equal(440.0);
    let mut out = vec![0.0f32; total];
    let mut current: [Option<usize>; 4] = [None; 4];
    let mut pos = 0usize;
    let taps: Vec<f32> = chain.pickup().tap_positions().to_vec();
    for (at, _, e) in ev {
        let at = (at as usize).min(total);
        if at > pos {
            render_blocks(&mut chain, &mut hands, &mut out[pos..at]);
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
                let mut cfg = *hands[s].config();
                cfg.fret = fret as u8;
                hands[s].set_config(cfg);
                let hz = grid.key_hz(i32::from(n.midi)) as f32;
                // the pickup stays where it is while the fretted string is shorter: its fraction of the string grows
                let k = 2f32.powf(fret as f32 / 12.0);
                let scaled: Vec<f32> = taps.iter().map(|t| t * k).collect();
                chain.bank_mut().get_mut(s).expect("element").resonator.set_taps(&scaled);
                let (g, press) = match n.art {
                    Art::Fingerstyle if tech == Tech::Pick => {
                        (Gesture::Pick(PickHit { velocity: n.vel, angle: PICK_ANGLE }), 0.0)
                    }
                    Art::Fingerstyle => (Gesture::Finger(PluckGesture { velocity: n.vel, position: BETA_FINGER, hz }), 0.0),
                    Art::Muted => (Gesture::Finger(PluckGesture { velocity: n.vel, position: BETA_MUTED, hz }), 1.0),
                    Art::Slap => (Gesture::Slap(SlapHit { velocity: n.vel, pop: false }), 0.0),
                };
                chain.control(s, &ContinuousControl { pressure: press, ..ContinuousControl::default() });
                hands[s].note_on(hz);
                chain.note_on(s, hz, &g);
            }
            Ev::Retune(i) => {
                let n: &Note = &line.notes[i];
                if let Some((s, fret)) = string_fret(i32::from(n.midi)) {
                    // the early-pitch workaround, through the hand: it applies the pitch at its next block
                    hands[s].set_pitch(grid.key_hz(i32::from(n.midi)) as f32, fret as u8);
                }
            }
            Ev::Stop(i) => {
                let Some((s, _)) = string_fret(i32::from(line.notes[i].midi)) else { continue };
                if current[s] == Some(i) {
                    hands[s].note_off();
                    chain.note_off(s, 0.3);
                    chain.damp(s, 1.0);
                }
            }
            Ev::Off(i) => {
                let Some((s, _)) = string_fret(i32::from(line.notes[i].midi)) else { continue };
                if current[s] == Some(i) {
                    hands[s].note_off();
                    chain.note_off(s, 0.3);
                    if line.notes[i].art == Art::Slap || tech == Tech::Pick {
                        // the slap and the pick have no finger release of their own: the hand rests on the string
                        chain.damp(s, 1.0);
                    }
                    current[s] = None;
                }
            }
        }
    }
    if pos < total {
        render_blocks(&mut chain, &mut hands, &mut out[pos..total]);
    }
    out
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
        notes: vec![Note { midi, beat: 0.0, len: len_s, vel, art: Art::Fingerstyle }],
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

/// 5 ms sliding RMS envelope
fn envelope(x: &[f32], rate: f64) -> Vec<f64> {
    let w = ((0.005 * rate) as usize).max(1);
    let mut cum = vec![0.0f64; x.len() + 1];
    for (i, v) in x.iter().enumerate() {
        cum[i + 1] = cum[i] + f64::from(*v) * f64::from(*v);
    }
    (0..x.len()).map(|i| ((cum[(i + w).min(x.len())] - cum[i]) / w as f64).sqrt()).collect()
}

/// The attack of a note: (onset sample, 10-90 % rise time in ms of the 5 ms RMS envelope, high-frequency attack level
/// in dB). The onset is the first sample where the envelope reaches 2 % of its maximum within the first 0.6 s; the
/// rise is measured against the envelope's maximum within 0.4 s after the onset. The high-frequency level is the
/// energy of 1 to 10 kHz in the 50 ms after the onset (Hann window, 20 Hz bins) over the energy of a window of
/// the same length and shape at 0.2 s after the onset (the sustained note: equal loudness, mostly the fundamental).
fn attack(x: &[f32], rate: f64) -> Option<(usize, f64, f64)> {
    let env = envelope(x, rate);
    let head = ((0.6 * rate) as usize).min(env.len());
    let emax = env[..head].iter().copied().fold(0.0, f64::max);
    if emax <= 0.0 {
        return None;
    }
    let onset = env[..head].iter().position(|&e| e >= 0.02 * emax)?;
    let stop = (onset + (0.4 * rate) as usize).min(env.len());
    let (pk_at, pk) = env[onset..stop].iter().enumerate().fold((0, 0.0), |m, (i, &e)| if e > m.1 { (i, e) } else { m });
    let pk_at = pk_at + onset;
    let t10 = (onset..=pk_at).find(|&i| env[i] >= 0.1 * pk)?;
    let t90 = (t10..=pk_at).find(|&i| env[i] >= 0.9 * pk)?;
    let rise_ms = (t90 - t10) as f64 / rate * 1000.0;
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
    Some((onset, rise_ms, 10.0 * (hf / sus).log10()))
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

/// rise (ms), 1-10 kHz level (dB), partial brightness (dB) of a note on string `s`, fret `fret`
fn note_metrics(x: &[f32], rate: f64, s: usize, fret: i32) -> Option<(f64, f64, f64)> {
    let (onset, rise, hf) = attack(x, rate)?;
    let nominal = f64::from(open_hz(s)) * 2f64.powf(f64::from(fret) / 12.0);
    Some((rise, hf, brightness(x, rate, onset, nominal, f64::from(B[s]))?))
}

fn measure(idmt: &Path) {
    println!("Attack of rendered notes and of IDMT-SMT-Bass recordings, E1 and A1 strings, frets 0 to 12");
    println!("rise = 10-90 % of the 5 ms RMS envelope (ms); HF = 1-10 kHz energy of the first 50 ms re the sustained note (dB,");
    println!("noise-limited in the recordings); bright = partials 8-20 minus partials 1-3, 30-230 ms after the onset (dB)");
    // per technique: [(rise, hf, bright)] of the renders (velocity 0.7) and a keyed map of the recordings
    let mut rendered: [Vec<(f64, f64, f64)>; 2] = [Vec::new(), Vec::new()];
    for (ti, tech) in [Tech::Finger, Tech::Pick].into_iter().enumerate() {
        for s in 0..2 {
            FORCE_STRING.with(|f| f.set(Some(s)));
            for fret in 0..=12 {
                let x = one_note(tech, (OPEN[s] + fret) as u8, 0.7, 2.0);
                if let Some(m) = note_metrics(&x, f64::from(RATE), s, fret) {
                    rendered[ti].push(m);
                }
            }
        }
    }
    FORCE_STRING.with(|f| f.set(None));
    let mut recorded: std::collections::BTreeMap<String, [Option<(f64, f64, f64)>; 2]> = Default::default();
    for (ti, dir) in ["FS", "PK"].iter().enumerate() {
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
            if part.len() != 8 || !(1..=2).contains(&snum) {
                continue;
            }
            let Some((x, rate)) = read_wav_mono(&f) else { continue };
            if let Some(m) = note_metrics(&x, rate, snum - 1, fret) {
                recorded.entry(format!("{}_{}_{}_{}", part[1], part[3], snum, fret)).or_default()[ti] = Some(m);
            }
        }
    }
    let show = |label: &str, v: &[(f64, f64, f64)]| {
        let col = |f: fn(&(f64, f64, f64)) -> f64| quartiles(&mut v.iter().map(f).collect::<Vec<_>>());
        let (r, h, b) = (col(|m| m.0), col(|m| m.1), col(|m| m.2));
        println!(
            "  {label:<18} n={:<3} rise {:5.1} [{:.1}, {:.1}] ms   HF {:6.1} [{:.1}, {:.1}] dB   bright {:6.1} [{:.1}, {:.1}] dB",
            v.len(), r.0, r.1, r.2, h.0, h.1, h.2, b.0, b.1, b.2
        );
    };
    println!("\nrendered, velocity 0.7:");
    show("finger", &rendered[0]);
    show("pick", &rendered[1]);
    println!("IDMT recordings:");
    let fs: Vec<_> = recorded.values().filter_map(|p| p[0]).collect();
    let pk: Vec<_> = recorded.values().filter_map(|p| p[1]).collect();
    show("fingerstyle", &fs);
    show("picked", &pk);
    let mut d: Vec<f64> = recorded.values().filter_map(|p| Some(p[0]?.2 - p[1]?.2)).collect();
    let darker = d.iter().filter(|&&x| x < 0.0).count();
    let (m, lo, hi) = quartiles(&mut d);
    println!("  paired (same bass, pickup, string, fret) finger minus pick, bright: {m:+.1} [{lo:+.1}, {hi:+.1}] dB, finger darker in {darker} of {} pairs", d.len());
    let db = |t: usize, k: usize| quartiles(&mut rendered[t].iter().map(|m| [m.0, m.1, m.2][k]).collect::<Vec<_>>()).0;
    println!(
        "rendered finger minus pick: bright {:+.1} dB, HF {:+.1} dB, rise {:+.1} ms",
        db(0, 2) - db(1, 2),
        db(0, 1) - db(1, 1),
        db(0, 0) - db(1, 0)
    );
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
    if args.first().map(String::as_str) == Some("--measure") {
        let d = args.get(1).cloned().unwrap_or_else(|| {
            "/Users/castrot1/Desktop/LinuxMusic/refs/datasets/IDMT-SMT-Bass/extracted".into()
        });
        measure(Path::new(&d));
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
    for (file, line, tone, tech) in jobs {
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
    Ok(())
}
