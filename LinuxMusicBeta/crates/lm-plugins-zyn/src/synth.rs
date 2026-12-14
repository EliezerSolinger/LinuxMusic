//! The synth of `zyn`: `lm-zyn`'s [`Built`] instrument as a [`lm_plugin::instrument::Synth`]. One voice is one
//! [`Note`] (all the kit items that match the key, each with its engines). The instrument functions of the framework
//! (pitch and bend, poly/mono/legato, glide, the pool and its stealing, the crossfade of a changed patch) are around it.

use lm_plugin::instrument::{NoteStart, Synth};
use lm_render::Rng;
use lm_zyn::kit::{Built, Note};
use lm_zyn::note::Controls;
use lm_zyn::params::KitItem;
use lm_zyn::util::part_velocity;

use crate::tree::{BuiltItemsRoot, path_set_parts};

/// The synth's parameters, in order (the instrument functions' follow)
pub mod p {
    pub const VOLUME: usize = 0;
    pub const PAN: usize = 1;
    /// `macro_1..macro_8`
    pub const MACRO: usize = 2;
    pub const CUTOFF: usize = 10;
    pub const RESONANCE: usize = 11;
    pub const BANDWIDTH: usize = 12;
    pub const FM_AMOUNT: usize = 13;
    pub const MODWHEEL: usize = 14;
    pub const COUNT: usize = 15;
}

/// One target of a macro: where it writes, the range, the curve, and the value the patch has there
#[derive(Clone, Debug)]
pub struct Target {
    pub parts: Vec<String>,
    pub from: f64,
    pub to: f64,
    pub curve: u8,
    pub base: f64,
}

#[derive(Clone, Debug, Default)]
pub struct MacroRt {
    pub targets: Vec<Target>,
}

fn curve(kind: u8, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match kind {
        1 => t * t,
        2 => t.sqrt(),
        3 => t * t * (3.0 - 2.0 * t),
        _ => t,
    }
}

/// The macros' neutral position: the patch is what it is there
pub const MACRO_NEUTRAL: f32 = 0.5;

#[derive(Clone, Debug)]
pub struct ZynSynth {
    pub built: Built,
    pub velocity_sense: u8,
    pub velocity_offset: u8,
    pub controls: Controls,
    macros: Vec<MacroRt>,
    /// Part volume and pan gains
    gain: f32,
    pan: [f32; 2],
    release_ms: f32,
}

impl ZynSynth {
    pub fn new(built: Built, velocity_sense: u8, velocity_offset: u8, macros: Vec<MacroRt>, release_ms: f32) -> Self {
        let mut s = Self {
            built,
            velocity_sense,
            velocity_offset,
            controls: Controls::default(),
            macros,
            gain: 1.0,
            pan: [core::f32::consts::FRAC_1_SQRT_2; 2],
            release_ms,
        };
        s.set_gain(96.0);
        s.set_pan(64.0);
        s
    }

    fn set_gain(&mut self, v: f32) {
        self.gain = lm_zyn::db_to_rap((v - 96.0) / 96.0 * 40.0);
    }

    fn set_pan(&mut self, v: f32) {
        let t = v / 127.0;
        self.pan = [libm::cosf(t * core::f32::consts::FRAC_PI_2), libm::cosf((1.0 - t) * core::f32::consts::FRAC_PI_2)];
    }

    /// Moves every target of macro `n` to where position `m` puts it (no allocation)
    fn apply_macro(&mut self, n: usize, m: f32) {
        let Some(mac) = self.macros.get(n) else { return };
        let (cur, neutral) = (f64::from(m), f64::from(MACRO_NEUTRAL));
        let mut root = BuiltItemsRoot(&mut self.built.items);
        for t in &mac.targets {
            let delta = (t.to - t.from) * (curve(t.curve, cur) - curve(t.curve, neutral));
            path_set_parts(&mut root, &t.parts, t.base + delta);
        }
    }
}

/// One note of the synth
#[derive(Debug)]
pub struct ZynVoice {
    note: Note,
}

impl Clone for ZynVoice {
    fn clone(&self) -> Self {
        Self { note: self.note.clone() }
    }

    fn clone_from(&mut self, source: &Self) {
        self.note.clone_from(&source.note);
    }
}

impl Synth for ZynSynth {
    type Voice = ZynVoice;
    const PARAMS: usize = p::COUNT;
    const VELOCITY_IS_LEVEL: bool = false;
    const OWN_ENVELOPES: bool = true;
    const RELEASE_FADE: bool = false;

    fn voice(&self) -> ZynVoice {
        ZynVoice { note: Note::new(&self.built) }
    }

    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            p::VOLUME => self.set_gain(value),
            p::PAN => self.set_pan(value),
            i if (p::MACRO..p::MACRO + 8).contains(&i) => self.apply_macro(i - p::MACRO, value),
            p::CUTOFF => self.controls.filter_cutoff = value,
            p::RESONANCE => self.controls.filter_q = value,
            p::BANDWIDTH => self.controls.bandwidth = value,
            p::FM_AMOUNT => self.controls.fm_amp = value,
            p::MODWHEEL => self.controls.modwheel = value,
            _ => {}
        }
    }

    fn start(&self, voice: &mut ZynVoice, note: &NoteStart, rng: &mut Rng) {
        let vel = part_velocity(note.velocity, self.velocity_sense, self.velocity_offset);
        let seed = rng.next_u64() as u32;
        voice.note.start(&self.built, note.key, note.freq, vel, seed, 0.0);
    }

    fn render(&self, voice: &mut ZynVoice, freq: f32, left: &mut [f32], right: &mut [f32]) {
        voice.note.render(&self.built, freq, &self.controls, left, right);
        let (gl, gr) = (self.gain * self.pan[0] * core::f32::consts::SQRT_2, self.gain * self.pan[1] * core::f32::consts::SQRT_2);
        for s in left.iter_mut() {
            *s *= gl;
        }
        for s in right.iter_mut() {
            *s *= gr;
        }
    }

    fn finished(&self, voice: &ZynVoice) -> bool {
        voice.note.finished()
    }

    fn release(&self, voice: &mut ZynVoice) {
        voice.note.release();
    }

    fn release_ms(&self) -> f32 {
        self.release_ms
    }
}

/// The longest an item's amplitude can ring after the note is let go (an upper bound: a note ends by itself when its
/// envelopes do), milliseconds, at the lowest key of the item
pub fn release_bound_ms(items: &[KitItem], lowest_hz: f32) -> f32 {
    use lm_zyn::envelope::EnvelopeParams;
    let tail = |e: &EnvelopeParams| -> f32 {
        let mut p = *e;
        if !p.freemode {
            p.convert_to_free();
        }
        let first = if p.envsustain == 0 { 1 } else { p.envsustain as usize + 1 };
        let stretch = libm::powf((440.0 / lowest_hz).max(1.0), p.envstretch as f32 / 64.0);
        (first..p.envpoints as usize).map(|i| p.get_dt(i)).sum::<f32>() * stretch
    };
    let mut worst = 20.0f32;
    for it in items {
        if let Some(a) = &it.add {
            worst = worst.max(tail(&a.global.amp_env));
            for v in a.voices.iter().filter(|v| v.enabled && v.amp_env_enabled) {
                worst = worst.max(tail(&v.amp_env));
            }
        }
        if let Some(s) = &it.sub {
            worst = worst.max(tail(&s.amp_env));
        }
        if let Some(p) = &it.pad {
            worst = worst.max(tail(&p.global.amp_env));
        }
    }
    (worst * 1.05 + 20.0).min(40_000.0)
}
