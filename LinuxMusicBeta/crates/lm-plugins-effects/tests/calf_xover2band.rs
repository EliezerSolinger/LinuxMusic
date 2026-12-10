//! Calf X-Over 2 Band: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/xover2band/`, their commands in its README). See `xover_common` for how the cases are made.

lm_plugin::contract_tests!(lm_plugins_effects::calf::xover2band::DESCRIPTOR, "calf-xover2band");

mod xover_common;
use xover_common::{Case, Unit, clicks, steady, sweep};

const UNIT: Unit = Unit {
    bands: 2,
    descriptor: &lm_plugins_effects::calf::xover2band::DESCRIPTOR,
    dir: "xover2band",
    label: "XOver2Band",
    freqs: &[1000.0],
    // 5000 frames: past the delay ring's end (4801 frames), for the click at frame 4810
    frames: 5000,
};

const CASES: &[Case] = &[
    Case { name: "defaults", input: steady, params: &[], mode: "lr4" },
    Case {
        name: "lr8_delay_phase",
        input: sweep,
        params: &[("freq0", 3000.0), ("level", 2.0), ("level1", 0.5), ("delay2", 5.0), ("phase2", 1.0)],
        mode: "lr8",
    },
    // the longest delay on one band, a short one on the other, over clicks that go round the ring
    Case {
        name: "lr2_clicks_ring",
        input: clicks,
        params: &[("freq0", 400.0), ("delay1", 20.0), ("delay2", 3.3), ("level2", 1.5)],
        mode: "lr2",
    },
];

#[test]
fn it_matches_calf_on_every_case() {
    xover_common::check_against_reference(&UNIT, CASES);
}

#[test]
fn the_main_output_is_the_sum_of_the_bands() {
    xover_common::main_is_the_sum_of_the_bands(&UNIT, &CASES[1]);
}

#[test]
fn a_mono_channel_is_the_unit_with_its_sides_alike() {
    xover_common::mono_channel_is_the_unit_with_both_sides_alike(&UNIT);
}

#[test]
fn write_references_inputs() {
    xover_common::write_references_inputs(&UNIT, CASES);
}
