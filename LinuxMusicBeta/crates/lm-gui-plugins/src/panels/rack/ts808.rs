//! The Ibanez TS808 Tube Screamer's rack face, a pedal on a pedalboard tray ([`crate::rackkit_pedal`]): the green
//! box, DRIVE and LEVEL above and TONE under them (black knobs with the white line), the red LED and the long rubber
//! footswitch pad. The footswitch is NOT the rack's bypass: it is bound to the unit's `engaged` parameter (the pedal's
//! own on/off, mappable to MIDI and automatable), and the LED follows `engaged`. The unit has no rack POWER.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, KnobKind, Pedal, PedalFinish, PedalKind, PedalKnob};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};

pub const ID: &str = "ts808";

const PEDAL: Pedal =
    Pedal::new(PedalKind::Standard, PedalFinish::Powder(0x3c9b4a), "TUBE SCREAMER").sub("OVERDRIVE PRO  TS808").led(0xff2a20).foot_param("engaged").pad().knobs(
        KnobKind::Davies,
        0x151517,
        0xf2f0e8,
        &[PedalKnob::new("drive", "Drive", 0.01), PedalKnob::new("level", "Level", 0.01), PedalKnob::new("tone", "Tone", 0.01)],
    );

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    PEDAL.draw_state(c, (cx.param)("engaged") >= 0.5 && !cx.bypass);
    // the maker's mark beside the LED, above the pad
    let l = PEDAL.layout();
    kit::text_bold(c, l.body.0 + 9.0, l.led.1 - 2.0, "Ibanez", 4.8, 0xf2f0e8, Align::Left);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PEDAL.panel(ID, draw_face));

#[cfg(test)]
mod tests {
    use super::*;

    const PARAMS: [(&str, f64, f64, f64); 4] =
        [("drive", 0.5, 0.0, 1.0), ("tone", 0.5, 0.0, 1.0), ("level", 0.5, 0.0, 1.0), ("engaged", 1.0, 0.0, 1.0)];

    /// The face passes the kit's checks with the unit's parameters and its pictures are saved
    #[test]
    fn the_face_is_sound() {
        crate::rackkit::check(&FACE, ID, &PARAMS).expect("the face's checks");
        let dir = std::env::var("LM_RACK_FACES").map_or_else(|_| std::env::temp_dir().join("lm-rack-faces"), Into::into);
        std::fs::create_dir_all(&dir).unwrap();
        crate::rackkit::save_pictures(&FACE, &PARAMS, &dir);
    }

    /// The footswitch is bound to `engaged`, not to the rack's bypass: the rack has no POWER for the unit
    #[test]
    fn the_footswitch_is_the_engaged_parameter() {
        assert!(crate::rack_power(ID).is_none() && crate::rack_power_area(ID).is_none());
        let on_area = FACE.controls.iter().filter(|c| c.id == "engaged").count();
        assert_eq!(on_area, 1);
    }
}
