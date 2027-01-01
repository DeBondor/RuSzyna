// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_linebreaker.cpp, tests/unit/test_hold_coil_lever.cpp, tests/unit/test_horn.cpp, tests/unit/test_engine_start.cpp, tests/unit/test_lights_preset_cablight.cpp, tests/unit/test_cab.cpp

use proptest::prelude::*;
use rsz_core::End;
use rsz_input::{Command as C, Phase};
use rsz_physics::VehicleCommand as V;
use rsz_physics::types::{Horns, LampSet};
use rsz_vehicle_def::cab::{CabPlace, Control, ControlType};
use rsz_vehicle_def::fiz::{Couplings, LightsPreset, Start};

use super::*;
use crate::bench::{Bench, add, remove, retype};
use crate::cab::{BreakerControl, CabRequest, CabSettings, Crew, RadioCall};

#[test]
fn every_command_of_a_vehicle_is_handled() {
    let handlers = [
        include_str!("auxiliary.rs"),
        include_str!("brakes.rs"),
        include_str!("controllers.rs"),
        include_str!("coupling.rs"),
        include_str!("doors.rs"),
        include_str!("equipment.rs"),
        include_str!("lights.rs"),
        include_str!("pantographs.rs"),
        include_str!("power.rs"),
        include_str!("radio.rs"),
        include_str!("seat.rs"),
        include_str!("steam.rs"),
    ]
    .concat();
    let is_named = |command: C| {
        // those of a row are found by their numbers: the first of it is named
        let name = format!("C::{command:?}");
        let row_of = |name: &str| name.replace(char::is_numeric, "");
        let row = row_of(&name);
        let mut named = handlers.match_indices("C::").map(|(at, _)| {
            handlers[at..]
                .split(|c: char| !(c.is_alphanumeric() || c == ':'))
                .next()
        });
        named.any(|other| other.is_some_and(|other| other == name || (row != name && row_of(other) == row)))
    };
    let missing: Vec<_> = C::ALL
        .iter()
        .filter(|command| is_handled(**command) && !is_named(**command))
        .collect();
    assert_eq!(missing, [] as [&C; 0]);
}

#[test]
fn the_battery_goes_on_and_off_and_others_hear_of_it() {
    let mut bench = Bench::new();
    assert!(!bench.state().electrics.low_voltage.battery_on);
    bench.click(C::BatteryToggle);
    assert!(bench.state().electrics.low_voltage.battery_on);
    assert!((bench.target(Control::BatterySwitch) - 1.0).abs() < 1e-6);
    let orders = bench.cab.take_orders();
    assert!(
        orders
            .iter()
            .any(|order| matches!(order.command, V::BatterySwitch { on: true, .. })),
        "{orders:?}"
    );
    bench.run(0.5);
    bench.click(C::BatteryToggle);
    assert!(!bench.state().electrics.low_voltage.battery_on);
    assert!(bench.target(Control::BatterySwitch).abs() < 1e-6);
}

#[test]
fn the_button_of_a_battery_may_have_to_be_held() {
    let mut bench = Bench::changed(|fiz, _| {
        fiz.control.starts.battery_button_impulse = true;
        fiz.control.starts.battery_button_held = true;
        fiz.control.starts.battery_button_hold_time = 1.0;
    });
    bench.press(C::BatteryEnable);
    bench.run(0.2);
    bench.release(C::BatteryEnable);
    assert!(
        !bench.state().electrics.low_voltage.battery_on,
        "let go too early"
    );
    bench.press(C::BatteryEnable);
    for _ in 0..40 {
        bench.send(CabInput::new(C::BatteryEnable, Phase::Repeat));
        bench.run(0.1);
    }
    bench.release(C::BatteryEnable);
    assert!(bench.state().electrics.low_voltage.battery_on);
}

