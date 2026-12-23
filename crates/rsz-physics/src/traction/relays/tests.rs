// SPDX-License-Identifier: MPL-2.0
//! What each relay holds and lets go.

use rsz_vehicle_def::fiz::{Couplings, FizDef, Genset};

use super::*;
use crate::rig::Rig;
use crate::traction::tests::bench::{Bench, series_motors};

/// Whether the breaker is still closed after the relays saw a voltage of the wire \[V\], from a closed one.
fn holds_at(bench: &mut Bench, voltage: f64) -> bool {
    let state = bench.state_mut();
    state.traction.main.line_breaker.closed = true;
    state.electrics.pantograph_circuit.supply_voltage = voltage;
    bench.turn(check_voltage_relays);
    bench.state().traction.main.line_breaker.closed
}

#[test]
fn the_breaker_of_series_motors_opens_out_of_the_range_of_the_collector() {
    let mut bench = Bench::running(|_| {});
    for (voltage, holds) in [(2000.0, true), (4000.0, true), (1999.0, false), (4001.0, false)] {
        bench.happened();
        assert_eq!(holds_at(&mut bench, voltage), holds, "{voltage} V");
        let told = bench.happened().contains(&Event::OutOfTheOrdinary);
        assert_eq!(told, !holds);
    }
    let relays = &bench.state().traction.main.relays;
    assert!(relays.undervoltage_holds && !relays.overvoltage_holds);
    // no relay for a voltage too high
    let mut bench = Bench::running(|fiz| {
        if let rsz_vehicle_def::fiz::SourceDetails::CurrentCollector(collector) =
            &mut fiz.power.engine.details
        {
            collector.overvoltage_relay = false;
        }
    });
    assert!(holds_at(&mut bench, 4001.0) && !holds_at(&mut bench, 1999.0));
    // nor any with another source
    let mut bench = Bench::running(|fiz| fiz.power.engine.kind = SourceKind::Accumulator);
    assert!(holds_at(&mut bench, 0.0));
}

#[test]
fn a_breaker_closed_ahead_of_the_pantographs_holds_and_the_relay_waits_for_a_new_start() {
    let mut bench = Bench::running(|fiz| fiz.control.starts.pantographs_require_line_breaker = true);
    bench.state_mut().controllers.main = 2;
    let mut undervoltage_holds = |voltage: f64, main: i32| {
        bench.state_mut().controllers.main = main;
        assert!(holds_at(&mut bench, voltage));
        bench.state().traction.main.relays.undervoltage_holds
    };
    assert!(undervoltage_holds(3000.0, 2));
    assert!(!undervoltage_holds(0.0, 2));
    // the voltage back, but the controller on a running position
    assert!(!undervoltage_holds(3000.0, 2));
    assert!(undervoltage_holds(3000.0, 1));
    assert!(undervoltage_holds(3000.0, 3));
}

#[test]
fn a_unit_opens_the_breakers_of_all_its_cars() {
    for (couplings, whole) in [
        (Couplings::CONTROL.with(Couplings::PERMANENT), true),
        (Couplings::CONTROL, false),
    ] {
        let mut rig = Rig::new();
        let ids = ["first", "second"].map(|name| {
            rig.add_with(name, |fiz| {
                series_motors(fiz);
                fiz.body.kind = TrainKind::Emu;
            })
        });
        rig.join_all(Couplings::COUPLER.with(couplings));
        for id in ids {
            rig.vehicle_mut(id).state.traction.main.line_breaker.closed = true;
        }
        rig.vehicle_mut(ids[0]).state.cab.active = 1;
        rig.fleet.with_turn(ids[0], check_voltage_relays);
        let closed = ids.map(|id| rig.state(id).traction.main.line_breaker.closed);
        assert_eq!(closed, [false, !whole]);
    }
}

