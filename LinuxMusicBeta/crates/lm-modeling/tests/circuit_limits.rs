//! The wiring network's capacity (pickup/circuit.rs): a schematic the solver cannot hold is an error, not a clamped
//! or dropped network.

use lm_dsp::analog::network::{MAX_NODES, MAX_PARTS};
use lm_modeling::pickup::circuit::{BassCut, CircuitError, check_layout};
use lm_modeling::pickup::{
    Bleed, CoilElectrical, Load, MAX_COILS, MAX_POSITIONS, MAX_TONES, MAX_UNITS, MAX_VOLUMES, PickupCircuit,
    PotSpec, SwitchPosition, Taper, ToneSpec, UnitHookup, UnitSpec, WiringControls, WiringSchematic,
};

/// The largest schematic the caps allow: four units on four volume pots (each with a treble bleed), four tones and
/// the bass cut in circuit, every unit on in the one position.
fn largest() -> (WiringSchematic, [CoilElectrical; MAX_COILS], WiringControls) {
    let unit = |i: u8| UnitSpec { first_coil: i, n_coils: 1, mutual_k: 0.0, volume: i, tone: Some(i) };
    let on = SwitchPosition { units: [UnitHookup::ON; MAX_UNITS], bass_cut: true };
    let pot = PotSpec {
        ohms: 250_000.0,
        taper: Taper::Audio,
        bleed: Some(Bleed { cap_f: 1e-9, series_ohm: 150_000.0, parallel_ohm: 0.0 }),
    };
    let tone = ToneSpec { pot_ohms: 250_000.0, taper: Taper::Audio, cap_f: 22e-9, on_sum: false };
    let sch = WiringSchematic {
        n_units: MAX_UNITS as u8,
        units: [unit(0), unit(1), unit(2), unit(3)],
        n_positions: 1,
        positions: [on; MAX_POSITIONS],
        n_volumes: MAX_VOLUMES as u8,
        volumes: [pot; MAX_VOLUMES],
        n_tones: MAX_TONES as u8,
        tones: [tone; MAX_TONES],
        bass_cut: Some(BassCut { cap_f: 47e-9, shunt_ohm: 1.0e6 }),
    };
    let coils = [CoilElectrical::new(6000.0, 2.4, 100e-12); MAX_COILS];
    (sch, coils, WiringControls::default())
}

#[test]
fn the_layout_check_refuses_a_network_past_the_solver() {
    assert_eq!(check_layout(MAX_NODES, MAX_NODES - 1, MAX_NODES), Ok(()));
    assert_eq!(
        check_layout(MAX_NODES + 1, MAX_NODES, MAX_NODES),
        Err(CircuitError::TooManyNodes { nodes: MAX_NODES + 1, limit: MAX_NODES })
    );
}

#[test]
fn the_layout_check_refuses_a_load_off_the_network() {
    // the audit's case: the node count was clamped but the load node was left past the end
    assert_eq!(check_layout(5, 7, MAX_NODES), Err(CircuitError::LoadNodeOutOfRange { node: 7, nodes: 5 }));
}

#[test]
fn a_schematic_past_the_parts_limit_is_an_error_not_a_dropped_load() {
    // the largest schematic needs more parts than the solver holds: the builder used to drop the parts past the
    // limit silently (the load's resistor went with them, and the output read zero)
    let (sch, coils, ctl) = largest();
    let mut c = PickupCircuit::new(48_000.0);
    let r = c.try_set(&coils, &[1.0; MAX_COILS], &sch, &ctl, &Load::STANDARD);
    assert!(
        matches!(r, Err(CircuitError::TooManyParts { limit: MAX_PARTS }) | Err(CircuitError::TooManyStates { .. })),
        "{r:?}"
    );
    assert_eq!(c.response(1_000.0), 0.0, "a refused schematic leaves the circuit silent");
}

#[test]
fn a_two_unit_schematic_within_the_limit_solves() {
    let (mut sch, coils, ctl) = largest();
    sch.n_units = 2;
    sch.n_volumes = 2;
    sch.n_tones = 0;
    sch.bass_cut = None;
    sch.positions[0].bass_cut = false;
    let mut c = PickupCircuit::new(48_000.0);
    assert_eq!(c.try_set(&coils, &[1.0; MAX_COILS], &sch, &ctl, &Load::STANDARD), Ok(()));
    assert!(c.response(1_000.0) > 0.5, "the load is connected: {}", c.response(1_000.0));
}