#[test]
fn the_line_breaker_closes_when_its_button_was_held_and_is_let_go() {
    let mut bench = Bench::new().powered();
    bench.click(C::LineBreakerClose);
    assert!(
        !bench.state().traction.main.line_breaker.closed,
        "a tap isn't enough"
    );
    bench.press(C::LineBreakerClose);
    bench.run(1.0);
    assert_eq!(bench.cab.breaker(), BreakerControl::Closing);
    assert!(!bench.state().traction.main.line_breaker.closed);
    bench.release(C::LineBreakerClose);
    assert!(bench.state().traction.main.line_breaker.closed);
    assert_eq!(bench.cab.breaker(), BreakerControl::Closed);
    // the other button opens it at once
    bench.press(C::LineBreakerOpen);
    assert!(!bench.state().traction.main.line_breaker.closed);
    assert!((bench.target(Control::MainOffButton) - 1.0).abs() < 1e-6);
    bench.release(C::LineBreakerOpen);
    assert!(bench.target(Control::MainOffButton).abs() < 1e-6);
}

#[test]
fn a_lever_left_on_over_an_open_breaker_goes_off_first() {
    let mut bench = Bench::changed(|_, mmd| {
        remove(mmd, Control::MainOnButton);
        remove(mmd, Control::MainOffButton);
        add(mmd, Control::MainSwitch, Some(ControlType::Toggle));
    })
    .powered();
    bench.click(C::LineBreakerToggle);
    bench.run(1.5);
    assert!(bench.state().traction.main.line_breaker.closed);
    // the relay of the converter knocks the breaker out: the lever stays on
    bench.state_mut().electrics.converter.overloaded = true;
    bench.state_mut().traction.main.line_breaker.closed = false;
    bench.run(0.5);
    assert_eq!(bench.cab.breaker(), BreakerControl::Open);
    assert!(bench.target(Control::MainSwitch) > 0.5);
    // off, and on again, though the breaker stays open
    bench.click(C::LineBreakerToggle);
    assert!(bench.target(Control::MainSwitch) < 0.5);
    bench.click(C::LineBreakerToggle);
    bench.run(1.5);
    assert!(bench.target(Control::MainSwitch) > 0.5);
    assert!(!bench.state().traction.main.line_breaker.closed);
    bench.click(C::LineBreakerToggle);
    // with the relay reset it closes again
    bench.state_mut().electrics.converter.overloaded = false;
    bench.run(1.5);
    assert!(
        !bench.state().traction.main.line_breaker.closed,
        "the lever is off"
    );
    bench.click(C::LineBreakerToggle);
    bench.run(1.5);
    assert!(bench.state().traction.main.line_breaker.closed);
    bench.click(C::LineBreakerToggle);
    assert!(!bench.state().traction.main.line_breaker.closed);
}

#[test]
fn the_button_which_switches_the_converter_off_springs_back() {
    for kind in ["manual", "impulse"] {
        let mut bench = Bench::changed(|fiz, mmd| {
            fiz.control.switches.converter = kind.into();
            add(mmd, Control::ConverterSwitch, None);
            add(mmd, Control::ConverterOffSwitch, None);
        })
        .powered();
        bench.hold(C::LineBreakerClose, 1.5);
        assert!(bench.state().traction.main.line_breaker.closed, "{kind}");
        bench.click(C::ConverterEnable);
        bench.run(1.0);
        assert!(bench.state().electrics.converter.allowed, "{kind}");
        assert!(bench.target(Control::ConverterOffSwitch) < 0.5, "{kind}");
        for time in ["the first time", "off already"] {
            bench.press(C::ConverterDisable);
            assert!(bench.target(Control::ConverterOffSwitch) > 0.5, "{kind}, {time}");
            bench.release(C::ConverterDisable);
            assert!(
                bench.target(Control::ConverterOffSwitch) < 0.5,
                "{kind}, {time}: it stays pressed"
            );
            assert!(bench.target(Control::ConverterSwitch) < 0.5, "{kind}, {time}");
            bench.run(1.0);
            assert!(
                !bench.state().electrics.converter.allowed,
                "{kind}, {time}: it is on"
            );
        }
    }
}

#[test]
fn the_ignition_key_springs_back() {
    let bare = |mmd: &mut rsz_vehicle_def::mmd::Mmd| {
        for control in [Control::MainOnButton, Control::MainOffButton] {
            remove(mmd, control);
        }
        add(mmd, Control::IgnitionKey, None);
    };
    for command in [C::LineBreakerClose, C::LineBreakerToggle] {
        let mut bench = Bench::changed(|_, mmd| bare(mmd)).powered();
        bench.press(command);
        bench.run(1.0);
        assert!(bench.target(Control::IgnitionKey) > 0.5);
        bench.release(command);
        bench.run(0.1);
        assert!(bench.state().traction.main.line_breaker.closed, "{command:?}");
        // open again, it stays open
        bench.click(C::LineBreakerOpen);
        bench.run(3.0);
        assert!(!bench.state().traction.main.line_breaker.closed, "{command:?}");
    }
}

