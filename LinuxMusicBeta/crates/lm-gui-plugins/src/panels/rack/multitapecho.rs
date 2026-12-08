//! Multitap Echo's rack face: a digital multitap echo of the late eighties, 1U. Champagne brushed plate, dark
//! encoders, an amber display that draws the train of taps (as many as the steps knob says, spread over the
//! longest echo) with the steps, the step length and the total time in numbers, and a lit swap button. Its five
//! parameters are on the face; each echo's own level and low-pass are fields, not parameters, and stay in the full
//! panel. The unit has no live frame, so the display is drawn from the parameters alone.

use std::sync::LazyLock;

use crate::raster::{Canvas, Rgba};
use crate::rackkit::{self as kit, Align, Finish, Glass, KnobKind, Plate, RackKnob, SwitchKind};
use crate::spec::{PanelSpec, SurfaceCx};
use crate::{RackWidth, rack_size};

pub const ID: &str = "multitapecho";

const INK: u32 = 0x24201a;
const SOFT: u32 = 0x5a5240;
const KNOB: RackKnob = RackKnob::new(KnobKind::Encoder, 26, 0x2a2a2d, 0xf0e6c8);
const KNOB_Y: f32 = 34.0;
/// Encoders: centre, legend
const KNOBS: [(f32, &str); 4] = [(408.0, "STEPS"), (474.0, "STEP"), (540.0, "FILTER"), (640.0, "DRY")];
const SWITCH: (f32, f32) = (704.0, 31.0);
/// The display's glass
const GLASS: (f32, f32, f32, f32) = (176.0, 13.0, 184.0, 44.0);

fn draw_face(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::plate(c, cx.w, cx.h, Plate { color: 0xcdbf9c, finish: Finish::Brushed });
    // the maker, the model and what it is
    kit::text_bold(c, 18.0, 12.0, "TAPLINE", 12.0, INK, Align::Left);
    kit::rule(c, (18.0, 30.0), (146.0, 30.0), 0.8, INK);
    kit::text(c, 18.0, 35.0, "MULTITAP ECHO", 5.0, INK, Align::Left);
    kit::text(c, 18.0, 45.0, "MODEL MT-32", 4.0, INK, Align::Left);
    kit::text(c, 18.0, 54.0, "32 TAP DIGITAL DELAY", 3.6, SOFT, Align::Left);
    kit::window(c, GLASS.0 - 4.0, GLASS.1 - 4.0, GLASS.2 + 8.0, GLASS.3 + 8.0, 2.0, 0x140a02);
    // the groups, each under a line with its name
    for (from, to, name) in [(380.0, 568.0, "ECHOES"), (616.0, 664.0, "MIX"), (680.0, 728.0, "INPUT")] {
        let mid = (from + to) / 2.0;
        let half = kit::text_width(name, 3.6) / 2.0 + 5.0;
        kit::rule(c, (from, 7.0), (mid - half, 7.0), 0.8, INK);
        kit::rule(c, (mid + half, 7.0), (to, 7.0), 0.8, INK);
        kit::text(c, mid, 5.0, name, 3.6, INK, Align::Center);
    }
    for (x, name) in KNOBS {
        kit::scale(c, (x, KNOB_Y), 17.0, 11, 2.0, INK);
        kit::text(c, x, 55.0, name, 4.2, INK, Align::Center);
    }
    // the second words of the legends that need them
    kit::text(c, KNOBS[0].0, 62.0, "COUNT", 3.5, SOFT, Align::Center);
    kit::text(c, KNOBS[1].0, 62.0, "LENGTH", 3.5, SOFT, Align::Center);
    kit::text(c, KNOBS[2].0, 62.0, "POLES", 3.5, SOFT, Align::Center);
    kit::text(c, KNOBS[3].0, 62.0, "LEVEL", 3.5, SOFT, Align::Center);
    kit::text(c, SWITCH.0, 55.0, "SWAP L-R", 4.2, INK, Align::Center);
    kit::screw(c, 744.0, 10.0, 1.4, 35.0);
    kit::screw(c, 744.0, 60.0, 1.4, 120.0);
    kit::text(c, 748.0, 33.0, "0417", 3.5, SOFT, Align::Right);
}

