//! Fill of a quad or a path: a solid colour or a two-stop linear gradient.

use crate::geom::Rgba;

/// One colour stop of a gradient. `percentage` runs from 0.0 to 1.0 along the gradient line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColorStop {
    pub color: Rgba,
    pub percentage: f32,
}

/// The fill of a primitive. The gpui `Background` also has pattern fills (not modelled in F1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Background {
    Solid(Rgba),
    LinearGradient { angle_deg: f32, from: ColorStop, to: ColorStop },
}

impl Default for Background {
    fn default() -> Self {
        Background::Solid(Rgba::TRANSPARENT)
    }
}