/// A cab with the switch of the selected pantographs, with and without what may set their valves.
fn with_selected_switch(others: &'static [Control]) -> Bench {
    Bench::changed(move |_, mmd| {
        for control in [
            Control::PantSelectedSwitch,
            Control::PantSelectSwitch,
            Control::PantValvesSwitch,
        ] {
            remove(mmd, control);
        }
        add(mmd, Control::PantSelectedSwitch, None);
        for control in others {
            add(mmd, *control, None);
        }
    })
}

/// Which of the two valves are asked to let the air in.
fn asked_up(bench: &Bench) -> [bool; 2] {
    let pantographs = &bench.state().electrics.pantographs;
    End::BOTH.map(|end| pantographs[end].valve.enabled && !pantographs[end].valve.disabled)
}

#[test]
fn the_switch_of_the_selected_pantographs_leaves_the_valves_alone_without_a_selector() {
    let mut bench = with_selected_switch(&[]);
    bench.click(C::PantographToggleRear);
    assert_eq!(asked_up(&bench), [false, true]);
    bench.click(C::PantographToggleSelected);
    assert_eq!(asked_up(&bench), [false, true]);
    let front = &bench.state().electrics.pantographs[End::Front].valve;
    assert!(!front.enabled && !front.disabled);
}

#[test]
fn the_switch_of_the_selected_pantographs_sets_the_valves_by_the_selector_which_stays() {
    // the presets of the vehicle are 0132: none, the one ahead, both, the one behind
    let wanted = [[false, false], [true, false], [true, true], [false, true]];
    for (place, wanted) in wanted.into_iter().enumerate() {
        let mut bench = with_selected_switch(&[Control::PantSelectSwitch]);
        let preset = i32::try_from(place).unwrap();
        bench.state_mut().electrics.pantograph_circuit.presets[End::Front] = preset;
        bench.press(C::PantographToggleSelected);
        assert_eq!(asked_up(&bench), wanted, "{place}");
        let presets = &bench.state().electrics.pantograph_circuit.presets;
        assert_eq!(presets[End::Front], preset);
    }
    // a cab with the switch of the valves sets them by that one only
    let mut bench = with_selected_switch(&[Control::PantSelectSwitch, Control::PantValvesSwitch]);
    bench.state_mut().electrics.pantographs[End::Front].valve.enabled = true;
    bench.press(C::PantographToggleSelected);
    assert_eq!(asked_up(&bench), [true, false]);
}

#[test]
fn one_request_for_the_compartment_lights_takes_back_what_the_other_left() {
    let buttons = [
        Control::CompartmentLightsOnSwitch,
        Control::CompartmentLightsOffSwitch,
    ];
    let mut bench = Bench::changed(move |fiz, mmd| {
        fiz.control.starts.compartment_lights = Start::Manual;
        for control in buttons {
            remove(mmd, control);
            add(mmd, control, Some(ControlType::Push));
        }
    });
    let requests = |bench: &Bench| {
        let lights = &bench.state().electrics.lights.compartments;
        (lights.enabled, lights.disabled)
    };
    // the computer who drove before left them asked for
    bench.state_mut().electrics.lights.compartments.enabled = true;
    bench.press(C::CompartmentLightsDisable);
    assert_eq!(requests(&bench), (false, true));
    bench.release(C::CompartmentLightsDisable);
    assert_eq!(requests(&bench), (false, false), "they stay off");
    bench.state_mut().electrics.lights.compartments.disabled = true;
    bench.press(C::CompartmentLightsEnable);
    assert_eq!(requests(&bench), (true, false));
}

