// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_crew.cpp, tests/unit/test_handover.cpp
//! Who sits where: drivers who come and go, a person who takes over, the state a vehicle is left in, and a whole set of drivers
//! saved and read back.

use std::collections::BTreeSet;

use rsz_brakes::HandlePosition;
use rsz_core::VehicleId;
use rsz_events::crew::{Decision, Request};
use rsz_physics::types::{Horns, Scope};
use rsz_physics::{VehicleCommand as C, VehicleState};
use rsz_vehicle::world::placing::{Order, Seat};
use rsz_vehicle_def::fiz::{BrakeSystem, Couplings, EngineKind, FizDef, HandleKind, LocalBrakeKind};

use crate::crews::Drivers;
use crate::handover::release_controls;
use crate::orders::Orders;
use crate::testing::{Yard, track};
use crate::told::Told;

fn state(yard: &Yard, id: VehicleId) -> &VehicleState {
    &yard.vehicles.fleet().vehicle(id).expect("there").state
}

fn cab(fiz: &mut FizDef) {
    fiz.control.main_positions = 43;
    fiz.control.second_positions = 6;
    fiz.brakes.handle = HandleKind::FV4a;
    fiz.brakes.handle_positions = 6;
    fiz.doors.has_warning = true;
    fiz.body.sand_capacity = 200.0;
}

/// A vehicle with a cab and the computer in it.
fn engine() -> (Yard, VehicleId) {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let id = yard.put("v", "line", 200.0, cab);
    yard.man(id, false);
    let own = &mut yard.vehicles.fleet_mut().vehicle_mut(id).expect("there").state;
    own.electrics.low_voltage.power_24v = true;
    own.body.sand.amount = 100.0;
    (yard, id)
}

const LOCAL: Scope = Scope::Local;

fn release(yard: &mut Yard, id: VehicleId) {
    yard.with(id, |_, scene| release_controls(scene, id, id));
}

fn holds_releaser(yard: &Yard, id: VehicleId) -> bool {
    state(yard, id).air.brakes.distributor.base().releaser()
}

#[test]
fn what_the_computer_held_is_let_go() {
    for horns in [1, 2, 3] {
        let (mut yard, id) = engine();
        yard.command(id, C::SetWarningSignal { horns: Horns(horns) });
        yard.command(
            id,
            C::Sandbox {
                on: true,
                scope: LOCAL,
            },
        );
        yard.command(
            id,
            C::SignalDeparture {
                on: true,
                scope: LOCAL,
            },
        );
        yard.command(id, C::BrakeReleaser { on: true });
        let own = state(&yard, id);
        assert_eq!(own.cab.horns, Horns(horns));
        assert!(own.body.sand.dosing && own.cab.departure_signal && holds_releaser(&yard, id));
        release(&mut yard, id);
        let own = state(&yard, id);
        assert!(own.cab.horns.is_none());
        assert!(!own.body.sand.dosing && !own.cab.departure_signal && !holds_releaser(&yard, id));
    }
}

#[test]
fn the_sand_a_person_or_the_vehicle_strews_goes_on() {
    let (mut yard, id) = engine();
    yard.command(
        id,
        C::SandboxManual {
            on: true,
            scope: LOCAL,
        },
    );
    assert!(state(&yard, id).body.sand.dosing);
    release(&mut yard, id);
    assert!(state(&yard, id).body.sand.dosing);
}

#[test]
fn nothing_else_changes() {
    let (mut yard, id) = engine();
    let before = state(&yard, id).clone();
    release(&mut yard, id);
    assert_eq!(*state(&yard, id), before);
}

#[test]
fn a_person_takes_over_and_gives_back() {
    let (mut yard, id) = engine();
    yard.say(id, "SetVelocity", [60.0, 40.0]);
    yard.say(id, "Warning_signal", [5.0, 2.0]);
    yard.told();
    assert_eq!(state(&yard, id).cab.horns, Horns(2));
    assert!(yard.act(|around, drivers| drivers.take_control(around, id, false, false)));
    let driver = yard.driver(id);
    assert!(driver.person && driver.timers.warning == 0.0);
    assert!(state(&yard, id).cab.horns.is_none());
    assert_eq!(yard.told(), [Told::DriverChanged { computer: false }]);
    let seen = yard.vehicles.vehicle(id).expect("there").state.crew.clone();
    assert!(seen.expect("somebody").person, "the vehicles know");
    // twice is once
    yard.act(|around, drivers| drivers.take_control(around, id, false, false));
    assert_eq!(yard.told(), []);
    yard.act(|around, drivers| drivers.take_control(around, id, true, false));
    let driver = yard.driver(id);
    assert!(!driver.person);
    assert_eq!(
        driver.assignment.list.current(),
        Orders::OBEY_TRAIN,
        "he goes on with it"
    );
    assert_eq!(driver.table.points.len(), 0);
    assert_eq!(yard.told(), [Told::DriverChanged { computer: true }]);
}

