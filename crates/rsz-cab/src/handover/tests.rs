// SPDX-License-Identifier: MPL-2.0

use rsz_vehicle_def::fiz::{DimmerPosition, LightsPreset};

use super::*;
use crate::bench::Bench;

const PC1: LampSet =
    LampSet(LampSet::HEADLIGHT_LEFT.0 | LampSet::HEADLIGHT_RIGHT.0 | LampSet::HEADLIGHT_UPPER.0);
const ALL: LampSet = LampSet(PC1.0 | LampSet::RED_LEFT.0 | LampSet::RED_RIGHT.0);

/// A selector with off and Pc1, and a dimmer whose third position is off.
fn vehicle() -> Bench {
    let mut bench = Bench::changed(|fiz, _| {
        fiz.lights.presets = vec![
            LightsPreset::default(),
            LightsPreset {
                front: 21,
                rear: 21,
                cab_light: None,
            },
        ];
        fiz.lights.preset_positions = 2;
        fiz.control.switches.modern_dimmer = true;
        let position = |high_beam, dimmed, off| DimmerPosition {
            high_beam,
            dimmed,
            off,
        };
        fiz.lights.dimmer = vec![
            position(false, true, false),
            position(true, true, false),
            position(false, false, true),
            position(false, false, false),
            position(true, false, false),
        ];
        fiz.lights.default_dimmer = 3;
    });
    bench.cab.crew = Crew::Computer;
    bench.state_mut().controllers.direction = 1;
    bench
}

fn position(bench: &Bench, lit: LampSet, inventory: LampSet) -> i32 {
    let vehicle = bench.rig.fleet.vehicle(bench.vehicles[0]).unwrap();
    selector_position(vehicle.definition(), &vehicle.state, End::Front, lit, inventory)
}

fn dimmer(bench: &Bench, has_headlights: bool) -> i32 {
    let vehicle = bench.rig.fleet.vehicle(bench.vehicles[0]).unwrap();
    dimmer_position(vehicle.definition(), &vehicle.state, has_headlights)
}

#[test]
fn what_the_program_held_down_is_let_go() {
    let mut bench = vehicle();
    let id = bench.vehicles[0];
    let commands = [
        V::SetWarningSignal {
            horns: Horns::LOW.with(Horns::HIGH),
        },
        V::Sandbox {
            on: true,
            scope: Scope::Consist,
        },
        V::SignalDeparture {
            on: true,
            scope: Scope::Consist,
        },
        V::BrakeReleaser { on: true },
    ];
    for command in commands {
        bench.rig.fleet.command(id, command).unwrap();
    }
    assert!(bench.state().body.sand.dosing && bench.state().cab.departure_signal);
    bench.cab.take_over(&mut bench.rig.fleet, ALL);
    let state = bench.state();
    assert_eq!(state.cab.horns, Horns::NONE);
    assert!(!state.body.sand.dosing && !state.cab.departure_signal);
    assert!(!state.air.brakes.distributor.base().releaser());
    assert_eq!(bench.cab.crew, Crew::Person);
}

#[test]
fn sand_somebody_asked_for_goes_on() {
    for manual in [true, false] {
        let mut bench = vehicle();
        let sand = &mut bench.state_mut().body.sand;
        (sand.dosing, sand.manual, sand.automatic) = (true, manual, !manual);
        bench.cab.take_over(&mut bench.rig.fleet, ALL);
        assert!(bench.state().body.sand.dosing);
    }
}

#[test]
fn the_selector_comes_to_the_lamps_the_program_has_lit() {
    let mut bench = vehicle();
    bench.state_mut().electrics.lights.position = 1;
    assert_eq!(position(&bench, PC1, ALL), 2);
    assert_eq!(position(&bench, LampSet(0), ALL), 1);
    // a vehicle without the upper lamp
    let mut inventory = ALL;
    inventory.remove(LampSet::HEADLIGHT_UPPER);
    let mut lit = PC1;
    lit.remove(LampSet::HEADLIGHT_UPPER);
    assert_eq!(position(&bench, lit, inventory), 2);
    // nothing gives that: it stays
    assert_eq!(position(&bench, LampSet::HEADLIGHT_LEFT, ALL), 1);
    // it is right already
    bench.state_mut().electrics.lights.position = 2;
    assert_eq!(position(&bench, PC1, ALL), 2);
    // hostile positions
    for wrong in [i32::MIN, -1, 0, 100, i32::MAX] {
        bench.state_mut().electrics.lights.position = wrong;
        assert_eq!(position(&bench, PC1, ALL), 2);
        assert_eq!(position(&bench, LampSet::HEADLIGHT_LEFT, ALL), wrong);
    }
}

#[test]
fn the_dimmer_leaves_its_off_position_with_the_lamps_lit() {
    let mut bench = vehicle();
    bench.state_mut().electrics.lights.dimmer = 2;
    assert_eq!((dimmer(&bench, true), dimmer(&bench, false)), (3, 2));
    for now in [0, 1, 3, 4] {
        bench.state_mut().electrics.lights.dimmer = now;
        assert_eq!(dimmer(&bench, true), now);
    }
    // the default one is off as well: the first plain one
    let mut bench = Bench::changed(|fiz, _| {
        fiz.control.switches.modern_dimmer = true;
        let off = DimmerPosition {
            off: true,
            ..DimmerPosition::default()
        };
        fiz.lights.dimmer = vec![off.clone(), off, DimmerPosition::default()];
        fiz.lights.default_dimmer = 1;
    });
    bench.state_mut().electrics.lights.dimmer = 0;
    assert_eq!(dimmer(&bench, true), 2);
    // without such a dimmer nothing changes
    let mut bench = Bench::new();
    bench.state_mut().electrics.lights.dimmer = 1;
    assert_eq!(dimmer(&bench, true), 1);
}
