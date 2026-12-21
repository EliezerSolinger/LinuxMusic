//! Text for the CLAP window (phase F8 of `docs/plano-nucleo-gl-independente.md`).
//!
//! fontdue (pure Rust) rasterizes each glyph to a coverage bitmap. The bitmap goes into the atlas of
//! `lm-gl-core-gl` under `AtlasKey::Glyph` (monochrome, no subpixel, no emoji) and is drawn as one `MonoSprite`
//! per glyph. Nothing here touches gpui or the app's text system.
//!
//! Layout is deliberately simple: one line, pen advances from the font's horizontal metrics, no kerning, no
//! wrapping. Pen positions and baselines are rounded to whole device pixels, and glyphs are always rasterized at
//! subpixel offset 0, so the same text gives the same bytes on every run.
//!
//! The font is `assets/FiraMono-Medium.ttf` (SIL Open Font License 1.1, see `assets/FiraMono-LICENSE`); a copy of the clap-strip one. The panels
//! of the app use Menlo, which is an Apple font and not in this repository, so the window cannot use it.

use lm_gl_core::{Atlas, AtlasError, AtlasKey, Bounds, ContentMask, DrawOrder, FloatKey, MonoSprite, Rgba, Scene, TextureKind};

/// The font compiled into the plugin.
pub const FONT_BYTES: &[u8] = include_bytes!("../../assets/FiraMono-Medium.ttf");
/// `font_id` of the glyph keys of this plugin's font.
pub const FONT_ID: u32 = 0;

/// A loaded font. Read-only after `load`, so it can be shared by every draw call.
pub struct Font {
    inner: fontdue::Font,
}

/// One line of text to draw: `x` is the pen start, `baseline` the y of the baseline (device pixels, top-left
/// origin), `px` the font size in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Label<'a> {
    pub text: &'a str,
    pub px: f32,
    pub x: f32,
    pub baseline: f32,
    pub color: Rgba,
}

impl Font {
    pub fn load() -> Result<Self, String> {
        fontdue::Font::from_bytes(FONT_BYTES, fontdue::FontSettings::default())
            .map(|inner| Self { inner })
            .map_err(|e| format!("cannot read the font: {e}"))
    }

    /// Ascent (baseline to top of the line) and line height, in pixels.
    pub fn line_metrics(&self, px: f32) -> Option<(f32, f32)> {
        self.inner.horizontal_line_metrics(px).map(|m| (m.ascent, m.new_line_size))
    }

    /// Width of `text` on one line, in pixels: the sum of the glyph advances (no kerning).
    pub fn text_width(&self, text: &str, px: f32) -> f32 {
        text.chars().map(|c| self.inner.metrics_indexed(self.inner.lookup_glyph_index(c), px).advance_width).sum()
    }
}

/// Draws `label` as monochrome sprites in `scene`. Every glyph is `order`, clipped by `clip`. Returns the width
/// of the text. The caller calls `scene.finish()` before rendering.
///
/// Glyph tiles are looked up in the atlas first, so a glyph is rasterized and uploaded once per font size.
pub fn draw_label<A: Atlas>(
    font: &Font,
    atlas: &mut A,
    scene: &mut Scene,
    label: &Label,
    order: DrawOrder,
    clip: Bounds,
) -> Result<f32, AtlasError> {
    let px = label.px;
    let baseline = label.baseline.round() as i32;
    let mut pen = label.x;
    for c in label.text.chars() {
        let index = font.inner.lookup_glyph_index(c);
        let metrics = font.inner.metrics_indexed(index, px);
        if metrics.width > 0 && metrics.height > 0 {
            let key = AtlasKey::Glyph {
                font_id: FONT_ID,
                glyph_id: index as u32,
                font_size: FloatKey::new(px),
                subpixel_variant: [0, 0],
                scale_factor: FloatKey::new(1.0),
                is_emoji: false,
                subpixel_rendering: false,
                dilation: 0,
            };
            let tile = match atlas.get(&key) {
                Some(tile) => tile,
                None => {
                    let (_, coverage) = font.inner.rasterize_indexed(index, px);
                    let tile = atlas.allocate(&key, metrics.width as u32, metrics.height as u32, TextureKind::Monochrome)?;
                    atlas.upload(&tile, &coverage)?;
                    tile
                }
            };
            // fontdue: `ymin` is the bottom of the bitmap above the baseline, `xmin` its left edge from the pen
            let left = pen.round() as i32 + metrics.xmin;
            let top = baseline - metrics.ymin - metrics.height as i32;
            scene.push_mono_sprite(MonoSprite {
                order,
                tile,
                bounds: Bounds::new(left as f32, top as f32, metrics.width as f32, metrics.height as f32),
                content_mask: ContentMask { bounds: clip },
                color: label.color,
                ..Default::default()
            });
        }
        pen += metrics.advance_width;
    }
    Ok(pen - label.x)
}
