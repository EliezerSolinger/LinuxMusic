//! The scene shared by the examples: one of every primitive.
use std::borrow::Cow;

use gpui::{
    AtlasKey, Background, Bounds, BorderStyle, ContentMask, Corners, DevicePixels, Edges, Hsla,
    ImageId, MonochromeSprite, Path, PlatformAtlas, PolychromeSprite, Quad, RenderImageParams,
    RenderSvgParams, ScaledPixels, Scene, Shadow, TransformationMatrix, Underline, point, px,
    radians, size, linear_gradient, linear_color_stop,
};

pub const W: i32 = 900;
pub const H: i32 = 560;

fn sp(v: f32) -> ScaledPixels {
    ScaledPixels(v)
}
fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<ScaledPixels> {
    Bounds { origin: point(sp(x), sp(y)), size: size(sp(w), sp(h)) }
}
fn mask() -> ContentMask<ScaledPixels> {
    ContentMask { bounds: bounds(0.0, 0.0, W as f32, H as f32) }
}
fn hsla(h: f32, s: f32, l: f32, a: f32) -> Hsla {
    Hsla { h, s, l, a }
}
fn quad(b: Bounds<ScaledPixels>, bg: impl Into<Background>, border: Hsla, radius: f32, width: f32, style: BorderStyle) -> Quad {
    Quad {
        order: 0,
        border_style: style,
        bounds: b,
        content_mask: mask(),
        background: bg.into(),
        border_color: border,
        corner_radii: Corners::all(sp(radius)),
        border_widths: Edges::all(sp(width)),
    }
}


