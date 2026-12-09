//! A plugin's faceplate as a picture, without a window and without a node: what the "Add effect" window shows on each
//! card. It is the unit's front as the rack draws it, at the parameters' defaults: the rack face when the plugin has
//! one ([`crate::rack_face`]), else its own panel when that is a rack unit (the Guitarix units and the analog
//! classics). The drawing is the CPU painter's ([`crate::rackkit::paint_controls`]) and an artwork file's SVG goes
//! through GPUI's renderer, so the whole thing can run on a background thread: [`render`] takes what it needs by value
//! and touches no view.
//!
//! The fixed texts of a panel (its `labels`) are drawn by GPUI at paint time, not by the painter, so a picture of a
//! unit that has them lacks those words; the faces draw their legends with the kit's stroke font and have them.

use std::sync::Arc;

use gpui::{DevicePixels, RenderImage, SvgRenderer, SvgSize, size};

use crate::raster::{Canvas, Rgba};
use crate::spec::PanelSpec;

/// The default parameters of a plugin: `(key, default, min, max)`, as its schema gives them
pub type Defaults = Vec<(&'static str, f64, f64, f64)>;

/// The panel the plugin's faceplate is drawn from: its rack face, else its own panel when that is a rack unit, else
/// its own panel when it has an artwork (a panel of its own look: the picture is its background)
fn spec_of(plugin: &str) -> Option<&'static PanelSpec> {
    crate::rack_face(plugin).or_else(|| {
        crate::panels::spec(plugin).filter(|s| crate::rack_format_of(s.size).is_some() || s.background.is_some())
    })
}

/// Whether the plugin has a faceplate to draw
pub fn has_faceplate(plugin: &str) -> bool {
    spec_of(plugin).is_some()
}

/// The faceplate's size in the rack's pixels (its proportions), `None` for a plugin without one
pub fn faceplate_size(plugin: &str) -> Option<(f32, f32)> {
    spec_of(plugin).map(|s| s.size)
}

/// The faceplate of `plugin` at its default parameters, `width` device pixels wide (its height follows its
/// proportions); `None` for a plugin without a faceplate, or when drawing it failed. Pure: safe off the main thread
pub fn render(plugin: &str, defaults: &Defaults, width: u32, svg: &SvgRenderer) -> Option<Arc<RenderImage>> {
    let spec = spec_of(plugin)?;
    let scale = width as f32 / spec.size.0;
    // a drawing that panics (a surface that expects a live frame) is a card without its picture, not a dead thread
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw(spec, defaults, scale, svg))).ok().flatten()
}

fn draw(spec: &PanelSpec, defaults: &Defaults, scale: f32, svg: &SvgRenderer) -> Option<Arc<RenderImage>> {
    let mut out = Canvas::new(spec.size.0, spec.size.1, scale);
    out.fill_rect(0.0, 0.0, spec.size.0, spec.size.1, Rgba::hex(spec.fill));
    if let Some(bg) = spec.background_of(0) {
        if bg.is_svg() {
            let parsed = svg.parse_svg(bg.bytes).ok()?;
            let target = size(DevicePixels(out.width as i32), DevicePixels(out.height as i32));
            let image = svg.render_parsed(&parsed, SvgSize::ExactSize(target)).ok()?;
            let bytes = image.as_bytes(0)?;
            let drawn = image.size(0);
            out.draw_bgra_premultiplied(bytes, drawn.width.0 as usize, drawn.height.0 as usize);
        } else {
            out.pixmap(crate::assets::image(bg), 0.0, 0.0, false);
        }
    }
    // (only a rack unit has controls the painter draws as the rack does; a panel of its own look is its artwork)
    if crate::rack_face(spec.plugin).is_some() || crate::rack_format_of(spec.size).is_some() {
        let params = |key: &str| defaults.iter().find(|p| p.0 == key).map_or((0.0, 0.0, 1.0), |p| (p.1, p.2, p.3));
        crate::rackkit::paint_controls(&mut out, spec, &params, &[]);
    }
    Some(out.into_image())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every plugin with a faceplate draws one, as wide as asked and as high as its format says; the pictures are
    /// saved to be looked at when `LM_THUMBS=<dir>` is set
    #[test]
    fn every_faceplate_draws() {
        let svg = SvgRenderer::new(Arc::new(()));
        let mut ids: Vec<&str> = crate::panels::rack::FACES.iter().map(|(id, _)| *id).collect();
        ids.extend(crate::plugins_with_panels());
        ids.sort_unstable();
        ids.dedup();
        let dir = std::env::var_os("LM_THUMBS").map(std::path::PathBuf::from);
        let mut drawn = 0;
        for id in ids {
            let Some((w, h)) = faceplate_size(id) else { continue };
            let image = render(id, &Vec::new(), 420, &svg).unwrap_or_else(|| panic!("{id}: no picture"));
            let got = image.size(0);
            assert_eq!(got.width.0, 420, "{id}");
            assert_eq!(got.height.0, (h * 420.0 / w).ceil() as i32, "{id}");
            assert!(image.as_bytes(0).unwrap().iter().any(|b| *b != 0), "{id}: blank");
            if let Some(dir) = &dir {
                std::fs::create_dir_all(dir).unwrap();
                let (bytes, n) = (image.as_bytes(0).unwrap(), got.width.0 as u32);
                let mut rgba = image::RgbaImage::new(n, got.height.0 as u32);
                for (i, p) in bytes.chunks_exact(4).enumerate() {
                    rgba.put_pixel(i as u32 % n, i as u32 / n, image::Rgba([p[2], p[1], p[0], p[3]]));
                }
                rgba.save(dir.join(format!("{id}.png"))).unwrap();
            }
            drawn += 1;
        }
        assert!(drawn >= 26, "the faces and the rack panels: {drawn}");
    }

    #[test]
    fn a_plugin_without_a_face_has_no_picture() {
        assert!(!has_faceplate("scale"));
        assert!(render("scale", &Vec::new(), 100, &SvgRenderer::new(Arc::new(()))).is_none());
    }
}

#[cfg(test)]
mod crash_hunt {
    use super::*;

    /// The picture thread is a background one with a small stack: every faceplate draws on one
    #[test]
    fn every_faceplate_draws_on_a_small_stack() {
        let mut ids: Vec<&'static str> = crate::panels::rack::FACES.iter().map(|(id, _)| *id).collect();
        ids.extend(crate::plugins_with_panels());
        ids.sort_unstable();
        ids.dedup();
        std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || {
                let svg = SvgRenderer::new(Arc::new(()));
                for id in ids {
                    eprintln!("{id}");
                    let _ = render(id, &Vec::new(), 440, &svg);
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
