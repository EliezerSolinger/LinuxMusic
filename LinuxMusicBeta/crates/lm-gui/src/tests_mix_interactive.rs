//! A mixing session through the interface, as a person does it (docs/mixagem-auditoria.md, "Sessão interativa").
//!
//! Every action is an in-process simulated event on the real program's window (GPUI's `window.dispatch_event` on a
//! headless window that renders real pixels): clicks, drags, keys, typed text, menus and shortcuts. The document is
//! never written directly; the only reads are the checks of what the user would see. Nothing reaches the screen or
//! the OS input: the window is never shown.
//!
//! Run with: `cargo test -p lm-gui --lib tests_mix_interactive -- --ignored --nocapture`
//! Output: screenshots in ~/Desktop/ui-checks/mix-interactive/, stems and MIDI in ~/Desktop/mix-audit/, the export at
//! ~/Desktop/mix-audit/mixagem-interativa.wav; the log of findings at `FINDINGS_LOG` (default: scratchpad path below).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{AppContext as _, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};
use lm_port::{CorePort, NodeId, Value};
use lm_session::{FanNoise, LocalPort, Session, SessionConfig};

use crate::actions::keys_for_platform;
use crate::model;
use crate::screens::Screen;
use crate::workspace::{self, Workspace};

/// The screen's folder for the screenshots and the files of this audit
const DESKTOP: &str = "/Users/castrot1/Desktop";
const SHOTS: &str = "/Users/castrot1/Desktop/ui-checks/mix-interactive";
const STEMS: &str = "/Users/castrot1/Desktop/mix-audit/stems/interativa";
const PROJECT_IN: &str = "/Users/castrot1/Desktop/mix-audit";
const EXPORT: &str = "/Users/castrot1/Desktop/mix-audit/mixagem-interativa.wav";
const FINDINGS_LOG: &str = "/private/tmp/claude-501/s/854307269177/scratchpad/mix-interactive-findings.txt";

const WIN_W: f32 = 1440.0;
const WIN_H: f32 = 900.0;

// --- the stems: 24 mono 16-bit files, 16 s, 44.1 kHz, made here (a drum kit, bass, guitars, keys, voices, backing) ---

const RATE: u32 = 44_100;
const SECS: f32 = 16.0;
const BPM: f32 = 112.0;

/// (file name, what it is)
const STEM_NAMES: [&str; 24] = [
    "01-kick-in",
    "02-kick-out",
    "03-snare-top",
    "04-snare-bottom",
    "05-hihat",
    "06-tom-1",
    "07-tom-2",
    "08-floor-tom",
    "09-oh-l",
    "10-oh-r",
    "11-room-l",
    "12-room-r",
    "13-bass-di",
    "14-gtr-l",
    "15-gtr-r",
    "16-gtr-lead",
    "17-keys-l",
    "18-keys-r",
    "19-vocal-lead",
    "20-vocal-double",
    "21-backing-1",
    "22-backing-2",
    "23-backing-3",
    "24-shaker",
];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % 2_000_000) as f32 / 1_000_000.0 - 1.0
    }
}

fn stem_samples(index: usize) -> Vec<f32> {
    let n = (SECS * RATE as f32) as usize;
    let mut out = vec![0.0f32; n];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (index as u64 * 7919 + 1));
    let beat = 60.0 / BPM;
    let t_of = |i: usize| i as f32 / RATE as f32;
    let tau = std::f32::consts::TAU;
    // a hit: an envelope from `start` for `len` seconds, the content by `f(t_since_start)`
    let mut hit = |out: &mut Vec<f32>, start: f32, len: f32, amp: f32, f: &mut dyn FnMut(f32, &mut Rng) -> f32| {
        let s0 = (start * RATE as f32) as usize;
        let s1 = (((start + len) * RATE as f32) as usize).min(n);
        for (k, i) in (s0..s1).enumerate() {
            let t = k as f32 / RATE as f32;
            let env = (-(t) * 6.0 / len).exp() * amp;
            out[i] += f(t, &mut rng) * env;
        }
    };
    match index {
        // kick: a sine that falls from 120 Hz to 50 Hz, on every beat with a skip
        0 | 1 => {
            let mut b = 0;
            while (b as f32) * beat < SECS {
                if b % 4 != 3 || index == 0 {
                    hit(&mut out, b as f32 * beat, 0.35, 0.9, &mut |t, _| (tau * (50.0 * t + 35.0 * (1.0 - (-t * 30.0).exp()) * t)).sin());
                }
                b += 1;
            }
        }
        // snare top and bottom: noise bursts on beats 2 and 4
        2 | 3 => {
            let mut b = 1;
            while (b as f32) * beat < SECS {
                hit(&mut out, b as f32 * beat, 0.22, if index == 2 { 0.6 } else { 0.35 }, &mut |_, r| r.next());
                b += 2;
            }
        }
        // hi-hat: eighth notes, bright noise
        4 => {
            let mut k = 0;
            while (k as f32) * beat / 2.0 < SECS {
                hit(&mut out, k as f32 * beat / 2.0, 0.05, 0.22, &mut |_, r| r.next());
                k += 1;
            }
        }
        // toms: short sines in a fall, on the last beats of each bar
        5..=7 => {
            let base = [180.0f32, 130.0, 90.0][index - 5];
            let mut b = 7;
            while (b as f32) * beat < SECS {
                hit(&mut out, b as f32 * beat, 0.4, 0.7, &mut |t, _| (tau * (base * t + 0.5 * base * (-t * 10.0).exp() * t)).sin());
                b += 8;
            }
        }
        // overheads and rooms: continuous noise, louder at the hits
        8..=11 => {
            let amp = if index < 10 { 0.10 } else { 0.05 };
            for (i, s) in out.iter_mut().enumerate() {
                let t = t_of(i);
                let pulse = (-(t % beat) * 4.0).exp();
                *s += rng.next() * amp * (0.3 + pulse);
            }
        }
        // bass DI: a plucked saw-ish line in A minor
        12 => {
            let notes = [45.0f32, 45.0, 48.0, 43.0];
            let mut b = 0;
            while (b as f32) * beat < SECS {
                let f = notes[(b / 2) % 4];
                hit(&mut out, b as f32 * beat, beat * 0.9, 0.55, &mut |t, _| {
                    let w = 440.0 * 2f32.powf((f - 69.0) / 12.0) / RATE as f32;
                    let mut acc = 0.0;
                    for h in 1..6 {
                        acc += (tau * w * t * h as f32 * RATE as f32 / RATE as f32).sin() / h as f32;
                    }
                    acc * 0.5
                });
                b += 2;
            }
        }
        // guitars: chords of harmonics, every bar, the lead a single line
        13..=15 => {
            let chords = [[57.0f32, 60.0, 64.0], [53.0, 57.0, 60.0], [55.0, 59.0, 62.0], [52.0, 55.0, 59.0]];
            let mut bar = 0;
            while (bar as f32) * beat * 4.0 < SECS {
                let c = chords[bar % 4];
                for &m in &c {
                    let f = 440.0 * 2f32.powf((m - 69.0) / 12.0);
                    let gain = if index == 15 { 0.0 } else { 0.18 };
                    hit(&mut out, bar as f32 * beat * 4.0, beat * 3.8, gain, &mut |t, _| (tau * f * t).sin() + 0.3 * (tau * 2.0 * f * t).sin());
                }
                bar += 1;
            }
            if index == 15 {
                let lead = [69.0f32, 72.0, 76.0, 74.0];
                let mut b = 0;
                while (b as f32) * beat < SECS {
                    let f = 440.0 * 2f32.powf((lead[b % 4] - 69.0) / 12.0);
                    hit(&mut out, b as f32 * beat, beat * 0.9, 0.3, &mut |t, _| (tau * f * t).sin());
                    b += 2;
                }
            }
        }
        // keys: sustained pads, slow attack
        16 | 17 => {
            let chords = [[60.0f32, 64.0, 67.0], [57.0, 60.0, 64.0]];
            let mut bar = 0;
            while (bar as f32) * beat * 8.0 < SECS {
                for &m in &chords[bar % 2] {
                    let f = 440.0 * 2f32.powf((m - 69.0) / 12.0) * if index == 17 { 1.002 } else { 1.0 };
                    hit(&mut out, bar as f32 * beat * 8.0, beat * 7.8, 0.12, &mut |t, _| (tau * f * t).sin() * (t * 2.0).min(1.0));
                }
                bar += 1;
            }
        }
        // vocals: a melody with vibrato, lead and double
        18 | 19 => {
            let melody = [69.0f32, 71.0, 72.0, 74.0, 72.0, 69.0, 67.0, 69.0];
            let shift = if index == 19 { 0.25 } else { 0.0 };
            for (k, m) in melody.iter().enumerate() {
                let f = 440.0 * 2f32.powf((m - 69.0 + shift) / 12.0);
                let start = k as f32 * beat * 2.0 + 0.5;
                hit(&mut out, start, beat * 1.8, 0.35, &mut |t, _| {
                    let vib = 1.0 + 0.01 * (tau * 5.5 * t).sin();
                    (tau * f * vib * t).sin() + 0.2 * (tau * 2.0 * f * t).sin()
                });
            }
        }
        // backing: long pad notes, three voices
        20..=22 => {
            let root = [48.0f32, 53.0, 57.0][index - 20];
            let mut bar = 0;
            while (bar as f32) * beat * 8.0 < SECS {
                let f = 440.0 * 2f32.powf((root - 69.0) / 12.0);
                hit(&mut out, bar as f32 * beat * 8.0, beat * 7.9, 0.16, &mut |t, _| (tau * f * t).sin() * (t * 1.5).min(1.0));
                bar += 1;
            }
        }
        // shaker: sixteenth notes, soft noise
        _ => {
            let mut k = 0;
            while (k as f32) * beat / 4.0 < SECS {
                hit(&mut out, k as f32 * beat / 4.0, 0.03, 0.10, &mut |_, r| r.next());
                k += 1;
            }
        }
    }
    out
}

fn write_wav(path: &Path, samples: &[f32]) {
    let mut data = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        data.extend(((s.clamp(-1.0, 1.0)) * 32767.0).round().to_le_bytes_i16());
    }
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    std::fs::write(path, out).expect("the WAV is written");
}

