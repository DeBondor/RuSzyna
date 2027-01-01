// SPDX-License-Identifier: MPL-2.0
use std::sync::Arc;

use rsz_core::Pose;
use rsz_core::glam::DQuat;
use rsz_physics::event::VehicleSound;
use rsz_physics::types::{Damage, LampSet, Scope, Side};
use rsz_physics::{Event, VehicleCommand};
use rsz_vehicle_def::fiz::Couplings;

use super::super::network::*;
use super::*;
use crate::num::near_eps;

/// Two machines on the same tracks, with the same train of three on each. The second one only shows it.
struct Pair {
    host: Scene,
    guest: Scene,
    train: Vec<VehicleId>,
}

impl Pair {
    fn new(layout: &Layout, track: &str, offset: f64) -> Self {
        let mut host = Scene::new(layout);
        let mut guest = Scene::new(layout);
        let train = host.train("wagon", track, offset, 3);
        assert_eq!(guest.train("wagon", track, offset, 3), train);
        for id in &train {
            guest.world.set_replica(*id, true);
        }
        Self { host, guest, train }
    }

    /// A frame of the host, and of the guest who hears of it at once.
    fn frame(&mut self) {
        self.host.frame();
        self.tell();
        self.guest.frame();
    }

    fn tell(&mut self) {
        let reference = self.train[1];
        let anchor = self
            .host
            .world
            .train_place(reference, &self.host.network)
            .expect("on the tracks");
        let shown = ShownPlace {
            anchor,
            travelled: anchor.travelled,
            speed: anchor.speed,
            acceleration: anchor.acceleration,
        };
        assert!(
            self.guest
                .world
                .show_train(reference, &shown, &mut self.guest.network)
        );
    }

    fn run(&mut self, time: f64) {
        for _ in 0..(time / 0.02) as usize {
            self.frame();
        }
    }

    /// How far the two trains are apart at the worst \[m\].
    fn apart(&self) -> f64 {
        self.train
            .iter()
            .map(|id| self.host.place(*id).distance(self.guest.place(*id)))
            .fold(0.0, f64::max)
    }
}

fn with_switch() -> Layout {
    let mut layout = Layout::default();
    layout.plain("before", at(0.0, -200.0), at(0.0, 0.0));
    layout.switch("switch", at(0.0, 0.0));
    layout.plain("straight", at(0.0, 30.0), at(0.0, 500.0));
    // counted against the way of the train
    layout.plain("aside", at(3.0, 500.0), at(3.0, 30.0));
    layout
}

#[test]
fn a_train_is_shown_where_it_is() {
    let mut pair = Pair::new(&with_switch(), "before", 180.0);
    for scene in [&mut pair.host, &mut pair.guest] {
        let switch = scene.network.find("switch").expect("there");
        scene.network.throw(switch, 1, -1.0, -1.0, &mut Vec::new());
    }
    pair.host.push(&pair.train, 12.0);
    pair.run(5.0);
    // the switch is thrown behind it, which doesn't bring it back
    let switch = pair.guest.network.find("switch").expect("there");
    pair.guest.network.throw(switch, 0, -1.0, -1.0, &mut Vec::new());
    pair.run(10.0);
    // couplers give, so the vehicles are a little apart from the straightened train
    assert!(pair.apart() < 0.05, "{}", pair.apart());
    let place = pair.guest.place(pair.train[1]);
    assert!(near_eps(place.x, 3.0, 0.001) && place.z > 100.0, "{place}");
    let shown = pair
        .guest
        .world
        .train_place(pair.train[1], &pair.guest.network)
        .expect("there");
    let told = pair
        .host
        .world
        .train_place(pair.train[1], &pair.host.network)
        .expect("there");
    assert_eq!((shown.track, shown.reversed), (told.track, true));
    assert!(near_eps(shown.along, told.along, 1e-6));
    // its wheels turn, and its body goes as fast
    let moves = |scene: &Scene| {
        scene
            .world
            .vehicle(pair.train[0])
            .expect("there")
            .state
            .moves
            .wheels
            .driving
    };
    assert!(moves(&pair.guest) != 0.0);
    assert!(near_eps(
        pair.guest.state(pair.train[0]).body.velocity,
        told.speed,
        1e-9
    ));
    // it is on the tracks for whoever looks for it
    let aside = pair.guest.network.find("aside").expect("there");
    assert_eq!(pair.guest.network.state(aside).vehicles.len(), 3);
}

