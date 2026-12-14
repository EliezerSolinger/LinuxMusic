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

/// The footswitch's hit area (centre x, centre y, width, height)
pub fn power_area() -> (f32, f32, f32, f32) {
    PEDAL.power_area()
}

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    PEDAL.draw_state(c, !cx.bypass);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PEDAL.panel(ID, draw_face));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rackkit::{PEDAL_SIZE, Pedal, PedalFinish, PedalKind};

    fn face_with(bypass: bool) -> Canvas {
        let mut c = Canvas::new(PEDAL_SIZE.0, PEDAL_SIZE.1, 1.0);
        let param = |_: &str| 0.0;
        let range = |_: &str| (0.0, 1.0);
        let field = |_: &str| lm_state::Value::default();
        let cx = SurfaceCx {
            w: PEDAL_SIZE.0,
            h: PEDAL_SIZE.1,
            param: &param,
            field: &field,
            frame: &[],
            active: None,
            range: &range,
            peaks: None,
            window: (0.0, 1.0),
            rate: 48_000.0,
            primary: "",
            tag: 0,
            zoom: 0.0,
            history: &[],
            press: (0.0, 0.0),
            base: &param,
            hover: None,
            bypass,
            local: &|_| None,
            dragging: None,
        };
        draw_face(&mut c, &cx);
        c
    }

    /// The status LED is lit while the unit works and dark when it is bypassed
    #[test]
    fn the_led_is_dark_when_bypassed() {
        let (x, y) = PEDAL.layout().led;
        let (on, off) = (face_with(false), face_with(true));
        let p = |c: &Canvas, dx: f32| c.pixel((x + dx) as usize, y as usize);
        for dx in [0.0, 1.5] {
            assert_ne!(p(&on, dx), p(&off, dx), "the LED differs at dx {dx}");
        }
        // lit it is brighter (its red channel), dark it is nearly black
        assert!(p(&on, 0.0)[0] > p(&off, 0.0)[0] + 0.2, "{:?} {:?}", p(&on, 0.0), p(&off, 0.0));
        // the glow around it is gone as well
        assert_ne!(p(&on, 9.0), p(&off, 9.0));
    }

    /// The footswitch's area: the 3PDT's 28 x 40 around the switch, the whole plate on the Compact box
    #[test]
    fn the_footswitch_area_fits_the_pedal() {
        assert_eq!(PEDAL.power_area(), (PEDAL.power().0, PEDAL.power().1, 28.0, 40.0));
        let compact = Pedal::new(PedalKind::Compact, PedalFinish::Powder(0x2d9552), "X");
        let (cx, cy, w, h) = compact.power_area();
        let (px, py, pw, ph) = compact.layout().plate.expect("a plate");
        assert_eq!((cx, cy, w, h), (px + pw / 2.0, py + ph / 2.0, pw, ph));
        assert!(w >= 70.0 && h >= 60.0, "the plate is big: {w} x {h}");
        // and the box is the pedal: the area is inside it
        let (bx, by, bw, bh) = compact.layout().body;
        assert!(cx - w / 2.0 >= bx && cx + w / 2.0 <= bx + bw && cy - h / 2.0 >= by && cy + h / 2.0 <= by + bh);
    }
}