#[test]
fn the_breaker_of_an_induction_drive_holds_200_v_more() {
    let induction = |fiz: &mut FizDef| fiz.engine.kind = EngineKind::ElectricInductionMotor;
    let mut bench = Bench::running(induction);
    for (voltage, holds) in [(2000.0, true), (4200.0, true), (1999.0, false), (4201.0, false)] {
        assert_eq!(holds_at(&mut bench, voltage), holds, "{voltage} V");
    }
    let mut bench = Bench::running(|fiz| {
        induction(fiz);
        fiz.control.starts.pantographs_require_line_breaker = true;
    });
    assert!(holds_at(&mut bench, 0.0) && !holds_at(&mut bench, 4201.0));
    // on the generator set the voltage of that counts, half of which is enough
    let mut bench = Bench::running(|fiz| {
        induction(fiz);
        fiz.power.genset = Some(Genset {
            voltage: 2800.0,
            ..Genset::default()
        });
    });
    bench.state_mut().electrics.traction_mode = crate::types::TractionMode::Genset;
    bench.state_mut().electrics.genset.voltage = 1400.0;
    assert!(holds_at(&mut bench, 0.0));
    bench.state_mut().electrics.genset.voltage = 1399.0;
    assert!(!holds_at(&mut bench, 0.0));
}

/// The contactors of a diesel-electric after a step of the relays on a position.
fn contactors(bench: &mut Bench, closed: bool, main: i32) -> bool {
    bench.state_mut().traction.main.contactors.closed = closed;
    bench.state_mut().controllers.main = main;
    bench.turn(check_voltage_relays);
    bench.state().traction.main.contactors.closed
}

#[test]
fn the_contactors_of_a_diesel_electric_close_on_the_first_position_alone() {
    let mut bench = Bench::running(|fiz| fiz.engine.kind = EngineKind::DieselElectric);
    bench.state_mut().controllers.direction = 1;
    for (closed, main, after) in [
        (false, 0, false),
        (false, 1, true),
        (false, 2, false),
        (true, 2, true),
        (true, 1, true),
        (true, 0, false),
    ] {
        assert_eq!(contactors(&mut bench, closed, main), after, "{closed} on {main}");
    }
    // each of these opens them or keeps them open
    let cuts: [fn(&mut VehicleState); 5] = [
        |state| state.traction.main.line_breaker.closed = false,
        |state| state.traction.fuse_blown = true,
        |state| state.traction.main.contactors.forced_open = true,
        |state| state.controllers.direction = 0,
        |state| state.air.brake_pipe.pressure = 3.5,
    ];
    for (at, cut) in cuts.into_iter().enumerate() {
        let mut bench = Bench::running(|fiz| fiz.engine.kind = EngineKind::DieselElectric);
        bench.state_mut().controllers.direction = 1;
        assert!(contactors(&mut bench, false, 1));
        cut(bench.state_mut());
        assert!(!contactors(&mut bench, true, 1), "{at}");
    }
    // the overspeed relay lets them stay, but not close
    bench.state_mut().traction.excitation.overspeed_tripped = true;
    assert!(!contactors(&mut bench, false, 1) && contactors(&mut bench, true, 1));
}

#[test]
fn the_overload_relay_trips_once() {
    let mut bench = Bench::running(|_| {});
    bench.turn(fuse_off);
    assert!(bench.state().traction.fuse_blown);
    let relay = Event::Sound {
        sound: VehicleSound::Relay,
        loud: true,
    };
    assert_eq!(bench.happened(), [Event::OutOfTheOrdinary, relay]);
    bench.turn(fuse_off);
    assert!(bench.happened().is_empty());
}

