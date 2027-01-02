// SPDX-License-Identifier: MPL-2.0
//! What a player does to a small world made up here to the last file.

use std::path::Path;
use std::sync::Arc;

use rsz_physics::settings::{CollisionModel, DerailmentModel};
use rsz_vfs::{Layer, LayerSource, Vfs};
use rsz_weather::{Choice, Date};

use super::*;
use crate::load::ground::GroundDetail;
use crate::load::{Content, Watch, Wish};
use crate::{Rules, Saved};

const TRACK: &str = "node -1 0 tor track normal 1000 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
    0 0 0 0  0 0 0  0 0 0  0 0 1000 0  0 endtrack\n";
const COACHES: &str = "trainset none tor 400 0\nnode -1 0 WAGON1 dynamic zmyslone none wagon 0 nobody 3 0 enddynamic\n\
    node -1 0 WAGON2 dynamic zmyslone none wagon 0 nobody 0 0 enddynamic\nendtrainset\n";

/// A scenery with a track and two coaches, what `before` says in front of it, and other files beside.
fn load(before: &str, more: &[(&str, &str)], wish: Wish) -> Arc<Content> {
    let folder = tempfile::tempdir().expect("a folder for a test");
    let scenery = format!("{before}\ntime 10:20 6:00 19:30 endtime\n{TRACK}FirstInit\n{COACHES}");
    let write = |path: &str, text: &str| {
        let path = folder.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).expect("a folder");
        std::fs::write(path, text).expect("a file");
    };
    write("scenery/proba.scn", &scenery);
    write(
        "dynamic/zmyslone/wagon.fiz",
        include_str!("../../../tests/fixtures/steam/wagon.fiz"),
    );
    write("dynamic/zmyslone/wagon.mmd", "models: wagon.t3d\nendmodels\n");
    for (path, text) in more {
        write(path, text);
    }
    let layer = Layer::scan(LayerSource::installation(folder.path())).expect("it was just written");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
    let wish = Wish {
        scenery: "proba.scn".into(),
        ground: GroundDetail::None,
        vehicle_models: false,
        ..wish
    };
    Content::load(files, &wish, &Watch::new()).expect("it can be read")
}

fn begin(content: &Arc<Content>, rules: Rules) -> (Simulation, PlayerId) {
    let mut simulation = Simulation::new(content, rules);
    let me = simulation.enter_alone("Player", rsz_core::glam::DVec3::new(-3.0, 0.0, 300.0), 0.0);
    (simulation, me)
}

fn debugging() -> Rules {
    let mut rules = Rules::default();
    rules.physics.debug = true;
    rules
}

fn key(command: Command, phase: Phase, value: f64) -> Action {
    Action::Cab {
        command,
        phase,
        value: [value, 0.0],
    }
}

#[test]
fn the_clock_jumps_in_the_debug_mode() {
    let content = load("config scenario.date 31.12 endconfig", &[], Wish::default());
    let press = |command, value| key(command, Phase::Press, value);
    let (mut simulation, me) = begin(&content, Rules::default());
    let small = press(Command::TimeJumpSmall, 0.0);
    assert_eq!(simulation.act(me, &small), Err(Refusal::NothingToDo));
    assert_eq!(
        (simulation.sky().time().hour, simulation.sky().time().minute),
        (10, 20)
    );

    let (mut simulation, me) = begin(&content, debugging());
    let clock = |simulation: &Simulation| {
        let time = simulation.sky().time();
        (time.hour, time.minute)
    };
    assert_eq!(simulation.act(me, &small), Ok(()));
    assert_eq!(clock(&simulation), (10, 25));
    // the key let go does nothing more
    assert_eq!(
        simulation.act(me, &key(Command::TimeJumpSmall, Phase::Release, 0.0)),
        Ok(())
    );
    assert_eq!(simulation.act(me, &press(Command::TimeJumpLarge, 0.0)), Ok(()));
    assert_eq!(clock(&simulation), (10, 45));
    // over midnight, and here over the end of the year
    assert_eq!(
        simulation.act(me, &press(Command::TimeJump, 14.0 * 3600.0)),
        Ok(())
    );
    assert_eq!(clock(&simulation), (0, 45));
    let date = simulation.sky().world().clock().date();
    assert_eq!((date.year, date.month, date.day), (2024, 1, 1));
    for nonsense in [f64::NAN, -5.0, 1e12] {
        assert_eq!(
            simulation.act(me, &press(Command::TimeJump, nonsense)),
            Err(Refusal::Impossible)
        );
    }
}