#[test]
fn the_switch_of_the_heating_shows_how_it_was_switched_to_who_comes_in() {
    let mut bench = Bench::changed(|fiz, mmd| {
        fiz.heating.switch_impulse = false;
        retype(mmd, Control::TrainHeatingSwitch, None);
    });
    let enter_again = |bench: &mut Bench| {
        bench.click(C::CabChangeBackward);
        bench.click(C::CabChangeForward);
        assert_eq!(bench.cab.place(), CabPlace::Front);
        bench.target(Control::TrainHeatingSwitch)
    };
    assert!(enter_again(&mut bench) < 0.5);
    let scope = rsz_physics::types::Scope::Local;
    let id = bench.vehicles[0];
    assert!(
        bench
            .rig
            .fleet
            .command(id, V::HeatingSwitch { on: true, scope })
            .is_ok()
    );
    bench.run(0.1);
    // no voltage, no heating
    assert!(!bench.state().electrics.heating.on);
    assert!(enter_again(&mut bench) > 0.5);
    assert!(
        bench
            .rig
            .fleet
            .command(id, V::HeatingSwitch { on: false, scope })
            .is_ok()
    );
    assert!(enter_again(&mut bench) < 0.5);
}

#[test]
fn only_a_button_declared_as_a_switch_is_the_lever_of_the_hold_coil() {
    let lever = |kind| {
        is_hold_coil_lever(
            Bench::changed(|_, mmd| retype(mmd, Control::MainOffButton, kind))
                .cab
                .panel(),
        )
    };
    assert!(lever(Some(ControlType::Toggle)));
    assert!(!lever(Some(ControlType::Push)));
    // no type given: a control is a switch by default, which cabs relied on for the button
    assert!(!lever(None));
    assert!(!cuts_off(0.0) && cuts_off(1.0));
}

#[test]
fn the_lever_of_the_hold_coil_stays_and_keeps_the_breaker_open() {
    let mut bench =
        Bench::changed(|_, mmd| retype(mmd, Control::MainOffButton, Some(ControlType::Toggle))).powered();
    bench.click(C::LineBreakerOpen);
    assert!(
        cuts_off(bench.target(Control::MainOffButton)),
        "it stays where it was put"
    );
    bench.hold(C::LineBreakerClose, 1.5);
    assert!(!bench.state().traction.main.line_breaker.closed);
    bench.click(C::LineBreakerOpen);
    assert!(!cuts_off(bench.target(Control::MainOffButton)));
    bench.hold(C::LineBreakerClose, 1.5);
    assert!(bench.state().traction.main.line_breaker.closed);
}

#[test]
fn a_lever_for_both_horns_sounds_one_at_a_time() {
    let mut bench = Bench::new();
    let horns = |bench: &Bench| bench.state().cab.horns;
    bench.press(C::HornLowActivate);
    assert_eq!(horns(&bench), Horns::LOW);
    // the lever moved over while the first key is still held
    bench.press(C::HornHighActivate);
    assert_eq!(horns(&bench), Horns::HIGH);
    assert!(bench.target(Control::HornButton) > 0.5);
    bench.release(C::HornLowActivate);
    assert_eq!(horns(&bench), Horns::HIGH);
    assert!(bench.target(Control::HornButton) > 0.5);
    bench.release(C::HornHighActivate);
    assert_eq!(horns(&bench), Horns::NONE);
    assert!(bench.target(Control::HornButton).abs() < 1e-6);
}

#[test]
fn buttons_of_their_own_sound_both_horns() {
    let mut bench = Bench::changed(|_, mmd| {
        add(mmd, Control::HornLowButton, None);
        add(mmd, Control::HornHighButton, None);
        add(mmd, Control::WhistleButton, None);
    });
    bench.press(C::HornLowActivate);
    bench.press(C::HornHighActivate);
    bench.press(C::WhistleActivate);
    let all = Horns::LOW.with(Horns::HIGH).with(Horns::THIRD);
    assert_eq!(bench.state().cab.horns, all);
    bench.release(C::HornLowActivate);
    assert_eq!(bench.state().cab.horns, Horns::HIGH.with(Horns::THIRD));
}

/// Three locomotives, the breaker of each with a switch of its own.
fn separate_trio(couplings: Couplings) -> Bench {
    let mut bench = Bench::train(3, couplings, |fiz, mmd| {
        fiz.engine.joint_start = false;
        for control in REMOTE_CONTROLS.into_iter().flatten() {
            add(
                mmd,
                control,
                Some(if control.key().ends_with("sw:") {
                    ControlType::Toggle
                } else {
                    ControlType::Push
                }),
            );
        }
    });
    for id in bench.vehicles.clone() {
        let state = &mut bench.rig.vehicle_mut(id).state;
        state.electrics.pantograph_air.pressure = 5.0;
    }
    bench.click(C::BatteryEnable);
    bench.click(C::PantographToggleRear);
    bench.run(12.0);
    bench.reset_relays();
    bench
}