#[test]
fn news_late_and_lost_still_bring_it_along() {
    let mut pair = Pair::new(&with_switch(), "before", 180.0);
    let reference = pair.train[1];
    pair.host.push(&pair.train, 12.0);
    let mut anchor = pair
        .host
        .world
        .train_place(reference, &pair.host.network)
        .expect("there");
    for frame in 0..600 {
        pair.host.frame();
        let now = pair
            .host
            .world
            .train_place(reference, &pair.host.network)
            .expect("there");
        if frame % 25 == 0 {
            anchor = now;
        }
        let shown = ShownPlace {
            anchor,
            travelled: now.travelled,
            speed: now.speed,
            acceleration: 0.0,
        };
        assert!(
            pair.guest
                .world
                .show_train(reference, &shown, &mut pair.guest.network)
        );
        pair.guest.frame();
        assert!(pair.apart() < 0.1, "{frame}: {}", pair.apart());
    }
}

#[test]
fn a_train_put_elsewhere_is_put_there_here_too() {
    let mut pair = Pair::new(&with_switch(), "before", 180.0);
    pair.run(0.1);
    let aside = pair.host.network.find("aside").expect("there");
    let mut offset = 300.0;
    for id in pair.train.clone() {
        assert!(
            pair.host
                .world
                .move_to(&mut pair.host.network, id, aside, offset, true)
        );
        offset += length();
    }
    pair.run(0.1);
    assert!(pair.apart() < 0.01, "{}", pair.apart());
    assert!(near_eps(
        pair.guest.place(pair.train[0]).z,
        200.0 + 0.5 * length(),
        0.05
    ));
}

#[test]
fn a_place_of_no_sense_is_refused() {
    let mut pair = Pair::new(&with_switch(), "before", 180.0);
    let reference = pair.train[1];
    let good = pair
        .host
        .world
        .train_place(reference, &pair.host.network)
        .expect("there");
    let from = pair.guest.place(reference);
    let mut show = |anchor: TrainPlace, travelled: f64| {
        let shown = ShownPlace {
            anchor,
            travelled,
            speed: 0.0,
            acceleration: 0.0,
        };
        pair.guest
            .world
            .show_train(reference, &shown, &mut pair.guest.network)
    };
    assert!(!show(good, f64::NAN));
    assert!(!show(
        TrainPlace {
            track: rsz_core::TrackId(77),
            ..good
        },
        0.0
    ));
    assert!(!show(TrainPlace { along: 1e30, ..good }, 0.0));
    assert_eq!(pair.guest.place(reference), from);
    // one it moves itself isn't shown
    let shown = ShownPlace {
        anchor: good,
        travelled: 0.0,
        speed: 0.0,
        acceleration: 0.0,
    };
    assert!(
        !pair
            .host
            .world
            .show_train(reference, &shown, &mut pair.host.network)
    );
}

