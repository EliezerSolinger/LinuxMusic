//! The Zyn face's drawing, without text: the orange chassis of a hardware synthesizer, knobs with their silk-screened
//! scale, black keys with a lit edge, the OLED displays and what they plot (the wave, the harmonics, an envelope, a
//! filter response, the build of a PAD). A face is a list of [`Prim`]s, each drawn alone in a small picture that the
//! view caches by what the prim shows, so a knob that turns draws one small picture, not the face.

use crate::rackkit::{KnobKind, RackKnob, draw_knob, gradient_rect};
use crate::raster::{Canvas, Cap, Paint, Rgba};

pub const ORANGE: u32 = 0xe4580e;
pub const ORANGE_HI: u32 = 0xf06a1c;
pub const ORANGE_LO: u32 = 0xc84a08;
pub const WHITE: u32 = 0xfdf6ee;
pub const OLED: u32 = 0x07090a;
pub const OTEXT: u32 = 0xfff0dc;
pub const OORANGE: u32 = 0xff7a1c;
pub const ODIM: u32 = 0x9a6a44;

/// A thing of the face: its box (`x`, `y` of the face, `w`, `h`) and what it draws
#[derive(Clone, Debug, PartialEq)]
pub struct Prim {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// The painted chassis with its cheeks, vents and screws
    Chassis,
    /// A group's outline, broken at the top left by its title of `gap` pixels
    Group {
        gap: f32,
    },
    /// A knob of diameter `d` at `v` (0 to 1), with its scale of dots
    Knob {
        d: u8,
        v: f32,
    },
    /// A black key, lit (`on`) or not, with an arrow on it
    Key {
        on: bool,
        arrow: Option<bool>,
        dim: bool,
    },
    /// The OLED's bezel and glass
    Lcd,
    /// The glass's reflection, over what the display shows
    Glass,
    Led {
        on: bool,
    },
    /// The wave of one cycle, its samples -1 to 1
    Wave {
        vals: Vec<f32>,
    },
    /// Bars 0 to 1; the first `hot` are lit; `cursor` is a bar to mark
    Bars {
        vals: Vec<f32>,
        hot: usize,
        cursor: Option<usize>,
    },
    /// A polyline of points (x, y both 0 to 1, y up), with its handles when `dots`
    Plot {
        pts: Vec<(f32, f32)>,
        dots: bool,
        grid: (u32, u32),
    },
    /// A horizontal bar 0 to 1
    Meter {
        v: f32,
    },
    /// A bar of cells, `done` of them lit, the next one white
    Cells {
        done: usize,
        total: usize,
    },
    /// A spinning arc (the build in progress): `phase` in degrees
    Spinner {
        phase: f32,
    },
    /// A thin rule
    Rule {
        light: bool,
    },
    /// A plate with a thin edge (the loading's box on the display)
    Plate,
}

impl Prim {
    pub fn new(x: f32, y: f32, w: f32, h: f32, what: What) -> Prim {
        Prim { x, y, w, h, what }
    }
}

fn rgba(c: u32, a: f32) -> Rgba {
    Rgba { a, ..Rgba::hex(c) }
}

fn solid(c: u32) -> Paint {
    Paint::Solid(Rgba::hex(c))
}

fn lin(y0: f32, y1: f32, stops: &[(f32, u32)]) -> Paint {
    Paint::Linear { x0: 0.0, y0, x1: 0.0, y1, stops: stops.iter().map(|&(t, c)| (t, Rgba::hex(c))).collect() }
}

fn polyline(c: &mut Canvas, pts: &[(f32, f32)], w: f32, color: Rgba) {
    for p in pts.windows(2) {
        c.line(p[0], p[1], w, Cap::Round, &Paint::Solid(color));
    }
}