pub fn build_scene(atlas: &dyn PlatformAtlas) -> Scene {
    // Monochrome tile: a ring with a bright dot, 64x64 R8 coverage.
    let mono_tile = atlas
        .get_or_insert_with(
            AtlasKey::Svg(RenderSvgParams { path: "ring".into(), size: size(DevicePixels(64), DevicePixels(64)) }),
            &mut || {
                let mut data = vec![0u8; 64 * 64];
                for y in 0..64 {
                    for x in 0..64 {
                        let dx = x as f32 - 31.5;
                        let dy = y as f32 - 31.5;
                        let d = (dx * dx + dy * dy).sqrt();
                        let ring = (1.0 - ((d - 24.0).abs() - 3.0).clamp(0.0, 1.0)).max(0.0);
                        // A bar from the centre upwards makes the rotation visible.
                        let bar = if dx.abs() < 2.5 && dy < 0.0 && dy > -22.0 { 1.0 } else { 0.0 };
                        data[y * 64 + x] = (ring.max(bar) * 255.0) as u8;
                    }
                }
                Ok(Some((size(DevicePixels(64), DevicePixels(64)), Cow::Owned(data))))
            },
        )
        .unwrap()
        .unwrap();

    // Polychrome tile: BGRA, premultiplied gradient square with a transparent border.
    let poly_tile = atlas
        .get_or_insert_with(AtlasKey::Image(RenderImageParams { image_id: ImageId(7), frame_index: 0 }), &mut || {
            let mut data = vec![0u8; 64 * 64 * 4];
            for y in 0..64usize {
                for x in 0..64usize {
                    let i = (y * 64 + x) * 4;
                    let inside = x > 3 && x < 60 && y > 3 && y < 60;
                    let a = if inside { 255u8 } else { 0 };
                    data[i] = (x * 4) as u8; // B
                    data[i + 1] = (y * 4) as u8; // G
                    data[i + 2] = 255 - (x * 2) as u8; // R
                    data[i + 3] = a;
                }
            }
            Ok(Some((size(DevicePixels(64), DevicePixels(64)), Cow::Owned(data))))
        })
        .unwrap()
        .unwrap();

        let mut scene = Scene::default();
        // Page background
        scene.insert_primitive(quad(bounds(0.0, 0.0, W as f32, H as f32), hsla(0.6, 0.1, 0.12, 1.0), hsla(0.0, 0.0, 0.0, 0.0), 0.0, 0.0, BorderStyle::Solid));
        // Rounded quad with border
        scene.insert_primitive(quad(bounds(20.0, 20.0, 160.0, 90.0), hsla(0.58, 0.6, 0.45, 1.0), hsla(0.0, 0.0, 1.0, 1.0), 16.0, 3.0, BorderStyle::Solid));
        // Dashed border, transparent fill
        scene.insert_primitive(quad(bounds(200.0, 20.0, 160.0, 90.0), hsla(0.0, 0.0, 0.0, 0.0), hsla(0.12, 0.9, 0.6, 1.0), 12.0, 2.0, BorderStyle::Dashed));
        // Linear gradient, 45 degrees
        scene.insert_primitive(quad(
            bounds(380.0, 20.0, 160.0, 90.0),
            linear_gradient(45.0, linear_color_stop(hsla(0.9, 0.8, 0.55, 1.0), 0.0), linear_color_stop(hsla(0.55, 0.8, 0.5, 1.0), 1.0)),
            hsla(0.0, 0.0, 0.0, 0.0), 8.0, 0.0, BorderStyle::Solid,
        ));
        // Plain unrounded quad
        scene.insert_primitive(quad(bounds(560.0, 20.0, 80.0, 90.0), hsla(0.33, 0.7, 0.4, 1.0), hsla(0.0, 0.0, 0.0, 0.0), 0.0, 0.0, BorderStyle::Solid));
        // Semi transparent quad over it
        scene.insert_primitive(quad(bounds(600.0, 50.0, 80.0, 90.0), hsla(0.0, 0.9, 0.5, 0.5), hsla(0.0, 0.0, 0.0, 0.0), 20.0, 0.0, BorderStyle::Solid));

        // Drop shadow + quad on top
        scene.insert_primitive(Shadow {
            order: 0, blur_radius: sp(14.0), bounds: bounds(40.0, 150.0, 140.0, 80.0), corner_radii: Corners::all(sp(12.0)),
            content_mask: mask(), color: hsla(0.0, 0.0, 0.0, 0.8), element_bounds: bounds(40.0, 150.0, 140.0, 80.0),
            element_corner_radii: Corners::all(sp(12.0)), inset: 0, pad: 0,
        });
        scene.insert_primitive(quad(bounds(40.0, 150.0, 140.0, 80.0), hsla(0.1, 0.1, 0.85, 1.0), hsla(0.0, 0.0, 0.0, 0.0), 12.0, 0.0, BorderStyle::Solid));
        // Inset shadow
        scene.insert_primitive(quad(bounds(220.0, 150.0, 140.0, 80.0), hsla(0.1, 0.1, 0.85, 1.0), hsla(0.0, 0.0, 0.0, 0.0), 12.0, 0.0, BorderStyle::Solid));
        scene.insert_primitive(Shadow {
            order: 0, blur_radius: sp(10.0), bounds: bounds(228.0, 158.0, 124.0, 64.0), corner_radii: Corners::all(sp(8.0)),
            content_mask: mask(), color: hsla(0.0, 0.0, 0.0, 0.7), element_bounds: bounds(220.0, 150.0, 140.0, 80.0),
            element_corner_radii: Corners::all(sp(12.0)), inset: 1, pad: 0,
        });

        // Underlines
        scene.insert_primitive(Underline { order: 0, pad: 0, bounds: bounds(400.0, 160.0, 140.0, 4.0), content_mask: mask(), color: hsla(0.0, 0.0, 1.0, 1.0), thickness: sp(2.0), wavy: false.into() });
        scene.insert_primitive(Underline { order: 0, pad: 0, bounds: bounds(400.0, 190.0, 140.0, 8.0), content_mask: mask(), color: hsla(0.0, 0.9, 0.6, 1.0), thickness: sp(2.0), wavy: true.into() });

        // Monochrome sprites: plain, rotated 30 degrees about its centre, scaled 1.5x and rotated -60.
        let centre = |cx: f32, cy: f32| bounds(cx - 32.0, cy - 32.0, 64.0, 64.0);
        let mono = |b: Bounds<ScaledPixels>, color: Hsla, t: TransformationMatrix| MonochromeSprite {
            order: 0, pad: 0, tile: mono_tile, bounds: b, content_mask: mask(), color, transformation: t,
        };
        scene.insert_primitive(mono(centre(60.0, 330.0), hsla(0.12, 0.9, 0.6, 1.0), TransformationMatrix::unit()));
        let rot_about = |cx: f32, cy: f32, deg: f32, scale: f32| {
            TransformationMatrix::unit()
                .translate(point(sp(cx), sp(cy)))
                .rotate(radians(deg.to_radians()))
                .scale(size(scale, scale))
                .translate(point(sp(-cx), sp(-cy)))
        };
        scene.insert_primitive(mono(centre(160.0, 330.0), hsla(0.5, 0.8, 0.6, 1.0), rot_about(160.0, 330.0, 30.0, 1.0)));
        scene.insert_primitive(mono(centre(280.0, 330.0), hsla(0.85, 0.8, 0.65, 1.0), rot_about(280.0, 330.0, -60.0, 1.5)));
        scene.insert_primitive(mono(centre(400.0, 330.0), hsla(0.0, 0.0, 1.0, 1.0), rot_about(400.0, 330.0, 90.0, 1.0)));

        // Polychrome sprites: plain, rounded with opacity, grayscale.
        let poly = |b: Bounds<ScaledPixels>, radius: f32, opacity: f32, gray: bool| PolychromeSprite {
            order: 0, pad: 0, tile: poly_tile, grayscale: gray.into(), opacity, bounds: b, content_mask: mask(), corner_radii: Corners::all(sp(radius)),
            transformation: TransformationMatrix::unit(),
        };
        scene.insert_primitive(poly(bounds(500.0, 290.0, 80.0, 80.0), 0.0, 1.0, false));
        scene.insert_primitive(poly(bounds(600.0, 290.0, 80.0, 80.0), 28.0, 0.7, false));
        scene.insert_primitive(poly(bounds(700.0, 290.0, 80.0, 80.0), 0.0, 1.0, true));

        // Paths: a filled triangle and a curved shape.
        let mut p = Path::new(point(px(40.0), px(470.0)));
        p.line_to(point(px(140.0), px(400.0)));
        p.line_to(point(px(240.0), px(470.0)));
        p.line_to(point(px(40.0), px(470.0)));
        let mut p = p.scale(1.0);
        p.color = hsla(0.4, 0.8, 0.5, 1.0).into();
        p.content_mask = mask();
        scene.insert_primitive(p);

        let mut p = Path::new(point(px(300.0), px(470.0)));
        p.curve_to(point(px(460.0), px(470.0)), point(px(380.0), px(380.0)));
        p.line_to(point(px(300.0), px(470.0)));
        let mut p = p.scale(1.0);
        p.color = linear_gradient(90.0, linear_color_stop(hsla(0.05, 0.9, 0.55, 1.0), 0.0), linear_color_stop(hsla(0.7, 0.9, 0.55, 1.0), 1.0));
        p.content_mask = mask();
        scene.insert_primitive(p);

        // Clipping: a quad clipped by a small content mask
        let mut clipped = quad(bounds(500.0, 410.0, 200.0, 100.0), hsla(0.0, 0.8, 0.5, 1.0), hsla(0.0, 0.0, 0.0, 0.0), 10.0, 0.0, BorderStyle::Solid);
        clipped.content_mask = ContentMask { bounds: bounds(520.0, 420.0, 120.0, 60.0) };
        scene.insert_primitive(clipped);
        scene.finish();
        scene
    
}
