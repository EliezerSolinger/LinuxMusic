//! [`ModelSynth`]: any [`lm_modeling::Model`] as an [`lm_plugin::element_instrument::ElementSynth`].
//!
//! It is the glue of the whole path, and the only place that knows both worlds: host notes in (ids, channels,
//! expressions, CCs), the model's router choosing the element and the fret, the articulation selector (keyswitch,
//! CC lane, automatic rules), the pedals' dampers, the MPE table, and the compiled chain out to the output channels.

use std::marker::PhantomData;

use lm_modeling::control::{ArticulationSelector, Expr, NoteFacts, NoteTable, Pedals, key_hz};
use lm_modeling::{
    ChainOps, ChainOut, Controls, GestureHint, GestureInput, MAX_BLOCK, MAX_MICS, Model, NoteId as MNoteId, Placement,
    ReleaseAction, RouteCtx, Router, SampleRate,
};
use lm_plugin::element_instrument::{ElementNote, ElementOut, ElementSynth};
use lm_render::{Expression, NoteId};

/// Notes followed at once
pub const MAX_NOTES: usize = 256;

/// The parameters every model instrument has, in index order: the general controls (section 3.4) and the output level
pub mod p {
    /// Strings new (0) to old (1)
    pub const STRINGS: usize = 0;
    /// Pickup blend
    pub const PICKUP: usize = 1;
    /// The instrument's own tone control
    pub const TONE: usize = 2;
    /// Mic distance
    pub const DISTANCE: usize = 3;
    /// Mechanical noise
    pub const NOISE: usize = 4;
    /// Output level, dB
    pub const LEVEL: usize = 5;
    /// How many
    pub const COUNT: usize = 6;
}

/// Pitch bend range of a channel's bend message (not MPE) on a model that bends, semitones **[guess]**
const GLOBAL_BEND_RANGE: f32 = 2.0;

/// A model as an element synth
pub struct ModelSynth<M: Model> {
    chain: M::Chain,
    router: M::Router,
    selector: ArticulationSelector,
    pedals: Pedals,
    notes: NoteTable,
    controls: Controls,
    rate: SampleRate,
    gain: f32,
    time_s: f64,
    last_on_s: f64,
    /// Elements whose key came up but whose damper is still (partly) lifted by a pedal
    pending: u128,
    /// The key each element last sounded, for the pedals
    element_key: [u8; 128],
    /// Pitch bend of the channel (not MPE), semitones
    bend: f32,
    pickup: [f32; MAX_BLOCK],
    mics: [[f32; MAX_MICS]; MAX_BLOCK],
    _model: PhantomData<M>,
}

impl<M: Model> std::fmt::Debug for ModelSynth<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelSynth").field("model", &M::KEY).field("notes", &self.notes.len()).finish_non_exhaustive()
    }
}

impl<M: Model> ModelSynth<M> {
    /// Builds the chain and the router (allocates: off the audio thread). `keyswitch_base` is the first keyswitch
    /// key, `articulation_cc` the CC lane
    pub fn new(rate: SampleRate, controls: Controls, keyswitch_base: u8, articulation_cc: u8) -> Self {
        Self {
            chain: M::build(rate, &controls),
            router: M::router(&controls),
            selector: ArticulationSelector::new(M::ARTICULATIONS, keyswitch_base, articulation_cc),
            pedals: Pedals::new(),
            notes: NoteTable::new(MAX_NOTES),
            controls,
            rate,
            gain: 1.0,
            time_s: 0.0,
            last_on_s: f64::NEG_INFINITY,
            pending: 0,
            element_key: [0; 128],
            bend: 0.0,
            pickup: [0.0; MAX_BLOCK],
            mics: [[0.0; MAX_MICS]; MAX_BLOCK],
            _model: PhantomData,
        }
    }

    /// The chain (tests)
    pub fn chain(&self) -> &M::Chain {
        &self.chain
    }

    /// The chain, mutably (tests)
    pub fn chain_mut(&mut self) -> &mut M::Chain {
        &mut self.chain
    }

    /// The pedals' state
    pub fn pedals(&self) -> &Pedals {
        &self.pedals
    }

    /// The articulation selector
    pub fn selector(&self) -> &ArticulationSelector {
        &self.selector
    }

    /// The sounding notes
    pub fn notes(&self) -> &NoteTable {
        &self.notes
    }

    /// Sets the keyswitch base key and the CC lane (a field changed)
    pub fn set_articulation_source(&mut self, keyswitch_base: u8, cc: u8) {
        self.selector.set_base(keyswitch_base);
        self.selector.set_cc(cc);
    }