fn closed(bench: &Bench) -> [bool; 3] {
    [0, 1, 2].map(|at| {
        bench
            .rig
            .state(bench.vehicles[at])
            .traction
            .main
            .line_breaker
            .closed
    })
}

#[test]
fn each_vehicle_in_multiple_has_its_own_switch() {
    let mut bench = separate_trio(Couplings(127));
    assert_eq!(remote(&bench, 0), Some(bench.vehicles[1]));
    assert_eq!(remote(&bench, 1), Some(bench.vehicles[2]));
    bench.hold(C::LineBreakerClose, 1.0);
    bench.run(0.5);
    assert_eq!(
        closed(&bench),
        [true, false, false],
        "the switch of the cab closes its own"
    );
    // let go too early
    bench.hold(C::LineBreakerCloseB, 0.1);
    bench.run(0.5);
    assert_eq!(closed(&bench), [true, false, false]);
    // the button closes as it is let go
    bench.press(C::LineBreakerCloseB);
    bench.run(1.0);
    assert_eq!(closed(&bench), [true, false, false]);
    bench.release(C::LineBreakerCloseB);
    bench.run(0.1);
    assert_eq!(closed(&bench), [true, true, false]);
    bench.hold(C::LineBreakerToggleC, 1.0);
    bench.run(0.1);
    assert_eq!(closed(&bench), [true, true, true]);
    bench.click(C::LineBreakerOpenB);
    assert_eq!(closed(&bench), [true, false, true]);
    bench.click(C::LineBreakerOpen);
    assert_eq!(closed(&bench), [false, false, true]);
}

fn remote(bench: &Bench, index: usize) -> Option<VehicleId> {
    let cab = bench.state().cab.occupied;
    bench.cab.units().engine(&bench.rig.fleet, cab, index + 2)
}

#[test]
fn without_the_cable_there_is_no_other_vehicle_to_switch() {
    let mut bench = separate_trio(Couplings::COUPLER.with(Couplings::BRAKE_HOSE));
    assert_eq!(remote(&bench, 0), None);
    bench.hold(C::LineBreakerCloseB, 2.0);
    assert_eq!(closed(&bench), [false; 3]);
}

fn lit(bench: &Bench) -> LampSet {
    bench.state().electrics.lights.lit[End::Front]
}

#[test]
fn one_switch_for_white_and_red_goes_round() {
    let mut bench = Bench::changed(|_, mmd| {
        remove(mmd, Control::LeftEndSwitch);
        remove(mmd, Control::RightEndSwitch);
    });
    let mut seen = Vec::new();
    for _ in 0..4 {
        bench.click(C::HeadlightToggleLeft);
        seen.push((lit(&bench), bench.target(Control::LeftLightSwitch)));
    }
    let (white, red) = (LampSet::HEADLIGHT_LEFT, LampSet::RED_LEFT);
    assert_eq!(seen, [(white, 1.0), (red, -1.0), (LampSet(0), 0.0), (white, 1.0)]);
}

#[test]
fn lamps_with_switches_of_their_own_go_on_and_off_alone() {
    let mut bench = Bench::new();
    bench.click(C::HeadlightToggleLeft);
    bench.click(C::RedMarkerToggleLeft);
    assert_eq!(lit(&bench), LampSet::HEADLIGHT_LEFT.with(LampSet::RED_LEFT));
    bench.click(C::HeadlightDisableLeft);
    assert_eq!(lit(&bench), LampSet::RED_LEFT);
    // the left lamp behind, as the driver sees it, is the right one of that end
    bench.click(C::HeadlightEnableRearLeft);
    let behind = bench.state().electrics.lights.lit[End::Rear];
    assert_eq!(behind, LampSet::HEADLIGHT_RIGHT);
}