#[test]
fn a_vehicle_its_driver_leaves_has_no_power_and_its_brakes_on() {
    let (mut yard, id) = engine();
    let own = &mut yard.vehicles.fleet_mut().vehicle_mut(id).expect("there").state;
    (own.controllers.main, own.controllers.second) = (20, 2);
    own.controllers.integrated.demand = 0.8;
    own.controllers.integrated.effective = 0.8;
    yard.act(|around, drivers| drivers.remove_driver(around, id));
    assert!(yard.drivers.get(id).is_none());
    let own = state(&yard, id);
    assert_eq!((own.controllers.main, own.controllers.second), (0, 0));
    let integrated = &own.controllers.integrated;
    assert_eq!((integrated.demand, integrated.effective), (0.0, 0.0));
    let emergency = own.air.brakes.handle.position(HandlePosition::Emergency);
    assert_eq!(own.air.brakes.levers.handle, emergency as i32);
    assert_eq!((own.cab.active, own.cab.occupied, own.cab.master), (0, 0, false));
    assert!(yard.vehicles.vehicle(id).expect("there").state.crew.is_none());
}

#[test]
fn a_car_its_driver_leaves_gets_the_brake_it_has() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let id = yard.put("v", "line", 200.0, |fiz| {
        cab(fiz);
        fiz.brakes.system = BrakeSystem::Individual;
        fiz.brakes.local = LocalBrakeKind::Pneumatic;
    });
    yard.man(id, false);
    yard.act(|around, drivers| drivers.remove_driver(around, id));
    assert_eq!(state(&yard, id).air.brakes.levers.independent, 1.0);
}

fn crew(yard: &mut Yard, text: &str, cab: f64, players: &[VehicleId]) -> Option<Decision> {
    let request = Request::parse(text, [cab, 0.0]).expect("it is the command");
    let players: BTreeSet<_> = players.iter().copied().collect();
    let activator = yard.vehicles.find("v");
    yard.act(|around, drivers| drivers.change_crew(around, &request, activator, &players))
}

#[test]
fn a_scenery_puts_drivers_in_and_takes_them_off() {
    let (mut yard, id) = engine();
    let rider = yard.put("other", "line", 400.0, cab);
    assert_eq!(crew(&mut yard, "Crew:v", 1.0, &[]), Some(Decision::HasDriver));
    assert_eq!(crew(&mut yard, "Crew:v", 0.0, &[id]), Some(Decision::Player));
    assert!(yard.drivers.get(id).is_some());
    assert_eq!(crew(&mut yard, "Crew:nobody", 0.0, &[]), None);
    assert_eq!(crew(&mut yard, "Crew:", 0.0, &[]), Some(Decision::Remove));
    assert!(yard.drivers.get(id).is_none());
    assert_eq!(crew(&mut yard, "Crew:v", 0.0, &[]), Some(Decision::Nothing));
    // in upper case it is the same vehicle
    assert_eq!(crew(&mut yard, "Crew:OTHER", -1.0, &[]), Some(Decision::AddRear));
    let driver = yard.driver(rider);
    assert!(driver.flags.primary && !driver.person);
    assert_eq!(state(&yard, rider).cab.occupied, -1);
    assert_eq!(crew(&mut yard, "Crew:v", 1.0, &[]), Some(Decision::AddFront));
    assert_eq!(
        yard.driver(id).assignment.list.all()[1..],
        [Orders::PREPARE_ENGINE, Orders::SHUNT]
    );
}

