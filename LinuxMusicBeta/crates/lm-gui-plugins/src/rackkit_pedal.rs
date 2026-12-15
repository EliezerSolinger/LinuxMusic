//! The kit's pedal format: a stompbox drawn as a real pedal standing on a pedalboard tray mounted in the rack.
//!
//! A pedal unit is one rack column wide (190 px) and four rack units high (280 px = [`PEDAL_UNITS`]): a shelf the
//! width of the cell, with a rail at the top and one at the bottom (each with its rack screws), a black ribbed
//! pedalboard surface between them, and on it the pedal: a die-cast enclosure seen from above, its input jack on the
//! right and its output jack on the left, each with a short patch-cable stub that runs to the cell's edge at the
//! same height ([`JACK_Y`]) in every pedal, so that two pedals side by side read as one chain: the cable of the
//! right one's output meets the left one's input.
//!
//! Four units tall because a pedal's proportions need it: the largest enclosure (the 125B-like one) is 192 px
//! high, and with the rails, its shadow and the room the cables need, three units (210 px) would crowd it.
//!
//! The footswitch of a pedal is the unit's bypass: [`Pedal::power`] is its centre, which the face's plugin hands to
//! `rack_power` (the rack puts its bypass button over [`Pedal::power_area`]). The status LED is lit while the unit works
//! and dark when bypassed (`SurfaceCx::bypass`; the rack also dims a bypassed unit). A face declares a pedal as a `const`:
//!
//! ```ignore
//! const PEDAL: Pedal = Pedal::new(PedalKind::Standard, PedalFinish::Powder(0x2f9a52), "TUBE DRIVER")
//!     .sub("OVERDRIVE")
//!     .knobs(KnobKind::Davies, 0x161618, 0xf2f0e8, &[PedalKnob::new("drive", "Drive", 0.01), ...]);
//! ```
//!
//! and draws it with [`Pedal::draw`] in its backdrop, places its knobs and switches with [`Pedal::controls`] (or
//! builds the whole `PanelSpec` with [`Pedal::panel`]). A face may carry its unit's real name (the legends are its own).

use crate::rackkit::{
    self as kit, Align, Finish, KnobKind, Plate, RackKnob, SwitchKind, dome, gradient_rect, mix, noise, polar, shade,
    with_alpha,
};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{Control, PanelSpec, SurfDrawFn};
use crate::{RackWidth, rack_size};

/// How many rack units high a pedal's tray is
pub const PEDAL_UNITS: u8 = 4;
/// The tray's size: one rack column wide, [`PEDAL_UNITS`] high
pub const PEDAL_SIZE: (f32, f32) = (190.0, 280.0);
/// The height of every pedal's jacks (and of the patch cables), the same in all so that neighbours' cables meet
pub const JACK_Y: f32 = 70.0;
/// The tray's rails, top and bottom
const RAIL: f32 = 16.0;
/// Where every enclosure's top edge is
const TOP: f32 = JACK_Y - 18.0;

/// The shapes of enclosure
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PedalKind {
    /// A small die-cast box (1590B-like proportions), 94 x 170
    Small,
    /// The classic tall die-cast box (125B-like), 104 x 192
    Standard,
    /// The compact moulded shape: the lower half is a sloped pedal plate with a rubber pad that is the footswitch,
    /// 100 x 176 (a unit of up to three knobs)
    Compact,
    /// A slim small box (the MXR-like one), 76 x 156
    Mini,
    /// A wide box (the big-fuzz one), 130 x 150
    Wide,
}

impl PedalKind {
    /// The enclosure's width and height
    pub const fn size(self) -> (f32, f32) {
        match self {
            PedalKind::Small => (94.0, 170.0),
            PedalKind::Standard => (104.0, 192.0),
            PedalKind::Compact => (100.0, 176.0),
            PedalKind::Mini => (76.0, 156.0),
            PedalKind::Wide => (130.0, 150.0),
        }
    }

    fn radius(self) -> f32 {
        match self {
            PedalKind::Small => 6.0,
            PedalKind::Standard => 7.0,
            PedalKind::Compact => 8.0,
            PedalKind::Mini => 5.5,
            PedalKind::Wide => 8.0,
        }
    }
}

/// How an enclosure is finished; the colour is the paint's
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PedalFinish {
    /// Smooth powder coat, with a soft sheen
    Powder(u32),
    /// Hammertone: a pebbled, dimpled paint
    Hammertone(u32),
    /// Sparkle or metal-flake: glittering flecks in the paint
    Sparkle(u32),
    /// Bare brushed aluminium
    Brushed,
}

impl PedalFinish {
    fn color(self) -> u32 {
        match self {
            PedalFinish::Powder(c) | PedalFinish::Hammertone(c) | PedalFinish::Sparkle(c) => c,
            PedalFinish::Brushed => 0xb4b8bc,
        }
    }
}

/// A knob of a pedal: its parameter, its name (printed in capitals above it), the wheel's step and whether it is log
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PedalKnob {
    pub param: &'static str,
    pub name: &'static str,
    pub step: f64,
    pub log: bool,
}

impl PedalKnob {
    pub const fn new(param: &'static str, name: &'static str, step: f64) -> PedalKnob {
        PedalKnob { param, name, step, log: false }
    }

    /// The same knob on a logarithmic scale
    pub const fn log(self) -> PedalKnob {
        PedalKnob { log: true, ..self }
    }
}

/// A mini toggle of a pedal: a 0/1 parameter and its name
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PedalSwitch {
    pub param: &'static str,
    pub name: &'static str,
}

