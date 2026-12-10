//! The overdrive pedal's rack face: the Guitarix overdrive unit (`gx-ts9sim`) as a pedal of its own, on a pedalboard
//! tray in the rack ([`crate::rackkit_pedal`]): a green powder-coated die-cast box with three small black knobs
//! (DRIVE and TONE above, LEVEL under them), the status LED and the footswitch. The footswitch is the unit's bypass
//! ([`crate::rack_power`]); the unit's own parameters are the knobs'; the DSP is the plugin's, untouched.

use std::sync::LazyLock;

use crate::rackkit::KnobKind;
use crate::rackkit::{Pedal, PedalFinish, PedalKind, PedalKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};

pub const ID: &str = "gx-ts9sim";

const PEDAL: Pedal =
    Pedal::new(PedalKind::Standard, PedalFinish::Powder(0x2d9552), "TUBE DRIVER").sub("OVERDRIVE").led(0xff2a20).knobs(
        KnobKind::Davies,
        0x151517,
        0xf2f0e8,
        &[
            PedalKnob::new("ts9sim_drive", "Drive", 0.01),
            PedalKnob::new("ts9sim_tone", "Tone", 1.03).log(),
            PedalKnob::new("ts9sim_level", "Level", 0.1),
        ],
    );

/// The centre of the footswitch (the rack's POWER switch)
pub fn power() -> (f32, f32) {
    PEDAL.power()
}

fn draw_face(c: &mut Canvas, _cx: &SurfaceCx<'_>) {
    PEDAL.draw(c);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PEDAL.panel(ID, draw_face));
