//! Upright (double) bass: an acoustic placeholder. Sources and confidence: docs/baixo-lm-models.md section 4.
//!
//! Known: string length 105 cm (41.3 in) for this model **[brief]**; orchestral basses run about 1050-1100 mm
//! **[src: Wikipedia, scale length]**; 3/4 basses are about 105 cm **[src: retailer]**. Four or five strings, tuned in
//! fourths E1-A1-D2-G2 **[src: Wikipedia, Double bass]**, fretless. Gut (now largely steel), steel and nylon strings
//! **[src: Wikipedia]**; pizzicato and arco; a piezo under the bridge through a 1/4 in cable and a microphone are the
//! two amplification routes **[src: Wikipedia]**.
//!
//! Not here, and needed before this model can sound: the acoustic stage (the body's radiation and the mic setup:
//! `ModelPreset` has no mic slot yet), the gut/steel string sets (no layer in `components`), the body's mass and
//! air cavity (no hollow-body model), the piezo option (a `ModelPreset` has no second rig for it). The body slot is the
//! spruce top, the only wood of the body the components know; the back and sides are maple **[src: general]**;
//! the mass is unknown. The strings and body slots are NOT set beyond that: unknown fields inherit the root defaults,
//! which are electric values and must not be read as this instrument's.

use crate::Family;
use crate::components::{NeckDefO, WOOD_SPRUCE_TOP, Wood};
use crate::model_preset::{ModelPreset, Pick};
use crate::preset::Layer;

/// String length (scale), metres: 105 cm **[brief; retailer and Wikipedia range agree]**.
pub const SCALE_M: Option<f32> = Some(1.05);
/// Frets: none, fretless **[src]**.
pub const FRETS: u8 = 0;

/// The neck of a fretless bass at 105 cm; the fingerboard is ebony in practice, which `Wood` does not have (gap: the
/// board is left at the root default, rosewood).
pub static UPRIGHT_NECK: Layer<NeckDefO> = Layer::root(
    "neck-upright-105",
    NeckDefO { scale_length_m: Some(1.05), frets: Some(FRETS), neck_wood: Some(Wood::Maple), ..NeckDefO::NONE },
);

/// The upright, a placeholder. Strings, pickups and bridge are left at the root defaults on purpose (see the module
/// docs). Year 0: no single date.
pub static UPRIGHT: ModelPreset = ModelPreset {
    maker: "",
    year: 0,
    blurb: "Acoustic double bass, 105 cm string length, fretless. Placeholder: the acoustic stage is not built yet.",
    body: Pick::Use(&WOOD_SPRUCE_TOP),
    neck: Pick::Use(&UPRIGHT_NECK),
    controls: Some(super::ACOUSTIC_CONTROLS),
    ..ModelPreset::root("bass.upright", "Upright bass", Family::Bass)
};
