//! The registry: one entry per plugin with its own panel. To add one: its file, its line in `ALL`.

use crate::spec::PanelSpec;

pub mod ampandir;
pub mod altec436;
pub mod manley_slam;
pub mod rca_ba6a;
pub mod bad_hg2;
pub mod bad_hg2_plugin;
pub mod bad_hg2ms;
pub mod amplifikation;
pub mod baixo_lm;
pub mod bitinvader;
pub mod calf;
pub mod chaososc;
pub mod cmtanalogue;
pub mod cmtorgan;
pub mod cmtphasemod;
pub mod compressor;
pub mod crossovereq;
pub mod delay;
pub mod effects;
pub mod emt140;
pub mod eq;
pub mod freeboy;
pub mod frequencyshifter;
pub mod granularpitchshifter;
pub mod guitarix;
mod guitarix_units;
mod guitarix_looks;
pub mod kicker;
pub mod dbx160x;
pub mod api560;
pub mod dbx231;
pub mod dbx_xl;
pub mod distressor;
pub mod fairchild670;
pub mod gates_sta_level;
pub mod fender6g15;
pub mod pultec_eqp1a;
pub mod pultec_eqh2;
pub mod pultec_hlf3c;
pub mod pultec_meq5;
pub mod neve1073;
pub mod neve1084;
pub mod api2500;
pub mod ssl_bus_comp;
pub mod api550;
pub mod re201;
pub mod la2a;
pub mod urei1176;
pub mod neve33609;
pub mod vx2000;
pub mod lb302;
pub mod lomm;
pub mod mallets;
pub mod mdx1400;
pub mod memoryman;
pub mod monstro;
pub mod multitapecho;
pub mod nes;
pub mod opulenz;
pub mod organic;
pub mod rack;
pub mod oscilloscope;
pub mod sampler;
mod sampler_wave;
pub mod sfxr;
pub mod shapers;
pub mod sid;
pub mod slicert;
pub mod slewdistortion;
pub mod spectrumanalyzer;
pub mod syndrum;
pub mod tripleoscillator;
pub mod vectorscope;
pub mod vibed;
pub mod watsyn;
pub mod xpressive;

type SpecFn = fn() -> &'static PanelSpec;

/// `plugin id → panel`
pub static ALL: &[(&str, SpecFn)] = &[
    (tripleoscillator::ID, || &tripleoscillator::PANEL),
    (baixo_lm::ID, || &baixo_lm::PANEL),
    (ampandir::ID, || &ampandir::PANEL),
    (amplifikation::ID, || &amplifikation::PANEL),
    (mallets::ID, || &mallets::PANEL),
    (bitinvader::ID, || &bitinvader::PANEL),
    (kicker::ID, || &kicker::PANEL),
    (chaososc::ID, || &chaososc::PANEL),
    (cmtorgan::ID, || &cmtorgan::PANEL),
    (cmtanalogue::ID, || &cmtanalogue::PANEL),
    (cmtphasemod::ID, || &cmtphasemod::PANEL),
    ("bitcrush", || &effects::BITCRUSH_PANEL),
    ("bassbooster", || &effects::BASSBOOSTER_PANEL),
    ("reverbsc", || &effects::REVERBSC_PANEL),
    ("flanger", || &effects::FLANGER_PANEL),
    ("amplifier", || &effects::AMPLIFIER_PANEL),
    ("stereomatrix", || &effects::STEREOMATRIX_PANEL),
    ("dualfilter", || &effects::DUALFILTER_PANEL),
    (lb302::ID, || &lb302::PANEL),
    (sid::ID, || &sid::PANEL),
    (organic::ID, || &organic::PANEL),
    (sfxr::ID, || &sfxr::PANEL),
    (nes::ID, || &nes::PANEL),
    (freeboy::ID, || &freeboy::PANEL),
    (opulenz::ID, || &opulenz::PANEL),
    (frequencyshifter::ID, || &frequencyshifter::PANEL),
    (granularpitchshifter::ID, || &granularpitchshifter::PANEL),
    (lomm::ID, || &lomm::PANEL),
    (crossovereq::ID, || &crossovereq::PANEL),
    (delay::ID, || &delay::PANEL),
    (la2a::ID, || &la2a::PANEL),
    (altec436::ID, || &altec436::PANEL),
    (rca_ba6a::ID, || &rca_ba6a::PANEL),
    (manley_slam::ID, || &manley_slam::PANEL),
    (bad_hg2::ID, || &bad_hg2::PANEL),
    (bad_hg2_plugin::ID, || &bad_hg2_plugin::PANEL),
    (bad_hg2ms::ID, || &bad_hg2ms::PANEL),
    (fairchild670::ID, || &fairchild670::PANEL),
    (gates_sta_level::ID, || &gates_sta_level::PANEL),
    (dbx160x::ID, || &dbx160x::PANEL),
    (api560::ID, || &api560::PANEL),
    (dbx231::ID, || &dbx231::PANEL),
    (dbx_xl::ID_166, || &dbx_xl::PANEL_166),
    (dbx_xl::ID_266, || &dbx_xl::PANEL_266),
    (pultec_eqp1a::ID, || &pultec_eqp1a::PANEL),
    (pultec_meq5::ID, || &pultec_meq5::PANEL),
    (neve1073::ID, || &neve1073::PANEL),
    (neve1084::ID, || &neve1084::PANEL),
    (api2500::ID, || &api2500::PANEL),
    (ssl_bus_comp::ID, || &ssl_bus_comp::PANEL),
    (api550::ID_A, || &api550::PANEL_A),
    (api550::ID_B, || &api550::PANEL_B),
    (pultec_eqh2::ID, || &pultec_eqh2::PANEL),
    (pultec_hlf3c::ID, || &pultec_hlf3c::PANEL),
    (re201::ID, || &re201::PANEL),
    (emt140::ID, || &emt140::PANEL),
    (fender6g15::ID, || &fender6g15::PANEL),
    (memoryman::ID, || &memoryman::PANEL),
    (vx2000::ID, || &vx2000::PANEL),
    (mdx1400::ID, || &mdx1400::PANEL),
    (distressor::ID, || &distressor::PANEL),
    (urei1176::ID, || &urei1176::PANEL),
    (neve33609::ID, || &neve33609::PANEL),
    (compressor::ID, || &compressor::PANEL),
    (eq::ID, || &eq::PANEL),
    (monstro::ID, || &monstro::PANEL),
    (vibed::ID, || &vibed::PANEL),
    (watsyn::ID, || &watsyn::PANEL),
    (xpressive::ID, || &xpressive::PANEL),
    (sampler::ID, || &sampler::PANEL),
    (slicert::ID, || &slicert::PANEL),
    (syndrum::ID, || &syndrum::PANEL),
    (slewdistortion::ID, || &slewdistortion::PANEL),
    (multitapecho::ID, || &multitapecho::PANEL),
    (oscilloscope::ID, || &oscilloscope::PANEL),
    (vectorscope::ID, || &vectorscope::PANEL),
    (spectrumanalyzer::ID, || &spectrumanalyzer::PANEL),
    (shapers::DYNAMICS_ID, || &shapers::DYNAMICS_PANEL),
    (shapers::WAVESHAPER_ID, || &shapers::WAVESHAPER_PANEL),
];