trait I16Bytes {
    fn to_le_bytes_i16(self) -> [u8; 2];
}

impl I16Bytes for f32 {
    fn to_le_bytes_i16(self) -> [u8; 2] {
        (self as i16).to_le_bytes()
    }
}

/// The 24 stems, written once: the folder the import reads
fn make_stems() -> PathBuf {
    let dir = PathBuf::from(STEMS);
    std::fs::create_dir_all(&dir).expect("the stems folder");
    for (i, name) in STEM_NAMES.iter().enumerate() {
        let path = dir.join(format!("{name}.wav"));
        if !path.exists() {
            write_wav(&path, &stem_samples(i));
        }
    }
    dir
}

/// A MIDI file: the arrangement's guide (the chords and the melody of the keys), a format 1 file with two tracks
fn make_midi() -> PathBuf {
    use lm_smf::{Event, Smf, Timed, Track};
    let t = |tick, event| Timed { tick, event };
    let mut keys = vec![t(0, Event::TrackName("Teclas guia".into()))];
    let chords = [[60u8, 64, 67], [57, 60, 64], [53, 57, 60], [55, 59, 62]];
    for (bar, c) in chords.iter().enumerate() {
        let on = bar as u64 * 1920;
        for &k in c {
            keys.push(t(on, Event::NoteOn { channel: 0, key: k, velocity: 90 }));
            keys.push(t(on + 1800, Event::NoteOff { channel: 0, key: k, velocity: 0 }));
        }
    }
    let mut melody = vec![t(0, Event::TrackName("Melodia guia".into()))];
    for (k, m) in [69u8, 71, 72, 74, 72, 69, 67, 69].iter().enumerate() {
        let on = k as u64 * 960;
        melody.push(t(on, Event::NoteOn { channel: 0, key: *m, velocity: 100 }));
        melody.push(t(on + 900, Event::NoteOff { channel: 0, key: *m, velocity: 0 }));
    }
    let bytes = lm_smf::write(&Smf {
        format: 1,
        ppq: 480,
        tracks: vec![Track { events: keys }, Track { events: melody }],
    });
    let path = PathBuf::from(PROJECT_IN).join("arranjo-guia.mid");
    std::fs::write(&path, bytes).expect("the MIDI file is written");
    path
}


// --- the harness ---------------------------------------------------------------------------------------------------
//
// Pass 1 runs in GPUI's test context (the real program on a real session, the real Apple text system is not needed):
// every action is a simulated event resolved from a debug selector, text goes through the window's input handler
// (`simulate_input`), native dialogs are answered with `simulate_path_prompt_response`, drops are `FileDropEvent`s.
// Each action is also written down as an op line; pass 2 (`the_session_replayed_for_screenshots`) replays the ops on
// the headless renderer, which draws real pixels, and takes the screenshots.

const OPS: &str = "/private/tmp/claude-501/s/854307269177/scratchpad/mix-interactive-ops.txt";

struct Ui<'a> {
    ws: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    /// the app context, to make a context for a second window (the explorers are windows of their own)
    tcx: TestAppContext,
    alt: Option<VisualTestContext>,
    use_alt: bool,
    over: (f32, f32),
    ops: Vec<String>,
    actions: usize,
    step: usize,
    step_start: usize,
    findings: Vec<String>,
}

fn run_for(cx: &mut VisualTestContext, wall: Duration) {
    let end = Instant::now() + wall;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
    }
}

impl<'a> Ui<'a> {
    fn op(&mut self, line: String) {
        self.ops.push(line);
        let _ = std::fs::write(OPS, self.ops.join("\n"));
    }

    fn wait(&mut self, ms: u64) {
        self.op(format!("W\t{ms}"));
        run_for(self.cx, Duration::from_millis(ms));
    }

    fn until(&mut self, what: &str, secs: u64, mut f: impl FnMut(&mut Self) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(secs);
        while !f(self) {
            if Instant::now() > end {
                self.note("alto", &format!("timeout waiting for: {what}"));
                return false;
            }
            run_for(self.cx, Duration::from_millis(30));
        }
        // the replay waits as long
        true
    }

    fn c(&mut self) -> &mut VisualTestContext {
        if self.use_alt { self.alt.as_mut().expect("the second window") } else { &mut *self.cx }
    }

    /// Follows the focus to a second window (the explorer) or back to the main one
    fn to_window(&mut self, second: bool) {
        self.op(format!("WIN\t{}", second as u8));
        if second {
            let h = self.cx.update(|_, app| crate::screens::effect_picker::current(app)).map(|(_, h)| h);
            match h {
                Some(h) => {
                    self.alt = Some(VisualTestContext::from_window(h, &self.tcx));
                    self.use_alt = true;
                }
                None => self.note("alto", "a janela do explorador não abriu"),
            }
        } else {
            self.use_alt = false;
            self.alt = None;
        }
    }

    fn at(&mut self, sel: &str) -> Option<gpui::Point<gpui::Pixels>> {
        let s: &'static str = lm_port::intern(sel);
        self.c().debug_bounds(s).map(|b| b.center())
    }

    /// A click at an offset from the top left of an element
    fn click_offset(&mut self, sel: &str, dx: f32, dy: f32) -> bool {
        let s: &'static str = lm_port::intern(sel);
        match self.c().debug_bounds(s) {
            Some(b) => {
                self.click_at(point(b.origin.x + px(dx), b.origin.y + px(dy)));
                true
            }
            None => {
                self.note("alto", &format!("o controle `{sel}` não está na tela"));
                false
            }
        }
    }

    /// A click at an offset from the centre of an element
    fn click_rel(&mut self, sel: &str, dx: f32, dy: f32) -> bool {
        match self.at(sel) {
            Some(p) => {
                self.click_at(point(p.x + px(dx), p.y + px(dy)));
                true
            }
            None => {
                self.note("alto", &format!("o controle `{sel}` não está na tela"));
                false
            }
        }
    }

    fn drawn(&mut self, sel: &str) -> bool {
        self.at(sel).is_some()
    }

    fn pt(p: gpui::Point<gpui::Pixels>) -> (f32, f32) {
        (f32::from(p.x), f32::from(p.y))
    }

    /// A click on the element with this debug selector. Returns false (and notes it) if it is not on screen
    fn click(&mut self, sel: &str) -> bool {
        if !self.use_alt {
            let o = self.over;
            self.reveal(sel, o);
        }
        match self.at(sel) {
            Some(p) => {
                self.click_at(p);
                true
            }
            None => {
                self.note("alto", &format!("the control `{sel}` is not on screen"));
                false
            }
        }
    }

    fn click_at(&mut self, p: gpui::Point<gpui::Pixels>) {
        let (x, y) = Self::pt(p);
        self.op(format!("C\t{x}\t{y}"));
        self.actions += 1;
        self.c().simulate_click(p, Modifiers::none());
        self.c().run_until_parked();
    }

    fn double_click_at(&mut self, p: gpui::Point<gpui::Pixels>) {
        let (x, y) = Self::pt(p);
        self.op(format!("DC\t{x}\t{y}"));
        self.actions += 2;
        self.c().simulate_event(gpui::MouseDownEvent {
            position: p,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: 1,
            first_mouse: false,
        });
        self.c().simulate_mouse_up(p, MouseButton::Left, Modifiers::none());
        self.c().simulate_event(gpui::MouseDownEvent {
            position: p,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: 2,
            first_mouse: false,
        });
        self.c().simulate_mouse_up(p, MouseButton::Left, Modifiers::none());
        self.c().run_until_parked();
    }

    fn right_click_at(&mut self, p: gpui::Point<gpui::Pixels>) {
        let (x, y) = Self::pt(p);
        self.op(format!("R\t{x}\t{y}"));
        self.actions += 1;
        self.c().simulate_event(gpui::MouseDownEvent {
            position: p,
            modifiers: Modifiers::none(),
            button: MouseButton::Right,
            click_count: 1,
            first_mouse: false,
        });
        self.c().simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
        self.c().run_until_parked();
    }

    fn right_click(&mut self, sel: &str) -> bool {
        if !self.use_alt {
            let o = self.over;
            self.reveal(sel, o);
        }
        match self.at(sel) {
            Some(p) => {
                self.right_click_at(p);
                true
            }
            None => {
                self.note("alto", &format!("the control `{sel}` is not on screen"));
                false
            }
        }
    }

    fn drag_at(&mut self, p: gpui::Point<gpui::Pixels>, dx: f32, dy: f32, m: Modifiers) {
        let (x, y) = Self::pt(p);
        self.op(format!("D\t{x}\t{y}\t{dx}\t{dy}\t{}", m.shift as u8 | (m.alt as u8) << 1 | (m.platform as u8) << 2));
        self.actions += 1;
        self.c().simulate_mouse_move(p, None, m);
        self.c().simulate_mouse_down(p, MouseButton::Left, m);
        for k in 1..=10 {
            let f = k as f32 / 10.0;
            self.c().simulate_mouse_move(point(p.x + px(dx * f), p.y + px(dy * f)), MouseButton::Left, m);
        }
        self.c().simulate_mouse_up(point(p.x + px(dx), p.y + px(dy)), MouseButton::Left, m);
        self.c().run_until_parked();
    }

    fn drag(&mut self, sel: &str, dx: f32, dy: f32) -> bool {
        if !self.use_alt {
            let o = self.over;
            self.reveal(sel, o);
        }
        match self.at(sel) {
            Some(p) => {
                self.drag_at(p, dx, dy, Modifiers::none());
                true
            }
            None => {
                self.note("alto", &format!("the control `{sel}` is not on screen"));
                false
            }
        }
    }

    fn key(&mut self, keys: &str) {
        self.op(format!("K\t{keys}"));
        self.actions += 1;
        self.c().simulate_keystrokes(&keys_for_platform(keys));
        self.c().run_until_parked();
    }

    /// Typed text goes to the focused field through the window's input handler (as the IME delivers it)
    fn type_text(&mut self, text: &str) {
        self.op(format!("T\t{text}"));
        self.actions += text.chars().count();
        self.c().simulate_input(text);
        self.c().run_until_parked();
    }

