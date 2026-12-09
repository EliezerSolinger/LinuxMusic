//! The graphs Calf's plugins draw into their LCD screens (`<line-graph>`): the screen with its grid is the
//! backdrop's; what a unit draws over it is its hook here ([`hook`]). A unit that has none shows the empty screen with
//! its grid. Graphs here are computed from the parameters (a response curve) or, when they are waveforms, would come
//! from the live frame: none of the ports gives a frame layout for them yet, so they stay empty.

use super::layout::text_w;
use super::reg::{GraphKind, ScreenKind, Wd};
use crate::raster::{Canvas, Cap, Paint, Rgba};
use crate::spec::{SurfText, SurfaceCx};

/// The level lines of the screen: 24 dB at the top, 12 dB apart
pub fn level_y(h: f32, db: f32) -> f32 {
    h * (0.12 + 0.01 * (24.0 - db))
}

/// The hook of a unit's graph: what it draws over its screen, by the unit and the graph's `param` in the XML
pub fn hook(unit: &str, param: &str) -> Option<GraphKind> {
    match (unit, param) {
        ("transientdesigner", "hipass") => Some(GraphKind::Response),
        _ => None,
    }
}

/// The magnitude in dB of `n` 12 dB/octave Butterworth sections (a `Off`, `12db`, `24db`, `36db` mode is 0..3 of them)
fn sections(mode: &str) -> f64 {
    match mode {
        "12db" => 1.0,
        "24db" => 2.0,
        "36db" => 3.0,
        _ => 0.0,
    }
}

/// Draws the unit's curve over its screen
pub fn draw(c: &mut Canvas, cx: &SurfaceCx<'_>, kind: GraphKind, d: &Wd) {
    if kind != GraphKind::Response {
        return;
    }
    let (hp, lp) = ((cx.param)("hipass"), (cx.param)("lopass"));
    let hp_n = sections((cx.field)("hp_mode").as_text().unwrap_or("off"));
    let lp_n = sections((cx.field)("lp_mode").as_text().unwrap_or("off"));
    let (w, h) = (cx.w, cx.h);
    let paint = Paint::Solid(Rgba { r: 0.15, g: 0.2, b: 0.0, a: 0.9 });
    let mut last: Option<(f32, f32)> = None;
    let steps = w as usize;
    for i in 0..steps {
        let f = 20.0 * 1000f64.powf(i as f64 / steps as f64);
        let mut power = 1.0f64;
        if hp_n > 0.0 {
            power /= 1.0 + (hp / f).powf(4.0 * hp_n);
        }
        if lp_n > 0.0 {
            power /= 1.0 + (f / lp).powf(4.0 * lp_n);
        }
        let db = (10.0 * power.max(1e-12).log10()) as f32;
        let y = level_y(h, db.max(-60.0));
        let pt = (i as f32, y);
        if let Some(l) = last {
            c.line(l, pt, 1.5 * d.k.max(0.8), Cap::Flat, &paint);
        }
        last = Some(pt);
    }
}

/// The legends of the screen (the level lines' dB), right aligned
pub fn texts(cx: &SurfaceCx<'_>, kind: ScreenKind, d: &Wd) -> Vec<SurfText> {
    let px = 8.0 * d.k;
    let mut out = Vec::new();
    if kind == ScreenKind::Plain {
        return out;
    }
    for i in 0..8 {
        let db = 24 - 12 * i;
        let text = format!("{db} dB");
        let y = level_y(cx.h, db as f32) - 2.0 * d.k;
        let x = cx.w - 4.0 * d.k - text_w(&text, px);
        out.push(SurfText { x, y, px, text, color: 0x3a4a00, centered: false });
    }
    if kind == ScreenKind::Frequency {
        for (f, name) in [(100.0f32, "100 Hz"), (1000.0, "1 kHz"), (10000.0, "10 kHz")] {
            let pos = (f / 20.0).log10() / 3.0;
            out.push(SurfText {
                x: cx.w * pos + 3.0 * d.k,
                y: cx.h - 4.0 * d.k,
                px,
                text: name.to_owned(),
                color: 0x3a4a00,
                centered: false,
            });
        }
    }
    out
}
