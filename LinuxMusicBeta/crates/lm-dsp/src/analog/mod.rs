//! The classic analog units (docs/analogicos.md), each its circuit solved at each sample ([`crate::circuit`]) with
//! what no netlist holds (an optical cell, a tape, a spring) modeled from its physics beside it.

pub mod bd2;
pub mod ce2;
pub mod dbx160x;
pub mod dbx160x_fit;
pub mod dbx231;
pub mod dd3;
pub mod dbx_xl;
pub mod distressor;
pub mod emt140;
pub mod fender6g15;
pub mod fender6g15_fit;
pub mod fairchild670;
pub mod fairchild670_fit;
pub mod pultec_eqp1a;
pub mod pultec_eqp1a_fit;
pub mod pultec_eqh2;
pub mod pultec_hlf3c;
pub mod pultec_meq5;
pub mod re201;
pub mod sections;
pub mod spring;
pub mod klon;
pub mod la2a;
pub mod la2a_fit;
pub mod mdx1400;
pub mod memoryman;
pub mod network;
pub mod noise;
pub mod ocd;
pub mod phase90;
pub mod t4;
pub mod ts808;
pub mod urei1176;
pub mod urei1176_fit;
pub mod vx2000;