    /// A click on a field, select all, typed text (the way a person replaces a field's content)
    fn fill(&mut self, sel: &str, text: &str) -> bool {
        if !self.click(sel) {
            return false;
        }
        self.key("secondary-a");
        self.type_text(text);
        true
    }

    fn drop_files(&mut self, files: &[PathBuf], at: gpui::Point<gpui::Pixels>) {
        let (x, y) = Self::pt(at);
        let list: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
        self.op(format!("F\t{x}\t{y}\t{}", list.join("\t")));
        self.actions += 1;
        // the pointer arrives over the window before the files enter (the OS sends moves first; without it the
        // first drop after a native dialog is lost on the test platform)
        self.c().simulate_mouse_move(at, None, Modifiers::none());
        self.c().simulate_event(gpui::FileDropEvent::Entered {
            position: at,
            paths: gpui::ExternalPaths(files.to_vec().into()),
        });
        self.c().simulate_event(gpui::FileDropEvent::Submit { position: at });
        self.c().run_until_parked();
    }

    fn shot(&mut self, name: &str) {
        self.op(format!("S\t{name}"));
    }

    /// The mouse wheel over a point
    fn scroll(&mut self, at: (f32, f32), dx: f32, dy: f32) {
        self.op(format!("SW\t{}\t{}\t{dx}\t{dy}", at.0, at.1));
        self.actions += 1;
        self.c().simulate_event(gpui::ScrollEvent {
            position: point(px(at.0), px(at.1)),
            delta: gpui::ScrollDelta::Pixels(point(px(dx), px(dy))),
            ..Default::default()
        });
        self.c().run_until_parked();
    }

    /// A mouse wheel (in lines) with Cmd held: the track height of the arrangement
    fn wheel_cmd(&mut self, at: (f32, f32), lines: f32) {
        self.op(format!("SWL\t{}\t{}\t{lines}", at.0, at.1));
        self.actions += 1;
        self.c().simulate_event(gpui::ScrollEvent {
            position: point(px(at.0), px(at.1)),
            delta: gpui::ScrollDelta::Lines(point(0.0, lines)),
            modifiers: Modifiers { platform: true, ..Modifiers::none() },
            ..Default::default()
        });
        self.c().run_until_parked();
    }

    /// Scrolls (the wheel over `over`) until the control is inside the visible area; false if it never gets there
    fn reveal(&mut self, sel: &str, over: (f32, f32)) -> bool {
        let popup = ["track-menu", "menu-", "swatch", "ep-", "br-menu", "confirm", "knob-menu", "np-", "create", "start-export"]
            .iter()
            .any(|p| sel.starts_with(p))
            || ["play", "stop", "automation-mode", "rec", "loop", "tempo", "metro", "lcd", "preroll", "countin", "punch"].contains(&sel);
        if popup && self.at(sel).is_some() {
            return true;
        }
        for k in 0..120 {
            let Some(p) = self.at(sel) else {
                if popup || k > 8 {
                    return false;
                }
                // not drawn: rows far from the view are not built; go down a page, then up from the top
                if k < 60 {
                    self.scroll(over, 0.0, -260.0);
                } else {
                    self.scroll(over, 0.0, 260.0);
                }
                continue;
            };
            let (x, y) = Self::pt(p);
            let dy = if y > 893.0 { -(y - 500.0).min(260.0) } else if y < 140.0 { (500.0 - y).min(260.0) } else { 0.0 };
            let dx = if x > 1440.0 { -(x - 700.0).min(500.0) } else if x < 0.0 { (700.0 - x).min(500.0) } else { 0.0 };
            if dx == 0.0 && dy == 0.0 {
                return true;
            }
            let before = (x, y);
            self.scroll(over, dx, dy);
            if let Some(q) = self.at(sel) {
                if Self::pt(q) == before {
                    self.note("medio", &format!("`{sel}` fica em ({x:.0}, {y:.0}), fora da janela, e a rolagem não chega lá"));
                    return false;
                }
            }
        }
        false
    }

    fn root(&mut self) -> Value {
        let core = self.ws.read_with(self.cx, |ws, _| ws.core.clone());
        core.read_with(self.cx, |c, _| c.port().root().clone())
    }

    fn status(&mut self) -> Value {
        let core = self.ws.read_with(self.cx, |ws, _| ws.core.clone());
        core.read_with(self.cx, |c, _| c.port().status().clone())
    }

    fn begin(&mut self, name: &str) {
        self.step += 1;
        self.step_start = self.actions;
        self.op(format!("# step {} {name}", self.step));
        eprintln!("== step {}: {name}", self.step);
    }

    fn end(&mut self, name: &str, friction: &[&str]) {
        let n = self.actions - self.step_start;
        let pr = self.status().get("project").map(|p| (p.get("name").and_then(Value::as_text).unwrap_or("").to_string(), p.get("untitled").and_then(Value::as_bool)));
        eprintln!("PROJ {name}: {pr:?}");
        self.findings.push(format!("  projeto: {pr:?}"));
        let t = toasts(self);
        if !t.is_empty() {
            self.findings.push(format!("  avisos na tela: {t:?}"));
            eprintln!("TOASTS {t:?}");
        }
        eprintln!("== end {name}: {n} actions");
        self.findings.push(format!("PASSO {} {name}: {n} ações", self.step));
        for f in friction {
            self.findings.push(format!("  fricção: {f}"));
        }
        self.save_log();
    }

    fn note(&mut self, sev: &str, what: &str) {
        let line = format!("  [{sev}] passo {}: {what}", self.step);
        eprintln!("NOTE {line}");
        self.findings.push(line);
    }

    fn save_log(&self) {
        let mut text = format!("ações simuladas no total: {}\n", self.actions);
        for l in &self.findings {
            text.push_str(l);
            text.push('\n');
        }
        let _ = std::fs::write(FINDINGS_LOG, text);
    }
}

fn start_session(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    start_session_with(cx, true)
}

fn start_session_with(cx: &mut TestAppContext, root: bool) -> (Entity<Workspace>, &mut VisualTestContext) {
    let scratch = PathBuf::from("/private/tmp/claude-501/s/854307269177/scratchpad/mix-interactive-start");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let mut config = SessionConfig::headless(scratch.join("untitled")).expect("config");
    config.dummy_source = Some(|| Box::new(FanNoise::default()));
    let session = Session::new(config).expect("a session");
    let port = LocalPort::new(session);
    let prefs = port.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let mut p: Option<Box<dyn CorePort>> = Some(Box::new(port));
    let slot: std::rc::Rc<std::cell::RefCell<Option<Entity<Workspace>>>> = Default::default();
    let s2 = slot.clone();
    // inside gpui-component's Root, as the real window is (the Tab key and the dialogs' focus need it)
    let (_root, vcx) = cx.add_window_view(move |window, cx| {
        let ws = cx.new(|cx| Workspace::new(p.take().unwrap(), window, cx));
        *s2.borrow_mut() = Some(ws.clone());
        gpui_component::Root::new(ws, window, cx)
    });
    let _ = root;
    let ws = slot.borrow_mut().take().unwrap();
    vcx.simulate_resize(size(px(WIN_W), px(WIN_H)));
    vcx.update(|window, _| window.activate_window());
    vcx.run_until_parked();
    (ws, vcx)
}

fn toasts(ui: &mut Ui) -> Vec<String> {
    ui.ws.read_with(ui.cx, |ws, _| ws.toasts.iter().map(|t| t.text.to_string()).collect())
}