fn grid(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, nx: u32, ny: u32) {
    for i in 0..=nx {
        c.fill_rect(x + w * i as f32 / nx as f32 - 0.25, y, 0.5, h, rgba(0xff9a50, 0.13));
    }
    for j in 0..=ny {
        c.fill_rect(
            x,
            y + h * j as f32 / ny as f32 - 0.25,
            w,
            0.5,
            rgba(0xff9a50, if j == ny / 2 { 0.22 } else { 0.13 }),
        );
    }
}

fn screw(c: &mut Canvas, x: f32, y: f32) {
    c.fill_circle(x, y + 1.0, 6.0, &solid(ORANGE_LO));
    c.fill_circle(
        x,
        y,
        5.5,
        &Paint::Radial {
            cx: x - 1.5,
            cy: y - 2.0,
            radius: 8.0,
            stops: vec![(0.0, Rgba::hex(0xd9dce0)), (1.0, Rgba::hex(0x5c6068))],
        },
    );
    c.line((x - 3.2, y + 1.6), (x + 3.2, y - 1.6), 1.3, Cap::Round, &solid(0x2a2c30));
}

fn chassis(c: &mut Canvas, w: f32, h: f32) {
    gradient_rect(c, 0.0, 0.0, w, h, Rgba::hex(0x0b0c0d), Rgba::hex(0x0b0c0d));
    let cw = 30.0;
    c.fill_rrect(
        cw - 6.0,
        0.0,
        w - 2.0 * cw + 12.0,
        h,
        10.0,
        &lin(0.0, h, &[(0.0, ORANGE_HI), (0.5, ORANGE), (1.0, ORANGE_LO)]),
    );
    let mut y = 2.0;
    while y < h {
        c.fill_rect(cw, y, w - 2.0 * cw, 0.5, rgba(0xffffff, 0.025));
        y += 3.0;
    }
    c.fill_rect(cw, 0.0, w - 2.0 * cw, 1.5, rgba(0xffffff, 0.35));
    c.fill_rect(cw, h - 2.0, w - 2.0 * cw, 2.0, rgba(0x000000, 0.25));
    for x in [0.0, w - cw] {
        c.fill_rect(x, 0.0, cw, h, Rgba::hex(0x17181a));
        c.fill_rect(x + if x == 0.0 { cw - 1.5 } else { 0.0 }, 0.0, 1.5, h, rgba(0xffffff, 0.08));
        c.fill_rect(x + 4.0, 0.0, 6.0, h, rgba(0xffffff, 0.04));
        let mut vy = h * 0.5 - 70.0;
        for _ in 0..12 {
            c.fill_rrect(x + 8.0, vy, cw - 16.0, 4.0, 2.0, &solid(0x050506));
            c.fill_rrect(x + 8.0, vy + 4.0, cw - 16.0, 1.0, 0.5, &solid(0x34363a));
            vy += 12.0;
        }
    }
    for (sx, sy) in [(cw + 14.0, 14.0), (w - cw - 14.0, 14.0), (cw + 14.0, h - 14.0), (w - cw - 14.0, h - 14.0)] {
        screw(c, sx, sy);
    }
}

fn group(c: &mut Canvas, w: f32, h: f32, gap: f32) {
    let p = Paint::Solid(rgba(WHITE, 0.8));
    let (r, b) = (w - 1.0, h - 1.0);
    let (x, y) = (1.0, 1.0);
    c.line((x + 8.0, y), (x + 3.0, y), 1.1, Cap::Round, &p);
    c.line((x + 3.0, y), (x, y + 3.0), 1.1, Cap::Round, &p);
    c.line((x, y + 3.0), (x, b - 3.0), 1.1, Cap::Round, &p);
    c.line((x, b - 3.0), (x + 3.0, b), 1.1, Cap::Round, &p);
    c.line((x + 3.0, b), (r - 3.0, b), 1.1, Cap::Round, &p);
    c.line((r - 3.0, b), (r, b - 3.0), 1.1, Cap::Round, &p);
    c.line((r, b - 3.0), (r, y + 3.0), 1.1, Cap::Round, &p);
    c.line((r, y + 3.0), (r - 3.0, y), 1.1, Cap::Round, &p);
    c.line((r - 3.0, y), (x + 16.0 + gap + 8.0, y), 1.1, Cap::Round, &p);
}

