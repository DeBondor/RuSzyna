// SPDX-License-Identifier: MPL-2.0
//! Our own scenarios, with everything joined: loading, the same run twice, a run saved in the middle, and people at work.

mod common;

use common::{DRIVE, WALK, content, files, run, speed, vehicle, wish};
use rsz_ai::Told;
use rsz_core::glam::DVec3;
use rsz_core::{End, Frame, PlayerId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_sim::load::footing::Stance;
use rsz_sim::load::{Content, LoadError, Stage, Watch, Wish};
use rsz_sim::objects::ObjectState;
use rsz_sim::{
    Action, Conducting, Difficulty, FRAME, Happening, Leaving, Refusal, RestoreError, Right, Rights, Rules,
    Saved, Simulation, walker_of,
};
use rsz_text::Severity;
use rsz_vehicle_def::fiz::Couplings;
use rsz_walk::WalkInput;
use rsz_walk::vehicle::OpeningKind;

const ENGINE: &str = "TEK4-007";
const FIRST_COACH: &str = "TWP2-011";
const LAST_COACH: &str = "TWP2-012";

fn begun(scenery: &str) -> Simulation {
    Simulation::new(&content(scenery), Rules::default())
}

/// The bytes of all of a simulation.
fn bytes(simulation: &mut Simulation) -> Vec<u8> {
    let saved = simulation.save().expect("it can be saved");
    saved.to_bytes().expect("and written")
}

#[test]
fn the_scenarios_are_read_without_an_error() {
    for (scenery, vehicles, drivers) in [(DRIVE, 10, 1), (WALK, 10, 2)] {
        let content = content(scenery);
        let errors: Vec<_> = content
            .report
            .faults
            .iter()
            .filter(|fault| fault.severity == Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{errors:#?}");
        assert!(content.places.missing.is_empty(), "{:?}", content.places.missing);
        let simulation = begun(scenery);
        assert_eq!(simulation.vehicles().ids().len(), vehicles, "{scenery}");
        assert_eq!(simulation.drivers().iter().count(), drivers, "{scenery}");
    }
}

#[test]
fn a_loading_can_be_watched_and_stopped() {
    let watch = Watch::new();
    let read = Content::load(files(), &wish(DRIVE), &watch).expect("it can be read");
    assert!(watch.progress() > 0.9, "{:?}", watch.stage());
    assert!(
        read.report
            .seconds
            .iter()
            .any(|(stage, _)| *stage == Stage::Vehicles)
    );
    let stopped = Watch::new();
    stopped.stop();
    assert!(matches!(
        Content::load(files(), &wish(DRIVE), &stopped),
        Err(LoadError::Stopped)
    ));
    let missing = Wish {
        scenery: "nowhere.scn".into(),
        ..Wish::default()
    };
    assert!(matches!(
        Content::load(files(), &missing, &Watch::new()),
        Err(LoadError::Scenery(_))
    ));
}

/// Somebody who does this and that, the same way every time.
fn live(simulation: &mut Simulation, frames: u64) {
    let me = PlayerId(0);
    for _ in 0..frames {
        let frame = simulation.frames();
        let input = WalkInput {
            forward: if frame % 700 < 500 { 1.0 } else { 0.0 },
            turn: 0.004 * (frame as f32 * 0.01).sin(),
            run: frame % 300 < 100,
            jump: frame.is_multiple_of(211),
            ..WalkInput::default()
        };
        simulation.walk(me, input);
        if frame % 400 == 13 {
            let _ = simulation.act(
                me,
                &Action::cab(Command::NearestCarCouplingIncrease, Phase::Press),
            );
        }
        if frame == 1500 {
            let order = Action::Order {
                vehicle: vehicle(simulation, ENGINE),
                text: "SetVelocity".into(),
                values: [40.0, 40.0],
            };
            let _ = simulation.act(me, &order);
        }
        simulation.step();
    }
}

fn walker(simulation: &mut Simulation) {
    let camera = simulation
        .content()
        .cameras
        .values()
        .next()
        .expect("the scenery has one")
        .position;
    simulation.enter_alone("Test", camera, 0.3);
}

#[test]
fn two_runs_are_the_same_to_the_bit_on_one_thread_and_on_several() {
    let begin = |threads| {
        let rules = Rules {
            threads: Some(threads),
            ..Rules::of(Difficulty::Real)
        };
        let mut simulation = Simulation::new(&content(WALK), rules);
        walker(&mut simulation);
        live(&mut simulation, 3000);
        bytes(&mut simulation)
    };
    let one = begin(1);
    assert!(one == begin(1), "two runs differ");
    assert!(one == begin(4), "a run on four threads differs");
}

/// Takes both on together, and stops at the first frame after which they differ.
fn stay_together(
    first: &mut Simulation,
    second: &mut Simulation,
    frames: u64,
    live: impl Fn(&mut Simulation),
) {
    for frame in 0..frames {
        live(first);
        live(second);
        let states =
            [&mut *first, &mut *second].map(|simulation| simulation.save().expect("it can be saved"));
        let apart = states[0].differences(&states[1]);
        assert!(apart.is_empty(), "apart after {} frames: {apart:?}", frame + 1);
    }
}

#[test]
fn a_run_goes_on_from_a_saved_state_to_the_bit() {
    let mut first = begun(DRIVE);
    walker(&mut first);
    live(&mut first, 1700);
    let kept = bytes(&mut first);
    let saved = Saved::from_bytes(&kept).expect("it can be read again");
    let mut second = Simulation::restore(&content(DRIVE), &saved).expect("and gone on from");
    assert!(bytes(&mut second) == kept, "the state put back is another one");
    stay_together(&mut first, &mut second, 100, |simulation| live(simulation, 1));
    live(&mut first, 1700);
    live(&mut second, 1700);
    assert!(bytes(&mut first) == bytes(&mut second), "the runs went apart");
    let other = Simulation::restore(&content(WALK), &saved);
    assert!(
        matches!(other, Err(RestoreError::OtherScenery { .. })),
        "{other:?}"
    );
}

/// Puts the player at the desk of the engine.
fn drive(simulation: &mut Simulation) -> VehicleId {
    let engine = vehicle(simulation, ENGINE);
    let me = PlayerId(0);
    assert!(
        simulation.seat_person(walker_of(me), engine, 1),
        "there is a seat"
    );
    simulation
        .act(
            me,
            &Action::TakeCab {
                vehicle: engine,
                cab: 1,
            },
        )
        .expect("the cab is free");
    engine
}

#[test]
fn a_run_with_somebody_in_the_cab_goes_on_to_the_bit() {
    let mut first = begun(DRIVE);
    walker(&mut first);
    let engine = drive(&mut first);
    let me = PlayerId(0);
    let work = |simulation: &mut Simulation| {
        for command in [Command::TrainBrakeIncrease, Command::MasterControllerIncrease] {
            let _ = simulation.act(me, &Action::cab(command, Phase::Press));
            run(simulation, 0.3);
            let _ = simulation.act(me, &Action::cab(command, Phase::Release));
            run(simulation, 1.0);
        }
    };
    work(&mut first);
    // a key is held as the state is taken
    let _ = first.act(me, &Action::cab(Command::HornLowActivate, Phase::Press));
    run(&mut first, 0.5);
    let kept = bytes(&mut first);
    let saved = Saved::from_bytes(&kept).expect("it can be read again");
    let mut second = Simulation::restore(&content(DRIVE), &saved).expect("and gone on from");
    assert_eq!(second.desks().of_player(me), Some(engine));
    stay_together(&mut first, &mut second, 50, Simulation::step);
    for simulation in [&mut first, &mut second] {
        run(simulation, 2.0);
        let _ = simulation.act(me, &Action::cab(Command::HornLowActivate, Phase::Release));
        work(simulation);
    }
    assert!(bytes(&mut first) == bytes(&mut second), "the runs went apart");
}

#[test]
fn a_lever_in_percent_and_faults_of_an_instructor_reach_the_train() {
    use rsz_physics::types::Faults;

    let mut simulation = begun(DRIVE);
    walker(&mut simulation);
    let me = PlayerId(0);
    assert_eq!(simulation.act(me, &Action::Power(0.5)), Err(Refusal::NoCab));
    let engine = drive(&mut simulation);
    simulation.act(me, &Action::Power(0.6)).expect("they sit there");
    let state = |simulation: &Simulation, id| {
        let fleet = simulation.vehicles().fleet();
        fleet.vehicle(id).expect("it is there").state.clone()
    };
    assert_eq!(state(&simulation, engine).controllers.integrated.analog, 0.6);
    let faults = Faults::CONVERTER;
    let order = Action::Faults {
        vehicle: engine,
        faults,
    };
    simulation.act(me, &order).expect("alone one may do everything");
    let coach = simulation.view().vehicle(engine).expect("it").coupled(End::Rear);
    let coach = coach.or_else(|| simulation.view().vehicle(engine)?.coupled(End::Front));
    for id in [engine, coach.expect("a coach").0] {
        assert_eq!(state(&simulation, id).body.faults, faults);
    }
}

#[test]
fn the_events_which_ran_are_told() {
    let mut simulation = begun(DRIVE);
    let mut ran = 0;
    for _ in 0..200 {
        run(&mut simulation, 1.0);
        for happening in simulation.take_happenings() {
            if let Happening::Launched { event, .. } = happening {
                assert!(simulation.content().program.event_name(event).is_some());
                ran += 1;
            }
        }
    }
    assert!(ran > 0);
}

#[test]
fn a_spoilt_state_brings_nothing_down() {
    let mut simulation = begun(DRIVE);
    run(&mut simulation, 1.0);
    let whole = bytes(&mut simulation);
    let mut dice = rsz_core::Rng::named(5, "spoil");
    let mut went_on = 0;
    for _ in 0..60 {
        let mut spoilt = whole.clone();
        for _ in 0..3 {
            let place = 12 + (dice.unit() * (spoilt.len() - 12) as f64) as usize;
            spoilt[place] ^= 1 << (dice.next_u64() % 8);
        }
        let Ok(saved) = Saved::from_bytes(&spoilt) else {
            continue;
        };
        if let Ok(mut again) = Simulation::restore(&content(DRIVE), &saved) {
            run(&mut again, 0.2);
            went_on += 1;
        }
    }
    assert!(went_on > 0, "some spoilt numbers make sense");
    for cut in [0, 11, 12, 100, whole.len() / 2, whole.len() - 1] {
        assert!(Saved::from_bytes(&whole[..cut]).is_err(), "cut at {cut}");
    }
}

#[test]
fn people_reach_only_what_is_near_and_do_only_what_they_may() {
    let mut simulation = begun(DRIVE);
    walker(&mut simulation);
    let me = PlayerId(0);
    let engine = vehicle(&simulation, ENGINE);
    let far = Action::TakeCab {
        vehicle: engine,
        cab: 1,
    };
    assert_eq!(simulation.act(me, &far), Err(Refusal::TooFar));
    let nobody = simulation.act(PlayerId(7), &far);
    assert_eq!(nobody, Err(Refusal::NoPlayer));
    simulation.player_mut(me).expect("it is me").rights = Rights::NONE.with(Right::Drive);
    let spawn = Action::Spawn("trainset none te_a_t3_0290 60 0 endtrainset".into());
    assert_eq!(simulation.act(me, &spawn), Err(Refusal::NotAllowed));
    let brake = Action::HandBrake {
        vehicle: engine,
        notches: 3,
    };
    assert_eq!(simulation.act(me, &brake), Err(Refusal::NotAllowed));
    drive(&mut simulation);
    // the crew of the train may, and is there
    assert_eq!(simulation.act(me, &brake), Ok(()));
    assert_eq!(
        simulation.act(me, &Action::LeaveCab(Leaving::Braked)),
        Ok(()),
        "whoever has a cab may leave it"
    );
    assert_eq!(
        simulation.act(me, &Action::LeaveCab(Leaving::Braked)),
        Err(Refusal::NoCab)
    );
}

/// Where somebody stands on the ground beside the joint between two vehicles.
fn beside_joint(simulation: &Simulation, id: VehicleId, end: End) -> DVec3 {
    let vehicle = simulation.vehicles().vehicle(id).expect("it is there");
    vehicle.end(end) + vehicle.state.frame.left * 2.2
}

#[test]
fn a_coach_is_parted_and_joined_by_hand() {
    let mut simulation = begun(DRIVE);
    walker(&mut simulation);
    let me = PlayerId(0);
    let coach = vehicle(&simulation, FIRST_COACH);
    let last = vehicle(&simulation, LAST_COACH);
    run(&mut simulation, 0.5);
    let end = End::BOTH
        .into_iter()
        .find(|end| {
            let joint = simulation.vehicles().joined(coach, *end, Couplings::COUPLER);
            joint.is_some_and(|joint| joint.vehicle == last)
        })
        .expect("the coaches are coupled");
    let place = beside_joint(&simulation, coach, end);
    simulation.place_person(walker_of(me), Frame::World, place, 0.0);
    let hose = Action::Disconnect {
        vehicle: coach,
        end,
        what: Couplings::BRAKE_HOSE,
    };
    let joined = |simulation: &Simulation, what| simulation.vehicles().joined(coach, end, what).is_some();
    assert!(joined(&simulation, Couplings::BRAKE_HOSE));
    assert_eq!(simulation.act(me, &hose), Ok(()));
    assert!(joined(&simulation, Couplings::COUPLER) && !joined(&simulation, Couplings::BRAKE_HOSE));
    assert_eq!(simulation.act(me, &hose), Err(Refusal::NothingToDo));
    let couple = Action::Couple { vehicle: coach, end };
    assert_eq!(simulation.act(me, &couple), Ok(()), "the hose goes on again");
    assert!(joined(&simulation, Couplings::BRAKE_HOSE));
    let part = Action::Uncouple { vehicle: coach, end };
    assert_eq!(simulation.act(me, &part), Ok(()));
    assert!(!simulation.vehicles().same_train(coach, last) && !joined(&simulation, Couplings::COUPLER));
    assert_eq!(simulation.act(me, &part), Err(Refusal::NobodyThere));
    run(&mut simulation, 0.5);
    assert_eq!(simulation.act(me, &couple), Ok(()));
    assert!(joined(&simulation, Couplings::COUPLER));
}

#[test]
fn a_switch_is_thrown_by_hand_unless_a_vehicle_stands_on_it() {
    let mut simulation = begun(DRIVE);
    walker(&mut simulation);
    let me = PlayerId(0);
    let network = simulation.network();
    let switch = (0_usize..)
        .zip(network.tracks())
        .find(|(_, track)| track.kind == rsz_scenery::TrackKind::Switch)
        .map(|(number, track)| (number.into(), track.path(0).point_at(0.0)))
        .expect("there are switches");
    let set = network.state(switch.0).set;
    let action = Action::Switch {
        track: switch.0,
        path: 1 - set,
    };
    assert_eq!(simulation.act(me, &action), Err(Refusal::TooFar));
    simulation.place_person(
        walker_of(me),
        Frame::World,
        switch.1 + DVec3::new(2.0, 0.5, 0.0),
        0.0,
    );
    assert_eq!(simulation.act(me, &action), Ok(()));
    assert_eq!(simulation.network().state(switch.0).set, 1 - set);
    assert_eq!(simulation.act(me, &action), Err(Refusal::NothingToDo));
    let happened = simulation.take_happenings();
    assert!(
        happened
            .iter()
            .any(|happening| matches!(happening, Happening::Switch { .. }))
    );
    let wagon = vehicle(&simulation, "TWK1-0417");
    simulation
        .act(
            me,
            &Action::Move {
                vehicle: wagon,
                track: switch.0,
                offset: 12.0,
            },
        )
        .expect("the wagons can be moved");
    let back = Action::Switch {
        track: switch.0,
        path: set,
    };
    assert_eq!(simulation.act(me, &back), Err(Refusal::Occupied));
}

#[test]
fn somebody_walks_from_the_platform_into_a_coach_and_rides_along() {
    let mut simulation = begun(WALK);
    walker(&mut simulation);
    let me = walker_of(PlayerId(0));
    let coach = vehicle(&simulation, FIRST_COACH);
    run(&mut simulation, 1.0);
    let folk = simulation.folk();
    assert_eq!(folk.walker(me).expect("I am there").frame, Frame::World);
    // the doors of our coaches are opened from the cab, or locked: a door by hand stands for both here
    let kind = simulation.view().kind(coach).expect("its kind is known");
    let form = std::sync::Arc::clone(kind.walk());
    let has_doors = form
        .openings
        .iter()
        .any(|opening| matches!(opening.kind, OpeningKind::Side(_)));
    assert!(has_doors && !form.seats.is_empty());
    let place = form.place_for(5).expect("there is room");
    simulation.place_person(me, Frame::Vehicle(coach), place, 0.0);
    run(&mut simulation, 2.0);
    let walker = simulation.folk().walker(me).expect("I am there");
    assert_eq!(walker.frame, Frame::Vehicle(coach));
    assert!(
        (walker.position - place).length() < 0.5,
        "{} from {place}",
        walker.position
    );
    assert_eq!(
        simulation
            .vehicles()
            .vehicle(coach)
            .map(|coach| coach.state.riders),
        Some(1)
    );
    let view = simulation.view();
    let person = view.people().next().expect("I am seen");
    let (now, before) = view.frame(person.state.frame).expect("in the coach");
    assert!(now.position.distance(before.position) < 0.1);
}

#[test]
fn trains_come_and_go_while_the_simulation_runs() {
    let mut simulation = begun(DRIVE);
    walker(&mut simulation);
    let me = PlayerId(0);
    let before = simulation.vehicles().ids().len();
    let text = "trainset none te_a_t3_0290 150 0
        node -1 0 GOSC-1 dynamic testowo twe1_rdza twe1 0 nobody 3 5 coal enddynamic
        node -1 0 GOSC-2 dynamic testowo twe1_rdza twe1 0 nobody 0 0 enddynamic
        endtrainset";
    assert_eq!(simulation.act(me, &Action::Spawn(text.into())), Ok(()));
    assert_eq!(simulation.vehicles().ids().len(), before + 2);
    let guest = vehicle(&simulation, "GOSC-1");
    simulation.take_happenings();
    assert_eq!(simulation.act(me, &Action::Remove(guest)), Ok(()));
    simulation.step();
    assert_eq!(simulation.vehicles().ids().len(), before);
    let gone = simulation.take_happenings();
    assert_eq!(
        gone.iter()
            .filter(|happening| matches!(happening, Happening::Removed(_)))
            .count(),
        2
    );
    let nonsense = Action::Spawn("no train at all".into());
    assert_eq!(simulation.act(me, &nonsense), Err(Refusal::NoSuchThing));
}

#[test]
fn a_drive_is_logged_and_scored() {
    let mut simulation = begun(DRIVE);
    walker(&mut simulation);
    let engine = drive(&mut simulation);
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a folder");
    let begin = rsz_sim::record::Begin {
        player: PlayerId(0),
        folder: Some(folder.path().to_owned()),
        local: rsz_record::blackbox::LocalTime {
            year: 2026,
            month: 12,
            day: 23,
            hour: 9,
            minute: 0,
            second: 0,
        },
        version: "test".into(),
        odometers: None,
    };
    simulation.begin_recording(&begin).expect("the file can be made");
    run(&mut simulation, 5.0);
    let ended = simulation.records_mut().end().expect("it was recorded");
    assert_eq!(ended.log.vehicle.to_lowercase(), ENGINE.to_lowercase());
    assert!((ended.log.duration - 5.0).abs() < 1.1, "{}", ended.log.duration);
    assert!(ended.score.is_none(), "who hasn't gone anywhere has no score");
    let path = ended.path.expect("there is a file");
    let again = rsz_record::drive::read_drive(&path).expect("it can be read");
    assert_eq!(again.vehicle, ended.log.vehicle);
    assert!(speed(&simulation, engine).abs() < 0.5);
}

/// How the computer drives a scenario.
struct Trip {
    stops: Vec<String>,
    dangers: usize,
    accidents: usize,
    farthest: f64,
}

fn ride(scenery: &str, train: &str, seconds: f64) -> Trip {
    let mut simulation = begun(scenery);
    let engine = vehicle(&simulation, train);
    let begin = simulation
        .vehicles()
        .vehicle(engine)
        .map_or(0.0, |vehicle| vehicle.state.travelled);
    let mut trip = Trip {
        stops: Vec::new(),
        dangers: 0,
        accidents: 0,
        farthest: 0.0,
    };
    for _ in 0..(seconds / FRAME) as u64 {
        simulation.step();
        for happening in simulation.take_happenings() {
            match happening {
                Happening::Driver(telling) if telling.by == engine => match telling.what {
                    rsz_ai::Told::Station(visit) => {
                        trip.stops.push(format!(
                            "{:?} {} at {:.0} s",
                            visit.kind,
                            visit.station,
                            simulation.time()
                        ));
                    }
                    rsz_ai::Told::PassedAtDanger(_) => trip.dangers += 1,
                    _ => {}
                },
                Happening::Accident(_) => trip.accidents += 1,
                _ => {}
            }
        }
    }
    let end = simulation
        .vehicles()
        .vehicle(engine)
        .map_or(0.0, |vehicle| vehicle.state.travelled);
    trip.farthest = (end - begin).abs();
    println!(
        "{scenery}: {} went {:.0} m, {:?}",
        train, trip.farthest, trip.stops
    );
    trip
}

#[test]
fn the_computer_drives_the_first_scenario_to_its_end() {
    // from 10:00 to 10:12: leaves at 10:05, arrives at 10:10
    let trip = ride(DRIVE, ENGINE, 720.0);
    assert_eq!((trip.dangers, trip.accidents), (0, 0));
    assert!((2500.0..3500.0).contains(&trip.farthest), "{}", trip.farthest);
    assert!(
        trip.stops
            .iter()
            .any(|stop| stop.starts_with("Stopped") && stop.contains("Probowice")),
        "{:?}",
        trip.stops
    );
}

#[test]
fn the_computer_drives_the_second_scenario_to_its_end() {
    // from 10:05: the passenger train leaves at 10:15, the goods train at 10:26
    let trip = ride(WALK, "TEK4-012", 1920.0);
    assert_eq!((trip.dangers, trip.accidents), (0, 0));
    assert!(trip.farthest > 2500.0, "{}", trip.farthest);
}

#[test]
fn the_program_waits_for_the_signal_of_a_person_who_is_the_conductor() {
    let mut simulation = begun(DRIVE);
    let me = simulation.enter_alone("Conductor", DVec3::new(-4.1, 1.2, 53.0), 0.0);
    let (engine, coach) = (vehicle(&simulation, ENGINE), vehicle(&simulation, "TWP2-011"));
    let place = DVec3::new(0.0, 1.3, 0.0);
    simulation.place_person(walker_of(me), Frame::Vehicle(coach), place, 0.0);
    let conduct =
        |simulation: &mut Simulation, what| simulation.act(me, &Action::Conduct { vehicle: coach, what });
    assert_eq!(conduct(&mut simulation, Conducting::Serve(true)), Ok(()));
    // it is 10:00, and the train leaves at 10:05
    run(&mut simulation, 60.0);
    assert_eq!(
        conduct(&mut simulation, Conducting::Signal),
        Err(Refusal::TooEarly)
    );
    let left = simulation
        .seconds_to_signal(engine)
        .expect("it stands at the platform");
    assert!((235.0..=241.0).contains(&left), "{left}");
    run(&mut simulation, 330.0);
    assert!(speed(&simulation, engine).abs() < 0.1, "nobody let it go");
    assert_eq!(conduct(&mut simulation, Conducting::Signal), Ok(()));
    let whistles = simulation.take_happenings().into_iter().filter(|happening| {
        matches!(happening, Happening::Driver(telling)
            if matches!(&telling.what, Told::DepartureCall { person: Some(_), .. }))
    });
    assert_eq!(whistles.count(), 1);
    run(&mut simulation, 90.0);
    assert!(
        speed(&simulation, engine).abs() > 3.0,
        "{}",
        speed(&simulation, engine)
    );
    assert_eq!(conduct(&mut simulation, Conducting::Signal), Err(Refusal::Moving));
}

#[test]
fn a_train_waits_for_its_conductor_after_loading_too() {
    let mut simulation = begun(DRIVE);
    let me = simulation.enter_alone("Conductor", DVec3::new(-4.1, 1.2, 53.0), 0.0);
    let (engine, coach) = (vehicle(&simulation, ENGINE), vehicle(&simulation, "TWP2-011"));
    let place = DVec3::new(0.0, 1.3, 0.0);
    simulation.place_person(walker_of(me), Frame::Vehicle(coach), place, 0.0);
    let act =
        |simulation: &mut Simulation, what| simulation.act(me, &Action::Conduct { vehicle: coach, what });
    assert_eq!(act(&mut simulation, Conducting::Serve(true)), Ok(()));
    let saved = Saved::from_bytes(&bytes(&mut simulation)).expect("read");
    let mut again = Simulation::restore(&content(DRIVE), &saved).expect("gone on from");
    assert_eq!(again.conductor_of(engine), simulation.conductor_of(engine));
    assert!(again.conductor_of(engine).is_some());
    // it is 10:00, and the train would leave by itself at 10:05
    run(&mut again, 420.0);
    assert!(speed(&again, engine).abs() < 0.1, "nobody let it go");
    assert_eq!(act(&mut again, Conducting::Signal), Ok(()));
    run(&mut again, 60.0);
    assert!(speed(&again, engine).abs() > 3.0);
}

/// The middle of the boom of a barrier which is down, seen from above, and its way: from what people near it bump into.
fn boom(simulation: &Simulation, gate: DVec3) -> Option<(DVec3, DVec3)> {
    let ground = simulation.folk().ground();
    let (_, chunk) = ground
        .things()
        .find(|(_, chunk)| chunk.origin().distance(gate) < 0.01)?;
    let corners = chunk
        .mesh()
        .triangles()
        .iter()
        .flat_map(|triangle| triangle.corners());
    // as high as the belt of somebody, and away from the post
    let is_of_boom =
        |corner: &DVec3| (0.8..1.5).contains(&corner.y) && DVec3::new(corner.x, 0.0, corner.z).length() > 1.5;
    let farthest = corners
        .filter(is_of_boom)
        .max_by(|a, b| a.length().total_cmp(&b.length()))?;
    let tip = DVec3::new(farthest.x, 0.0, farthest.z);
    Some((gate + 0.6 * tip, tip.normalize()))
}

/// How far somebody gets who walks at the boom from 1.2 m before it for two and a half seconds \[m\]: over zero past it.
fn walked_past(simulation: &mut Simulation, (middle, along): (DVec3, DVec3)) -> f64 {
    let me = walker_of(PlayerId(0));
    let ahead = DVec3::new(along.z, 0.0, -along.x);
    simulation.place_person(me, Frame::World, middle - 1.2 * ahead, ahead.x.atan2(ahead.z));
    let forward = WalkInput {
        forward: 1.0,
        ..WalkInput::default()
    };
    for _ in 0..125 {
        assert!(simulation.walk(PlayerId(0), forward));
        simulation.step();
    }
    simulation.walk(PlayerId(0), WalkInput::default());
    let walker = simulation.folk().walker(me).expect("I am there");
    (walker.position - middle).dot(ahead)
}

#[test]
fn a_barrier_stops_people_only_while_it_is_down() {
    let mut simulation = begun(DRIVE);
    let model = simulation.content().model_names["te_prz_rogatka1"];
    let gate = simulation.content().places.models[model.index()]
        .transform
        .w_axis
        .truncate();
    let me = simulation.enter_alone("Somebody", gate + DVec3::new(6.0, 0.5, 0.0), 0.0);
    let launch = |simulation: &mut Simulation, name| {
        let event = simulation.content().program.event(name).expect("it is there");
        assert_eq!(simulation.act(me, &Action::Event(event)), Ok(()));
        // it waits up to 7 s and takes 10 s to turn
        run(simulation, 19.0);
    };
    run(&mut simulation, 1.0);
    assert_eq!(boom(&simulation, gate), None, "it is up");
    launch(&mut simulation, "te_prz_ramie1_dol");
    let down = boom(&simulation, gate).expect("it is down");
    let past = walked_past(&mut simulation, down);
    assert!(past < 0.0, "{past} m past the boom");
    launch(&mut simulation, "te_prz_ramie1_gora");
    assert_eq!(boom(&simulation, gate), None, "it is up again");
    let past = walked_past(&mut simulation, down);
    assert!(past > 1.0, "{past} m past the boom");
}

#[test]
fn nobody_runs_into_what_an_event_has_hidden() {
    let content = content(DRIVE);
    let (models, program) = (&content.places.models, &content.program);
    let footing = &content.footing;
    let model = content.model_names["te_prz_rogatka1"];
    let state = ObjectState {
        visible: Some(false),
        ..ObjectState::default()
    };
    assert!(program.moved_submodels().any(|(id, _)| id == model));
    assert!(footing.thing(model, models, &Stance::of(None)).is_some());
    assert!(footing.thing(model, models, &Stance::of(Some(&state))).is_none());
    assert!(!Stance::of(None).is_of(Some(&state)));
}