#[gpui::test]
#[ignore = "the interactive mixing audit: run with --ignored (writes to the Desktop and the scratchpad)"]
fn a_mix_session_through_the_interface(tcx: &mut TestAppContext) {
    let stems = make_stems();
    let midi = make_midi();
    eprintln!("stems: {}  midi: {}", stems.display(), midi.display());
    let t2 = tcx.clone();
    let (ws, cx) = start_session(tcx);
    let mut ui = Ui { ws, cx, tcx: t2, alt: None, use_alt: false, over: (900.0, 500.0), ops: vec![], actions: 0, step: 0, step_start: 0, findings: vec![] };
    ui.begin("0 abrir o programa");
    ui.wait(300);
    ui.shot("00-abertura");
    ui.end("0 abrir o programa", &[]);

    ui.begin("1 novo projeto");
    ui.key("secondary-n");
    ui.wait(200);
    ui.shot("01-novo-projeto-dialogo");
    // without clicking: is the Name field focused as the dialog opens? select all and type straight away
    ui.key("secondary-a");
    ui.type_text("Mix Audit Interativo");
    ui.wait(100);
    ui.shot("01a-digitado-sem-clicar");
    // Tab goes to the place field
    ui.key("tab");
    ui.key("secondary-a");
    ui.type_text(PROJECT_IN);
    ui.click("np-rate-0");
    ui.shot("01b-novo-projeto-preenchido");
    ui.click("create");
    ui.until("the new project", 10, |u| {
        let s = u.status();
        s.get("project").and_then(|p| p.get("name")).and_then(Value::as_text) == Some("Mix Audit Interativo")
    });
    ui.wait(300);
    ui.shot("02-projeto-criado");
    let st = ui.status();
    eprintln!("project: {:?}", st.get("project"));
    ui.end("1 novo projeto", &["o padrão do diálogo é 48 kHz; os stems são 44,1 kHz (escolhido por clique em 44,1 kHz)"]);

    // 2. import: two stems by the import command (Cmd-I) and the system's dialog, one file per dialog
    ui.begin("2 importar stems pelo diálogo (2)");
    for k in 0..2 {
        ui.key("secondary-i");
        ui.wait(100);
        if ui.cx.did_prompt_for_paths() {
            let f = stems.join(format!("{}.wav", STEM_NAMES[k]));
            let g = f.clone();
            ui.cx.simulate_path_prompt_response(move |_| Some(vec![g.clone()]));
            ui.op(format!("N\t{}", f.display()));
        } else {
            ui.note("alto", "Cmd-I não abriu o diálogo de importação do sistema");
        }
        ui.until("the track", 30, |u| model::tracks(&u.root()).len() > k);
    }
    ui.wait(300);
    ui.shot("03-import-dialogo");
    ui.end("2 importar stems pelo diálogo", &[]);

    // 3. the other 22 by drag and drop onto the arrangement (one file per drop: the order of the tracks is then the
    // order of the files; several files in one drop come in the order the imports finish, which varies between runs)
    ui.begin("3 importar stems por arrastar e soltar (22)");
    let r = ui.cx.debug_bounds("ruler").expect("ruler");
    let at = point(r.origin.x + px(200.), r.origin.y + px(300.));
    for k in 2..24 {
        let f = stems.join(format!("{}.wav", STEM_NAMES[k]));
        ui.drop_files(&[f], at);
        ui.until("the track", 30, |u| model::tracks(&u.root()).len() > k);
        if k == 12 {
            ui.shot("04-import-arrastar-meio");
        }
    }
    ui.wait(500);
    let tr = model::tracks(&ui.root());
    eprintln!("tracks after drops: {} {:?}", tr.len(), tr.iter().map(|t| t.name.to_string()).collect::<Vec<_>>());
    ui.end("3 importar stems por arrastar e soltar", &["vários arquivos soltos de uma vez entram na ordem em que terminam de importar: em 5 execuções seguidas a ordem das faixas foi diferente a cada vez"]);

    // 4. the guide MIDI by the import command
    ui.begin("4 importar MIDI guia");
    ui.key("secondary-i");
    ui.wait(100);
    if ui.cx.did_prompt_for_paths() {
        let f = midi.clone();
        ui.cx.simulate_path_prompt_response(move |_| Some(vec![f.clone()]));
        ui.op(format!("N\t{}", midi.display()));
    }
    ui.until("MIDI tracks", 20, |u| model::tracks(&u.root()).len() >= 26);
    ui.wait(300);
    let tr = model::tracks(&ui.root());
    eprintln!("tracks after midi: {} {:?}", tr.len(), tr.iter().skip(24).map(|t| t.name.to_string()).collect::<Vec<_>>());
    ui.shot("05-import-midi");
    ui.end("4 importar MIDI guia", &[]);

    // helpers of the session
    let names = |ui: &mut Ui| -> Vec<String> { model::tracks(&ui.root()).iter().map(|t| t.name.to_string()).collect() };
    let track_index = |ui: &mut Ui, name: &str| -> Option<usize> { model::tracks(&ui.root()).iter().position(|t| &*t.name == name) };
    let nm = names(&mut ui);
    ui.note("info", &format!("faixas depois das importações: {nm:?}"));

    // 5. rename and colour tracks through the header
    ui.begin("5 nomear e colorir faixas");
    for (old, new) in [("01-kick-in", "Bumbo In"), ("03-snare-top", "Caixa Cima"), ("13-bass-di", "Baixo DI"), ("19-vocal-lead", "Voz Principal")] {
        if let Some(i) = track_index(&mut ui, old) {
            if ui.reveal(&format!("tname-{i}"), (900.0, 500.0)) {
                let p = ui.at(&format!("tname-{i}")).unwrap();
                ui.double_click_at(p);
                ui.key("secondary-a");
                ui.type_text(new);
                ui.key("enter");
            } else {
                ui.note("medio", &format!("o nome da faixa {old} (linha {i}) não aparece mesmo rolando"));
            }
        } else {
            ui.note("alto", &format!("faixa {old} não encontrada"));
        }
    }
    let after = names(&mut ui);
    ui.note("info", &format!("nomes depois de renomear: {:?}", &after[..after.len().min(26)]));
    // a colour by the header's menu: Random colour (row 19) on the vocal; the palette on the kick
    for (name, via_palette) in [("Caixa Cima", false), ("Bumbo In", true)] {
        if let Some(i) = track_index(&mut ui, name) {
            if ui.reveal(&format!("tname-{i}"), (900.0, 500.0)) {
                let p = ui.at(&format!("tname-{i}")).unwrap();
                ui.right_click_at(p);
                if via_palette {
                    ui.click("track-menu-17");
                    ui.shot("07-paleta-de-cores");
                    if !ui.click("swatch-9") {
                        ui.note("medio", "a paleta de cores não tem a amostra swatch-9");
                    }
                } else {
                    ui.click("track-menu-19");
                }
            }
        }
    }
    let cols: Vec<(String, Option<u32>)> = model::tracks(&ui.root()).iter().filter(|t| t.color.is_some()).map(|t| (t.name.to_string(), t.color)).collect();
    ui.note("info", &format!("faixas com cor: {cols:?}"));
    ui.scroll((900.0, 500.0), 0.0, 5000.0);
    ui.shot("08-cores");
    ui.end("5 nomear e colorir faixas", &[]);

    // 6. a folder for the drums: "+ Pasta", then it is dragged up by its grip and the drum tracks enter it from their menus
    ui.begin("6 pasta Bateria");
    // the "+ Pasta" button lives under the last track and is out of reach once the list is longer than the window
    // (the scroll stops at the last track): the track height is shrunk with Cmd + wheel, as a REAPER user does
    ui.scroll((900.0, 500.0), 0.0, -6000.0);
    let ok = ui.at("add-folder-track").map(|p| Ui::pt(p).1 < 880.0).unwrap_or(false);
    let posn = ui.at("add-folder-track").map(Ui::pt);
    ui.note(if ok { "info" } else { "alto" }, &format!("'+ Pasta' alcançável com 26 faixas na altura padrão: {ok} (posição {posn:?})"));
    ui.shot("09a-fim-da-lista");
    ui.wheel_cmd((900.0, 500.0), -10.0);
    ui.wait(100);
    ui.scroll((900.0, 500.0), 0.0, 6000.0);
    ui.shot("09b-faixas-baixas");
    let n0 = model::tracks(&ui.root()).len();
    ui.click("add-folder-track");
    ui.wait(300);
    let tr = model::tracks(&ui.root());
    ui.note("info", &format!("faixas {n0} -> {} depois de + Pasta", tr.len()));
    if tr.len() > n0 {
        ui.shot("09-pasta-criada");
        // give it a name
        let fi = tr.iter().position(|t| t.folder).unwrap();
        if ui.reveal(&format!("tname-{fi}"), (900.0, 500.0)) {
            let p = ui.at(&format!("tname-{fi}")).unwrap();
            ui.double_click_at(p);
            ui.key("secondary-a");
            ui.type_text("Bateria");
            ui.key("enter");
        }
        // up to the top: the grip is dragged to the first visible row, as many times as it takes
        for round in 0..12 {
            let tr = model::tracks(&ui.root());
            let fi = tr.iter().position(|t| t.folder).unwrap();
            if fi == 0 {
                break;
            }
            if !ui.reveal(&format!("grip-{fi}"), (900.0, 500.0)) {
                ui.note("medio", "a alça da pasta não aparece");
                break;
            }
            let p = ui.at(&format!("grip-{fi}")).unwrap();
            let (_, y) = Ui::pt(p);
            let first = ui.at("tname-0").map(|q| Ui::pt(q).1).unwrap_or(160.0);
            ui.drag_at(p, 0.0, first - 8.0 - y, Modifiers::none());
            let fi2 = model::tracks(&ui.root()).iter().position(|t| t.folder).unwrap();
            eprintln!("folder row {fi} -> {fi2} (round {round})");
            if fi2 == fi {
                ui.note("medio", "arrastar a alça da pasta não a moveu");
                break;
            }
            // back to where the folder is
            ui.scroll((900.0, 500.0), 0.0, 200.0);
        }
        ui.scroll((900.0, 500.0), 0.0, 6000.0);
        ui.shot("10-pasta-no-topo");
        // the first 12 tracks enter it
        for k in 1..=8 {
            let tr = model::tracks(&ui.root());
            let Some(fi) = tr.iter().position(|t| t.folder) else { break };
            let target = fi + k;
            if target >= tr.len() {
                break;
            }
            if tr[target].parent.is_some() {
                continue;
            }
            if ui.reveal(&format!("tname-{target}"), (900.0, 500.0)) {
                let p = ui.at(&format!("tname-{target}")).unwrap();
                ui.right_click_at(p);
                if !ui.click("track-menu-14") {
                    ui.note("medio", "'Entrar na pasta de cima' não está no menu");
                }
            }
        }
        let tr = model::tracks(&ui.root());
        let inside = tr.iter().filter(|t| t.parent.is_some()).count();
        ui.note("info", &format!("faixas dentro da pasta: {inside}"));
        ui.scroll((900.0, 500.0), 0.0, 6000.0);
        ui.shot("11-pasta-com-bateria");
    }
    ui.end("6 pasta Bateria", &[]);

    // 7. two instrument tracks through the instrument explorer (a window of its own)
    ui.begin("7 faixas de instrumento pelo explorador");
    for (query, label) in [("Baixo", "Baixo LM"), ("Zyn", "ZynAddSubFX")] {
        let n0 = model::tracks(&ui.root()).len();
        ui.click("add-instrument-track");
        ui.wait(300);
        ui.to_window(true);
        ui.wait(200);
        ui.shot(&format!("12-explorador-{}", label.replace(' ', "-")));
        ui.click("ep-search");
        ui.type_text(query);
        ui.wait(200);
        let ids: Vec<String> = ui
            .cx
            .update(|_, app| crate::screens::effect_picker::current(app))
            .map(|(v, _)| v.read_with(ui.cx, |p, _| p.shown_ids()))
            .unwrap_or_default();
        ui.note("info", &format!("explorador: busca '{query}' mostra {ids:?}"));
        ui.shot(&format!("13-busca-{}", label.replace(' ', "-")));
        if let Some(id) = ids.first() {
            ui.click(&format!("ep-card-{id}"));
            ui.shot(&format!("14-cartao-{}", label.replace(' ', "-")));
            ui.click("ep-add");
        } else {
            ui.note("alto", &format!("o explorador não achou '{label}'"));
        }
        ui.wait(500);
        ui.to_window(false);
        let n1 = model::tracks(&ui.root()).len();
        ui.note("info", &format!("faixas {n0} -> {n1} depois de adicionar {label}"));
    }
    ui.shot("15-faixas-de-instrumento");
    ui.end("7 faixas de instrumento", &[]);

    // 8. the mixer page
    ui.begin("8 mixer: reconhecer");
    ui.key("secondary-2");
    ui.over = (400.0, 500.0);
    ui.wait(500);
    ui.shot("16-mixer");
    let chans = model::channels(&ui.root());
    let lines: Vec<String> = chans.iter().map(|c| format!("{}:{:?}:{}", c.id.number, c.kind, c.name)).collect();
    ui.note("info", &format!("canais: {lines:?}"));
    ui.end("8 mixer: reconhecer", &[]);

    ui.end("8 mixer: reconhecer", &["as 24 faixas de áudio importadas e as 2 de instrumento não têm canal na mesa: só as 2 faixas MIDI importadas e os 4 retornos aparecem; para mixar uma faixa é preciso criar o canal (Shift+Insert) e roteá-la na tela de Roteamento"]);

    // 9. channels for four tracks: Shift+Insert, rename, then the Routing screen
    ui.begin("9 canais e roteamento");
    let wanted = [("Bumbo In", "Bumbo"), ("Caixa Cima", "Caixa"), ("Baixo DI", "Baixo"), ("Voz Principal", "Voz")];
    let mut made: Vec<(String, NodeId)> = Vec::new();
    // the desk's shortcuts work once the page has the focus: a click on a strip's name gives it
    let first = model::channels(&ui.root()).iter().find(|c| c.kind == crate::model::ChannelKind::Normal).map(|c| c.id.number).unwrap_or(0);
    ui.click(&format!("name-{first}"));
    for (_, ch_name) in wanted {
        let before: Vec<NodeId> = model::channels(&ui.root()).iter().map(|c| c.id).collect();
        let focus = made.last().map(|(_, c): &(String, NodeId)| c.number).unwrap_or(first);
        ui.click(&format!("name-{focus}"));
        ui.key("shift-insert");
        ui.wait(200);
        let all = model::channels(&ui.root());
        let Some(c) = all.iter().find(|c| !before.contains(&c.id)) else {
            ui.note("alto", "Shift+Insert não criou um canal");
            continue;
        };
        let id = c.id;
        ui.click(&format!("name-{}", id.number));
        ui.key("f2");
        ui.key("secondary-a");
        ui.type_text(ch_name);
        ui.key("enter");
        made.push((ch_name.to_string(), id));
    }
    ui.shot("17-canais-criados");
    let lines: Vec<String> = model::channels(&ui.root()).iter().map(|c| format!("{}:{:?}:{}", c.id.number, c.kind, c.name)).collect();
    ui.note("info", &format!("canais agora: {lines:?}"));
    // the Routing screen: the mixer page's first tool
    ui.click_at(point(px(1133.), px(66.)));
    ui.over = (720.0, 450.0);
    ui.wait(300);
    ui.shot("18-roteamento");
    for ((track_name, _), (_, ch)) in wanted.iter().zip(made.iter()) {
        let tr = model::tracks(&ui.root());
        let Some(t) = tr.iter().find(|t| &*t.name == *track_name) else {
            ui.note("alto", &format!("faixa {track_name} não achada"));
            continue;
        };
        let oid = t.outputs[0].id;
        if ui.click(&format!("route-{}", oid.number)) {
            if *track_name == "Baixo DI" {
                ui.shot("19a-roteamento-baixo");
            }
            if !ui.click(&format!("pick-{}-{}", oid.number, ch.number)) {
                ui.note("alto", &format!("o canal não aparece na lista da saída de {track_name}"));
            }
        } else {
            ui.note("alto", &format!("a linha de roteamento de {track_name} não está na tela (a lista rola?)"));
        }
    }
    ui.shot("19-roteamento-feito");
    let tr = model::tracks(&ui.root());
    let routed: Vec<String> = tr.iter().filter(|t| made.iter().any(|(_, c)| t.outputs.first().map(|o| o.to) == Some(*c))).map(|t| t.name.to_string()).collect();
    ui.note("info", &format!("faixas roteadas a canais novos: {routed:?}"));
    ui.key("escape");
    ui.over = (400.0, 500.0);
    ui.wait(200);
    ui.end("9 canais e roteamento", &["não existe ação 'criar canais para todas as faixas': cada faixa pede Shift+Insert, nome (F2) e 2 cliques no Roteamento (cerca de 7 ações por faixa; 26 faixas seriam ~180 ações)"]);

    // helpers for the mix
    fn chan(ui: &mut Ui, name: &str) -> Option<crate::model::ChannelView> {
        model::channels(&ui.root()).into_iter().find(|c| &*c.name == name)
    }
    fn rv(c: &crate::model::ChannelView, path: &[&str]) -> Option<f64> {
        model::at(&c.rack, path).and_then(|v| v.as_real().or_else(|| v.as_int().map(|i| i as f64)))
    }
    fn field(ui: &mut Ui, id: NodeId, key: &str) -> Option<f64> {
        let core = ui.ws.read_with(ui.cx, |ws, _| ws.core.clone());
        core.read_with(ui.cx, |c, _| c.port().find(id).and_then(|n| n.get(key).and_then(|v| v.as_real().or_else(|| v.as_int().map(|i| i as f64)))))
    }
    fn knob(ui: &mut Ui, name: &str, sec: &str, key: &str, dy: f32) {
        let Some(c) = chan(ui, name) else {
            ui.note("alto", &format!("canal {name} não existe"));
            return;
        };
        let before = if sec.is_empty() { field(ui, c.id, key) } else { rv(&c, &[sec, key]) };
        let sel = format!("rk-{}-{}-{key}", c.id.number, if sec.is_empty() { "ch" } else { sec });
        if ui.drag(&sel, 0.0, dy) {
            let after = if sec.is_empty() { field(ui, c.id, key) } else { chan(ui, name).and_then(|c2| rv(&c2, &[sec, key])) };
            ui.note("info", &format!("{name}: {sec}.{key} {before:?} -> {after:?} (arrasto de {dy} px)"));
            if before.is_some() && before == after {
                ui.note("medio", &format!("o botão {sec}.{key} de {name} não mudou com o arrasto"));
            }
        }
    }

    // 10. mixer gestures on the new channels
    ui.begin("10 gestos na mesa");
    for (name, extra) in [("Caixa", true), ("Bumbo", false), ("Baixo", false), ("Voz", true)] {
        let Some(c) = chan(&mut ui, name) else { continue };
        if !ui.drawn(&format!("name-{}", c.id.number)) || ui.at(&format!("name-{}", c.id.number)).map(|p| Ui::pt(p).0 < 5.0).unwrap_or(true) {
            // the strip is scrolled out of the window: the arrow keys walk the selection and the desk follows it
            ui.key("left");
            ui.wait(200);
            if ui.at(&format!("name-{}", c.id.number)).map(|p| Ui::pt(p).0 < 5.0).unwrap_or(true) {
                ui.note("medio", &format!("a tira de {name} está fora da janela e as setas não a trazem (a mesa não rola até a seleção)"));
            }
        }
        ui.click(&format!("name-{}", c.id.number));
        ui.wait(200);
        knob(&mut ui, name, "tube", "drive", -30.0);
        knob(&mut ui, name, "filters", "highPass", -25.0);
        knob(&mut ui, name, "eq", "hfGain", -20.0);
        knob(&mut ui, name, "eq", "lmfGain", 15.0);
        knob(&mut ui, name, "dynamics", "compAmount", -25.0);
        knob(&mut ui, name, "dynamics", "compRatio", -20.0);
        knob(&mut ui, name, "", "pan", if name == "Caixa" { -15.0 } else { 0.0 });
        if extra {
            knob(&mut ui, name, "eq", "hmfGain", -15.0);
            knob(&mut ui, name, "filters", "lowPass", 15.0);
        }
        let c0 = chan(&mut ui, name).unwrap();
        if ui.drag(&format!("fader-{}", c0.id.number), 0.0, if name == "Baixo" { 18.0 } else { -12.0 }) {
            let c1 = chan(&mut ui, name).unwrap();
            ui.note("info", &format!("{name}: fader {:.1} dB -> {:.1} dB", crate::view::gain_to_db(c0.volume), crate::view::gain_to_db(c1.volume)));
        }
        if name == "Caixa" {
            ui.shot("20-mesa-caixa");
        }
    }
    ui.shot("21-mesa-depois-dos-gestos");
    ui.end("10 gestos na mesa", &[]);

    // 11. solo and mute, the way a person tries them
    ui.begin("11 solo e mudo");
    if let Some(c) = chan(&mut ui, "Voz") {
        let n = c.id.number;
        ui.click(&format!("solo-{n}"));
        let a = chan(&mut ui, "Voz").map(|c| (c.solo, c.mute));
        ui.shot("22-solo-voz");
        ui.click(&format!("solo-{n}"));
        ui.click(&format!("mute-{n}"));
        let b = chan(&mut ui, "Voz").map(|c| (c.solo, c.mute));
        ui.click(&format!("mute-{n}"));
        let c2 = chan(&mut ui, "Voz").map(|c| (c.solo, c.mute));
        ui.note("info", &format!("Voz (solo, mudo): após solo {a:?}, após mudo {b:?}, após desligar {c2:?}"));
    }
    ui.end("11 solo e mudo", &[]);

    // 12. sends to the returns: the FX knobs of the strip
    ui.begin("12 envios para os retornos");
    for (name, fx, dy) in [("Voz", 1, -25.0), ("Caixa", 1, -15.0), ("Voz", 2, -12.0)] {
        if let Some(c) = chan(&mut ui, name) {
            ui.click(&format!("name-{}", c.id.number));
            let key = format!("fx{fx}");
            let before = (field(&mut ui, c.id, &key), c.sends.len());
            ui.drag(&format!("fx-{}-{fx}", c.id.number), 0.0, dy);
            let c2 = chan(&mut ui, name).unwrap();
            let after = field(&mut ui, c2.id, &key);
            ui.note("info", &format!("{name}: botão FX {fx}: campo {key} {:?} -> {:?} (lista de envios {} -> {})", before.0, after, before.1, c2.sends.len()));
        }
    }
    ui.shot("23-envios");
    ui.end("12 envios para os retornos", &[]);

    // 13. inserts through the effect explorer: reverb on the return FX 1, Juicy Compressor on the bass, an EQ on the voice
    ui.begin("13 efeitos pelo explorador");
    let add_effect = |ui: &mut Ui, ch_name: &str, query: &str| {
        let Some(c) = chan(ui, ch_name) else { ui.note("alto", &format!("canal {ch_name} não existe")); return };
        let n_before = c.inserts.len();
        ui.click(&format!("name-{}", c.id.number));
        ui.wait(200);
        if !ui.click("ef-add") {
            return;
        }
        ui.wait(300);
        ui.to_window(true);
        ui.wait(200);
        ui.click("ep-search");
        ui.type_text(query);
        ui.wait(200);
        let ids: Vec<String> = ui.cx.update(|_, app| crate::screens::effect_picker::current(app)).map(|(v, _)| v.read_with(ui.cx, |p, _| p.shown_ids())).unwrap_or_default();
        ui.note("info", &format!("explorador de efeitos: '{query}' mostra {:?}", &ids[..ids.len().min(8)]));
        ui.shot(&format!("24-explorador-efeitos-{}", query.replace(' ', "-")));
        if let Some(id) = ids.first() {
            ui.click(&format!("ep-card-{id}"));
            ui.click("ep-add");
        }
        ui.wait(500);
        ui.to_window(false);
        let n_after = chan(ui, ch_name).map(|c| c.inserts.len()).unwrap_or(0);
        ui.note("info", &format!("{ch_name}: inserts {n_before} -> {n_after} ({query})"));
    };
    add_effect(&mut ui, "FX 1", "Reverb");
    add_effect(&mut ui, "Baixo", "Juicy Compressor");
    add_effect(&mut ui, "Voz", "EQ");
    ui.shot("25-efeitos-adicionados");
    ui.end("13 efeitos pelo explorador", &[]);

    // 14. the master chain: EQ, Juicy Compressor, Juicy Limiter (ceiling -1 dBTP)
    ui.begin("14 cadeia do master");
    ui.click_offset("strip-0", 40.0, 12.0);
    ui.wait(200);
    for q in ["EQ", "Juicy Compressor", "Juicy Limiter"] {
        let n_before = chan(&mut ui, "Master").map(|c| c.inserts.len()).unwrap_or(0);
        if !ui.click("ef-add") {
            break;
        }
        ui.wait(300);
        ui.to_window(true);
        ui.wait(200);
        ui.click("ep-search");
        ui.type_text(q);
        ui.wait(200);
        let ids: Vec<String> = ui.cx.update(|_, app| crate::screens::effect_picker::current(app)).map(|(v, _)| v.read_with(ui.cx, |p, _| p.shown_ids())).unwrap_or_default();
        ui.note("info", &format!("explorador (master): '{q}' mostra {:?}", &ids[..ids.len().min(8)]));
        if let Some(id) = ids.first() {
            ui.click(&format!("ep-card-{id}"));
            ui.click("ep-add");
        }
        ui.wait(500);
        ui.to_window(false);
        let n_after = chan(&mut ui, "Master").map(|c| c.inserts.len()).unwrap_or(0);
        ui.note("info", &format!("Master: inserts {n_before} -> {n_after} ({q})"));
    }
    ui.shot("26-master");
    ui.end("14 cadeia do master", &[]);

    // the limiter's ceiling: its tab and the knob's value entry (double click, type, Enter)
    ui.begin("15 limitador: teto -1 dBTP");
    let lim_state = |ui: &mut Ui| -> Option<(Option<f64>, Option<f64>)> {
        let m = chan(ui, "Master")?;
        let ins = m.inserts.iter().find(|p| &*p.plugin == "juicy-limiter")?;
        let g = |k: &str| ins.state.get("params").and_then(|p| p.get(k)).and_then(|v| v.as_real().or_else(|| v.as_int().map(|i| i as f64)));
        Some((g("ceil"), g("truePeak")))
    };
    let st0 = lim_state(&mut ui);
    ui.note("info", &format!("limitador (teto, true peak) antes: {st0:?}"));
    ui.shot("27-master-limitador");
    ui.click("tab-limiter");
    ui.wait(150);
    if let Some(p) = ui.at("ceil") {
        ui.double_click_at(p);
        ui.shot("27a-valor-do-teto");
        // the entry keeps the old text and appends to it (no select-all); typing "-1" here sent the keys to the
        // desk's shortcuts (the master fader moved): the entry is cancelled and the knob is dragged instead
        let m0 = chan(&mut ui, "Master").map(|c| crate::view::gain_to_db(c.volume));
        ui.type_text("-1");
        ui.key("enter");
        ui.wait(200);
        let m1 = chan(&mut ui, "Master").map(|c| crate::view::gain_to_db(c.volume));
        let st1 = lim_state(&mut ui);
        ui.note("info", &format!("digitar '-1' no valor do teto: fader do master {m0:?} -> {m1:?} dB; teto {st1:?}"));
        ui.shot("28-limitador-teto");
        // the entry is still open (Enter and Escape did not reach it): its OK button closes it
        let open_after = ui.drawn("value-entry");
        ui.note("info", &format!("a janela 'Alterar valor' continua aberta depois de Enter: {open_after}"));
        ui.key("escape");
        let open_after_esc = ui.drawn("value-entry");
        ui.note("info", &format!("... e depois de Esc: {open_after_esc}"));
        if open_after_esc {
            ui.click("value-entry-ok");
        }
        // back to 0 dB on the master fader: a double click on it
        if let Some(q) = ui.at("fader-0") {
            ui.double_click_at(q);
        }
        let m2 = chan(&mut ui, "Master").map(|c| crate::view::gain_to_db(c.volume));
        ui.note("info", &format!("fader do master depois do duplo clique: {m2:?} dB"));
        // the knob: 1 px at a time until the ceiling reads -1 dB
        for k in 0..40 {
            let Some(p) = ui.at("ceil") else {
                ui.note("medio", "o botão `ceil` sumiu da tela durante o ajuste");
                break;
            };
            ui.drag_at(p, 0.0, 3.0, Modifiers::none());
            let v = lim_state(&mut ui).and_then(|x| x.0);
            if k < 3 {
                ui.note("info", &format!("teto depois do arrasto {}: {v:?}", k + 1));
            }
            if v.is_some_and(|v| v <= -1.0) {
                ui.note("info", &format!("teto do limitador {v:?} dB depois de {} arrastos", k + 1));
                break;
            }
        }
        ui.shot("28a-limitador-teto-arrastado");
    } else {
        ui.note("alto", "o botão `ceil` do limitador não está na tela do rack do master");
    }
    let st = ui.ws.read_with(ui.cx, |ws, _| ws.core.clone());
    let ins_state = st.read_with(ui.cx, |c, _| model::channels(c.port().root()).into_iter().find(|c| &*c.name == "Master").and_then(|m| m.inserts.iter().find(|p| &*p.plugin == "juicy-limiter").map(|p| format!("{:?}", p.state.get("params").map(|q| q.keys().collect::<Vec<_>>())))));
    ui.note("info", &format!("chaves do estado do limitador: {ins_state:?}"));
    ui.end("15 limitador", &[]);

    // 16. fader automation written by hand: global mode Write, play, move the fader of the voice, stop
    ui.begin("16 automação do fader");
    fn count_points(v: &Value) -> usize {
        let here = v.get("points").map_or(0, |p| p.len());
        here + v.entries().map(|(_, c)| count_points(c)).sum::<usize>() + v.items().map(count_points).sum::<usize>()
    }
    let pts0 = count_points(&ui.root());
    for _ in 0..3 {
        ui.click("automation-mode");
    }
    let mode = model::at(&ui.root(), &["transport", "automationMode"]).and_then(Value::as_text).map(str::to_string);
    ui.note("info", &format!("modo de automação global depois de 3 cliques (Touch): {mode:?}"));
    ui.key("home");
    ui.click("play");
    ui.wait(600);
    let mid = chan(&mut ui, "Master").map(|c| c.id).unwrap();
    let (pos, mpk) = {
        let core = ui.ws.read_with(ui.cx, |ws, _| ws.core.clone());
        core.read_with(ui.cx, |c, _| (format!("{:?}", c.port().telemetry().position), c.port().telemetry().peak(mid)))
    };
    ui.note("info", &format!("transporte tocando: posição {pos}, pico do master {mpk}"));
    if let Some(c) = chan(&mut ui, "Voz") {
        ui.click(&format!("name-{}", c.id.number));
        if let Some(p) = ui.at(&format!("fader-{}", c.id.number)) {
            ui.op(format!("D\t{}\t{}\t0\t60\t0", Ui::pt(p).0, Ui::pt(p).1));
            ui.actions += 1;
            ui.c().simulate_mouse_move(p, None, Modifiers::none());
            ui.c().simulate_mouse_down(p, MouseButton::Left, Modifiers::none());
            for k in 1..=10 {
                let y = if k < 6 { 8.0 * k as f32 } else { 8.0 * (10 - k) as f32 };
                ui.c().simulate_mouse_move(point(p.x, p.y + px(y)), MouseButton::Left, Modifiers::none());
                run_for(ui.cx, Duration::from_millis(250));
            }
            ui.c().simulate_mouse_up(p, MouseButton::Left, Modifiers::none());
            ui.c().run_until_parked();
        }
    }
    ui.wait(300);
    let pos = ui.status().get("project").is_some();
    let _ = pos;
    ui.click("stop");
    ui.wait(300);
    ui.shot("29-automacao-escrita");
    // off the Write mode again (one more click: lanes)
    ui.click("automation-mode");
    let lanes: Vec<(String, usize)> = model::tracks(&ui.root()).iter().filter(|t| !t.automation.is_empty()).map(|t| (t.name.to_string(), t.automation.len())).collect();
    let root_has = format!("{:?}", ui.root().get("mixer").map(|m| m.get("automation").is_some()));
    ui.note("info", &format!("faixas com pistas de automação: {lanes:?}; mixer.automation: {root_has}"));
    let pts1 = count_points(&ui.root());
    ui.note("info", &format!("pontos de automação no documento: {pts0} -> {pts1}"));
    ui.end("16 automação do fader", &[]);

    // 17. export through the export screen to the wanted file
    ui.begin("17 exportar");
    ui.key("secondary-e");
    ui.wait(400);
    ui.shot("30-exportar");
    let _ = std::fs::remove_file(EXPORT);
    // the folder and the name fields: Tab walks the switches first (WAV, FLAC, OGG, MP3, Dither, Loop), then the folder
    // and the name; a click on a field does not focus it (the typed keys became shortcuts)
    for _ in 0..7 {
        ui.key("tab");
    }
    ui.key("secondary-a");
    ui.type_text(PROJECT_IN);
    ui.key("tab");
    ui.key("secondary-a");
    ui.type_text("mixagem-interativa");
    ui.shot("31-exportar-preenchido");
    let se = ui.at("start-export").map(Ui::pt);
    ui.note("info", &format!("botão Exportar em {se:?} (pass 2 viu 887,726)"));
    let fmts: Vec<bool> = ["fmt-wav", "fmt-flac", "fmt-ogg", "fmt-mp3"].iter().map(|s| ui.drawn(s)).collect();
    ui.note("info", &format!("formatos desenhados (wav, flac, ogg, mp3): {fmts:?}"));
    ui.click("start-export");
    ui.until("the export", 120, |u| u.status().get("lastExport").is_some_and(|r| !r.is_null()));
    ui.wait(500);
    ui.shot("32-exportado");
    let rep = ui.status().get("lastExport").cloned();
    ui.note("info", &format!("relatório da exportação: {rep:?}"));
    ui.note("info", &format!("arquivo exportado existe: {}", Path::new(EXPORT).exists()));
    ui.key("escape");
    ui.end("17 exportar", &[]);

    // 18. save, then close (a new project) and reopen from the recent list, and compare
    ui.begin("18 salvar, fechar e reabrir");
    fn summary(ui: &mut Ui) -> String {
        let tr = model::tracks(&ui.root());
        let chs = model::channels(&ui.root());
        let mut v = format!("faixas={} pasta_membros={}", tr.len(), tr.iter().filter(|t| t.parent.is_some()).count());
        for c in &chs {
            if matches!(&*c.name, "Caixa" | "Bumbo" | "Baixo" | "Voz" | "Master" | "FX 1") {
                let lim = c.inserts.iter().find(|p| &*p.plugin == "juicy-limiter").and_then(|p| p.state.get("params").and_then(|q| q.get("ceil")).and_then(|v| v.as_real()));
                v.push_str(&format!(" | {} vol={:.2} ins={} hpf={:?} hf={:?} ceil={:?}", c.name, crate::view::gain_to_db(c.volume), c.inserts.len(), model::at(&c.rack, &["filters", "highPass"]).and_then(|x| x.as_real()), model::at(&c.rack, &["eq", "hfGain"]).and_then(|x| x.as_real()), lim));
            }
        }
        v
    }
    let before = summary(&mut ui);
    let modified = |ui: &mut Ui| -> bool {
        let core = ui.ws.read_with(ui.cx, |ws, _| ws.core.clone());
        core.read_with(ui.cx, |c, _| c.port().modified())
    };
    let m0 = modified(&mut ui);
    let open_screens: Vec<String> = [Screen::Export, Screen::Project, Screen::NewProject].iter().filter(|s| ui.ws.read_with(ui.cx, |ws, _| ws.is_open(**s))).map(|s| format!("{s:?}")).collect();
    ui.note("info", &format!("antes de salvar: alterado={m0}, telas abertas {open_screens:?}"));
    ui.key("secondary-s");
    ui.wait(1500);
    let m1 = modified(&mut ui);
    let t = toasts(&mut ui);
    ui.note("info", &format!("depois de Cmd-S: alterado={m1}, avisos {t:?}"));
    let mod_after_save = ui.root().get("modified").is_some();
    let _ = mod_after_save;
    ui.shot("33-salvo");
    // "close": a new project replaces it
    ui.key("secondary-n");
    ui.wait(300);
    ui.key("secondary-a");
    ui.type_text("Outro Projeto");
    ui.key("tab");
    ui.key("secondary-a");
    ui.type_text(PROJECT_IN);
    ui.click("create");
    ui.until("the other project", 20, |u| u.status().get("project").and_then(|p| p.get("name")).and_then(Value::as_text) == Some("Outro Projeto"));
    ui.wait(400);
    ui.shot("34-outro-projeto");
    ui.key("secondary-o");
    ui.wait(1500);
    if !ui.drawn("recent-0") {
        ui.note("alto", "Cmd-O (Abrir projeto) não fez nada logo depois de criar um projeto (os atalhos só voltam depois de um clique na janela)");
        ui.click_at(point(px(900.), px(700.)));
        ui.key("secondary-o");
        ui.wait(1500);
        let back = ui.drawn("recent-0");
        ui.note("info", &format!("Cmd-O depois de um clique na janela abre a lista de recentes: {back}"));
    }
    ui.shot("35-abrir-recentes");
    // the recent list: the first one is the other project, the next is the mix
    let recent: Vec<String> = ui.status().get("recent").map(|l| l.items().map(|r| r.get("name").and_then(Value::as_text).unwrap_or("").to_string()).collect()).unwrap_or_default();
    ui.note("info", &format!("projetos recentes: {recent:?}"));
    let idx = recent.iter().position(|n| n == "Mix Audit Interativo").unwrap_or(1);
    if ui.drawn(&format!("recent-{idx}")) {
        ui.click(&format!("recent-{idx}"));
        ui.click("open-recent");
    } else {
        ui.note("alto", "a lista de recentes não apareceu; o projeto é reaberto soltando a pasta dele na janela (F-ARR-011)");
        ui.key("escape");
        ui.wait(200);
        let r = ui.cx.debug_bounds("ruler");
        if let Some(r) = r {
            let at = point(r.origin.x + px(200.), r.origin.y + px(100.));
            ui.drop_files(&[PathBuf::from(PROJECT_IN).join("Mix Audit Interativo")], at);
        }
    }
    ui.until("the mix reopened", 60, |u| u.status().get("project").and_then(|p| p.get("name")).and_then(Value::as_text) == Some("Mix Audit Interativo"));
    ui.wait(2500);
    ui.shot("36-reaberto");
    let after = summary(&mut ui);
    ui.note("info", &format!("antes de fechar:  {before}"));
    ui.note("info", &format!("depois de reabrir: {after}"));
    ui.note(if before == after { "info" } else { "alto" }, &format!("o projeto reaberto é igual ao salvo: {}", before == after));
    ui.end("18 salvar, fechar e reabrir", &[]);

    // 19. (c) a 48 kHz project with 44.1 kHz stems: the new-project dialog's default rate, one stem dropped
    ui.begin("19 projeto a 48 kHz com stem de 44,1 kHz");
    let len44 = model::tracks(&ui.root()).iter().find(|t| &*t.name == "Bumbo In").and_then(|t| t.items.first()).map(|i| i.length);
    ui.note("info", &format!("(c) projeto a 44,1 kHz: o clipe do mesmo stem tem {len44:?} ticks"));
    ui.key("escape");
    ui.wait(200);
    ui.key("secondary-n");
    ui.wait(600);
    if !ui.drawn("create") {
        ui.note("alto", "Cmd-N não abriu o diálogo logo depois de reabrir um projeto (os atalhos só voltam depois de um clique na janela)");
        ui.click_at(point(px(900.), px(700.)));
        ui.key("secondary-n");
    }
    ui.until("the new project dialog", 10, |u| u.drawn("create"));
    ui.wait(300);
    ui.key("secondary-a");
    ui.type_text("Teste 48k");
    ui.key("tab");
    ui.key("secondary-a");
    ui.type_text(PROJECT_IN);
    ui.click("create");
    ui.until("the 48k project", 20, |u| u.status().get("project").and_then(|p| p.get("name")).and_then(Value::as_text) == Some("Teste 48k"));
    ui.wait(500);
    ui.over = (900.0, 500.0);
    let r = ui.cx.debug_bounds("ruler").expect("ruler");
    let at = point(r.origin.x + px(200.), r.origin.y + px(100.));
    ui.drop_files(&[stems.join("01-kick-in.wav")], at);
    ui.until("the track", 30, |u| !model::tracks(&u.root()).is_empty());
    ui.wait(800);
    let tr = model::tracks(&ui.root());
    let len = tr.first().and_then(|t| t.items.first()).map(|i| i.length);
    ui.note("info", &format!("(c) projeto 48 kHz: clipe do stem de 16 s (44,1 kHz) tem {len:?} ticks (16 s a 120 bpm = 15360)"));
    fn find_key(v: &Value, key: &str) -> Option<Value> {
        if let Some(x) = v.get(key) {
            return Some(x.clone());
        }
        v.entries().find_map(|(_, c)| find_key(c, key)).or_else(|| v.items().find_map(|c| find_key(c, key)))
    }
    let rate_text = format!("{:?}", find_key(&ui.root(), "sampleRate"));
    ui.note("info", &format!("(c) taxa do projeto: {rate_text}"));
    ui.shot("37-projeto-48k-stem-44k");
    ui.end("19 projeto a 48 kHz com stem de 44,1 kHz", &[]);

    // 20. (b) the keys a person types with no field focused: the raw toasts
    ui.begin("20 teclas soltas viram atalhos (avisos)");
    ui.click_at(point(px(900.), px(600.)));
    let mut seen: Vec<String> = Vec::new();
    for c in "Mix Audit Interativo".chars().filter(|c| *c != ' ') {
        ui.key(&c.to_string().to_lowercase());
        for t in toasts(&mut ui) {
            if !seen.contains(&t) {
                seen.push(t);
            }
        }
    }
    ui.note("info", &format!("(b) avisos vistos ao digitar 'Mix Audit Interativo' sem campo em foco: {seen:?}"));
    ui.shot("38-atalhos-sem-campo");
    // (a) as a person does: Cmd-N, a click on the Name field, then typing "s" (the split shortcut): if the field has
    // no focus the key acts as the shortcut (a toast) instead of entering the field
    ui.key("secondary-n");
    ui.wait(400);
    ui.click_rel("create", -141.0, -149.0);
    ui.key("secondary-a");
    ui.type_text("s");
    ui.wait(150);
    let t = toasts(&mut ui);
    ui.note("info", &format!("(a) após clicar no campo Nome do diálogo Projeto novo e digitar 's': avisos {t:?}"));
    ui.shot("39-click-campo-nome");
    ui.key("escape");
    ui.end("20 teclas soltas", &[]);

    let _ = (DESKTOP, &midi);
    let _ = (DESKTOP, midi, toasts(&mut ui), Screen::Export);
    ui.save_log();
}