pub fn spec(plugin: &str) -> Option<&'static PanelSpec> {
    if let Some(p) = guitarix::spec(plugin) {
        return Some(p);
    }
    ALL.iter().find(|(id, _)| *id == plugin).map(|(_, f)| f())
}

/// Every panel's images (the asset test decodes them all)
pub static ASSETS: &[&[&crate::assets::Asset]] = &[
    tripleoscillator::ASSETS,
    amplifikation::ASSETS,
    bitinvader::ASSETS,
    kicker::ASSETS,
    effects::ASSETS,
    lb302::ASSETS,
    sid::ASSETS,
    organic::ASSETS,
    sfxr::ASSETS,
    nes::ASSETS,
    frequencyshifter::ASSETS,
    granularpitchshifter::ASSETS,
    lomm::ASSETS,
    mallets::ASSETS,
    crossovereq::ASSETS,
    delay::ASSETS,
    la2a::ASSETS,
    altec436::ASSETS,
    rca_ba6a::ASSETS,
    manley_slam::ASSETS,
    bad_hg2::ASSETS,
    bad_hg2_plugin::ASSETS,
    bad_hg2ms::ASSETS,
    fairchild670::ASSETS,
    gates_sta_level::ASSETS,
    dbx160x::ASSETS,
    api560::ASSETS,
    dbx231::ASSETS,
    dbx_xl::ASSETS,
    pultec_eqp1a::ASSETS,
    pultec_meq5::ASSETS,
    neve1073::ASSETS,
    neve1084::ASSETS,
    api2500::ASSETS,
    ssl_bus_comp::ASSETS,
    api550::ASSETS,
    pultec_eqh2::ASSETS,
    pultec_hlf3c::ASSETS,
    re201::ASSETS,
    emt140::ASSETS,
    fender6g15::ASSETS,
    memoryman::ASSETS,
    vx2000::ASSETS,
    mdx1400::ASSETS,
    distressor::ASSETS,
    urei1176::ASSETS,
    neve33609::ASSETS,
    compressor::ASSETS,
    eq::ASSETS,
    monstro::ASSETS,
    vibed::ASSETS,
    watsyn::ASSETS,
    xpressive::ASSETS,
    sampler::ASSETS,
    slicert::ASSETS,
    slewdistortion::ASSETS,
    multitapecho::ASSETS,
    oscilloscope::ASSETS,
    spectrumanalyzer::ASSETS,
    shapers::DYNAMICS_ASSETS,
    shapers::WAVESHAPER_ASSETS,
];