/// A pedal: its enclosure, its colours, its name and its controls
#[derive(Clone, Copy, Debug)]
pub struct Pedal {
    pub kind: PedalKind,
    pub finish: PedalFinish,
    /// The name printed large on the enclosure (capitals)
    pub name: &'static str,
    /// The line under the name (what kind of effect it is), may be empty
    pub sub: &'static str,
    /// The colour of the printed legends
    pub ink: u32,
    pub led: u32,
    pub knob_kind: KnobKind,
    pub knob_body: u32,
    pub knob_mark: u32,
    pub knobs: &'static [PedalKnob],
    pub switches: &'static [PedalSwitch],
    /// The 0-1 parameter the footswitch is bound to (the pedal's own on/off, MIDI-mappable and automatable) instead
    /// of the rack's bypass; the LED follows it
    pub foot_param: Option<&'static str>,
    /// The footswitch is a long rubber pad across the box's lower part (the Ibanez-style pedal) instead of the 3PDT
    pub pad: bool,
}

/// Where a pedal's parts are, in the tray's pixels
#[derive(Clone, Debug)]
pub struct PedalLayout {
    /// The enclosure's box: x, y, width, height
    pub body: (f32, f32, f32, f32),
    /// Each knob's centre and diameter
    pub knobs: Vec<(f32, f32, u8)>,
    /// The name's centre x and top y, and its size
    pub name: (f32, f32, f32),
    pub led: (f32, f32),
    /// The footswitch's centre (the rack's POWER switch)
    pub foot: (f32, f32),
    /// Each mini toggle's centre
    pub switches: Vec<(f32, f32)>,
    /// The Compact kind's sloped plate (x, y, w, h)
    pub plate: Option<(f32, f32, f32, f32)>,
}

impl Pedal {
    pub const fn new(kind: PedalKind, finish: PedalFinish, name: &'static str) -> Pedal {
        Pedal {
            kind,
            finish,
            name,
            sub: "",
            ink: 0xf2f0e8,
            led: 0xff2a20,
            knob_kind: KnobKind::WhiteLine,
            knob_body: 0x141416,
            knob_mark: 0xf4f2ea,
            knobs: &[],
            switches: &[],
            foot_param: None,
            pad: false,
        }
    }

    pub const fn sub(self, sub: &'static str) -> Pedal {
        Pedal { sub, ..self }
    }

    /// The colour of the printed legends
    pub const fn ink(self, ink: u32) -> Pedal {
        Pedal { ink, ..self }
    }

    /// The status LED's colour (red, green, blue...)
    pub const fn led(self, led: u32) -> Pedal {
        Pedal { led, ..self }
    }

    /// The knobs: their style (body and mark colours) and the list, left to right and top to bottom
    pub const fn knobs(self, kind: KnobKind, body: u32, mark: u32, knobs: &'static [PedalKnob]) -> Pedal {
        Pedal { knob_kind: kind, knob_body: body, knob_mark: mark, knobs, ..self }
    }

    pub const fn switches(self, switches: &'static [PedalSwitch]) -> Pedal {
        Pedal { switches, ..self }
    }

    /// Binds the footswitch to the stepped 0-1 parameter `param` (1 = on): the footswitch toggles it and the LED
    /// follows it. The unit then has no rack POWER (the pedal's own switch is its on/off)
    pub const fn foot_param(self, param: &'static str) -> Pedal {
        Pedal { foot_param: Some(param), ..self }
    }

    /// The footswitch is a long rubber pad across the lower part of the box
    pub const fn pad(self) -> Pedal {
        Pedal { pad: true, ..self }
    }

    /// Where the parts are
    pub fn layout(&self) -> PedalLayout {
        let (bw, bh) = self.kind.size();
        let bx = (PEDAL_SIZE.0 - bw) / 2.0;
        let by = TOP;
        let cx = bx + bw / 2.0;
        let compact = self.kind == PedalKind::Compact;
        let n = self.knobs.len().min(6);
        let wide = self.kind == PedalKind::Wide;
        let small = matches!(self.kind, PedalKind::Mini | PedalKind::Compact);
        let d: u8 = match (n, wide, small) {
            (1, _, false) => 36,
            (1, _, true) => 30,
            (2, _, false) => 30,
            (2, _, true) => 24,
            (_, true, _) => 28,
            (_, _, false) => 26,
            (_, _, true) => 21,
        };
        let row1 = by + if compact { 30.0 } else { 38.0 };
        let gap = f32::from(d) + 15.0;
        let mut knobs = Vec::new();
        let spread = |count: usize, step: f32, y: f32, out: &mut Vec<(f32, f32, u8)>| {
            for i in 0..count {
                out.push((cx + (i as f32 - (count as f32 - 1.0) / 2.0) * step, y, d));
            }
        };
        match (n, wide) {
            (0, _) => {}
            (1, _) => spread(1, 0.0, row1, &mut knobs),
            (2, _) => spread(2, bw * 0.46, row1, &mut knobs),
            (3, true) => spread(3, bw * 0.31, row1, &mut knobs),
            (3, false) if compact => spread(3, bw * 0.30, row1, &mut knobs),
            (3, false) => {
                spread(2, bw * 0.46, row1, &mut knobs);
                spread(1, 0.0, row1 + gap, &mut knobs);
            }
            (4, true) => spread(4, bw * 0.215, row1, &mut knobs),
            (4, false) => {
                spread(2, bw * 0.46, row1, &mut knobs);
                spread(2, bw * 0.46, row1 + gap, &mut knobs);
            }
            (_, _) => {
                let top = n.div_ceil(2);
                spread(top, bw * 0.31, row1, &mut knobs);
                spread(n - top, bw * 0.31, row1 + gap, &mut knobs);
            }
        }
        let knobs_bottom = knobs.iter().map(|k| k.1 + f32::from(k.2) / 2.0).fold(by + 18.0, f32::max);
        let foot_y = if compact { by + bh * 0.5 + 41.0 } else { by + bh - 28.0 };
        let led_y = if compact { by + bh * 0.5 - 8.0 } else { foot_y - 32.0 };
        let size: f32 = match self.kind {
            PedalKind::Mini => 7.5,
            PedalKind::Small => 9.0,
            PedalKind::Wide => 11.5,
            _ => 10.0,
        };
        let size = size.min((bw - 14.0) / (kit::text_width(self.name, 1.0)).max(1.0));
        let name_y = knobs_bottom + 10.0;
        let switch_dx = (bw * 0.34).min(34.0);
        let switches = (0..self.switches.len().min(2))
            .map(|i| (cx + if i == 0 { -switch_dx } else { switch_dx }, if compact { led_y + 1.0 } else { foot_y }))
            .collect();
        PedalLayout {
            body: (bx, by, bw, bh),
            knobs,
            name: (cx, name_y, size),
            led: (cx, led_y),
            foot: (cx, foot_y),
            switches,
            plate: compact.then_some((bx + 6.0, by + bh * 0.5 + 6.0, bw - 12.0, bh * 0.5 - 12.0)),
        }
    }