#[test]
fn what_goes_on_in_a_vehicle_is_shown() {
    let mut pair = Pair::new(&with_switch(), "before", 180.0);
    let id = pair.train[0];
    let command = |scene: &mut Scene, command| {
        scene.world.command(id, command).expect("it can be done");
    };
    command(
        &mut pair.host,
        VehicleCommand::BatterySwitch {
            on: true,
            scope: Scope::Local,
        },
    );
    command(
        &mut pair.host,
        VehicleCommand::SetLitLights {
            end: End::Front,
            lamps: LampSet::RED_LEFT,
        },
    );
    let state = &mut pair.host.world.fleet_mut().vehicle_mut(id).expect("there").state;
    state.air.brake_pipe.pressure = 4.7;
    state.doors.sides[Side::Left].position = 1.0;
    state.doors.sides[Side::Left].opening = true;
    let (levels, switched) = (pair.host.world.levels(id), pair.host.world.switched(id));
    assert!(pair.guest.world.show_levels(id, &levels));
    assert!(pair.guest.world.show_switched(id, &switched));
    // of a later version, and out of all reason
    assert!(
        pair.guest
            .world
            .show_levels(id, &[(255, 1), (Level::MainPipe.id(), i32::MAX)])
    );

    let state = pair.guest.state(id);
    assert_eq!(state.air.brake_pipe.pressure, 4.7);
    assert_eq!(state.air.main_pipe.pressure, 20.0);
    assert_eq!(state.electrics.lights.lit[End::Front], LampSet::RED_LEFT);
    assert_eq!(
        state.electrics.low_voltage.battery_on,
        pair.host.state(id).electrics.low_voltage.battery_on
    );
    assert_eq!(pair.guest.world.switched(id), switched);
    // the doors go there in a while
    assert_eq!(state.doors.sides[Side::Left].position, 0.0);
    pair.guest.frame();
    let door = pair.guest.state(id).doors.sides[Side::Left].clone();
    assert!(
        door.opening && door.position > 0.05 && door.position < 0.3,
        "{}",
        door.position
    );
    pair.guest.run(2.0);
    let door = &pair.guest.state(id).doors.sides[Side::Left];
    assert!(door.open && door.opening && !door.closed);
    // they are told to close, and wait with their warning
    let state = &mut pair.host.world.fleet_mut().vehicle_mut(id).expect("there").state;
    (
        state.doors.sides[Side::Left].opening,
        state.doors.sides[Side::Left].closing,
    ) = (false, true);
    let switched = pair.host.world.switched(id);
    assert!(pair.guest.world.show_switched(id, &switched));
    pair.guest.frame();
    let door = &pair.guest.state(id).doors.sides[Side::Left];
    assert!(door.closing && !door.opening && door.open);
    // no other machine changes what is moved here
    assert!(!pair.host.world.show_levels(id, &levels));
    assert!(pair.host.world.levels(VehicleId(99)).is_empty());
}

#[test]
fn a_derailed_vehicle_lies_where_it_is_told() {
    let mut pair = Pair::new(&with_switch(), "before", 180.0);
    let id = pair.train[2];
    let pose = Pose {
        position: DVec3::new(4.0, 0.3, -90.0),
        rotation: DQuat::from_rotation_y(0.4),
    };
    assert!(
        pair.guest
            .world
            .show_off_track(id, Some((&pose, true)), &pair.guest.network)
    );
    pair.host.push(&pair.train, 5.0);
    pair.run(1.0);
    let frame = pair.guest.world.vehicle(id).expect("there").state.frame;
    assert!(
        frame.position.distance(pose.position) < 1e-9
            && frame.pose().rotation.angle_between(pose.rotation) < 1e-6
    );
    let odd = Pose {
        position: DVec3::NAN,
        rotation: DQuat::IDENTITY,
    };
    assert!(
        !pair
            .guest
            .world
            .show_off_track(id, Some((&odd, true)), &pair.guest.network)
    );
    // put back on the rails
    assert!(pair.guest.world.show_off_track(id, None, &pair.guest.network));
    assert!(!pair.guest.state(id).body.damage.has(Damage::DERAILED));
    assert_eq!(pair.guest.place(id).x, 0.0);
}

#[test]
fn a_train_goes_on_elsewhere_from_the_state_it_had() {
    let mut pair = Pair::new(&with_switch(), "before", 180.0);
    pair.host.push(&pair.train, 8.0);
    pair.run(3.0);
    let state = pair
        .host
        .world
        .hand_over(pair.train[2], &pair.host.network)
        .expect("it has a state");
    assert_eq!(state.vehicles.len(), 3);
    // as it comes over the network
    let sent = postcard::to_allocvec(&state).expect("it can be written");
    assert!(sent.len() < 3 * 8000, "{}", sent.len());
    let state: TrainState = postcard::from_bytes(&sent).expect("it can be read");
    pair.guest
        .world
        .take_over(&state, &mut pair.guest.network)
        .expect("it fits");
    assert_eq!(pair.guest.world.own_vehicles().count(), 3);
    pair.host.run(10.0);
    pair.guest.run(10.0);
    assert!(pair.apart() < 1e-6, "{}", pair.apart());
    for id in &pair.train {
        assert_eq!(pair.host.state(*id).rng, pair.guest.state(*id).rng);
    }
}