#[test]
fn the_relays_of_the_main_circuit_are_reset_only_at_zero_with_the_reverser_set() {
    let tripped = |change: fn(&mut FizDef), state_change: fn(&mut VehicleState)| {
        let mut bench = Bench::running(change);
        let state = bench.state_mut();
        state.controllers.direction = 1;
        state.traction.fuse_blown = true;
        state.traction.main.relays.ground_holds = false;
        state_change(state);
        let reset = bench.turn(|turn| fuse_on(turn, Scope::Local)) == Ok(true);
        let traction = &bench.state().traction;
        (reset, traction.fuse_blown, traction.main.relays.ground_holds)
    };
    let (reset, tripped_still) = ((true, false, true), (false, true, false));
    assert_eq!(tripped(|_| {}, |_| {}), reset);
    assert_eq!(tripped(|_| {}, |state| state.controllers.main = 1), tripped_still);
    assert_eq!(
        tripped(|_| {}, |state| state.controllers.second = 1),
        tripped_still
    );
    assert_eq!(
        tripped(|_| {}, |state| state.controllers.direction = 0),
        tripped_still
    );
    assert_eq!(
        tripped(|_| {}, |state| state.body.faults = Faults::DIFFERENTIAL_RELAY),
        tripped_still
    );
    let unpowered = |state: &mut VehicleState| {
        state.electrics.low_voltage.power_110v = false;
        state.electrics.low_voltage.power_24v = false;
    };
    assert_eq!(tripped(|_| {}, unpowered), tripped_still);
    // a ground relay which comes back by itself has no button, a mixed one has
    let kind = |fiz: &mut FizDef| fiz.engine.kind = EngineKind::DieselElectric;
    assert_eq!(tripped(kind, |_| {}), reset);
    assert_eq!(
        tripped(|fiz| fiz.control.starts.ground_relay = Start::Automatic, |_| {}),
        (true, false, false)
    );
    assert_eq!(
        tripped(|fiz| fiz.control.starts.ground_relay = Start::Mixed, |_| {}),
        reset
    );
    // induction motors have none of these
    assert_eq!(
        tripped(|fiz| fiz.engine.kind = EngineKind::ElectricInductionMotor, |_| {}),
        tripped_still
    );
}

#[test]
fn the_relay_of_the_converter_is_reset_with_the_converter_off() {
    let mut bench = Bench::running(|_| {});
    bench.state_mut().electrics.converter.overloaded = true;
    let mut reset = |allowed: bool| {
        bench.state_mut().electrics.converter.allowed = allowed;
        bench.turn(|turn| relay_reset(turn, Relays::CONVERTER_PRIMARY, Scope::Local)) == Ok(true)
    };
    assert_eq!((reset(true), reset(false), reset(false)), (false, true, false));
    assert!(!bench.state().electrics.converter.overloaded);
}

#[test]
fn a_universal_button_resets_what_the_definition_gives_it() {
    let mut bench = Bench::running(|fiz| {
        // the first button only the ground relay, the second one only the overload relay, the third one nothing
        fiz.control.switches.reset_buttons = [1, 4, 0];
    });
    bench.state_mut().controllers.direction = 1;
    for (button, fuse_blown, ground_holds) in [
        (2, true, false),
        (3, true, false),
        (0, true, true),
        (1, false, false),
    ] {
        let traction = &mut bench.state_mut().traction;
        traction.fuse_blown = true;
        traction.main.relays.ground_holds = false;
        let done = bench.turn(|turn| universal_reset_button(turn, button, Scope::Local));
        assert_eq!(done, Ok(button < 2), "button {button}");
        let traction = &bench.state().traction;
        assert_eq!(
            (traction.fuse_blown, traction.main.relays.ground_holds),
            (fuse_blown, ground_holds)
        );
    }
}

#[test]
fn the_high_threshold_is_known_by_the_current_of_the_relay() {
    let mut bench = Bench::running(|_| {});
    for (current, high) in [(400, false), (600, true)] {
        bench.state_mut().traction.max_current = current;
        assert_eq!(bench.turn(overload_relay_high_threshold), high);
    }
    let mut bench = Bench::running(|fiz| fiz.series.max_current_high = 0);
    bench.state_mut().traction.max_current = 600;
    assert!(!bench.turn(overload_relay_high_threshold));
}