#[test]
fn a_broken_coupler_is_mended() {
    let content = load("", &[], Wish::default());
    let (mut simulation, me) = begin(&content, Rules::default());
    let [one, other] =
        ["wagon1", "wagon2"].map(|name| simulation.vehicles().find(name).expect("it is there"));
    let joined = simulation
        .vehicles()
        .joined(one, End::Rear, Couplings::COUPLER)
        .expect("they are joined");
    assert_eq!(joined.vehicle, other);
    let broken = |simulation: &Simulation, id, end| {
        let body = simulation.vehicles().fleet().vehicle(id).expect("it is there");
        body.state.couplers[end].broken
    };
    for (id, end) in [(one, End::Rear), (other, joined.end)] {
        let body = simulation
            .rail
            .vehicles
            .fleet_mut()
            .vehicle_mut(id)
            .expect("it is there");
        body.state.couplers[end].broken = true;
    }
    let mend = Action::RepairCoupler {
        vehicle: one,
        end: End::Rear,
    };
    assert_eq!(simulation.act(me, &mend), Ok(()));
    // the one it is joined with as well
    assert!(!broken(&simulation, one, End::Rear) && !broken(&simulation, other, joined.end));
    assert_eq!(simulation.act(me, &mend), Err(Refusal::NothingToDo));
}

#[test]
fn a_scenery_sets_how_hard_it_is() {
    let config = "config crashdamage no physics.derailment off physics.collisions new livetraction no \
        ai.trainman yes couplerphysics perhaps endconfig";
    let simulation = Simulation::new(&load(config, &[], Wish::default()), Rules::default());
    let (rules, usual) = (simulation.rules(), Rules::default());
    assert!(!rules.physics.crash_damage && !rules.vehicles.live_wires && rules.drivers.trainman);
    assert_eq!(rules.physics.derailment, DerailmentModel::Off);
    assert_eq!(rules.physics.collisions, CollisionModel::Physical);
    // a value it can't have leaves the rule
    assert_eq!(rules.physics.couplers, usual.physics.couplers);
    assert_eq!(simulation.rail.driver_settings, rules.drivers);
    // one which sets nothing changes nothing
    let plain = Simulation::new(&load("", &[], Wish::default()), Rules::default());
    assert_eq!(*plain.rules(), usual);
}

#[test]
fn the_clock_is_locked_with_the_weather_of_now() {
    let today = Date {
        year: 2026,
        month: 12,
        day: 24,
    };
    let wish = Wish {
        weather: Some(Choice::Live),
        now: Some((today, 72_345.0)),
        ..Wish::default()
    };
    let clock = Action::Weather(Box::new(rsz_weather::Command::Clock {
        date: today,
        seconds: 0.0,
    }));
    // the mark is in the file with the tracks
    let track = [("scenery/okolica.scm", "//$g PUWG1992 571000 244000\n")];
    let content = load("include okolica.scm end", &track, wish.clone());
    assert!(content.land.origin.is_some() && content.weather.place.is_some());
    let (mut simulation, me) = begin(&content, Rules::default());
    assert_eq!(
        (simulation.sky().time().hour, simulation.sky().time().minute),
        (20, 5)
    );
    assert_eq!(simulation.act(me, &clock), Err(Refusal::Locked));
    // off the map there is no such weather
    let (mut simulation, me) = begin(&load("", &[], wish), Rules::default());
    assert_eq!(simulation.act(me, &clock), Ok(()));
}

#[test]
fn a_table_of_climates_beside_the_game_holds() {
    let table = "station Tutaj 50.0 20.0 200\nmonth 6 28 34 40 1 0 0 0 0 0 0 0\n";
    let files = [("climate/stations.txt", table)];
    let content = load("//$g PUWG1992 571000 244000", &files, Wish::default());
    let simulation = Simulation::new(&content, Rules::default());
    let known = |simulation: &Simulation| simulation.sky().world().stations().clone();
    assert_eq!(known(&simulation).list().len(), 1);
    assert_eq!(simulation.sky().world().temperature(), 31.0);
    let saved = simulation.save().expect("it can be saved");
    let again = Simulation::restore(&content, &saved).expect("and gone on from");
    assert_eq!(known(&again), known(&simulation));
}