#[test]
fn who_sits_down_next_has_the_timetable_of_who_got_up() {
    use rsz_scenery::timetable::Timetable;
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let first = yard.train("t", "line", 200.0, 3, true);
    let [second, third] = ["t1", "t2"].map(|name| yard.vehicles.find(name).expect("there"));
    yard.with(first, |driver, _| {
        driver.service.run = crate::service::Run::new(Timetable {
            train: "TE101".into(),
            ..Timetable::default()
        });
        driver.service.run.index = 4;
        driver.service.radio_channel = 3;
        driver.assignment.text = "to the port".into();
    });
    let get_up = |yard: &mut Yard, id| yard.act(|around, drivers| drivers.remove_driver(around, id));
    let sit = |yard: &mut Yard, id, seat, person| {
        yard.act(|around, drivers| assert!(drivers.seat(around, id, seat, person)));
        let driver = yard.driver(id);
        (
            driver.service.run.name().to_owned(),
            driver.service.run.index,
            driver.service.radio_channel,
            driver.assignment.text.clone(),
        )
    };
    let whole = ("TE101".to_owned(), 4, 3, "to the port".to_owned());
    let nothing = ("none".to_owned(), 0, 1, String::new());
    get_up(&mut yard, first);
    assert_eq!(yard.drivers.duties().len(), 1);
    // a rider and the computer have no use for it
    assert_eq!(sit(&mut yard, second, Seat::Rider, true), nothing);
    get_up(&mut yard, second);
    assert_eq!(sit(&mut yard, second, Seat::HeadCab, false), nothing);
    get_up(&mut yard, second);
    // the next driver gets it in whichever cab he takes, once
    assert_eq!(sit(&mut yard, third, Seat::RearCab, true), whole);
    assert!(yard.drivers.duties().is_empty());
    get_up(&mut yard, third);
    assert_eq!(sit(&mut yard, first, Seat::HeadCab, true), whole);
}

#[test]
fn a_person_goes_from_cab_to_cab() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let first = yard.train("t", "line", 200.0, 3, true);
    let [second, third] = ["t1", "t2"].map(|name| yard.vehicles.find(name).expect("there"));
    let go = |yard: &mut Yard, from, to| yard.act(|around, drivers| drivers.move_to(around, from, to));
    assert!(go(&mut yard, first, second));
    assert!(yard.drivers.get(first).is_none());
    assert_eq!(
        (yard.driver(second).person, yard.driver(second).vehicle),
        (true, second)
    );
    let crew = |yard: &Yard, id| yard.vehicles.vehicle(id).expect("there").state.crew.is_some();
    assert!(!crew(&yard, first) && crew(&yard, second));
    // the computer in his way leaves
    yard.act(|around, drivers| assert!(drivers.seat(around, third, Seat::Rider, false)));
    assert!(go(&mut yard, second, third));
    assert_eq!(
        (yard.drivers.iter().count(), yard.driver(third).person),
        (1, true)
    );
    // but the computer who comes to a person goes away
    yard.act(|around, drivers| drivers.seat(around, first, Seat::HeadCab, false));
    assert!(!go(&mut yard, first, third));
    assert!(yard.drivers.get(first).is_none() && yard.driver(third).person);
    assert!(!go(&mut yard, first, second), "nobody sits there");
}

#[test]
fn who_leads_the_train_leads_every_vehicle_of_it() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let first = yard.train("t", "line", 200.0, 3, false);
    let last = yard.vehicles.find("t2").expect("there");
    let leader = yard.act(|around, drivers| drivers.in_charge(around, last).map(|driver| driver.vehicle));
    assert_eq!(leader, Some(first));
    let facts = yard.drivers.train_facts(first).expect("he is there");
    assert_eq!((&*facts.next_station, facts.stops_next), ("none", false));
    yard.act(|around, drivers| drivers.remove_driver(around, first));
    let leader = yard.act(|around, drivers| drivers.in_charge(around, last).map(|driver| driver.vehicle));
    assert_eq!(leader, None);
}

/// Some seconds of a world: the drivers act in their turns.
fn run(yard: &mut Yard, id: VehicleId, seconds: f64) {
    for _ in 0..(seconds / 0.02) as usize {
        yard.act(|around, drivers| drivers.update(around, id, 0.02));
        yard.step();
    }
}

#[test]
fn a_saved_driver_goes_on_as_if_nothing_had_been() {
    let begun = || {
        let (mut yard, id) = engine();
        let order = Order {
            driver: id,
            timetable: String::new(),
            velocity: 20.0,
        };
        assert!(yard.act(|around, drivers| drivers.begin(around, &order)));
        run(&mut yard, id, 2.0);
        (yard, id)
    };
    let (mut saved, id) = begun();
    let bytes = postcard::to_allocvec(&saved.drivers).expect("it can be written");
    let read: Drivers = postcard::from_bytes(&bytes).expect("and read");
    saved.drivers.take_told();
    assert_eq!(read, saved.drivers);
    // both go on the same way
    saved.drivers = read;
    run(&mut saved, id, 3.0);
    let (mut other, _) = begun();
    run(&mut other, id, 3.0);
    assert_eq!(*saved.driver(id), *other.driver(id));
    assert!(saved.driver(id).timers.elapsed > 4.9);
}