    /// The footswitch's centre: the unit's POWER (the bypass), for `rack_power`
    pub fn power(&self) -> (f32, f32) {
        self.layout().foot
    }

    /// The footswitch's hit area as the rack's bypass button (centre x, centre y, width, height): around the 3PDT
    /// switch, or on the `Compact` kind the whole plate (the pedal is stepped on anywhere on it)
    pub fn power_area(&self) -> (f32, f32, f32, f32) {
        let l = self.layout();
        match l.plate {
            Some((x, y, w, h)) => (x + w / 2.0, y + h / 2.0, w, h),
            None if self.pad => (l.foot.0, l.foot.1, l.body.2 - 18.0, 40.0),
            None => (l.foot.0, l.foot.1, 28.0, 40.0),
        }
    }

    /// The knobs and mini switches as controls, the tray at `(dx, dy)` on the face (0, 0 on a pedal's own face)
    pub fn controls(&self, dx: f32, dy: f32) -> Vec<Control> {
        let l = self.layout();
        let mut out = Vec::new();
        for (k, &(x, y, d)) in self.knobs.iter().zip(&l.knobs) {
            let mut c = kit::knob(
                k.param,
                x + dx,
                y + dy,
                RackKnob::new(self.knob_kind, d, self.knob_body, self.knob_mark),
                k.step,
                k.name,
                "",
            );
            if k.log {
                c = c.log();
            }
            out.push(c);
        }
        if let Some(param) = self.foot_param {
            let (x, y, w, h) = self.power_area();
            out.push(kit::hotspot_switch(param, x + dx, y + dy, w, h, "Footswitch"));
        }
        for (s, &(x, y)) in self.switches.iter().zip(&l.switches) {
            out.push(kit::switch(s.param, x + dx, y + dy, SwitchKind::MiniToggle, 0x000000, s.name));
        }
        out
    }

    /// The LOW LAT mini toggle ([`kit::low_latency`]) of a pedal whose unit has the choice field `lowLatency`: beside
    /// the status LED, on the side the pedal's own legends leave free, its legend over it in the pedal's ink
    pub fn low_latency(&self) -> Vec<Control> {
        let l = self.layout();
        let dx = (l.body.2 * 0.34).min(34.0);
        kit::low_latency(l.led.0 + dx, l.led.1 + 4.0, SwitchKind::MiniToggle, self.ink, true)
    }

    /// The whole face of a pedal unit: `draw` is the face's backdrop (it calls [`Pedal::draw`]), then the controls
    pub fn panel(&self, plugin: &'static str, draw: SurfDrawFn) -> PanelSpec {
        // a footswitch on a parameter: the backdrop is drawn again when that parameter changes (the LED)
        let backdrop = match self.foot_param {
            Some(p) => kit::readout("face", 0.0, 0.0, PEDAL_SIZE.0, PEDAL_SIZE.1, std::slice::from_ref(Box::leak(Box::new(p))), draw),
            None => kit::backdrop(PEDAL_SIZE.0, PEDAL_SIZE.1, draw),
        };
        let mut controls = vec![backdrop];
        controls.extend(self.controls(0.0, 0.0));
        PanelSpec {
            plugin,
            size: rack_size(PEDAL_UNITS, RackWidth::Quarter),
            background: None,
            view_backgrounds: &[],
            fill: 0x0d0d0f,
            controls,
            labels: vec![],
            file_drop: None,
        }
    }

    /// Draws the tray, the pedal on it and every legend, in a canvas of the tray's size
    pub fn draw(&self, c: &mut Canvas) {
        self.draw_state(c, true);
    }

    /// [`Pedal::draw`] with the status LED lit (`working`) or dark (the unit is bypassed)
    pub fn draw_state(&self, c: &mut Canvas, working: bool) {
        let l = self.layout();
        tray(c);
        let (bx, by, bw, _) = l.body;
        shadow_under(c, l.body, self.kind.radius());
        // the patch cables: the input (right) and the output (left)
        cable(c, bx + bw, 1.0);
        cable(c, bx, -1.0);
        enclosure(c, self);
        // the jacks' legends and the DC jack on the top edge
        let ink = self.ink;
        kit::text_bold(c, bx + bw - 6.0, JACK_Y - 12.0, "IN", 3.6, ink, Align::Right);
        kit::text_bold(c, bx + 6.0, JACK_Y - 12.0, "OUT", 3.6, ink, Align::Left);
        dc_jack(c, bx + bw * 0.5, by);
        // the knobs' legends
        for (k, &(x, y, d)) in self.knobs.iter().zip(&l.knobs) {
            let name = k.name.to_uppercase();
            kit::text_bold(c, x, y - f32::from(d) / 2.0 - 7.2, &name, 4.2, ink, Align::Center);
        }
        // the name and what it is
        let (nx, ny, size) = l.name;
        heavy(c, nx, ny, self.name, size, ink);
        if !self.sub.is_empty() {
            kit::text_bold(c, nx, ny + size + 4.2, self.sub, 3.8, ink, Align::Center);
        }
        // the toggles' legends
        for (s, &(x, y)) in self.switches.iter().zip(&l.switches) {
            kit::text_bold(c, x, y - 21.0, &s.name.to_uppercase(), 3.8, ink, Align::Center);
        }
        if let Some(p) = l.plate {
            boss_plate(c, p, self);
        }
        led(c, l.led, self.led, working);
        if l.plate.is_none() {
            if self.pad {
                foot_pad(c, self.power_area());
            } else {
                footswitch(c, l.foot);
            }
        }
    }
}