/// A knob in a box of its diameter plus the scale's margin
pub const SCALE_MARGIN: f32 = 12.0;

fn knob(c: &mut Canvas, d: u8, value: f32) {
    let m = SCALE_MARGIN;
    let (cx, cy) = (f32::from(d) / 2.0 + m, f32::from(d) / 2.0 + m);
    let r = f32::from(d) / 2.0 + 7.0;
    for i in 0..=10 {
        let a = (-135.0 + 27.0 * i as f32).to_radians();
        let (sx, sy) = (a.sin(), -a.cos());
        let major = i == 0 || i == 5 || i == 10;
        let (r0, r1) = if major { (r - 1.0, r + 4.5) } else { (r, r + 2.8) };
        c.line(
            (cx + sx * r0, cy + sy * r0),
            (cx + sx * r1, cy + sy * r1),
            if major { 1.5 } else { 1.1 },
            Cap::Round,
            &Paint::Solid(rgba(WHITE, 0.95)),
        );
    }
    let k = RackKnob::new(KnobKind::Ribbed, d, 0x15161a, 0xfdf6ee);
    let (kw, kh) = k.size();
    let mut kc = Canvas::new(kw, kh, c.scale);
    draw_knob(&mut kc, k, (value.clamp(0.0, 1.0) * 270.0 - 135.0) as i32, true);
    c.composite(&kc, cx - kw / 2.0, cy - kh / 2.0);
}

fn led(c: &mut Canvas, on: bool) {
    let (x, y) = (11.0, 11.0);
    c.fill_circle(x, y, 4.6, &solid(0x1a0c04));
    if on {
        c.fill_circle(
            x,
            y,
            9.0,
            &Paint::Radial {
                cx: x,
                cy: y,
                radius: 9.0,
                stops: vec![(0.0, rgba(0xffe9a8, 0.55)), (1.0, rgba(0xffe9a8, 0.0))],
            },
        );
        c.fill_circle(
            x,
            y,
            3.6,
            &Paint::Radial {
                cx: x - 0.8,
                cy: y - 0.8,
                radius: 4.0,
                stops: vec![(0.0, Rgba::hex(0xffffff)), (1.0, Rgba::hex(0xffc24a))],
            },
        );
    } else {
        c.fill_circle(x, y, 3.4, &solid(0x5a2a10));
    }
}

fn key(c: &mut Canvas, w: f32, h: f32, on: bool, arrow: Option<bool>, dim: bool) {
    let (x, y) = (2.0, 2.0);
    let (w, h) = (w - 4.0, h - 5.0);
    c.fill_rrect(x - 1.0, y + 1.5, w + 2.0, h + 1.0, 6.0, &solid(0x7a2e06));
    c.fill_rrect(x, y, w, h, 5.0, &solid(0x050506));
    let (top, bot) = if on {
        (0x3a3b3f, 0x1e1f22)
    } else if dim {
        (0x232427, 0x121315)
    } else {
        (0x303135, 0x17181a)
    };
    c.fill_rrect(x + 1.2, y + 1.2, w - 2.4, h - 2.8, 4.0, &lin(y, y + h, &[(0.0, top), (1.0, bot)]));
    c.fill_rect(x + 4.0, y + 1.3, w - 8.0, 1.0, rgba(0xffffff, 0.18));
    if on {
        c.fill_rrect(x + 8.0, y + h - 5.5, w - 16.0, 2.2, 1.0, &solid(0xffc24a));
        c.fill_rrect(
            x + 5.0,
            y + h - 8.0,
            w - 10.0,
            7.0,
            3.0,
            &Paint::Linear {
                x0: 0.0,
                y0: y + h - 8.0,
                x1: 0.0,
                y1: y + h,
                stops: vec![(0.0, rgba(0xffb040, 0.0)), (1.0, rgba(0xffb040, 0.28))],
            },
        );
    }
    if let Some(right) = arrow {
        let (cx, cy, s) = (x + w / 2.0, y + h / 2.0, 7.0);
        let d = if right { 1.0 } else { -1.0 };
        c.fill_polygon(
            &[(cx - d * s * 0.6, cy - s), (cx - d * s * 0.6, cy + s), (cx + d * s * 0.9, cy)],
            &solid(0xe8e8ec),
        );
    }
}

