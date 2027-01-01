// SPDX-License-Identifier: MPL-2.0

use rsz_core::End;
use rsz_physics::types::LampSet;
use rsz_vehicle_def::fiz::{DimmerPosition, LightsPreset};

use super::*;
use crate::bench::{Bench, add};

const PC1: LampSet =
    LampSet(LampSet::HEADLIGHT_LEFT.0 | LampSet::HEADLIGHT_RIGHT.0 | LampSet::HEADLIGHT_UPPER.0);

/// A selector with off and Pc1, and a dimmer whose third position is off.
fn vehicle() -> Bench {
    let mut bench = Bench::changed(|fiz, mmd| {
        add(mmd, Control::ModernDimmerSwitch, None);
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
    bench.cab.take_over(&mut bench.rig.fleet, 0);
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
        bench.cab.take_over(&mut bench.rig.fleet, 0);
        assert!(bench.state().body.sand.dosing);
    }
}

#[test]
fn the_lights_stay_as_the_driver_of_the_program_left_them() {
    let mut bench = vehicle();
    // the head of the train is another vehicle: nothing is lit at the own end
    let lights = &mut bench.state_mut().electrics.lights;
    (lights.position, lights.dimmer) = (2, 1);
    lights.lit[End::Front] = LampSet::NONE;
    lights.lit[End::Rear] = PC1;
    bench.cab.take_over(&mut bench.rig.fleet, 1);
    let lights = &bench.state().electrics.lights;
    assert_eq!((lights.position, lights.dimmer), (2, 1));
    assert_eq!(bench.target(Control::ModernDimmerSwitch), 1.0);
}