#[test]
fn a_driver_goes_with_his_vehicle() {
    let (mut yard, id) = engine();
    let mut gone = Yard::new(&track("line", 0.0, 1000.0, ""));
    gone.drivers = std::mem::take(&mut yard.drivers);
    let mut also = gone.drivers.clone();
    gone.act(|around, drivers| drivers.update(around, id, 0.02));
    assert_eq!(gone.drivers.iter().count(), 0);
    gone.act(|around, _| also.forget_gone(around));
    assert_eq!(also.iter().count(), 0);
}

#[test]
fn the_dimmer_of_a_person_doesnt_hide_the_lamps_of_the_computer() {
    use rsz_vehicle_def::fiz::DimmerPosition;
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let id = yard.put("v", "line", 200.0, |fiz| {
        cab(fiz);
        fiz.control.switches.modern_dimmer = true;
        fiz.lights.dimmer = vec![DimmerPosition {
            off: true,
            dimmed: true,
            high_beam: true,
        }];
    });
    yard.man(id, true);
    yard.vehicles.follow_dimmer(id);
    let switches = |yard: &Yard| yard.vehicles.vehicle(id).expect("there").state.lamp_switches;
    let hidden = switches(&yard);
    assert!(hidden.off[rsz_core::End::Front] && hidden.dimmed && hidden.high_beam);
    yard.act(|around, drivers| drivers.take_control(around, id, true, false));
    assert_eq!(switches(&yard), Default::default());
}

#[test]
fn the_reversers_of_the_train_are_as_that_of_who_sits_down() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let [first, second] = [200.0, 186.0].map(|at| yard.put(&format!("v{at}"), "line", at, cab));
    yard.vehicles.fleet_mut().join_line(
        &[first, second],
        Couplings(Couplings::COUPLER.0 | Couplings::CONTROL.0),
    );
    yard.man(first, true);
    let reverser = |yard: &Yard| state(yard, second).controllers.direction;
    let turn = |yard: &mut Yard, direction| {
        let own = &mut yard
            .vehicles
            .fleet_mut()
            .vehicle_mut(second)
            .expect("there")
            .state;
        (own.controllers.direction, own.controllers.direction_absolute) = (direction, direction);
    };
    turn(&mut yard, -1);
    yard.act(|around, drivers| drivers.sync_reversers(around, first));
    assert_eq!(
        (state(&yard, first).controllers.direction, reverser(&yard)),
        (1, 1)
    );
    // who only rides along sets nothing
    turn(&mut yard, -1);
    yard.with(first, |driver, _| driver.flags.primary = false);
    yard.act(|around, drivers| drivers.sync_reversers(around, first));
    assert_eq!(reverser(&yard), -1);
}

/// Not so in the original: there the movement back and forth of the reverser leaves the trolley without an active cab.
#[test]
fn who_sits_down_on_a_trolley_keeps_its_cab() {
    for (cab, direction) in [(1, 1), (1, 0), (-1, 1), (1, -1)] {
        let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
        let id = yard.put("trolley", "line", 200.0, |fiz| {
            fiz.engine.kind = EngineKind::WheelsDriven;
            fiz.control.main_positions = 1;
        });
        yard.man(id, true);
        let own = &mut yard.vehicles.fleet_mut().vehicle_mut(id).expect("there").state;
        (own.cab.active, own.cab.occupied) = (cab, cab);
        own.controllers.direction = direction;
        own.controllers.direction_absolute = direction * cab;
        yard.act(|around, drivers| drivers.sync_reversers(around, id));
        let own = state(&yard, id);
        assert_eq!(
            (
                own.cab.active,
                own.controllers.direction,
                own.controllers.direction_absolute
            ),
            (cab, direction, direction * cab)
        );
    }
}

#[test]
fn the_controls_given_back_at_a_stand_have_a_direction() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let id = yard.train("t", "line", 200.0, 1, false);
    for (engine, direction) in [(true, 1), (false, 0)] {
        yard.with(id, |driver, scene| {
            driver.assignment.direction = 0;
            driver.power.engine_active = engine;
            // he lets a person take his place for a while
            driver.timers.action = -5.0;
            assert!(!driver.prepare_engine(scene));
            assert_eq!(driver.assignment.direction, direction, "{engine}");
        });
    }
}