#[test]
fn the_selector_of_the_lights_may_set_the_light_of_the_cab() {
    let mut bench = Bench::changed(|fiz, mmd| {
        let row = |cab| LightsPreset {
            front: 5,
            rear: 0,
            cab_light: cab,
        };
        fiz.lights.presets = vec![row(Some(0)), row(None), row(Some(1)), row(Some(3)), row(Some(-1))];
        fiz.lights.preset_positions = 5;
        add(mmd, Control::LightsSwitch, None);
    });
    let mut seen = Vec::new();
    for _ in 0..4 {
        bench.click(C::LightsPresetActivateNext);
        let light = bench.cab.light(CabPlace::Front);
        seen.push((light.is_on, light.is_dimmed));
    }
    // the last position leaves it to its own switch
    assert_eq!(seen, [(false, false), (true, false), (true, true), (true, true)]);
    assert!((bench.target(Control::LightsSwitch) - 4.0).abs() < 1e-6);
    // it stops at its end, and the lamps of single switches are left alone
    bench.click(C::LightsPresetActivateNext);
    assert_eq!(bench.state().electrics.lights.position, 5);
    bench.cab.take_requests();
    let lamps = lit(&bench);
    bench.click(C::HeadlightToggleLeft);
    assert_eq!(lit(&bench), lamps);
}

#[test]
fn the_radio_answers_only_with_power() {
    let mut bench = Bench::changed(|_, mmd| {
        for control in [
            Control::RadioSwitch,
            Control::RadioChannelSwitch,
            Control::RadioStopSwitch,
        ] {
            add(mmd, control, None);
        }
    });
    bench.click(C::RadioChannelIncrease);
    assert_eq!(bench.cab.radio_channel(), 1, "it is off");
    bench.click(C::BatteryEnable);
    bench.run(0.1);
    if !bench.state().cab.radio {
        bench.click(C::RadioToggle);
    }
    bench.click(C::RadioChannelIncrease);
    assert_eq!(bench.cab.radio_channel(), 2);
    bench.cab.take_requests();
    bench.click(C::RadioCall1Send);
    bench.click(C::RadioStopSend);
    let vehicle = bench.vehicles[0];
    let expected = [
        CabRequest::RadioCall(vehicle, RadioCall::One, 2),
        CabRequest::RadioStop(vehicle),
    ];
    assert_eq!(bench.cab.take_requests(), expected);
    bench.send(CabInput::with(C::RadioChannelSet, 99.0));
    assert_eq!(bench.cab.radio_channel(), 10);
}

#[test]
fn the_reverser_needs_the_controller_at_zero() {
    let mut bench = Bench::new();
    bench.click(C::BatteryEnable);
    bench.run(0.2);
    bench.click(C::ReverserIncrease);
    assert_eq!(bench.state().controllers.direction, 1);
    bench.click(C::MasterControllerIncrease);
    assert_eq!(bench.state().controllers.main, 1);
    bench.click(C::ReverserDecrease);
    assert_eq!(bench.state().controllers.direction, 1);
    bench.click(C::MasterControllerDecrease);
    bench.click(C::ReverserDecrease);
    bench.click(C::ReverserDecrease);
    assert_eq!(bench.state().controllers.direction, -1);
    let rest = bench.cab.panel().gauge(Control::DirKey).unwrap().target();
    assert!((rest + 1.0).abs() < 1e-6);
}

#[test]
fn the_controllers_go_to_the_position_a_lever_names() {
    let mut bench = Bench::new();
    bench.click(C::BatteryEnable);
    bench.run(0.2);
    bench.click(C::ReverserIncrease);
    bench.send(CabInput::with(C::MasterControllerSet, 7.0));
    assert_eq!(bench.state().controllers.main, 7);
    bench.send(CabInput::with(C::MasterControllerSet, 1e30));
    assert_eq!(bench.state().controllers.main, 25);
    bench.send(CabInput::with(C::MasterControllerSet, f64::NAN));
    assert_eq!(bench.state().controllers.main, 25, "no number, no command");
    bench.send(CabInput::with(C::IndependentBrakeSet, 0.4));
    assert!((bench.state().air.brakes.levers.independent - 0.4).abs() < 1e-6);
    let state = bench.cab.input_state(&bench.rig.fleet);
    assert_eq!((state.master_positions, state.second_positions), (25, 3));
    assert!((state.independent_brake - 0.4).abs() < 1e-6);
}