    fn bends(&self) -> f32 {
        if M::PEDALS { 0.0 } else { self.bend }
    }

    /// A note's pitch with its own bend and the channel's
    fn hz_of(&self, base_hz: f32, note_bend: f32) -> f32 {
        base_hz * libm::exp2f((note_bend + self.bends()) / 12.0)
    }

    /// Ends the note of a slot: the router says what to do with the element
    fn end_note(&mut self, slot: lm_modeling::control::NoteSlot, velocity: f32) {
        self.pedals.note_off(slot.key);
        let element = usize::from(slot.element);
        let damp = match self.router.release(slot.id) {
            ReleaseAction::Damp | ReleaseAction::HammerOff => {
                if M::PEDALS {
                    self.pedals.damper_amount(slot.key)
                } else {
                    1.0
                }
            }
            ReleaseAction::LetRing => 0.0,
        };
        self.chain.note_off(element, velocity);
        if damp > 0.0 {
            self.chain.damp(element, damp);
        }
        if damp < 1.0 && M::PEDALS {
            self.pending |= 1u128 << (slot.element & 127);
        }
    }

    /// The pedals moved: every released element's damper follows
    fn follow_pedals(&mut self) {
        let mut left = self.pending;
        while left != 0 {
            let e = left.trailing_zeros() as usize;
            left &= left - 1;
            let amount = self.pedals.damper_amount(self.element_key[e]);
            self.chain.damp(e, amount);
            if amount >= 1.0 {
                self.pending &= !(1u128 << e);
            }
        }
    }

    fn pitch_all(&mut self) {
        let bend = self.bends();
        for i in 0..self.notes.len() {
            let Some(s) = self.notes.iter().nth(i).copied() else { break };
            self.chain
                .set_pitch(usize::from(s.element), s.base_hz * libm::exp2f((s.control.bend_semitones + bend) / 12.0));
        }
    }
}