// ---- the tray --------------------------------------------------------------------------------------------------

/// The rack shelf: two rails with their screws and a black ribbed pedalboard surface between them
fn tray(c: &mut Canvas) {
    let (w, h) = PEDAL_SIZE;
    c.fill_rect(0.0, 0.0, w, h, Rgba::hex(0x09090a));
    // the ribs of the board: black tubes side by side, each a little lit on top
    let pitch = 9.0;
    let mut y = RAIL + 1.0;
    let mut k = 0;
    while y + pitch <= h - RAIL {
        let tone = noise(k * 3 + 1) * 0.06;
        c.fill_rrect(
            0.0,
            y,
            w,
            pitch - 2.0,
            2.8,
            &Paint::Linear {
                x0: 0.0,
                y0: y,
                x1: 0.0,
                y1: y + pitch - 2.0,
                stops: vec![
                    (0.0, shade(Rgba::hex(0x3c3d42), tone)),
                    (0.35, Rgba::hex(0x232427)),
                    (1.0, Rgba::hex(0x0e0e10)),
                ],
            },
        );
        c.fill_rect(0.0, y + 0.6, w, 0.7, Rgba::alpha(255, 255, 255, 26));
        y += pitch;
        k += 1;
    }
    // the fine grain of the powder coat
    for i in 0..1400u32 {
        let (x, yy) = (noise(i * 2 + 31) * w, RAIL + noise(i * 2 + 32) * (h - 2.0 * RAIL));
        let tone = if noise(i + 5) > 0.5 { Rgba::alpha(255, 255, 255, 18) } else { Rgba::alpha(0, 0, 0, 40) };
        c.fill_circle(x, yy, 0.45, &Paint::Solid(tone));
    }
    // the rails
    for (y, top) in [(0.0, true), (h - RAIL, false)] {
        let mut rail = Canvas::new(w, RAIL, c.scale);
        kit::plate(&mut rail, w, RAIL, Plate { color: 0x303236, finish: Finish::Anodized });
        c.composite(&rail, 0.0, y);
        // the folded lip, and the rack screws in their slots
        let lip = if top { RAIL - 3.0 } else { 3.0 };
        c.fill_rect(0.0, y + lip, w, 0.9, Rgba::alpha(0, 0, 0, 110));
        c.fill_rect(0.0, y + lip + 0.9, w, 0.7, Rgba::alpha(255, 255, 255, 40));
        for (i, x) in [12.0, 178.0].into_iter().enumerate() {
            let yy = y + RAIL / 2.0 + if top { -1.0 } else { 1.0 };
            kit::round_rect(c, x - 6.2, yy - 3.4, 12.4, 6.8, 3.4, Rgba::alpha(0, 0, 0, 200));
            kit::screw(c, x, yy, 3.0, 25.0 + 70.0 * i as f32 + if top { 0.0 } else { 40.0 });
        }
    }
    // the rails cast their shadow on the board, and the board's edge catches the light
    gradient_rect(c, 0.0, RAIL, w, 7.0, Rgba::alpha(0, 0, 0, 150), Rgba::alpha(0, 0, 0, 0));
    gradient_rect(c, 0.0, h - RAIL - 6.0, w, 6.0, Rgba::alpha(0, 0, 0, 0), Rgba::alpha(0, 0, 0, 110));
}

/// The soft shadow of the pedal on the board
fn shadow_under(c: &mut Canvas, body: (f32, f32, f32, f32), r: f32) {
    let (x, y, w, h) = body;
    for k in 0..7 {
        let grow = k as f32 * 1.7;
        let a = 0.085 * (1.0 - k as f32 / 8.0);
        c.fill_rrect(
            x + 2.2 - grow,
            y + 4.0 - grow,
            w + 2.0 * grow,
            h + 2.0 * grow,
            r + grow,
            &Paint::Solid(Rgba { r: 0.0, g: 0.0, b: 0.0, a: a * 3.2 }),
        );
    }
}

