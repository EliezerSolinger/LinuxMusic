//! The one colour picker (F-GER-010): the same 48-colour palette and the same grid of swatches for a track, a clip,
//! a marker or region and a mixer channel. The palette is the legacy's (`ColorChooser::nicePalette`): 8 hues in 6
//! shades, by column.

use gpui::{Context, Div, SharedString, Window, div, prelude::*, px};

use super::theme::{THEME, c};

/// The 48 colours as 0xRRGGBB
pub fn palette() -> [u32; 48] {
    let mut out = [0u32; 48];
    for x in 0..8 {
        for y in 0..6 {
            // QColor::setHsl: hue in degrees, saturation and lightness 0..255
            let h = (44 * x as i32 - 1).max(0) as f32;
            let s = (150 - 20 * y) as f32 / 255.0;
            let l = (140 - 10 * y) as f32 / 255.0;
            out[6 * x + y] = hsl(h, s, l);
        }
    }
    out
}

/// One of the palette by a seed (the "pick random" of every colour menu)
pub fn random(seed: usize) -> u32 {
    palette()[seed % 48]
}

/// A seed from the clock
pub fn random_seed() -> usize {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos()) as usize
}

fn hsl(h: f32, s: f32, l: f32) -> u32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f32| (((v + m) * 255.0).round().clamp(0.0, 255.0)) as u32;
    (to(r) << 16) | (to(g) << 8) | to(b)
}

/// The grid of 48 swatches: `prefix` names them (`<prefix>-<n>`, for the tests), `current` gets a border, `pick`
/// runs with the colour clicked. `cols` swatches per row, each `size` pixels
pub fn grid<V: 'static>(
    prefix: &'static str,
    current: Option<u32>,
    size: f32,
    cols: u16,
    cx: &Context<V>,
    pick: impl Fn(&mut V, u32, &mut Window, &mut Context<V>) + Clone + 'static,
) -> Div {
    div().grid().grid_cols(cols).gap(px(2.)).children(palette().into_iter().enumerate().map(|(n, color)| {
        let pick = pick.clone();
        div()
            .id(SharedString::from(format!("{prefix}-{n}")))
            .debug_selector(move || format!("{prefix}-{n}"))
            .size(px(size))
            .rounded(px(2.))
            .bg(c(color))
            .cursor_pointer()
            .border_1()
            .border_color(c(if current == Some(color) { THEME.text } else { color }))
            .hover(|d| d.border_color(c(THEME.text)))
            .on_click(cx.listener(move |v, _, window, cx| pick(v, color, window, cx)))
    }))
}