#[test]
fn a_state_which_does_not_fit_is_refused() {
    let mut pair = Pair::new(&with_switch(), "before", 180.0);
    let network = &mut pair.guest.network;
    let good = pair
        .host
        .world
        .hand_over(pair.train[0], &pair.host.network)
        .expect("it has a state");
    let world = &mut pair.guest.world;
    let before = world.snapshot();
    let with = |change: &dyn Fn(&mut TrainState)| {
        let mut state = good.clone();
        change(&mut state);
        state
    };
    let mut refused = |state: TrainState| world.take_over(&state, network).expect_err("it doesn't fit");
    assert_eq!(
        refused(with(&|state| state.vehicles.clear())),
        HandOverError::Vehicles
    );
    assert_eq!(
        refused(with(&|state| state.vehicles[0].0 = VehicleId(9))),
        HandOverError::Vehicles
    );
    let twice = refused(with(&|state| state.vehicles[1] = state.vehicles[0].clone()));
    assert_eq!(twice, HandOverError::Vehicles);
    let one = refused(with(&|state| {
        state.vehicles.truncate(1);
    }));
    assert!(matches!(one, HandOverError::Couplings(_)));
    let nowhere = refused(with(&|state| state.place.track = rsz_core::TrackId(50)));
    assert_eq!(nowhere, HandOverError::Place);
    let long = refused(with(&|state| {
        state.vehicles[0].2.destination.station = "x".repeat(5000)
    }));
    assert_eq!(long, HandOverError::Unsound(Unsound::LongText(5000)));
    let odd = refused(with(&|state| state.vehicles[0].1.body.velocity = f64::NAN));
    assert_eq!(odd, HandOverError::Unsound(Unsound::Number));
    assert_same(&world.snapshot(), &before);
    // and here, where the train is moved already
    let own = pair.host.world.take_over(&good, &mut pair.host.network);
    assert_eq!(own, Err(HandOverError::NotAReplica(pair.train[0])));
}

#[test]
fn a_train_parted_on_both_machines_goes_on_in_two() {
    let mut pair = Pair::new(&with_switch(), "before", 180.0);
    for scene in [&mut pair.host, &mut pair.guest] {
        scene
            .world
            .uncouple(pair.train[0], End::Rear)
            .expect("they stand");
    }
    pair.host.push(&pair.train[..1], 4.0);
    pair.run(5.0);
    let gone = |scene: &Scene| scene.place(pair.train[0]).z;
    // the reference of what was told is in the rest
    assert!(near_eps(gone(&pair.guest), 180.0 - 200.0 - 0.5 * length(), 0.01));
    assert!(gone(&pair.host) > gone(&pair.guest) + 10.0);
    assert!(
        !pair
            .guest
            .world
            .are_connected(pair.train[0], pair.train[1], Couplings::COUPLER)
    );
}

#[test]
fn what_is_only_heard_of_a_vehicle_is_told_too() {
    let mut pair = Pair::new(&with_switch(), "before", 180.0);
    let id = pair.train[0];
    let relays = |pair: &mut Pair| {
        let (levels, switched) = (pair.host.world.levels(id), pair.host.world.switched(id));
        assert!(pair.guest.world.show_levels(id, &levels) && pair.guest.world.show_switched(id, &switched));
        let report = pair.guest.frame();
        let own = report.events.into_iter().filter(|event| event.vehicle == id);
        own.filter(|event| matches!(event.event, Event::Sound { .. } | Event::CouplerSound { .. }))
            .map(|event| event.event)
            .collect::<Vec<_>>()
    };
    let relay = |pair: &mut Pair, loud| {
        let state = &mut pair.host.world.fleet_mut().vehicle_mut(id).expect("there").state;
        state.outbox.emit(Event::Sound {
            sound: VehicleSound::Relay,
            loud,
        });
        pair.host.frame();
    };
    relay(&mut pair, false);
    let state = &mut pair.host.world.fleet_mut().vehicle_mut(id).expect("there").state;
    state.traction.motor_moment = -1230.0;
    state.air.brakes.unit_force = 4560.0;
    state.body.wheels.flat = 7.5;
    state.doors.locked = true;
    state.air.supply.compressor.governor_locked = true;
    assert_eq!(relays(&mut pair), [], "what was before isn't heard now");
    let state = pair.guest.state(id);
    assert_eq!(state.traction.motor_moment, -1230.0);
    assert_eq!(state.air.brakes.unit_force, 4560.0);
    assert_eq!(state.body.wheels.flat, 7.5);
    assert!(state.doors.locked && state.air.supply.compressor.governor_locked);
    relay(&mut pair, true);
    let heard = Event::Sound {
        sound: VehicleSound::Relay,
        loud: true,
    };
    assert_eq!(relays(&mut pair), [heard]);
    assert_eq!(relays(&mut pair), [], "once");
}

