//! The classic analog units (docs/analogicos.md): each a plugin on its circuit, solved at each sample by
//! `lm_dsp::circuit` (or linearized, in its economy mode), each instance its own unit (the `unit` field, drawn when
//! it is inserted), mono on a mono channel and the unit's own stereo version on a stereo one.

#![forbid(unsafe_code)]

mod api550_plugin;
mod lowlat;
pub mod altec436;
pub mod api2500;
pub mod api550a;
pub mod api550b;
pub mod api560;
pub mod dbx160x;
pub mod dbx231;
pub mod dbx_xl;
pub mod distressor;
pub mod dynacomp;
pub mod emt140;
pub mod fairchild670;
pub mod fender6g15;
pub mod gates_sta_level;
pub mod pultec_eqp1a;
pub mod pultec_eqh2;
pub mod pultec_hlf3c;
pub mod pultec_meq5;
pub mod manley_slam;
pub mod rca_ba6a;
pub mod bad_hg2;
pub mod bad_hg2_plugin;
pub mod bad_hg2ms;
pub mod re201;
pub mod ssl_bus_comp;
pub mod la2a;
pub mod mdx1400;
pub mod memoryman;
pub mod neve33609;
pub mod neve1073;
pub mod neve1084;
pub mod dd3;
pub mod ce2;
pub mod klon;
pub mod bd2;
pub mod ocd;
pub mod phase90;
pub mod ts808;
pub mod urei1176;
pub mod vx2000;

use lm_plugin::Descriptor;

/// Every analog unit
pub static ALL: &[&Descriptor] = &[&la2a::DESCRIPTOR, &urei1176::DESCRIPTOR, &fairchild670::DESCRIPTOR, &dbx160x::DESCRIPTOR, &dbx_xl::xl166::DESCRIPTOR, &dbx_xl::xl266::DESCRIPTOR, &pultec_eqp1a::DESCRIPTOR, &pultec_meq5::DESCRIPTOR, &dbx231::DESCRIPTOR, &re201::DESCRIPTOR, &pultec_eqh2::DESCRIPTOR, &pultec_hlf3c::DESCRIPTOR, &emt140::DESCRIPTOR, &fender6g15::DESCRIPTOR, &memoryman::DESCRIPTOR, &vx2000::DESCRIPTOR, &mdx1400::DESCRIPTOR, &distressor::DESCRIPTOR, &ts808::DESCRIPTOR, &klon::DESCRIPTOR, &ocd::DESCRIPTOR, &bd2::DESCRIPTOR, &ce2::DESCRIPTOR, &phase90::DESCRIPTOR, &dynacomp::DESCRIPTOR, &dd3::DESCRIPTOR, &neve1073::DESCRIPTOR, &neve1084::DESCRIPTOR, &neve33609::DESCRIPTOR, &api550a::DESCRIPTOR, &api550b::DESCRIPTOR, &api560::DESCRIPTOR, &api2500::DESCRIPTOR];
