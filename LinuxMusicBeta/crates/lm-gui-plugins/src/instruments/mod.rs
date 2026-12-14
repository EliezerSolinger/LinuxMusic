//! The physically-modelled instruments' drawings: each one a function that draws the instrument with the drawing kit
//! ([`crate::rackkit_instruments`]), by code and with no artwork files.

use crate::rackkit_instruments::{KnobTop, P};

pub mod precision_bass;
pub mod upright_bass;
pub mod hofner_500_1;
pub mod siodoni_2;
pub mod guitarron;
pub mod jazz_bass;
pub mod stingray;
pub mod jazz_bass_v;
pub mod ibanez_sr506;

/// Where a drawing's strings, knobs and switches are, in the drawing's own layer pixels (its `render`): the face
/// puts its hot spots and its live knobs over them, and reads the frets off the neck (`nut`, `k`, `scale_mm`)
#[derive(Clone, Debug)]
pub struct Board {
    /// The centre of the nut
    pub nut: P,
    /// Layer pixels per millimetre (the drawing's `k`)
    pub k: f32,
    /// The scale length in millimetres
    pub scale_mm: f32,
    /// Each string, the lowest pitch first: its lateral place at the nut and at the saddle, in millimetres from the
    /// centre line (negative: the bass side, the top of the drawing)
    pub strings: Vec<(f32, f32)>,
    /// The knobs the drawing shows, each with the parameter it turns
    pub knobs: Vec<BoardKnob>,
    /// The slide switches the drawing shows, each with the two choices it selects
    pub switches: Vec<BoardSwitch>,
}

/// A knob of the drawing: the parameter it turns, its centre and radius in layer pixels, and how it is topped
#[derive(Clone, Debug)]
pub struct BoardKnob {
    pub param: &'static str,
    pub c: P,
    pub r: f32,
    pub look: KnobLook,
}

/// How a knob is topped: the kit's knob tops, or the Höfner's ivory ring and gold dome
#[derive(Clone, Copy, Debug)]
pub enum KnobLook {
    Top(KnobTop),
    /// The Höfner's control knobs: an ivory ring round a gold dome
    Hofner,
}

/// A slide switch of the drawing: the choice of field `field` at its lower and upper positions, each where its half
/// of the switch is (layer pixels)
#[derive(Clone, Debug)]
pub struct BoardSwitch {
    pub field: &'static str,
    pub low_key: &'static str,
    pub high_key: &'static str,
    pub low: P,
    pub high: P,
}