impl<M: Model> ElementSynth for ModelSynth<M> {
    const PARAMS: usize = p::COUNT;

    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            p::STRINGS => self.controls.strings = value,
            p::PICKUP => self.controls.pickup = value,
            p::TONE => self.controls.tone = value,
            p::DISTANCE => self.controls.distance = value,
            p::NOISE => self.controls.noise = value,
            p::LEVEL => {
                self.gain = libm::powf(10.0, value / 20.0);
                return;
            }
            _ => return,
        }
        M::retune(&mut self.chain, self.rate, &self.controls);
    }

    fn note_on(&mut self, note: &ElementNote) {
        if self.selector.key_switch(note.key) {
            // A keyswitch is not played, and its note-off finds no note
            return;
        }
        let facts = NoteFacts {
            key: note.key,
            velocity: note.velocity,
            overlaps_held: !self.notes.is_empty(),
            now_s: self.time_s,
        };
        let res = self.selector.resolve(&facts);
        let ctx = RouteCtx {
            sounding: self.notes.sounding(),
            articulation: res.articulation.index(),
            since_last_note_s: (self.time_s - self.last_on_s).min(1.0e6) as f32,
        };
        self.last_on_s = self.time_s;
        let Some(Placement { element, fret, gesture_hint }) = self.router.route(note.key, note.velocity, &ctx) else {
            return;
        };
        let placement = Placement {
            element,
            fret,
            gesture_hint: if res.hint == GestureHint::Strike { gesture_hint } else { res.hint },
        };
        // The new note takes the element: the old one on it is cut (the string is re-terminated, not stolen)
        if let Some(old) = self.notes.on_element(element).map(|s| s.id) {
            self.notes.remove(old);
        }
        let base_hz = key_hz(note.key);
        if !self.notes.insert(MNoteId(note.id.0), element, note.key, base_hz) {
            return;
        }
        self.pedals.note_on(note.key);
        self.element_key[usize::from(element & 127)] = note.key;
        self.pending &= !(1u128 << (element & 127));
        let control = self.notes.get(MNoteId(note.id.0)).map(|s| s.control).unwrap_or_default();
        let hz = self.hz_of(base_hz, control.bend_semitones);
        let el = usize::from(element);
        self.chain.damp(el, 0.0);
        self.chain.control(el, &control);
        if placement.gesture_hint == GestureHint::Legato {
            // hammer-on, pull-off, slide: the string is re-terminated at the new pitch, not excited again
            self.chain.set_pitch(el, hz);
        } else {
            let g = M::gesture(&GestureInput {
                velocity: note.velocity,
                placement,
                articulation: res.articulation,
                alternate_finger: res.alternate_finger,
                control,
                una_corda: self.pedals.una_corda(),
            });
            self.chain.note_on(el, hz, &g);
        }
    }

    fn note_off(&mut self, id: NoteId, velocity: f32) {
        if let Some(slot) = self.notes.remove(MNoteId(id.0)) {
            self.end_note(slot, velocity);
        }
    }

    fn expression(&mut self, id: NoteId, expression: Expression, value: f32, _ramp: u32) {
        let e = match expression {
            Expression::Tuning => Expr::Bend,
            Expression::Pressure => Expr::Pressure,
            Expression::Timbre => Expr::Timbre,
            Expression::Pan => return,
        };
        // (the element smooths a pitch change over about 5 ms: the host's ramp is not needed)
        if let Some((element, control)) = self.notes.express(MNoteId(id.0), e, value) {
            let el = usize::from(element);
            self.chain.control(el, &control);
            if e == Expr::Bend
                && let Some(s) = self.notes.get(MNoteId(id.0))
            {
                let hz = self.hz_of(s.base_hz, control.bend_semitones);
                self.chain.set_pitch(el, hz);
            }
        }
    }

    fn midi(&mut self, bytes: [u8; 3]) {
        match bytes[0] & 0xF0 {
            0xB0 => {
                let (cc, v) = (bytes[1], bytes[2]);
                if self.selector.control_change(cc, v) {
                    return;
                }
                if M::PEDALS && self.pedals.control_change(cc, v) {
                    self.follow_pedals();
                }
            }
            // A bend of the channel's own (a plain, non-MPE channel): every note, on a model that bends
            0xE0 if bytes[0] & 0x0F == 0 => {
                let v = (i32::from(bytes[2] & 0x7F) << 7) | i32::from(bytes[1] & 0x7F);
                self.bend = ((v - 8192) as f32 / 8192.0).clamp(-1.0, 1.0) * GLOBAL_BEND_RANGE;
                self.pitch_all();
            }
            _ => {}
        }
    }

    fn release_all(&mut self) {
        while let Some(slot) = self.notes.pop() {
            self.end_note(slot, 0.0);
        }
    }

    fn sound_off(&mut self) {
        self.chain.reset();
        self.notes.clear();
        self.pedals.reset();
        self.selector.reset_notes();
        self.pending = 0;
        self.bend = 0.0;
    }

    fn render(&mut self, out: &mut ElementOut<'_, '_>) {
        let total = out.frames();
        let channels = out.channels();
        let mut at = 0;
        while at < total {
            let n = (total - at).min(MAX_BLOCK);
            let mut piece = ChainOut {
                pickup: if M::MICS == 0 { &mut self.pickup[..n] } else { &mut [] },
                mics: if M::MICS > 0 { &mut self.mics[..n] } else { &mut [] },
            };
            self.chain.render(&mut piece);
            let g = self.gain;
            if M::MICS == 0 {
                // one pickup signal, to every channel of the first output
                let first = M::OUTPUTS.first().map_or(1, |o| usize::from(o.channels)).min(channels);
                for ch in 0..first {
                    let dst = &mut out.channel(ch)[at..at + n];
                    for (d, s) in dst.iter_mut().zip(&self.pickup[..n]) {
                        *d += *s * g;
                    }
                }
            } else {
                for ch in 0..channels.min(M::MICS) {
                    let dst = &mut out.channel(ch)[at..at + n];
                    for (d, s) in dst.iter_mut().zip(&self.mics[..n]) {
                        *d += s[ch] * g;
                    }
                }
            }
            at += n;
        }
        self.time_s += total as f64 / f64::from(self.rate.hz());
    }

    fn can_adopt(&self, old: &Self) -> bool {
        self.rate == old.rate
    }

    fn adopt(&mut self, old: &mut Self) {
        std::mem::swap(&mut self.chain, &mut old.chain);
        std::mem::swap(&mut self.router, &mut old.router);
        std::mem::swap(&mut self.pedals, &mut old.pedals);
        std::mem::swap(&mut self.notes, &mut old.notes);
        std::mem::swap(&mut self.pending, &mut old.pending);
        std::mem::swap(&mut self.element_key, &mut old.element_key);
        self.bend = old.bend;
        self.time_s = old.time_s;
        self.last_on_s = old.last_on_s;
        M::retune(&mut self.chain, self.rate, &self.controls);
    }
}