fn lcd(c: &mut Canvas, w: f32, h: f32) {
    let (x, y, w, h) = (8.0, 8.0, w - 16.0, h - 16.0);
    c.fill_rrect(x - 7.0, y - 7.0, w + 14.0, h + 14.0, 10.0, &solid(0x7a2e06));
    c.fill_rrect(
        x - 8.0,
        y - 8.0,
        w + 16.0,
        h + 16.0,
        10.0,
        &lin(y - 8.0, y + h + 8.0, &[(0.0, 0x0a0a0b), (1.0, 0x242528)]),
    );
    c.fill_rrect(x - 3.0, y - 3.0, w + 6.0, h + 6.0, 6.0, &solid(0x000000));
    c.fill_rrect(x, y, w, h, 4.0, &solid(OLED));
    c.fill_rrect(
        x,
        y,
        w,
        h,
        4.0,
        &Paint::Radial {
            cx: x + w * 0.5,
            cy: y + h * 0.4,
            radius: w * 0.7,
            stops: vec![(0.0, rgba(0x3a2010, 0.45)), (1.0, rgba(0x3a2010, 0.0))],
        },
    );
}

fn glass(c: &mut Canvas, w: f32, h: f32) {
    let (x, y, w, h) = (8.0, 8.0, w - 16.0, h - 16.0);
    c.fill_polygon(
        &[(x + 2.0, y + 1.0), (x + w * 0.55, y + 1.0), (x + w * 0.35, y + h * 0.42), (x + 2.0, y + h * 0.42)],
        &Paint::Solid(rgba(0xffffff, 0.035)),
    );
    c.stroke_rrect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 4.0, 1.0, &Paint::Solid(rgba(0xffffff, 0.08)));
}

fn wave(c: &mut Canvas, w: f32, h: f32, vals: &[f32]) {
    grid(c, 0.0, 0.0, w, h, 4, 4);
    if vals.len() < 2 {
        return;
    }
    let m = vals.iter().fold(0.0_f32, |a, &b| a.max(b.abs())).max(0.001);
    let n = vals.len() - 1;
    let pts: Vec<(f32, f32)> =
        vals.iter().enumerate().map(|(i, v)| (w * i as f32 / n as f32, h * 0.5 - v / m * h * 0.44)).collect();
    polyline(c, &pts, 4.2, rgba(OORANGE, 0.2));
    polyline(c, &pts, 1.8, Rgba::hex(0xffb070));
}

fn bars(c: &mut Canvas, w: f32, h: f32, vals: &[f32], hot: usize, cursor: Option<usize>) {
    grid(c, 0.0, 0.0, w, h, 0, 4);
    let n = vals.len().max(1);
    let pitch = w / n as f32;
    for (k, a) in vals.iter().enumerate() {
        let bh = a.clamp(0.0, 1.0) * h * 0.96;
        let bx = k as f32 * pitch + pitch * 0.14;
        let bw = pitch * 0.72;
        let on = k < hot;
        let top = if on { 0xffd08a } else { 0x6a4a30 };
        let bot = if on { 0xe0500c } else { 0x3a2818 };
        c.fill_rect(bx, h - bh, bw, bh, Rgba::hex(bot));
        c.fill_rect(bx, h - bh, bw, (bh * 0.45).min(bh), rgba(top, 0.55));
        c.fill_rect(bx, h - bh, bw, 1.4, Rgba::hex(top));
        if cursor == Some(k) {
            c.fill_rect(bx - 1.0, 0.0, bw + 2.0, h, rgba(0xffffff, 0.12));
        }
    }
}