#[test]
fn a_person_goes_from_one_cab_to_the_other() {
    let mut bench = Bench::new();
    bench.click(C::BatteryEnable);
    bench.run(0.2);
    assert_eq!(bench.cab.place(), CabPlace::Front);
    bench.cab.take_requests();
    // there is no engine room in between
    bench.click(C::CabChangeBackward);
    assert_eq!(
        (bench.state().cab.occupied, bench.cab.place()),
        (-1, CabPlace::Rear)
    );
    assert!(
        bench
            .cab
            .take_requests()
            .contains(&CabRequest::DirectionChanged(bench.vehicles[0]))
    );
    bench.click(C::CabChangeBackward);
    assert_eq!(bench.state().cab.occupied, -1, "it is the last one");
    // the battery is on in this cab too
    assert!((bench.target(Control::BatterySwitch) - 1.0).abs() < 1e-6);
}

#[test]
fn somebody_goes_to_another_vehicle_and_leaves_the_first_at_rest() {
    let mut bench = Bench::train(2, Couplings(127), |_, _| {});
    bench.click(C::BatteryEnable);
    bench.run(0.2);
    let kit = std::sync::Arc::clone(bench.cab.kit());
    let other = bench.vehicles[1];
    assert!(bench.cab.move_to(&mut bench.rig.fleet, other, -1, kit));
    assert_eq!((bench.cab.vehicle(), bench.cab.place()), (other, CabPlace::Rear));
    assert_eq!(bench.state().cab.occupied, 0);
    assert_eq!(bench.rig.state(other).cab.occupied, -1);
    let nowhere = VehicleId(999);
    let kit = std::sync::Arc::clone(bench.cab.kit());
    assert!(!bench.cab.move_to(&mut bench.rig.fleet, nowhere, 1, kit));
    assert_eq!(bench.cab.vehicle(), other);
}

#[test]
fn what_was_held_is_let_go_when_the_player_looks_away() {
    let mut bench = Bench::new();
    bench.press(C::HornLowActivate);
    bench.press(C::SandboxActivate);
    assert_eq!(bench.state().cab.horns, Horns::LOW);
    bench.cab.let_go(&mut bench.rig.fleet);
    assert_eq!(bench.state().cab.horns, Horns::NONE);
    assert!(!bench.state().body.sand.manual);
}

#[test]
fn a_vehicle_without_a_cab_is_still_driven_by_commands() {
    let mut bench = Bench::changed(|_, mmd| {
        mmd.cabs.front = None;
        mmd.cabs.rear = None;
    });
    assert_eq!(
        bench
            .cab
            .panel()
            .gauges()
            .iter()
            .filter(|gauge| gauge.is_present())
            .count(),
        0
    );
    bench.click(C::BatteryEnable);
    bench.run(0.2);
    bench.click(C::ReverserIncrease);
    assert!(bench.state().electrics.low_voltage.battery_on);
    assert_eq!(bench.state().controllers.direction, 1);
}

#[test]
fn nobody_can_enter_a_vehicle_which_is_not_there() {
    let mut bench = Bench::new();
    let kit = std::sync::Arc::clone(bench.cab.kit());
    let settings = CabSettings::default();
    assert!(Cab::enter(&mut bench.rig.fleet, VehicleId(77), kit, Crew::Person, settings).is_none());
    // one which goes while somebody is in it
    bench.rig.fleet.remove(bench.vehicles[0]);
    bench.press(C::BatteryToggle);
    let around = crate::update::Surroundings::default();
    bench.cab.update(&mut bench.rig.fleet, &around, 0.01);
}

