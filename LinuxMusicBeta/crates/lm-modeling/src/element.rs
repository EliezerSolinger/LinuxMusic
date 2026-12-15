//! Physical elements and note routing (docs/lm-modeling-architecture.md 2.3).
//!
//! Voices are physical elements: a string, a key's string set, a drum piece always exists; a note selects an
//! element. The [`Router`] decides which element and fret a key sounds on.

use crate::stage::{ContinuousControl, Exciter, Resonator};

/// Identifier of a sounding note (the host's note id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoteId(pub u32);

/// How the router wants the exciter to behave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GestureHint {
    /// A normal excitation.
    Strike,
    /// Legato: re-terminate the string without re-exciting it (hammer-on, pull-off, slide).
    Legato,
    /// Ghost / muted.
    Muted,
}

/// Where a note goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Element index.
    pub element: u8,
    /// Fret or position along the element (0 = open), fractional for slides.
    pub fret: f32,
    /// Excitation hint.
    pub gesture_hint: GestureHint,
}

/// What to do with an element when its note ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseAction {
    /// Damp it (finger, damper).
    Damp,
    /// Let it ring by its own decay.
    LetRing,
    /// Hammer-off to a lower fret still held.
    HammerOff,
}

/// What the router knows about the moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RouteCtx {
    /// Bit set of elements currently sounding.
    pub sounding: u128,
    /// Articulation key switch / CC value of the moment (a model-defined small integer).
    pub articulation: u8,
    /// Time since the previous note-on on any element, seconds.
    pub since_last_note_s: f32,
}

/// Model-independent logic that decides which element a note sounds on.
pub trait Router: Send + 'static {
    /// Choose (element, fret) for a key given what is held. `None`: out of range.
    fn route(&mut self, key: u8, vel: f32, ctx: &RouteCtx) -> Option<Placement>;
    /// A note ended.
    fn release(&mut self, id: NoteId) -> ReleaseAction;
}

/// One element: its exciter and its resonator, persistent across notes.
#[derive(Debug)]
pub struct Element<E: Exciter, R: Resonator> {
    /// The exciter.
    pub exciter: E,
    /// The resonator.
    pub resonator: R,
}

/// The fixed set of elements of an instrument, allocated at build.
#[derive(Debug)]
pub struct ElementBank<E: Exciter, R: Resonator> {
    elements: Vec<Element<E, R>>,
}

impl<E: Exciter, R: Resonator> ElementBank<E, R> {
    /// Build `n` elements from the same parameter blocks (allocates).
    pub fn new(n: usize, pe: &E::Params, pr: &R::Params, rate: crate::SampleRate) -> Self {
        let elements = (0..n).map(|_| Element { exciter: E::new(pe, rate), resonator: R::new(pr, rate) }).collect();
        Self { elements }
    }

    /// Build one element per `(exciter, resonator)` parameter pair: each element has its own constants (per string
    /// B, T60, impedance). Allocates.
    pub fn with_params(per_element: &[(E::Params, R::Params)], rate: crate::SampleRate) -> Self {
        let elements = per_element
            .iter()
            .map(|(pe, pr)| Element { exciter: E::new(pe, rate), resonator: R::new(pr, rate) })
            .collect();
        Self { elements }
    }

    /// Re-tune each element with its own parameter pair (no allocation). Pairs beyond the element count are
    /// ignored, elements beyond the pairs are left alone.
    pub fn retune_each(&mut self, per_element: &[(E::Params, R::Params)], rate: crate::SampleRate) {
        for (e, (pe, pr)) in self.elements.iter_mut().zip(per_element) {
            e.exciter.retune(pe, rate);
            e.resonator.retune(pr, rate);
        }
    }

    /// Re-tune one element alone. Out-of-range index: ignored.
    pub fn retune_element(&mut self, index: usize, pe: &E::Params, pr: &R::Params, rate: crate::SampleRate) {
        if let Some(e) = self.elements.get_mut(index) {
            e.exciter.retune(pe, rate);
            e.resonator.retune(pr, rate);
        }
    }

    /// Number of elements.
    pub fn len(&self) -> usize {
        self.elements.len()
    }

    /// True with no elements.
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// An element, if the index exists (read-only).
    pub fn get(&self, index: usize) -> Option<&Element<E, R>> {
        self.elements.get(index)
    }

    /// An element, if the index exists.
    pub fn get_mut(&mut self, index: usize) -> Option<&mut Element<E, R>> {
        self.elements.get_mut(index)
    }

    /// All elements.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Element<E, R>> {
        self.elements.iter_mut()
    }

    /// Re-tune every element.
    pub fn retune(&mut self, pe: &E::Params, pr: &R::Params, rate: crate::SampleRate) {
        for e in &mut self.elements {
            e.exciter.retune(pe, rate);
            e.resonator.retune(pr, rate);
        }
    }

    /// Take the prebuilt resonator designs of `fresh`, a bank built off the audio thread for new parameters (the
    /// old ones stay in it, to be dropped off the audio thread). Follow with [`retune`](Self::retune).
    pub fn swap_designs(&mut self, fresh: &mut Self) {
        for (a, b) in self.elements.iter_mut().zip(fresh.elements.iter_mut()) {
            a.resonator.swap_design(&mut b.resonator);
        }
    }

    /// Silence every element.
    pub fn reset(&mut self) {
        for e in &mut self.elements {
            e.exciter.reset();
            e.resonator.reset();
        }
    }

    /// Start a note on an element: set the pitch, then trigger the exciter. Out-of-range element: ignored.
    pub fn note_on(&mut self, element: usize, hz: f32, g: &E::Gesture) {
        if let Some(e) = self.elements.get_mut(element) {
            e.resonator.set_pitch(hz);
            e.exciter.trigger(g);
        }
    }

    /// End a note on an element.
    pub fn note_off(&mut self, element: usize, velocity: f32) {
        if let Some(e) = self.elements.get_mut(element) {
            e.exciter.release(velocity);
        }
    }

    /// Continuous (MPE) control for an element.
    pub fn control(&mut self, element: usize, c: &ContinuousControl) {
        if let Some(e) = self.elements.get_mut(element) {
            e.exciter.control(c);
        }
    }
}
