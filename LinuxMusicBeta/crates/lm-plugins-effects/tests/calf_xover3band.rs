//! Calf X-Over 3 Band: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/xover3band/`, their commands in its README). See `xover_common` for how the cases are made.

lm_plugin::contract_tests!(lm_plugins_effects::calf::xover3band::DESCRIPTOR, "calf-xover3band");

mod xover_common;
use xover_common::{Case, Unit, hot, steady, sweep};

const UNIT: Unit = Unit {
    bands: 3,
    descriptor: &lm_plugins_effects::calf::xover3band::DESCRIPTOR,
    dir: "xover3band",
    label: "XOver3Band",
    freqs: &[150.0, 3000.0],
    frames: 3600,
};

const CASES: &[Case] = &[
    Case { name: "defaults", input: steady, params: &[], mode: "lr4" },
    Case {
        name: "lr8_phase_levels",
        input: sweep,
        params: &[
            ("freq0", 200.0),
            ("freq1", 2500.0),
            ("level", 0.5),
            ("level2", 4.0),
            ("phase1", 1.0),
            ("delay3", 2.5),
        ],
        mode: "lr8",
    },
    Case {
        name: "lr2_hot_inactive",
        input: hot,
        params: &[("active2", 0.0), ("delay1", 7.77), ("level3", 3.0)],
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