/// A patch cable from the jack on the side of the enclosure at `edge` out to the cell's edge: `dir` 1 to the right
/// (the input), -1 to the left (the output)
fn cable(c: &mut Canvas, edge: f32, dir: f32) {
    let y = JACK_Y;
    let at = |d: f32| edge + dir * d;
    let end = if dir > 0.0 { PEDAL_SIZE.0 + 1.0 } else { -1.0 };
    // the cable and its shadow
    c.line((at(24.0), y + 2.4), (end, y + 2.4), 4.6, Cap::Flat, &Paint::Solid(Rgba::alpha(0, 0, 0, 120)));
    c.line((at(24.0), y), (end, y), 4.4, Cap::Flat, &Paint::Solid(Rgba::rgb(22, 22, 24)));
    c.line((at(24.0), y - 1.0), (end, y - 1.0), 1.0, Cap::Flat, &Paint::Solid(Rgba::alpha(255, 255, 255, 52)));
    let span = |c: &mut Canvas, d0: f32, d1: f32, h: f32, top: Rgba, bottom: Rgba| {
        let (a, b) = (at(d0).min(at(d1)), at(d0).max(at(d1)));
        gradient_rect(c, a, y - h / 2.0, b - a, h, top, bottom);
    };
    // the jack's nut and ferrule
    span(c, 0.0, 3.2, 9.0, Rgba::rgb(210, 214, 218), Rgba::rgb(96, 99, 104));
    // the plug: a chrome barrel with grooves, a collar and the boot
    c.fill_rect(at(3.2).min(at(14.0)), y + 3.0, (at(14.0) - at(3.2)).abs(), 1.6, Rgba::alpha(0, 0, 0, 90));
    span(c, 3.2, 14.0, 6.6, Rgba::rgb(236, 238, 240), Rgba::rgb(104, 108, 114));
    for d in [6.0, 8.2, 10.4] {
        c.line((at(d), y - 3.0), (at(d), y + 3.0), 0.6, Cap::Flat, &Paint::Solid(Rgba::alpha(0, 0, 0, 80)));
    }
    span(c, 14.0, 17.0, 7.6, Rgba::rgb(120, 124, 130), Rgba::rgb(52, 54, 58));
    // the boot tapers into the cable
    let boot = [(at(17.0), y - 4.3), (at(24.0), y - 2.4), (at(24.0), y + 2.4), (at(17.0), y + 4.3)];
    c.fill_polygon(&boot, &Paint::Solid(Rgba::rgb(26, 26, 28)));
    c.line((at(17.5), y - 2.9), (at(23.0), y - 1.8), 0.8, Cap::Flat, &Paint::Solid(Rgba::alpha(255, 255, 255, 58)));
}

// ---- the enclosure -----------------------------------------------------------------------------------------------

fn enclosure(c: &mut Canvas, p: &Pedal) {
    let (x, y, w, h) = (p.layout().body.0, p.layout().body.1, p.layout().body.2, p.layout().body.3);
    let r = p.kind.radius();
    let base = Rgba::hex(p.finish.color());
    // the cast edge: a rim a little darker than the paint, lit up left and shaded down right
    c.fill_rrect(x, y, w, h, r, &Paint::Solid(shade(base, -0.5)));
    c.fill_rrect(
        x + 0.6,
        y + 0.6,
        w - 1.2,
        h - 1.2,
        r - 0.6,
        &Paint::Linear {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
            stops: vec![(0.0, shade(base, 0.4)), (0.5, shade(base, -0.1)), (1.0, shade(base, -0.55))],
        },
    );
    // the lid
    let m = 3.2;
    let (lx, ly, lw, lh) = (x + m, y + m, w - 2.0 * m, h - 2.0 * m);
    c.fill_rrect(
        lx,
        ly,
        lw,
        lh,
        r - m * 0.6,
        &Paint::Linear {
            x0: lx,
            y0: ly,
            x1: lx + lw * 0.8,
            y1: ly + lh,
            stops: vec![(0.0, shade(base, 0.1)), (0.55, base), (1.0, shade(base, -0.2))],
        },
    );
    texture(c, p.finish, base, (lx + 2.0, ly + 2.0, lw - 4.0, lh - 4.0));
    // a sheen along the top, and the lid's step
    if !matches!(p.finish, PedalFinish::Brushed) {
        c.fill_rrect(
            lx + 1.0,
            ly + 1.0,
            lw - 2.0,
            lh * 0.34,
            r - m * 0.6,
            &Paint::Linear {
                x0: 0.0,
                y0: ly,
                x1: 0.0,
                y1: ly + lh * 0.34,
                stops: vec![(0.0, Rgba::alpha(255, 255, 255, 40)), (1.0, Rgba::alpha(255, 255, 255, 0))],
            },
        );
    }
    c.stroke_rrect(lx, ly, lw, lh, r - m * 0.6, 0.8, &Paint::Solid(Rgba::alpha(0, 0, 0, 120)));
    c.stroke_rrect(
        lx + 0.8,
        ly + 0.8,
        lw - 1.6,
        lh - 1.6,
        r - m * 0.6 - 0.8,
        0.6,
        &Paint::Solid(Rgba::alpha(255, 255, 255, 36)),
    );
}

/// The paint's texture over the lid (`area`: x, y, w, h)
fn texture(c: &mut Canvas, finish: PedalFinish, base: Rgba, area: (f32, f32, f32, f32)) {
    let (x, y, w, h) = area;
    match finish {
        PedalFinish::Powder(_) => {
            // a fine orange-peel grain
            let count = (w * h / 14.0) as u32;
            for k in 0..count {
                let (px, py) = (x + noise(k * 2 + 501) * w, y + noise(k * 2 + 502) * h);
                let tone = if noise(k + 7) > 0.5 { Rgba::alpha(255, 255, 255, 9) } else { Rgba::alpha(0, 0, 0, 14) };
                c.fill_circle(px, py, 0.5, &Paint::Solid(tone));
            }
        }
        PedalFinish::Hammertone(_) => {
            // dimples: a darker pool with a lit rim up left and a shaded one down right
            let count = (w * h / 11.0) as u32;
            for k in 0..count {
                let (px, py) = (x + 2.0 + noise(k * 2 + 601) * (w - 4.0), y + 2.0 + noise(k * 2 + 602) * (h - 4.0));
                let r = 1.2 + noise(k + 63) * 1.8;
                c.fill_circle(px + r * 0.25, py + r * 0.3, r, &Paint::Solid(Rgba::alpha(0, 0, 0, 22)));
                c.fill_circle(
                    px - r * 0.1,
                    py - r * 0.15,
                    r * 0.82,
                    &Paint::Solid(with_alpha(shade(base, 0.025), 0.9)),
                );
                c.fill_circle(px - r * 0.38, py - r * 0.42, r * 0.34, &Paint::Solid(Rgba::alpha(255, 255, 255, 34)));
                c.fill_circle(px + r * 0.5, py + r * 0.55, r * 0.28, &Paint::Solid(Rgba::alpha(0, 0, 0, 26)));
            }
        }
        PedalFinish::Sparkle(_) => {
            let count = (w * h / 2.8) as u32;
            for k in 0..count {
                let (px, py) = (x + noise(k * 2 + 701) * w, y + noise(k * 2 + 702) * h);
                let r = 0.3 + noise(k + 11).powi(3) * 0.6;
                let n = noise(k + 303);
                let tone = if n > 0.8 {
                    Rgba::alpha(255, 255, 250, 200)
                } else if n > 0.4 {
                    with_alpha(shade(base, 0.55), 0.85)
                } else if n > 0.15 {
                    with_alpha(mix(base, Rgba::rgb(255, 235, 190), 0.5), 0.7)
                } else {
                    Rgba::alpha(0, 0, 0, 90)
                };
                c.fill_circle(px, py, r, &Paint::Solid(tone));
            }
        }
        PedalFinish::Brushed => {
            let rows = (h * c.scale) as u32;
            for k in 0..rows {
                let n = noise(k * 7 + 211);
                let line = if n > 0.5 { Rgba::alpha(255, 255, 255, 255) } else { Rgba::alpha(0, 0, 0, 255) };
                c.fill_rect(x, y + k as f32 / c.scale, w, 1.0 / c.scale, with_alpha(line, (n - 0.5).abs() * 0.34));
            }
            // the light running along the brushing
            gradient_rect(c, x, y, w, h * 0.5, Rgba::alpha(255, 255, 255, 34), Rgba::alpha(255, 255, 255, 0));
        }
    }
}

