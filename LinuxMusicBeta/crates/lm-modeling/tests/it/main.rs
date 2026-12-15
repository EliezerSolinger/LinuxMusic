//! One test binary for this crate (consolidated: one link instead of one per file).
//! Each module is a former tests/<name>.rs; the shared helpers stay where they were.
mod acoustic;
mod blend_pot;
mod circuit_limits;
#[path = "../common/mod.rs"]
mod common;
mod couple_body;
mod damper;
mod damper_thump;
mod exciter_pitch_change;
mod fingering;
mod fretting;
mod golden_testmodel;
mod kernel_cpu;
mod loop_t60_rate;
mod noises;
mod piano_pedals;
mod pickup;
mod pickup_adapter;
mod pickup_contact;
mod pickup_network;
mod pickup_silence;
mod rail_read_glide;
mod shared_tone;
mod strum;
mod taps;
mod tremolo;
mod unison;
mod velocity_monotone;
