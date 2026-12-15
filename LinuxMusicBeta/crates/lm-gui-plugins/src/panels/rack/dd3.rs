//! The Boss DD-3 Digital Delay's rack face, a pedal on a pedalboard tray ([`crate::rackkit_pedal`]): the Boss white
//! compact box with its sloped plate and the rubber footswitch, E.LEVEL, F.BACK and D.TIME under the name, the BOSS
//! mark beside the LED. D.TIME is a logarithmic knob (50 to 800 ms). The footswitch is bound to the unit's `engaged`
//! parameter (its own on/off), and the LED follows it. The unit has no rack POWER.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, KnobKind, Pedal, PedalFinish, PedalKind, PedalKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};

pub const ID: &str = "dd3";

const PEDAL: Pedal =
    Pedal::new(PedalKind::Compact, PedalFinish::Powder(0xe6e6e0), "DD-3").sub("DIGITAL DELAY").ink(0x1a1a1a).led(0xff2a20).foot_param("engaged").knobs(
        KnobKind::Davies,
        0x151517,
        0xf2f0e8,
        &[
            PedalKnob::new("e_level", "E.Level", 0.01),
            PedalKnob::new("f_back", "F.Back", 0.01),
            PedalKnob::new("d_time", "D.Time", 1.03).log(),
        ],
    );

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    PEDAL.draw_state(c, (cx.param)("engaged") >= 0.5 && !cx.bypass);
    let l = PEDAL.layout();
    kit::text_bold(c, l.body.0 + 9.0, l.led.1 - 2.0, "BOSS", 4.4, 0x1a1a1a, Align::Left);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut face = PEDAL.panel(ID, draw_face);
    face.controls.extend(PEDAL.low_latency());
    face
});

#[cfg(test)]
mod tests {
    use super::*;

    const PARAMS: [(&str, f64, f64, f64); 4] =
        [("e_level", 0.5, 0.0, 1.0), ("f_back", 0.3, 0.0, 1.0), ("d_time", 300.0, 50.0, 800.0), ("engaged", 1.0, 0.0, 1.0)];

    /// The face passes the kit's checks with the unit's parameters and its pictures are saved
    #[test]
    fn the_face_is_sound() {
        crate::rackkit::check(&FACE, ID, &PARAMS).expect("the face's checks");
        let dir = std::env::var("LM_RACK_FACES").map_or_else(|_| std::env::temp_dir().join("lm-rack-faces"), Into::into);
        std::fs::create_dir_all(&dir).unwrap();
        crate::rackkit::save_pictures(&FACE, &PARAMS, &dir);
    }
}