// ---- parts ---------------------------------------------------------------------------------------------------------

/// Letters made heavier: a display type with a stroke thicker than the kit's bold
fn heavy(c: &mut Canvas, x: f32, y: f32, s: &str, size: f32, color: u32) {
    kit::text_bold(c, x + 0.5, y + 0.6, s, size, 0x000000, Align::Center);
    kit::text_bold(c, x - 0.25, y, s, size, color, Align::Center);
    kit::text_bold(c, x + 0.3, y, s, size, color, Align::Center);
}

/// The 3PDT stomp switch seen from above: washer, hex nut, the bushing and the chrome cap
fn footswitch(c: &mut Canvas, p: (f32, f32)) {
    let (x, y) = p;
    c.fill_circle(x + 1.4, y + 2.6, 15.0, &Paint::Solid(Rgba::alpha(0, 0, 0, 110)));
    c.fill_circle(x, y, 14.0, &dome(p, 14.0, Rgba::rgb(150, 154, 160), 0.35));
    c.stroke_rrect(x - 14.0, y - 14.0, 28.0, 28.0, 14.0, 0.7, &Paint::Solid(Rgba::alpha(0, 0, 0, 120)));
    let hex: Vec<(f32, f32)> = (0..6).map(|k| polar(p, k as f32 * 60.0 + 30.0, 12.6)).collect();
    c.fill_polygon(&hex, &dome(p, 12.6, Rgba::rgb(184, 188, 194), 0.55));
    for k in 0..6 {
        let (a, b) = (hex[k], hex[(k + 1) % 6]);
        c.line(a, b, 0.7, Cap::Flat, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
    }
    c.fill_circle(x, y, 9.6, &Paint::Solid(Rgba::rgb(40, 41, 44)));
    c.fill_circle(x, y, 8.6, &dome(p, 8.6, Rgba::rgb(210, 214, 220), 0.7));
    c.fill_circle(x, y, 6.2, &dome(p, 6.2, Rgba::rgb(188, 192, 198), 0.8));
    c.arc(x - 6.6, y - 6.6, 13.2, 100.0, 70.0, 1.2, Cap::Round, Rgba::alpha(255, 255, 255, 190));
    c.arc(x - 8.6, y - 8.6, 17.2, 100.0, 70.0, 0.8, Cap::Round, Rgba::alpha(255, 255, 255, 90));
}

/// The long rubber footswitch pad (centre x, centre y, width, height): a black ribbed pad in a chrome frame
fn foot_pad(c: &mut Canvas, area: (f32, f32, f32, f32)) {
    let (cx, cy, w, h) = area;
    let (x, y) = (cx - w / 2.0, cy - h / 2.0);
    c.fill_rrect(x - 1.0, y - 0.5, w + 2.0, h + 3.0, 6.0, &Paint::Solid(Rgba::alpha(0, 0, 0, 120)));
    c.fill_rrect(
        x,
        y,
        w,
        h,
        5.0,
        &Paint::Linear {
            x0: 0.0,
            y0: y,
            x1: 0.0,
            y1: y + h,
            stops: vec![(0.0, Rgba::rgb(206, 210, 216)), (0.5, Rgba::rgb(150, 154, 160)), (1.0, Rgba::rgb(92, 95, 100))],
        },
    );
    let (px, py, pw, ph) = (x + 3.0, y + 3.0, w - 6.0, h - 6.0);
    c.fill_rrect(
        px,
        py,
        pw,
        ph,
        3.5,
        &Paint::Linear {
            x0: 0.0,
            y0: py,
            x1: 0.0,
            y1: py + ph,
            stops: vec![(0.0, Rgba::rgb(52, 53, 56)), (0.45, Rgba::rgb(30, 31, 33)), (1.0, Rgba::rgb(16, 16, 18))],
        },
    );
    // the ribs of the rubber
    let mut ry = py + 4.0;
    while ry < py + ph - 3.0 {
        c.fill_rect(px + 4.0, ry, pw - 8.0, 1.0, Rgba::alpha(0, 0, 0, 120));
        c.fill_rect(px + 4.0, ry + 1.0, pw - 8.0, 0.8, Rgba::alpha(255, 255, 255, 22));
        ry += 4.5;
    }
    c.fill_rect(px + 3.0, py + 0.6, pw - 6.0, 0.8, Rgba::alpha(255, 255, 255, 60));
}

/// The status LED in its chrome bezel, lit, with its glow on the paint
fn led(c: &mut Canvas, p: (f32, f32), color: u32, lit: bool) {
    let (x, y) = p;
    let on = Rgba::hex(color);
    if lit {
        for k in 0..5 {
            c.fill_circle(x, y, 11.0 - k as f32 * 1.5, &Paint::Solid(with_alpha(on, 0.05 + k as f32 * 0.012)));
        }
    }
    c.fill_circle(x + 0.5, y + 1.0, 6.0, &Paint::Solid(Rgba::alpha(0, 0, 0, 110)));
    c.fill_circle(x, y, 5.4, &dome(p, 5.4, Rgba::rgb(168, 172, 178), 0.6));
    c.fill_circle(x, y, 3.7, &Paint::Solid(Rgba::rgb(22, 22, 24)));
    // an unlit LED is the dark lens: a hint of its colour, no highlight
    let lens = |v: f32| if lit { v } else { v - 0.78 };
    c.fill_circle(
        x,
        y,
        3.3,
        &Paint::Radial {
            cx: x - 0.6,
            cy: y - 0.7,
            radius: 3.6,
            stops: vec![(0.0, shade(on, lens(0.85))), (0.45, shade(on, lens(0.15))), (1.0, shade(on, lens(-0.35)))],
        },
    );
    c.fill_circle(x - 1.0, y - 1.1, 0.9, &Paint::Solid(Rgba::alpha(255, 255, 255, if lit { 220 } else { 60 })));
}

/// The DC jack on the enclosure's top edge: a black barrel with its silver ring and the hole
fn dc_jack(c: &mut Canvas, x: f32, top: f32) {
    c.fill_rrect(x - 7.5, top - 4.5, 15.0, 8.0, 2.0, &Paint::Solid(Rgba::alpha(0, 0, 0, 90)));
    c.fill_rrect(
        x - 7.0,
        top - 5.0,
        14.0,
        8.0,
        2.0,
        &Paint::Linear {
            x0: 0.0,
            y0: top - 5.0,
            x1: 0.0,
            y1: top + 3.0,
            stops: vec![(0.0, Rgba::rgb(58, 59, 62)), (1.0, Rgba::rgb(16, 16, 18))],
        },
    );
    c.fill_circle(x, top - 1.0, 2.6, &Paint::Solid(Rgba::rgb(6, 6, 7)));
    c.fill_circle(x, top - 1.0, 0.8, &Paint::Solid(Rgba::rgb(150, 154, 160)));
    c.stroke_rrect(x - 7.0, top - 5.0, 14.0, 8.0, 2.0, 0.6, &Paint::Solid(Rgba::alpha(255, 255, 255, 50)));
}

/// The compact shape's sloped plate: the cast plate with its hinge, two screws and the rubber pad that is the
/// footswitch (the switch's centre is the pad's)
fn boss_plate(c: &mut Canvas, plate: (f32, f32, f32, f32), p: &Pedal) {
    let (x, y, w, h) = plate;
    let base = Rgba::hex(p.finish.color());
    // the hinge's gap, dark under the upper panel's edge
    c.fill_rrect(x - 1.5, y - 3.0, w + 3.0, h + 5.0, 6.0, &Paint::Solid(Rgba::alpha(0, 0, 0, 120)));
    c.fill_rrect(
        x,
        y,
        w,
        h,
        5.0,
        &Paint::Linear {
            x0: 0.0,
            y0: y,
            x1: 0.0,
            y1: y + h,
            stops: vec![
                (0.0, shade(base, -0.45)),
                (0.2, shade(base, -0.12)),
                (0.7, shade(base, 0.12)),
                (1.0, shade(base, 0.22)),
            ],
        },
    );
    c.stroke_rrect(x, y, w, h, 5.0, 0.8, &Paint::Solid(Rgba::alpha(255, 255, 255, 60)));
    for sx in [x + 7.0, x + w - 7.0] {
        kit::screw(c, sx, y + 5.0, 2.4, if sx < x + w / 2.0 { 30.0 } else { 100.0 });
    }
    // the rubber pad
    let (px, py, pw, ph) = (x + 8.0, y + 11.0, w - 16.0, h - 19.0);
    c.fill_rrect(px + 0.6, py + 1.2, pw, ph, 4.0, &Paint::Solid(Rgba::alpha(0, 0, 0, 110)));
    c.fill_rrect(
        px,
        py,
        pw,
        ph,
        4.0,
        &Paint::Linear {
            x0: 0.0,
            y0: py,
            x1: 0.0,
            y1: py + ph,
            stops: vec![(0.0, Rgba::rgb(52, 53, 56)), (0.5, Rgba::rgb(30, 31, 33)), (1.0, Rgba::rgb(18, 18, 20))],
        },
    );
    let mut gy = py + 5.0;
    while gy < py + ph - 4.0 {
        c.fill_rect(px + 5.0, gy, pw - 10.0, 1.1, Rgba::alpha(0, 0, 0, 120));
        c.fill_rect(px + 5.0, gy + 1.1, pw - 10.0, 0.7, Rgba::alpha(255, 255, 255, 22));
        gy += 4.2;
    }
    c.stroke_rrect(px, py, pw, ph, 4.0, 0.8, &Paint::Solid(Rgba::alpha(255, 255, 255, 38)));
}

// ---- the pedal knobs and the mini toggle -------------------------------------------------------------------------

/// A small black round knob with a tall flat-topped cylinder and a skirt, a white pointer line across the top (the
/// 1900H-like pedal knob)
pub(crate) fn davies(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    let (cx, cy) = center;
    c.fill_circle(cx, cy, r, &dome(center, r, shade(body, 0.02), 0.28));
    c.arc(cx - r + 0.5, cy - r + 0.5, 2.0 * r - 1.0, 100.0, 80.0, 0.9, Cap::Round, Rgba::alpha(255, 255, 255, 70));
    c.arc(cx - r + 0.5, cy - r + 0.5, 2.0 * r - 1.0, 280.0, 80.0, 0.9, Cap::Round, Rgba::alpha(0, 0, 0, 120));
    // the step from the skirt up to the cylinder
    let top = r * 0.74;
    c.fill_circle(cx + 0.3, cy + 0.5, top + 0.8, &Paint::Solid(Rgba::alpha(0, 0, 0, 120)));
    c.fill_circle(cx, cy, top, &dome(center, top, shade(body, 0.04), 0.4));
    c.arc(cx - top + 0.4, cy - top + 0.4, 2.0 * top - 0.8, 95.0, 80.0, 0.8, Cap::Round, Rgba::alpha(255, 255, 255, 90));
    let (a, b) = (polar(center, angle, top * 0.12), polar(center, angle, top - 0.4));
    c.line(a, b, (r * 0.13).max(1.3), Cap::Round, &Paint::Solid(mark));
}

/// A black knob with a ring of spun silver round its top (the compact pedal's) and a mark on the black
pub(crate) fn silver_ring(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    let (cx, cy) = center;
    c.fill_circle(cx, cy, r, &dome(center, r, body, 0.3));
    let ring = r * 0.86;
    let n = 36;
    for i in 0..n {
        let (a0, a1) = (i as f32 * 360.0 / n as f32, (i + 1) as f32 * 360.0 / n as f32 + 0.8);
        let t = ((((a0 + a1) / 2.0 - 315.0).to_radians() * 2.0).cos() + 1.0) / 2.0;
        let tone = mix(Rgba::rgb(96, 99, 104), Rgba::rgb(238, 240, 242), t.powf(1.5));
        c.fill_polygon(
            &[center, polar(center, a0, ring), polar(center, (a0 + a1) / 2.0, ring + 0.2), polar(center, a1, ring)],
            &Paint::Solid(tone),
        );
    }
    let top = r * 0.68;
    c.fill_circle(cx, cy, top + 0.7, &Paint::Solid(Rgba::alpha(0, 0, 0, 140)));
    c.fill_circle(cx, cy, top, &dome(center, top, shade(body, 0.02), 0.45));
    c.arc(
        cx - top + 0.4,
        cy - top + 0.4,
        2.0 * top - 0.8,
        100.0,
        70.0,
        0.8,
        Cap::Round,
        Rgba::alpha(255, 255, 255, 80),
    );
    c.line(
        polar(center, angle, top * 0.2),
        polar(center, angle, top * 0.95),
        (r * 0.12).max(1.2),
        Cap::Round,
        &Paint::Solid(mark),
    );
}

/// A black knurled cylinder with a flat top and a long white line (the small-box pedal knob)
pub(crate) fn white_line(c: &mut Canvas, center: (f32, f32), r: f32, angle: f32, body: Rgba, mark: Rgba) {
    let (cx, cy) = center;
    c.fill_circle(cx, cy, r, &dome(center, r, shade(body, 0.02), 0.22));
    // the knurling: fine ribs round the edge, each lit on its upper-left side
    let ribs = 28;
    for i in 0..ribs {
        let a = i as f32 * 360.0 / ribs as f32;
        let l = ((a - 315.0).to_radians().cos() + 1.0) / 2.0;
        c.line(
            polar(center, a, r * 0.8),
            polar(center, a, r - 0.2),
            (r * 0.17).max(0.8),
            Cap::Flat,
            &Paint::Solid(with_alpha(shade(body, 0.35 * l - 0.2), 0.9)),
        );
    }
    c.arc(cx - r + 0.4, cy - r + 0.4, 2.0 * r - 0.8, 100.0, 80.0, 0.8, Cap::Round, Rgba::alpha(255, 255, 255, 60));
    let top = r * 0.8;
    c.fill_circle(cx, cy, top, &dome(center, top, shade(body, 0.03), 0.4));
    c.arc(cx - top + 0.4, cy - top + 0.4, 2.0 * top - 0.8, 95.0, 80.0, 0.8, Cap::Round, Rgba::alpha(255, 255, 255, 70));
    c.line(
        polar(center, angle, top * 0.08),
        polar(center, angle, top * 0.96),
        (r * 0.14).max(1.3),
        Cap::Round,
        &Paint::Solid(mark),
    );
}

/// A mini toggle: a chrome hex nut and a small bat that tips up or down
pub(crate) fn mini_toggle(c: &mut Canvas, w: f32, h: f32, on: bool) {
    let (cx, cy) = (w / 2.0, h / 2.0);
    c.fill_circle(cx + 0.4, cy + 0.8, 5.8, &Paint::Solid(Rgba::alpha(0, 0, 0, 100)));
    let hex: Vec<(f32, f32)> = (0..6).map(|k| polar((cx, cy), k as f32 * 60.0 + 30.0, 5.6)).collect();
    c.fill_polygon(&hex, &dome((cx, cy), 5.6, Rgba::rgb(176, 180, 186), 0.55));
    c.fill_circle(cx, cy, 3.4, &Paint::Solid(Rgba::rgb(36, 37, 40)));
    let tip = (cx, cy + if on { -9.0 } else { 9.0 });
    c.line((cx, cy), (tip.0 + 0.5, tip.1 + 0.9), 3.0, Cap::Round, &Paint::Solid(Rgba::alpha(0, 0, 0, 110)));
    c.line((cx, cy), tip, 2.6, Cap::Round, &Paint::Solid(Rgba::rgb(150, 154, 160)));
    c.line((cx - 0.5, cy), (tip.0 - 0.5, tip.1), 1.0, Cap::Round, &Paint::Solid(Rgba::rgb(238, 240, 242)));
    c.fill_circle(tip.0, tip.1, 2.2, &dome(tip, 2.2, Rgba::rgb(214, 218, 222), 0.7));
}