fn any_input() -> impl Strategy<Value = CabInput> {
    let commands: Vec<_> = C::ALL.to_vec();
    let value = prop_oneof![
        Just(0.0),
        Just(1.0),
        -2.0..30.0_f64,
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(-1e300),
    ];
    let phase = prop_oneof![Just(Phase::Press), Just(Phase::Repeat), Just(Phase::Release)];
    let standing = prop_oneof![
        3 => Just(Standing::Inside),
        1 => Just(Standing::Outside(None)),
        1 => (0..4_u32).prop_map(|id| Standing::Outside(Some((VehicleId(id), End::Rear)))),
    ];
    (
        proptest::sample::select(commands),
        phase,
        [value.clone(), value],
        standing,
    )
        .prop_map(|(command, phase, value, standing)| CabInput {
            command,
            phase,
            value,
            standing,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn no_command_breaks_a_cab(inputs in proptest::collection::vec(any_input(), 1..120), is_full in any::<bool>()) {
        let mut bench = Bench::train(2, Couplings(127), |_, mmd| {
            if is_full {
                for control in Control::all() {
                    if !mmd.cabs.front.as_ref().unwrap().controls.iter().any(|known| {
                        known.shows == rsz_vehicle_def::cab::Shows::Control(control)
                    }) {
                        add(mmd, control, None);
                    }
                }
            }
        });
        for input in &inputs {
            bench.send(*input);
            bench.run(0.02);
            for gauge in bench.cab.panel().gauges() {
                prop_assert!(gauge.target().is_finite() && gauge.value().is_finite(), "{:?} after {input:?}", gauge.shows);
            }
        }
        let _ = bench.cab.advise(crate::guide::Goal::Moving, &mut bench.rig.fleet);
        prop_assert!(bench.state().controllers.main <= 25);
    }
}

#[test]
fn the_knobs_and_the_handles_of_pneumatic_wipers_are_worked() {
    use rsz_vehicle_def::cab::{Drag, Shows};
    use rsz_vehicle_def::fiz::WiperDrive;
    let mut bench = Bench::changed(|fiz, mmd| {
        fiz.wipers.drive = WiperDrive::Pneumatic;
        for wiper in 0..2 {
            add(mmd, Control::WiperDrive(wiper), None);
            add(mmd, Control::WiperReducer(wiper), None);
        }
        let front = mmd.cabs.front.as_mut().expect("a cab");
        for def in &mut front.controls {
            if def.shows == Shows::Control(Control::WiperReducer(1)) {
                def.gauge.drag = Drag::Left;
            }
        }
    });
    bench.state_mut().cab.wipers.fit(4);
    let reducers = |bench: &Bench| bench.state().cab.wipers.reducers;
    // held it turns from open to closed in three seconds
    bench.hold(C::Wiper2ReducerDecrease, 1.5);
    assert!((reducers(&bench)[1] - 0.5).abs() < 0.03, "{:?}", reducers(&bench));
    bench.run(1.0);
    assert!((reducers(&bench)[1] - 0.5).abs() < 0.03, "let go it stays");
    let knob = f64::from(bench.target(Control::WiperReducer(1)));
    // a control moves by hundredths
    assert!(
        (knob - reducers(&bench)[1]).abs() < 0.011,
        "{knob} {:?}",
        reducers(&bench)
    );
    bench.hold(C::Wiper2ReducerIncrease, 0.6);
    assert!((reducers(&bench)[1] - 0.7).abs() < 0.03, "{:?}", reducers(&bench));
    bench.hold(C::Wiper2ReducerDecrease, 4.0);
    assert_eq!(reducers(&bench), [1.0, 0.0, 1.0, 1.0]);
    let set = |bench: &mut Bench, command, position| {
        let mut input = CabInput::new(command, Phase::Press);
        input.value = [position, 0.0];
        bench.send(input);
    };
    set(&mut bench, C::Wiper2ReducerSet, 0.25);
    bench.release(C::Wiper2ReducerSet);
    assert_eq!(reducers(&bench)[1], 0.25);
    // the handle takes the wiper along till it is let go
    set(&mut bench, C::Wiper1HandleSet, 0.4);
    assert_eq!(bench.state().cab.wipers.handle_dragged[0], Some(0.4));
    bench.release(C::Wiper1HandleSet);
    assert_eq!(bench.state().cab.wipers.handle_dragged, [None; 4]);
    bench.state_mut().cab.wipers.arms[0].position = 0.4;
    // and the mouse is told where they are and how they are dragged
    let input = bench.cab.input_state(&bench.rig.fleet);
    assert_eq!(
        (input.wiper_handles[0].position, input.wiper_reducers[1].position),
        (0.4, 0.25)
    );
    assert_eq!(input.wiper_handles[0].drag, rsz_input::DragDirection::None);
    assert_eq!(input.wiper_reducers[1].drag, rsz_input::DragDirection::Left);
}