#[test]
fn the_calls_of_an_etcs_are_told_too() {
    use rsz_protection::etcs::{EtcsCalls, EtcsLevel, EtcsMessage, MovementAuthority, TrainData};
    use rsz_protection::{AtpConfig, ProtectionConfig, Telegram, TrainProtection};

    let mut pair = Pair::new(&with_switch(), "before", 180.0);
    let id = pair.train[0];
    let tell = |pair: &mut Pair| {
        let switched = pair.host.world.switched(id);
        assert!(pair.guest.world.show_switched(id, &switched));
        pair.guest.world.heard(id).expect("it is there").etcs
    };
    assert_eq!(tell(&mut pair), EtcsCalls::default());
    let protection = &mut pair
        .host
        .world
        .fleet_mut()
        .vehicle_mut(id)
        .expect("there")
        .state
        .security
        .protection;
    *protection = TrainProtection::new(&ProtectionConfig {
        atp: AtpConfig {
            etcs_level1: true,
            ..AtpConfig::default()
        },
        ..ProtectionConfig::default()
    });
    let train = TrainData {
        length: 100.0,
        brake_percentage: 100.0,
        max_speed: 100.0,
        ..TrainData::default()
    };
    protection.atp.etcs_start_directly(EtcsLevel::Level1, train);
    let message = EtcsMessage {
        authority: Some(MovementAuthority {
            end_of_authority: 3000.0,
            ..MovementAuthority::default()
        }),
        ..EtcsMessage::default()
    };
    assert!(protection.read(&Telegram::etcs(message)));
    let own = EtcsCalls::of(protection.atp.etcs().expect("it is fitted"));
    assert!(own.information > 0, "{own:?}");
    assert_eq!(tell(&mut pair), own);
}

#[test]
fn everybody_sees_the_same_wipers() {
    use rsz_vehicle_def::fiz::Wipers;

    use crate::own_wipers::{OWN_WIPERS, usual};

    let put = |scene: &mut Scene| {
        scene.put_with("wagon", "line", 100.0, |placing| {
            let mut stock =
                (*super::super::testing::stock_with(|fiz| fiz.wipers = usual(1, 4, &Wipers::default())))
                    .clone();
            stock.parts.wipers = OWN_WIPERS;
            placing.stock = std::sync::Arc::new(stock);
        })
    };
    let (mut host, mut guest) = (Scene::line(500.0), Scene::line(500.0));
    let id = put(&mut host);
    assert_eq!(put(&mut guest), id);
    guest.world.set_replica(id, true);
    let body = host.world.fleet.vehicle_mut(id).expect("there");
    (body.state.cab.active, body.state.electrics.low_voltage.battery_on) = (-1, true);
    let command = VehicleCommand::StepWiperSelector { wiper: None, step: 2 };
    host.world.command(id, command).expect("it can");
    let mut farthest = 0.0_f64;
    for _ in 0..120 {
        host.frame();
        assert!(guest.world.show_switched(id, &host.world.switched(id)));
        guest.frame();
        let [own, seen] = [&host, &guest].map(|scene| scene.state(id).cab.wipers.position(1));
        assert!((own - seen).abs() < 0.1, "{own} is seen as {seen}");
        farthest = farthest.max(seen);
        assert_eq!(
            guest.state(id).cab.wipers.position(0),
            0.0,
            "those of the other cab stand"
        );
    }
    assert!(farthest > 0.95, "{farthest}");
}