fn plot(c: &mut Canvas, w: f32, h: f32, pts: &[(f32, f32)], dots: bool, g: (u32, u32)) {
    grid(c, 0.0, 0.0, w, h, g.0, g.1);
    let p: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (x * w, h - y * h)).collect();
    polyline(c, &p, 4.0, rgba(OORANGE, 0.2));
    polyline(c, &p, 1.8, Rgba::hex(0xffb070));
    if dots {
        for q in &p {
            c.fill_circle(q.0, q.1, 3.2, &solid(0xffffff));
        }
    }
}

impl Prim {
    /// Draws the prim alone, in a canvas of its box at `scale`
    pub fn draw(&self, scale: f32) -> Canvas {
        let (w, h) = (self.w, self.h);
        let mut c = Canvas::new(w, h, scale);
        match &self.what {
            What::Chassis => chassis(&mut c, w, h),
            What::Group { gap } => group(&mut c, w, h, *gap),
            What::Knob { d, v } => knob(&mut c, *d, *v),
            What::Key { on, arrow, dim } => key(&mut c, w, h, *on, *arrow, *dim),
            What::Lcd => lcd(&mut c, w, h),
            What::Glass => glass(&mut c, w, h),
            What::Led { on } => led(&mut c, *on),
            What::Wave { vals } => wave(&mut c, w, h, vals),
            What::Bars { vals, hot, cursor } => bars(&mut c, w, h, vals, *hot, *cursor),
            What::Plot { pts, dots, grid } => plot(&mut c, w, h, pts, *dots, *grid),
            What::Meter { v } => {
                c.fill_rrect(0.0, 0.0, w, h, 2.0, &solid(0x24160c));
                c.fill_rrect(
                    0.0,
                    0.0,
                    (w * v.clamp(0.0, 1.0)).max(0.0),
                    h,
                    2.0,
                    &lin(0.0, h, &[(0.0, 0xffb070), (1.0, 0xe0500c)]),
                );
            }
            What::Cells { done, total } => {
                let step = w / (*total).max(1) as f32;
                for i in 0..*total {
                    let x = step * i as f32;
                    let color = if i < *done {
                        if i % 8 == 7 { 0xffd08a } else { 0xff7a1c }
                    } else if i == *done {
                        0xffffff
                    } else {
                        0x33241a
                    };
                    c.fill_rect(x, 0.0, step - 1.6, h, Rgba::hex(color));
                }
            }
            What::Spinner { phase } => {
                let d = w - 4.0;
                c.arc(2.0, 2.0, d, 0.0, 360.0, 3.0, Cap::Round, rgba(OORANGE, 0.18));
                c.arc(2.0, 2.0, d, *phase, 80.0, 3.0, Cap::Round, rgba(0xffb070, 1.0));
            }
            What::Rule { light } => {
                c.fill_rect(0.0, 0.0, w, h.max(1.0), rgba(OORANGE, if *light { 0.2 } else { 0.35 }))
            }
            What::Plate => {
                c.fill_rrect(0.0, 0.0, w, h, 5.0, &solid(0x1a0f08));
                c.stroke_rrect(0.5, 0.5, w - 1.0, h - 1.0, 5.0, 1.0, &Paint::Solid(rgba(OORANGE, 0.55)));
            }
        }
        c
    }

    /// The box of the picture: a knob's reaches beyond its diameter by the scale
    pub fn knob_box(x: f32, y: f32, d: u8) -> (f32, f32, f32) {
        let side = f32::from(d) + 2.0 * SCALE_MARGIN;
        (x - side / 2.0, y - side / 2.0, side)
    }
}
