//! The Klon Centaur's rack face, a pedal on a pedalboard tray ([`crate::rackkit_pedal`]): the champagne-gold box with
//! its label in the Centaur's style (KLON over CENTAUR, text only), GAIN and TREBLE above and OUTPUT under them, the
//! red LED and the footswitch. The footswitch is bound to the unit's `engaged` parameter (its own on/off), and the LED
//! follows it. The unit has no rack POWER.

use std::sync::LazyLock;

use crate::rackkit::{KnobKind, Pedal, PedalFinish, PedalKind, PedalKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};

pub const ID: &str = "klon";

const PEDAL: Pedal =
    Pedal::new(PedalKind::Standard, PedalFinish::Powder(0xd6bd82), "KLON").sub("CENTAUR").ink(0x231c10).led(0xff2a20).foot_param("engaged").knobs(
        KnobKind::Davies,
        0x151517,
        0xf2f0e8,
        &[PedalKnob::new("gain", "Gain", 0.01), PedalKnob::new("treble", "Treble", 0.01), PedalKnob::new("level", "Output", 0.01)],
    );

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    PEDAL.draw_state(c, (cx.param)("engaged") >= 0.5 && !cx.bypass);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PEDAL.panel(ID, draw_face));

#[cfg(test)]
mod tests {
    use super::*;

    const PARAMS: [(&str, f64, f64, f64); 4] =
        [("gain", 0.5, 0.0, 1.0), ("treble", 0.5, 0.0, 1.0), ("level", 0.5, 0.0, 1.0), ("engaged", 1.0, 0.0, 1.0)];

    /// The face passes the kit's checks with the unit's parameters and its pictures are saved
    #[test]
    fn the_face_is_sound() {
        crate::rackkit::check(&FACE, ID, &PARAMS).expect("the face's checks");
        let dir = std::env::var("LM_RACK_FACES").map_or_else(|_| std::env::temp_dir().join("lm-rack-faces"), Into::into);
        std::fs::create_dir_all(&dir).unwrap();
        crate::rackkit::save_pictures(&FACE, &PARAMS, &dir);
    }
}