/// The pressure of a report is there for the vehicles and after a saved drive, and one without a boiler doesn't care. That a steam engine
/// feels it is in `tests/steam.rs`.
#[test]
fn the_pressure_is_for_the_vehicles_and_in_a_saved_drive() {
    let content = load("", &[], Wish::default());
    let report = |pressure: &str| {
        let (mut simulation, me) = begin(&content, Rules::default());
        let text = format!("27010KT 9999 15/10{pressure}");
        let command = rsz_weather::Command::Text { text, seconds: 0.0 };
        assert_eq!(simulation.act(me, &Action::Weather(Box::new(command))), Ok(()));
        let wagon = simulation.vehicles().find("wagon1").expect("it is there");
        simulation.push_train(wagon, 5.0);
        (simulation, wagon)
    };
    let go = |simulation: &mut Simulation| (0..100).for_each(|_| simulation.step());
    let told = |simulation: &Simulation| simulation.sky().around(&Default::default()).air_pressure;
    let ((mut low, wagon), (mut untold, _)) = (report(" Q0981"), report(""));
    go(&mut low);
    go(&mut untold);
    assert_eq!((told(&low), told(&untold)), (Some(981.0), None));

    let states = [&low, &untold].map(|one| {
        let body = one.vehicles().fleet().vehicle(wagon).expect("it is there");
        assert!(body.state.body.velocity.abs() > 1.0);
        body.state.clone()
    });
    assert_eq!(states[0], states[1]);

    let bytes = low
        .save()
        .expect("it can be saved")
        .to_bytes()
        .expect("and written");
    let saved = Saved::from_bytes(&bytes).expect("and read");
    let mut again = Simulation::restore(&content, &saved).expect("and gone on from");
    go(&mut low);
    go(&mut again);
    assert_eq!(told(&again), Some(981.0));
    let states = [&low, &again].map(|one| one.save().expect("it can be saved"));
    assert_eq!(states[0].differences(&states[1]), [] as [String; 0]);
}

/// The cases of `tests/unit/test_vehicle_owner.cpp`.
#[test]
fn the_brakes_of_another_train_are_out_of_reach_those_of_a_vehicle_nobody_drives_arent() {
    let (ours, theirs) = (Some(VehicleId(0)), Some(VehicleId(1)));
    assert!(!is_other_train(ours, ours));
    assert!(is_other_train(theirs, ours));
    // a wagon uncoupled from its train
    assert!(!is_other_train(None, ours));
    // one's own vehicle without a driver
    assert!(!is_other_train(None, None));
    assert!(is_other_train(theirs, None));
}

#[test]
fn a_brake_key_on_foot_passes_over_a_train_somebody_else_drives() {
    // another coach five metres to the side, whose driver stays in it
    let beside = "node -1 0 obok track normal 1000 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
        -5 0 0 0  0 0 0  0 0 0  -5 0 1000 0  0 endtrack\n";
    let world = |driver: &str| {
        let train = format!(
            "{beside}FirstInit\ntrainset none obok 400 0\nnode -1 0 OBCY dynamic zmyslone none wagon 0 {driver} 0 0 \
             enddynamic\nendtrainset\n"
        );
        begin(&load(&train, &[], Wish::default()), Rules::default())
    };
    let press = |command| key(command, Phase::Press, 0.0);
    let turned = |simulation: &Simulation| {
        ["wagon1", "obcy"].map(|name| {
            let id = simulation.vehicles().find(name).expect("it is there");
            let body = simulation.vehicles().fleet().vehicle(id).expect("it is there");
            body.state.air.brakes.levers.hand_brake
        })
    };
    let stand = |simulation: &mut Simulation, me: PlayerId, aside: f64| {
        let id = simulation.vehicles().find("wagon1").expect("it is there");
        let middle = simulation
            .vehicles()
            .vehicle(id)
            .expect("it is there")
            .state
            .frame
            .position;
        let place = rsz_core::glam::DVec3::new(aside, 0.0, middle.z);
        simulation.place_person(walker_of(me), rsz_core::Frame::World, place, 0.0);
    };

    // nearer to the other one, which has a driver of its own
    let (mut simulation, me) = world("headdriver");
    stand(&mut simulation, me, -3.0);
    let nearest = simulation.beside(walker_of(me)).map(|(id, _)| id);
    assert_eq!(
        nearest,
        simulation.vehicles().find("obcy"),
        "the keys of the couplers take the nearest"
    );
    // both stand with their hand brakes on
    let before = turned(&simulation);
    assert_eq!(simulation.act(me, &press(Command::ManualBrakeDecrease)), Ok(()));
    let after = turned(&simulation);
    assert!(
        after[0] < before[0] && after[1] == before[1],
        "{before:?} {after:?}"
    );
    assert_eq!(simulation.act(me, &press(Command::ManualBrakeIncrease)), Ok(()));
    assert_eq!(turned(&simulation), before);
    // with nothing of one's own or nobody's within reach there is nothing to turn
    stand(&mut simulation, me, -7.0);
    assert_eq!(
        simulation.act(me, &press(Command::ManualBrakeDecrease)),
        Err(Refusal::NoCab)
    );
    assert_eq!(turned(&simulation), before);

    // the same place, and nobody in the other one: it is the nearest
    let (mut simulation, me) = world("nobody");
    stand(&mut simulation, me, -3.0);
    let before = turned(&simulation);
    assert_eq!(simulation.act(me, &press(Command::ManualBrakeDecrease)), Ok(()));
    let after = turned(&simulation);
    assert!(
        after[1] < before[1] && after[0] == before[0],
        "{before:?} {after:?}"
    );
}
