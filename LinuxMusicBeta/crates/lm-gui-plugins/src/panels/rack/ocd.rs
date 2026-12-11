//! The Fulltone OCD's rack face, a pedal on a pedalboard tray ([`crate::rackkit_pedal`]): the cream enclosure with
//! the OCD name and the Fulltone mark, DRIVE and TONE above and VOLUME under them (black knobs with the white line),
//! the HP/LP toggle beside the footswitch, the LED and the footswitch. The footswitch is bound to the unit's `engaged`
//! parameter (its own on/off), and the LED follows it. The unit has no rack POWER.

use std::sync::LazyLock;

use crate::rackkit::{self as kit, Align, KnobKind, Pedal, PedalFinish, PedalKind, PedalKnob, SwitchKind};
use crate::raster::Canvas;
use crate::spec::{PanelSpec, SurfaceCx};

pub const ID: &str = "ocd";

const PEDAL: Pedal =
    Pedal::new(PedalKind::Standard, PedalFinish::Powder(0xebe3cb), "OCD").sub("OVERDRIVE").ink(0x1d1a14).led(0xff2a20).foot_param("engaged").knobs(
        KnobKind::Davies,
        0x151517,
        0xf2f0e8,
        &[PedalKnob::new("drive", "Drive", 0.01), PedalKnob::new("tone", "Tone", 0.01), PedalKnob::new("level", "Volume", 0.01)],
    );

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    PEDAL.draw_state(c, (cx.param)("engaged") >= 0.5 && !cx.bypass);
    let l = PEDAL.layout();
    // the maker's mark beside the LED, above the pad
    kit::text_bold(c, l.body.0 + 9.0, l.led.1 - 2.0, "Fulltone", 4.2, 0x1d1a14, Align::Left);
    // the HP/LP toggle's legend, beside the switch (the kit's own legends are smaller)
    let (sx, sy) = (l.foot.0 - 33.0, l.foot.1);
    kit::text_bold(c, sx, sy - 21.0, "HP/LP", 4.2, 0x1d1a14, Align::Center);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| {
    let mut spec = PEDAL.panel(ID, draw_face);
    // the high-pass switch: a mini toggle on the parameter `hp` (1 = HP), its legend drawn above
    let l = PEDAL.layout();
    let (x, y) = (l.foot.0 - 33.0, l.foot.1);
    spec.controls.push(kit::switch("hp", x, y, SwitchKind::MiniToggle, 0x000000, "HP/LP"));
    spec
});

#[cfg(test)]
mod tests {
    use super::*;

    const PARAMS: [(&str, f64, f64, f64); 6] = [
        ("drive", 0.5, 0.0, 1.0),
        ("tone", 0.5, 0.0, 1.0),
        ("level", 0.5, 0.0, 1.0),
        ("hp", 0.0, 0.0, 1.0),
        ("engaged", 1.0, 0.0, 1.0),
        ("input", 0.5, 0.0, 1.0),
    ];

    /// The face passes the kit's checks with the unit's parameters and its pictures are saved
    #[test]
    fn the_face_is_sound() {
        crate::rackkit::check(&FACE, ID, &PARAMS).expect("the face's checks");
        let dir = std::env::var("LM_RACK_FACES").map_or_else(|_| std::env::temp_dir().join("lm-rack-faces"), Into::into);
        std::fs::create_dir_all(&dir).unwrap();
        crate::rackkit::save_pictures(&FACE, &PARAMS, &dir);
    }
}
