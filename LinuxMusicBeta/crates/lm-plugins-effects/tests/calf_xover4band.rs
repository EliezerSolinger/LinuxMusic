//! Calf X-Over 4 Band: the contract, and the A/B against Calf's own code (`tools/ladspa-ab`, the references in
//! `tests/data/calf/xover4band/`, their commands in its README). See `xover_common` for how the cases are made.

lm_plugin::contract_tests!(lm_plugins_effects::calf::xover4band::DESCRIPTOR, "calf-xover4band");

mod xover_common;
use xover_common::{Case, Unit, hot, steady, sweep};

const UNIT: Unit = Unit {
    bands: 4,
    descriptor: &lm_plugins_effects::calf::xover4band::DESCRIPTOR,
    dir: "xover4band",
    label: "XOver4Band",
    freqs: &[50.0, 500.0, 5000.0],
    frames: 2400,
};

const CASES: &[Case] = &[
    Case { name: "defaults", input: steady, params: &[], mode: "lr4" },
    Case {
        name: "lr8_delays_phase",
        input: sweep,
        params: &[
            ("freq0", 80.0),
            ("freq1", 800.0),
            ("freq2", 6000.0),
            ("delay1", 1.0),
            ("delay2", 2.5),
            ("delay4", 10.0),
            ("phase3", 1.0),
        ],
        mode: "lr8",
    },
    // the second transition set under the first (it is held 10% above it), the last band off, a hot signal
    Case {
        name: "lr2_clamped_hot",
        input: hot,
        params: &[("freq0", 500.0), ("freq1", 300.0), ("freq2", 5000.0), ("active4", 0.0), ("level4", 2.0)],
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