/// The display: a train of taps, one bar per step, with the numbers beside it
fn draw_display(c: &mut Canvas, cx: &SurfaceCx<'_>) {
    kit::glass(c, 0.0, 0.0, cx.w, cx.h, Glass::Amber);
    let steps = (cx.param)("steps").round().clamp(4.0, 32.0);
    let ms = (cx.param)("stepLength");
    let stages = (cx.param)("lowpassStages").round();
    let (_, lit, unlit) = Glass::Amber.colors();
    // the picture: the thirty-two slots faint, the dry sound on the left, the taps lit
    let (x0, x1, base) = (8.0, 102.0, 30.0);
    for k in 0..32 {
        let x = x0 + 6.0 + (x1 - x0 - 6.0) * k as f32 / 31.0;
        c.fill_rect(x - 0.5, base - 2.0, 1.0, 2.0, Rgba::hex(unlit));
    }
    c.fill_rect(x0 - 0.5, base - 18.0, 1.6, 18.0, Rgba::hex(lit));
    for k in 1..=steps as usize {
        let x = x0 + 6.0 + (x1 - x0 - 6.0) * k as f32 / steps as f32;
        c.fill_rect(x - 0.9, base - 12.0, 1.8, 12.0, Rgba::alpha(255, 164, 30, 60));
        c.fill_rect(x - 0.5, base - 12.0, 1.0, 12.0, Rgba::hex(lit));
    }
    c.fill_rect(x0 - 2.0, base + 1.0, x1 - x0 + 6.0, 0.8, Rgba::hex(lit));
    kit::lcd_text(c, x0 - 2.0, 35.0, "DRY", 3.6, Glass::Amber, Align::Left);
    kit::lcd_text(c, x1 + 3.0, 35.0, "TAPS", 3.6, Glass::Amber, Align::Right);
    // the numbers
    kit::lcd_text(c, 112.0, 4.0, "STEPS", 3.6, Glass::Amber, Align::Left);
    kit::seg7(c, 176.0, 3.0, &kit::number(steps as f64, 0, 2), 11.0, Glass::Amber);
    kit::lcd_text(c, 112.0, 18.0, "STEP MS", 3.6, Glass::Amber, Align::Left);
    let digits = if ms < 10.0 { kit::number(ms, 1, 3) } else { kit::number(ms, 0, 3) };
    kit::seg7(c, 176.0, 17.0, &digits, 11.0, Glass::Amber);
    kit::lcd_text(c, 112.0, 35.0, &format!("LP {}", stages as i32), 3.6, Glass::Amber, Align::Left);
    kit::lcd_text(c, 176.0, 35.0, &format!("{} MS", ((steps as f64 * ms / 5.0).round() * 5.0) as i32), 3.6, Glass::Amber, Align::Right);
}

pub static FACE: LazyLock<PanelSpec> = LazyLock::new(|| PanelSpec {
    plugin: ID,
    size: rack_size(1, RackWidth::Full),
    background: None,
    view_backgrounds: &[],
    fill: 0xcdbf9c,
    controls: vec![
        kit::backdrop(760.0, 70.0, draw_face),
        kit::readout("display", GLASS.0, GLASS.1, GLASS.2, GLASS.3, &["steps", "stepLength", "lowpassStages"], draw_display),
        kit::knob("steps", KNOBS[0].0, KNOB_Y, KNOB, 1.0, "Steps", ""),
        kit::knob("stepLength", KNOBS[1].0, KNOB_Y, KNOB, 1.0, "Step length", "ms").log(),
        kit::knob("lowpassStages", KNOBS[2].0, KNOB_Y, KNOB, 1.0, "Low-pass stages", ""),
        kit::knob("dryGain", KNOBS[3].0, KNOB_Y, KNOB, 0.5, "Dry gain", "dB"),
        kit::switch("swapInputs", SWITCH.0, SWITCH.1, SwitchKind::LedButton, 0xffa41e, "Swap inputs"),
    ],
    labels: vec![],
    file_drop: None,
});