// --- pass 2: the same ops replayed on the headless renderer (real pixels), for the screenshots --------------------

#[test]
#[ignore = "pass 2 of the interactive mixing audit: replays the ops of pass 1 on the headless renderer"]
fn the_session_replayed_for_screenshots() {
    use gpui::{
        AppContext, HeadlessAppContext, KeyDownEvent, Keystroke, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
        PlatformInput,
    };
    use gpui_component::Root;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;

    let ops = std::fs::read_to_string(OPS).expect("run pass 1 first");
    let scratch = PathBuf::from("/private/tmp/claude-501/s/854307269177/scratchpad/mix-interactive-replay");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let mut config = SessionConfig::headless(scratch.join("untitled")).expect("config");
    config.dummy_source = Some(|| Box::new(FanNoise::default()));
    let port: Box<dyn CorePort> = Box::new(LocalPort::new(Session::new(config).expect("a session")));
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(gpui_apple::AppleTextSystem::new()),
        Arc::new(()),
        || gpui_platform::current_headless_renderer(),
    );
    let prefs = port.preferences().clone();
    cx.update(|cx| workspace::start(cx, &prefs));
    let slot: Rc<RefCell<Option<Box<dyn CorePort>>>> = Rc::new(RefCell::new(Some(port)));
    let s2 = slot.clone();
    let handle = cx
        .open_window(size(px(WIN_W), px(WIN_H)), move |window, cx| {
            let ws = cx.new(|cx| Workspace::new(s2.borrow_mut().take().unwrap(), window, cx));
            cx.new(|cx| Root::new(ws, window, cx))
        })
        .expect("the window opens");
    let w: gpui::AnyWindowHandle = handle.into();
    cx.run_until_parked();
    cx.update_window(w, |_, win, _| win.activate_window()).ok();
    cx.run_until_parked();

    let tw = std::cell::Cell::new(w);
    let dir = PathBuf::from(SHOTS);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let dispatch = |cx: &mut HeadlessAppContext, e: PlatformInput| {
        cx.update_window(tw.get(), |_, win, cx| {
            win.dispatch_event(e, cx);
        })
        .expect("the window takes the event");
        cx.run_until_parked();
    };
    let wait = |cx: &mut HeadlessAppContext, ms: u64| {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
            cx.advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
        }
    };
    let keystroke = |cx: &mut HeadlessAppContext, k: Keystroke| {
        cx.update_window(tw.get(), |_, win, cx| {
            win.dispatch_keystroke(k, cx);
        })
        .expect("the window takes the key");
        cx.run_until_parked();
    };
    fn ks(s: &str) -> Option<Keystroke> {
        Keystroke::parse(Box::leak(s.to_string().into_boxed_str())).ok()
    }
    let mods = |m: u32| Modifiers { shift: m & 1 != 0, alt: m & 2 != 0, platform: m & 4 != 0, ..Modifiers::none() };
    let pos = |x: &str, y: &str| point(px(x.parse::<f32>().unwrap()), px(y.parse::<f32>().unwrap()));
    for line in ops.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "C" | "R" | "DC" => {
                let p = pos(f[1], f[2]);
                let button = if f[0] == "R" { MouseButton::Right } else { MouseButton::Left };
                dispatch(&mut cx, PlatformInput::MouseMove(MouseMoveEvent { position: p, modifiers: Modifiers::none(), pressed_button: None }));
                for n in 1..=if f[0] == "DC" { 2 } else { 1 } {
                    dispatch(&mut cx, PlatformInput::MouseDown(MouseDownEvent { position: p, modifiers: Modifiers::none(), button, click_count: n, first_mouse: false }));
                    dispatch(&mut cx, PlatformInput::MouseUp(MouseUpEvent { position: p, modifiers: Modifiers::none(), button, click_count: n }));
                }
            }
            "D" => {
                let p = pos(f[1], f[2]);
                let (dx, dy): (f32, f32) = (f[3].parse().unwrap(), f[4].parse().unwrap());
                let m = mods(f[5].parse().unwrap());
                dispatch(&mut cx, PlatformInput::MouseMove(MouseMoveEvent { position: p, modifiers: m, pressed_button: None }));
                dispatch(&mut cx, PlatformInput::MouseDown(MouseDownEvent { position: p, modifiers: m, button: MouseButton::Left, click_count: 1, first_mouse: false }));
                for k in 1..=10 {
                    let fr = k as f32 / 10.0;
                    dispatch(&mut cx, PlatformInput::MouseMove(MouseMoveEvent { position: point(p.x + px(dx * fr), p.y + px(dy * fr)), modifiers: m, pressed_button: Some(MouseButton::Left) }));
                }
                dispatch(&mut cx, PlatformInput::MouseUp(MouseUpEvent { position: point(p.x + px(dx), p.y + px(dy)), modifiers: m, button: MouseButton::Left, click_count: 1 }));
            }
            "K" => {
                for s in keys_for_platform(f[1]).split(' ') {
                    keystroke(&mut cx, ks(s).expect("a keystroke"));
                }
            }
            "T" => {
                for c in f[1].chars() {
                    keystroke(&mut cx, ks(&c.to_string()).unwrap_or_else(|| Keystroke { modifiers: Modifiers::none(), key: c.to_string(), key_char: Some(c.to_string()) }));
                }
            }
            "F" => {
                let p = pos(f[1], f[2]);
                let files: Vec<PathBuf> = f[3..].iter().map(PathBuf::from).collect();
                dispatch(&mut cx, PlatformInput::MouseMove(MouseMoveEvent { position: p, modifiers: Modifiers::none(), pressed_button: None }));
                dispatch(&mut cx, PlatformInput::FileDrop(gpui::FileDropEvent::Entered { position: p, paths: gpui::ExternalPaths(files.into()) }));
                dispatch(&mut cx, PlatformInput::FileDrop(gpui::FileDropEvent::Submit { position: p }));
            }
            "N" => {
                // the system's dialog cannot be answered on the headless platform: the same files arrive by a drop
                let p = pos("700", "500");
                let files: Vec<PathBuf> = f[1..].iter().map(PathBuf::from).collect();
                dispatch(&mut cx, PlatformInput::MouseMove(MouseMoveEvent { position: p, modifiers: Modifiers::none(), pressed_button: None }));
                dispatch(&mut cx, PlatformInput::FileDrop(gpui::FileDropEvent::Entered { position: p, paths: gpui::ExternalPaths(files.into()) }));
                dispatch(&mut cx, PlatformInput::FileDrop(gpui::FileDropEvent::Submit { position: p }));
            }
            "WIN" => {
                if f[1] == "1" {
                    cx.run_until_parked();
                    let all = cx.update(|app| app.windows());
                    if let Some(h) = all.into_iter().find(|h| *h != w) {
                        tw.set(h);
                    }
                } else {
                    tw.set(w);
                }
            }
            "SW" => {
                let p = pos(f[1], f[2]);
                dispatch(&mut cx, PlatformInput::Scroll(gpui::ScrollEvent {
                    position: p,
                    delta: gpui::ScrollDelta::Pixels(point(px(f[3].parse().unwrap()), px(f[4].parse().unwrap()))),
                    ..Default::default()
                }));
            }
            "SWL" => {
                let p = pos(f[1], f[2]);
                dispatch(&mut cx, PlatformInput::Scroll(gpui::ScrollEvent {
                    position: p,
                    delta: gpui::ScrollDelta::Lines(point(0.0, f[3].parse().unwrap())),
                    modifiers: Modifiers { platform: true, ..Modifiers::none() },
                    ..Default::default()
                }));
            }
            "W" => wait(&mut cx, f[1].parse::<u64>().unwrap() * 2),
            "S" => {
                cx.update_window(tw.get(), |_, win, _| win.refresh()).ok();
                cx.run_until_parked();
                wait(&mut cx, 80);
                let img = cx.capture_screenshot(tw.get()).expect("the window renders");
                img.save(dir.join(format!("{}.png", f[1]))).expect("the PNG is written");
                eprintln!("shot: {}", f[1]);
            }
            _ => {}
        }
        let _ = KeyDownEvent { keystroke: Keystroke::parse("a").unwrap(), is_held: false, prefer_character_input: false };
    }
}

