//! The MXR Dyna Comp's rack face, a pedal on a pedalboard tray ([`crate::rackkit_pedal`]): the MXR red small box with
//! the name, OUTPUT and SENSITIVITY knobs, the LED and the footswitch. The footswitch is bound to the unit's `engaged`
//! parameter (its own on/off), and the LED follows it. The unit has no rack POWER.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, KnobKind, Pedal, PedalFinish, PedalKind, PedalKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};

pub const ID: &str = "dynacomp";

const PEDAL: Pedal =
    Pedal::new(PedalKind::Standard, PedalFinish::Powder(0xc2261f), "DYNA COMP").sub("COMPRESSOR").ink(0xf2f0e8).led(0xff2a20).foot_param("engaged").knobs(
        KnobKind::Davies,
        0x151517,
        0xf2f0e8,
        &[PedalKnob::new("output", "Output", 0.01), PedalKnob::new("sensitivity", "Sensitivity", 0.01)],
    );

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    PEDAL.draw_state(c, (cx.param)("engaged") >= 0.5 && !cx.bypass);
    let l = PEDAL.layout();
    kit::text_bold(c, l.body.0 + 6.0, l.led.1 - 2.0, "MXR", 4.2, 0xf2f0e8, Align::Left);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut face = PEDAL.panel(ID, draw_face);
    face.controls.extend(PEDAL.low_latency());
    face
});

#[cfg(test)]
mod tests {
    use super::*;

    const PARAMS: [(&str, f64, f64, f64); 3] =
        [("output", 0.5, 0.0, 1.0), ("sensitivity", 0.5, 0.0, 1.0), ("engaged", 1.0, 0.0, 1.0)];

    /// The face passes the kit's checks with the unit's parameters and its pictures are saved
    #[test]
    fn the_face_is_sound() {
        crate::rackkit::check(&FACE, ID, &PARAMS).expect("the face's checks");
        let dir = std::env::var("LM_RACK_FACES").map_or_else(|_| std::env::temp_dir().join("lm-rack-faces"), Into::into);
        std::fs::create_dir_all(&dir).unwrap();
        crate::rackkit::save_pictures(&FACE, &PARAMS, &dir);
    }
}