#[test]
fn everybody_sees_the_knobs_and_the_handles_of_pneumatic_wipers() {
    use rsz_vehicle_def::fiz::WiperDrive;

    let put = |scene: &mut Scene| {
        scene.put_with("wagon", "line", 100.0, |placing| {
            let mut stock =
                (*super::super::testing::stock_with(|fiz| fiz.wipers.drive = WiperDrive::Pneumatic)).clone();
            stock.parts.wipers = 4;
            placing.stock = std::sync::Arc::new(stock);
        })
    };
    let (mut host, mut guest) = (Scene::line(500.0), Scene::line(500.0));
    let id = put(&mut host);
    assert_eq!(put(&mut guest), id);
    guest.world.set_replica(id, true);
    for command in [
        VehicleCommand::SetWiperReducer {
            wiper: 1,
            setting: 0.4,
        },
        VehicleCommand::SetWiperReducer {
            wiper: 3,
            setting: 0.0,
        },
        VehicleCommand::ToggleWiperCutOff { wiper: 2 },
        VehicleCommand::HoldWiperHandle { wiper: 0, held: true },
        VehicleCommand::DragWiperHandle {
            wiper: 3,
            position: Some(0.5),
        },
    ] {
        host.world.command(id, command).expect("it can");
    }
    let tell = |host: &Scene, guest: &mut Scene| {
        assert!(guest.world.show_switched(id, &host.world.switched(id)));
        guest.state(id).cab.wipers.clone()
    };
    let seen = tell(&host, &mut guest);
    assert_eq!(
        (seen.reducers[0], seen.reducers[2], seen.reducers[3]),
        (1.0, 1.0, 0.0)
    );
    assert!((seen.reducers[1] - 0.4).abs() < 0.005, "{:?}", seen.reducers);
    assert_eq!(seen.cut_off, [false, false, true, false]);
    assert_eq!(seen.handle_held, [true, false, false, false]);
    assert_eq!(seen.handle_dragged, [None, None, None, Some(0.5)]);
    for _ in 0..40 {
        host.frame();
        guest.frame();
    }
    for wiper in 0..4 {
        let [own, seen] = [&host, &guest].map(|scene| scene.state(id).cab.wipers.position(wiper));
        assert!((own - seen).abs() < 1e-9, "{wiper}: {own} is seen as {seen}");
    }
    assert_eq!(guest.state(id).cab.wipers.position(3), 0.5);
    let command = VehicleCommand::DragWiperHandle {
        wiper: 3,
        position: None,
    };
    host.world.command(id, command).expect("it can");
    assert_eq!(tell(&host, &mut guest).handle_dragged, [None; 4]);
}

#[test]
fn wipers_of_a_car_without_a_battery_have_the_voltage_of_the_train() {
    use rsz_vehicle_def::fiz::{Start, Wipers};

    use crate::own_wipers::usual;

    let moved = |battery_on: bool, is_replica: bool| {
        let mut scene = Scene::line(500.0);
        // the driving car, whose battery is never on, and the one with the motors
        let driving = scene.put_with("driving", "line", 200.0, |placing| {
            placing.stock = super::super::testing::stock_with(|fiz| {
                fiz.wipers = usual(1, 4, &Wipers::default());
                fiz.control.starts.battery = Start::Disabled;
            });
        });
        let motor = scene.put(
            "motor",
            "line",
            200.0 - super::super::testing::stock().definition.length(),
        );
        let scene_network = &mut scene.network;
        scene
            .world
            .attach_next(driving, motor, Couplings::COUPLER, scene_network);
        let train = [driving, motor];
        let body = scene.world.fleet.vehicle_mut(train[0]).expect("there");
        body.state.cab.wipers.selector = 3;
        (body.state.cab.active, body.state.electrics.low_voltage.battery_on) = (1, false);
        let motor = scene.world.fleet.vehicle_mut(train[1]).expect("there");
        motor.state.electrics.low_voltage.battery_on = battery_on;
        for id in &train {
            scene.world.set_replica(*id, is_replica);
        }
        let mut farthest = 0.0_f64;
        for _ in 0..60 {
            scene.frame();
            farthest = farthest.max(scene.state(train[0]).cab.wipers.position(0));
        }
        farthest
    };
    for is_replica in [false, true] {
        assert!(moved(true, is_replica) > 0.9);
        assert_eq!(moved(false, is_replica), 0.0);
    }
}