#[gpui::test]
#[ignore = "probe"]
fn drop_probe(tcx: &mut TestAppContext) {
    let stems = make_stems();
    let t2 = tcx.clone();
    let (ws, cx) = start_session(tcx);
    let mut ui = Ui { ws, cx, tcx: t2, alt: None, use_alt: false, over: (900.0, 500.0), ops: vec![], actions: 0, step: 0, step_start: 0, findings: vec![] };
    ui.key("secondary-n");
    ui.wait(200);
    ui.key("secondary-a");
    ui.type_text("Probe");
    ui.key("tab");
    ui.key("secondary-a");
    ui.type_text(PROJECT_IN);
    ui.click("create");
    ui.wait(800);
    let r = ui.cx.debug_bounds("ruler").expect("ruler");
    let drop_one = |ui: &mut Ui, k: usize, tag: &str| {
        let at = point(r.origin.x + px(200.), r.origin.y + px(100.));
        ui.drop_files(&[stems.join(format!("{}.wav", STEM_NAMES[k]))], at);
        ui.wait(1500);
        eprintln!("{tag}: tracks {} toasts {:?}", model::tracks(&ui.root()).len(), toasts(ui));
    };
    drop_one(&mut ui, 0, "A drop after create");
    ui.key("secondary-i");
    ui.wait(100);
    let f = stems.join(format!("{}.wav", STEM_NAMES[1]));
    ui.cx.simulate_path_prompt_response(move |_| Some(vec![f.clone()]));
    ui.wait(1500);
    eprintln!("B after dialog import: tracks {}", model::tracks(&ui.root()).len());
    drop_one(&mut ui, 2, "C drop after dialog import");
    ui.cx.simulate_mouse_move(point(px(900.), px(500.)), None, Modifiers::none());
    drop_one(&mut ui, 3, "D drop after mouse move");
    ui.click_at(point(px(900.), px(600.)));
    drop_one(&mut ui, 4, "E drop after click");
}
