//! Upright (double) bass: an acoustic placeholder. Sources and confidence: docs/baixo-lm-models.md section 4.
//!
//! Known: string length 105 cm (41.3 in) for this model **[brief]**; orchestral basses run about 1050-1100 mm
//! **[src: Wikipedia, scale length]**; 3/4 basses are about 105 cm **[src: retailer]**. Four or five strings, tuned in
//! fourths E1-A1-D2-G2 **[src: Wikipedia, Double bass]**, fretless. Gut (now largely steel), steel and nylon strings
//! **[src: Wikipedia]**; pizzicato and arco; a piezo under the bridge through a 1/4 in cable and a microphone are the
//! two amplification routes **[src: Wikipedia]**.
//!
//! The strings: the steel orchestral set is the model's, and `UPRIGHT_GUT` the gut variation (`components`
//! `STEEL_ORCHESTRAL_UPRIGHT_E1`, `GUT_UPRIGHT_E1`: [guess] gauges and decays at 105 cm, tensions by Mersenne).
//! The fingerboard is ebony **[general practice]**, now a `Wood`. Not here, and needed before this model can sound:
//! the acoustic stage (the body's radiation and the mic setup: `ModelPreset` has no mic slot yet), the body's mass and
//! air cavity (no hollow-body model), the piezo option (a `ModelPreset` has no second rig for it). The body slot is the
//! spruce top, the only wood of the body the components know; the back and sides are maple **[src: general]**;
//! the mass is unknown and left at the root default, which is an electric value, not this instrument's.

use crate::Family;
use crate::components::{GUT_UPRIGHT_E1, NeckDefO, STEEL_ORCHESTRAL_UPRIGHT_E1, WOOD_SPRUCE_TOP, Wood};
use crate::model_preset::{ModelPreset, Pick};
use crate::preset::Layer;

/// String length (scale), metres: 105 cm **[brief; retailer and Wikipedia range agree]**.
pub const SCALE_M: Option<f32> = Some(1.05);
/// Frets: none, fretless **[src]**.
pub const FRETS: u8 = 0;

/// The neck of a fretless bass at 105 cm, with an ebony fingerboard **[general practice]**.
pub static UPRIGHT_NECK: Layer<NeckDefO> = Layer::root(
    "neck-upright-105",
    NeckDefO {
        scale_length_m: Some(1.05),
        frets: Some(FRETS),
        neck_wood: Some(Wood::Maple),
        board_wood: Some(Wood::Ebony),
        ..NeckDefO::NONE
    },
);

/// The upright, a placeholder. Strings, pickups and bridge are left at the root defaults on purpose (see the module
/// docs). Year 0: no single date.
pub static UPRIGHT: ModelPreset = ModelPreset {
    maker: "",
    year: 0,
    blurb: "Acoustic double bass, 105 cm string length, fretless. Placeholder: the acoustic stage is not built yet.",
    strings: Pick::Use(&STEEL_ORCHESTRAL_UPRIGHT_E1),
    body: Pick::Use(&WOOD_SPRUCE_TOP),
    neck: Pick::Use(&UPRIGHT_NECK),
    controls: Some(super::ACOUSTIC_CONTROLS),
    ..ModelPreset::root("bass.upright", "Upright bass", Family::Bass)
};

/// The upright with gut strings (the older set).
pub static UPRIGHT_GUT: ModelPreset = ModelPreset {
    strings: Pick::Use(&GUT_UPRIGHT_E1),
    ..ModelPreset::over("bass.upright-gut", "Upright bass, gut strings", &UPRIGHT)
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::StringMaterial;
    use crate::preset::Resolve;

    #[test]
    fn steel_and_gut_sets_at_105_cm_follow_mersenne_and_their_materials() {
        for (m, mat) in [(&UPRIGHT, StringMaterial::Steel), (&UPRIGHT_GUT, StringMaterial::Gut)] {
            let s = m.resolve().strings;
            assert_eq!(s.material, mat, "{}", m.key);
            assert!(!s.is_mixed());
            // T = mu (2 L f)^2 for the E1 at 105 cm
            let want = f64::from(s.linear_density_kg_m) * (2.0 * 1.05 * 41.203f64).powi(2);
            assert!((f64::from(s.tension_n) - want).abs() / want < 0.01, "{}: {} vs {want}", m.key, s.tension_n);
        }
        let steel = UPRIGHT.resolve().strings;
        let gut = UPRIGHT_GUT.resolve().strings;
        assert!(steel.inharm_scale > gut.inharm_scale, "steel is stiffer than gut");
    }

    #[test]
    fn the_fingerboard_is_ebony() {
        assert_eq!(UPRIGHT.resolve().neck.board_wood, Wood::Ebony);
    }
}