#[test]
fn a_steam_locomotive_is_shown_with_its_smoke_and_its_beats() {
    use rsz_physics::diesel::steam::SteamLever;
    use rsz_vehicle_def::fiz::{EngineKind, Steam};

    let mut layout = Layout::default();
    layout.plain("line", at(0.0, 0.0), at(0.0, 2000.0));
    let stock = stock_with(|fiz| {
        fiz.engine.kind = EngineKind::SteamEngine;
        fiz.body.power = 1600.0;
        fiz.steam = Some(Box::new(Steam::default()));
        (fiz.control.main_positions, fiz.control.second_positions) = (20, 20);
    });
    let mut scenes = [Scene::new(&layout), Scene::new(&layout)];
    let ids = scenes.each_mut().map(|scene| {
        scene.put_with("steam", "line", 300.0, |placing| {
            placing.stock = Arc::clone(&stock)
        })
    });
    assert_eq!(ids[0], ids[1]);
    let id = ids[0];
    let [mut host, mut guest] = scenes;
    guest.world.set_replica(id, true);
    for command in [
        VehicleCommand::SteamLever {
            lever: SteamLever::Reverser,
            value: 0.8,
        },
        VehicleCommand::SteamLever {
            lever: SteamLever::Regulator,
            value: 0.6,
        },
        VehicleCommand::SteamLever {
            lever: SteamLever::Blower,
            value: 0.5,
        },
        VehicleCommand::SteamLever {
            lever: SteamLever::CylinderCocks,
            value: 1.0,
        },
        VehicleCommand::SteamFireman { on: false },
    ] {
        host.world.command(id, command).expect("it can be done");
    }
    // what only it has is told of it alone: another vehicle costs no more on the line than before
    let plain = host.put("plain", "line", 600.0);
    let told = |id| (host.world.levels(id).len(), host.world.switched(id).len());
    assert_eq!(told(id), (told(plain).0 + 13, told(plain).1 + 13));
    let steam = |scene: &Scene| scene.state(id).diesel.steam.as_ref().expect("it has").clone();
    let mut began = None;
    for _ in 0..500 {
        host.push(&[id], 8.0);
        host.frame();
        let anchor = host.world.train_place(id, &host.network).expect("on the tracks");
        let shown = ShownPlace {
            anchor,
            travelled: anchor.travelled,
            speed: anchor.speed,
            acceleration: anchor.acceleration,
        };
        assert!(guest.world.show_train(id, &shown, &mut guest.network));
        assert!(guest.world.show_levels(id, &host.world.levels(id)));
        assert!(guest.world.show_switched(id, &host.world.switched(id)));
        guest.frame();
        began.get_or_insert_with(|| [&host, &guest].map(|scene| steam(scene).readings.beats));
    }
    let (there, here) = (steam(&host), steam(&guest));
    assert!(!here.fireman);
    let near = |one: f64, other: f64, by: f64| assert!((one - other).abs() <= by, "{one} and {other}");
    let (told, seen) = (there.readings, here.readings);
    assert!(
        told.chimney_steam > 0.5 && told.cocks > 0.0 && told.blower > 0.0,
        "{told:?}"
    );
    near(told.boiler_pressure, seen.boiler_pressure, 0.01);
    near(told.chest_pressure, seen.chest_pressure, 0.01);
    near(told.water_glass, seen.water_glass, 0.01);
    near(told.chimney_steam, seen.chimney_steam, 0.02);
    near(told.chimney_gas, seen.chimney_gas, 0.02);
    near(told.cocks, seen.cocks, 0.02);
    near(told.blower, seen.blower, 0.02);
    near(told.smoke, seen.smoke, 0.01);
    near(told.tender_water, seen.tender_water, 50.0);
    near(told.tender_coal, seen.tender_coal, 10.0);
    near(told.injectors, seen.injectors, 0.1);
    near(told.fire_temperature, seen.fire_temperature, 10.0);
    // its smoke looks the same, and it is heard as often
    let plume = |scene: &Scene| {
        let body = scene.world.fleet().vehicle(id).expect("there");
        crate::steam::plume(body.definition(), &body.state).expect("it has a chimney")
    };
    near(plume(&host).density, plume(&guest).density, 0.02);
    let began = began.expect("it went");
    let beats = [told.beats - began[0], seen.beats - began[1]];
    assert!(beats[0] > 40 && beats[0].abs_diff(beats[1]) <= 3, "{beats:?}");
    // its levers stand as they do there
    let levers = [&host, &guest].map(|scene| scene.state(id).diesel.steam_controls);
    near(levers[0].regulator, levers[1].regulator, 1e-9);
    near(levers[0].blower, levers[1].blower, 1e-9);
    assert!(levers[1].cylinder_cocks);
}
