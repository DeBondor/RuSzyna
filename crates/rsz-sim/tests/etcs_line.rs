// SPDX-License-Identifier: MPL-2.0
//! Magnets and balises on the line, and a locomotive with the ETCS which runs over them.

mod common;
#[cfg(feature = "net")]
#[path = "common/play.rs"]
mod play;

use common::{DRIVE, ETCS, content, run, speed, vehicle};
use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_physics::VehicleState;
use rsz_protection::etcs::{
    Acknowledgement, BrakeTest, EtcsDisplay, EtcsLevel, EtcsMode, EtcsOnboard, RadioState, StartStep,
};
use rsz_sim::trackside::point_models;
use rsz_sim::{Action, FRAME, Rules, Saved, Simulation, walker_of};
use rsz_text::Severity;

const ENGINE: &str = "TEK4E-021";
const ME: PlayerId = PlayerId(0);
/// Where the authority ends in the last scenario: the marker before the wagons, metres along the line.
const END: f64 = 3500.0;
/// Where the front of the train stands at the beginning.
const START: f64 = 470.0;

fn state(simulation: &Simulation, id: VehicleId) -> &VehicleState {
    &simulation
        .vehicles()
        .fleet()
        .vehicle(id)
        .expect("it is there")
        .state
}

fn etcs(simulation: &Simulation, id: VehicleId) -> &EtcsOnboard {
    let atp = &state(simulation, id).security.protection.atp;
    atp.etcs().expect("it has the ETCS")
}

fn display(simulation: &Simulation, id: VehicleId) -> EtcsDisplay {
    etcs(simulation, id).display()
}

fn cab(simulation: &mut Simulation, command: Command, value: [f64; 2]) {
    for phase in [Phase::Press, Phase::Release] {
        let action = Action::Cab {
            command,
            phase,
            value,
        };
        simulation.act(ME, &action).expect("they sit at the desk");
    }
}

/// A touch on the display.
fn dmi(simulation: &mut Simulation, request: i32, value: i32) {
    cab(simulation, Command::EtcsDmi, [request.into(), value.into()]);
    simulation.step();
}

fn launch(simulation: &mut Simulation, event: &str) {
    let event = simulation.content().program.event(event).expect("it is there");
    simulation.act(ME, &Action::Event(event)).expect("alone one may");
    run(simulation, 0.1);
}

/// Sits down at the front desk of an engine, whose driver has made it ready.
fn sit_down(simulation: &mut Simulation, engine: VehicleId) {
    simulation.enter_alone("Test", DVec3::new(-5.2, 1.5, 30.0), 0.0);
    assert!(simulation.seat_person(walker_of(ME), engine, 1));
    let take = Action::TakeCab {
        vehicle: engine,
        cab: 1,
    };
    simulation.act(ME, &take).expect("the cab is free");
}

/// What is asked for at the start of a mission, and what the driver enters: the numbers of the requests and their values.
const MISSION: [(StartStep, &[(i32, i32)]); 6] = [
    (StartStep::DriverId, &[(1, 105)]),
    (StartStep::Level, &[(2, 2)]),
    (StartStep::RadioBlockCentre, &[(9, 1)]),
    (StartStep::TrainData, &[(7, 1), (4, 90), (5, 70), (6, 80), (8, 0)]),
    (StartStep::TrainRunningNumber, &[(3, 105)]),
    (StartStep::Start, &[(15, 0)]),
];

/// The train at its platform with its mission begun in level 2, the exit signal clear.
fn supervised() -> (Simulation, VehicleId) {
    let mut simulation = Simulation::new(&content(ETCS), Rules::default());
    let engine = vehicle(&simulation, ENGINE);
    run(&mut simulation, 60.0);
    sit_down(&mut simulation, engine);
    cab(&mut simulation, Command::TrainBrakeRelease, [0.0; 2]);
    // the driver held the train with the brake of the engine alone
    cab(&mut simulation, Command::IndependentBrakeDecreaseFast, [0.0; 2]);
    run(&mut simulation, 10.0);
    assert_eq!(etcs(&simulation, engine).mode(), EtcsMode::StandBy);
    let step = |simulation: &Simulation| display(simulation, engine).start;
    for (wanted, entries) in MISSION {
        assert_eq!(step(&simulation), wanted);
        for (request, value) in entries {
            dmi(&mut simulation, *request, *value);
        }
    }
    // the test vents the pipe twice, and it is filled again by the valve
    for _ in 0..90 {
        run(&mut simulation, 1.0);
        if display(&simulation, engine).brake_test == BrakeTest::Passed {
            break;
        }
    }
    let shown = display(&simulation, engine);
    assert_eq!(shown.brake_test, BrakeTest::Passed, "{:?}", shown.messages);
    assert_eq!(shown.radio, RadioState::Connected);
    dmi(&mut simulation, 10, 0);
    run(&mut simulation, 3.0);
    let shown = display(&simulation, engine);
    assert_eq!(shown.level, Some(EtcsLevel::Level2));
    assert_eq!(
        shown.mode,
        EtcsMode::FullSupervision,
        "the centre has sent an authority"
    );
    (simulation, engine)
}

/// How far along the line the front of the train is, metres.
struct Way(f64);

impl Way {
    fn of(simulation: &Simulation, engine: VehicleId) -> Self {
        Self(START - travelled(simulation, engine))
    }

    fn front(&self, simulation: &Simulation, engine: VehicleId) -> f64 {
        self.0 + travelled(simulation, engine)
    }
}

fn travelled(simulation: &Simulation, engine: VehicleId) -> f64 {
    let vehicle = simulation.vehicles().vehicle(engine).expect("it is there");
    vehicle.state.travelled
}

/// Drives for a second: at `wanted` km/h, or as slowly as the display asks.
fn drive(simulation: &mut Simulation, engine: VehicleId, wanted: f64) {
    let shown = display(simulation, engine).supervision;
    let mut limit = wanted.min(shown.permitted - 4.0);
    if shown.indication_distance.is_some_and(|distance| distance < 120.0) || shown.target_monitoring {
        limit = limit.min((shown.permitted - 8.0).max(12.0));
    }
    let now = speed(simulation, engine);
    let state = state(simulation, engine);
    let current = state.traction.motor_current.abs();
    let position = state.controllers.main;
    // power is taken with the brakes off, and once it was cut off only from nought again
    let is_braked = state.air.brakes.cylinder_pressure > 0.2 || state.air.brake_pipe.pressure < 4.8;
    let is_cut_off = position > 3 && current < 1.0;
    let (notch, brake) = if now > limit + 3.0 {
        (0, true)
    } else if now > limit || is_braked || is_cut_off {
        (0, false)
    } else if current < 330.0 {
        (position + 1, false)
    } else {
        (position, false)
    };
    cab(simulation, Command::MasterControllerSet, [notch.into(), 0.0]);
    let brake = if brake {
        Command::TrainBrakeFirstService
    } else {
        Command::TrainBrakeRelease
    };
    cab(simulation, brake, [0.0; 2]);
    // the vigilance device and the signal of the cab
    cab(simulation, Command::AlerterAcknowledge, [0.0; 2]);
    if display(simulation, engine).acknowledgement.is_some() {
        dmi(simulation, 11, 0);
    }
    run(simulation, 1.0);
}

fn halt(simulation: &mut Simulation, engine: VehicleId) {
    cab(simulation, Command::MasterControllerSet, [0.0; 2]);
    cab(simulation, Command::TrainBrakeFullService, [0.0; 2]);
    for _ in 0..60 {
        run(simulation, 1.0);
        if speed(simulation, engine).abs() < 0.01 {
            return;
        }
    }
    panic!("it doesn't stop");
}

#[test]
fn the_scenario_is_read_with_its_points() {
    let content = content(ETCS);
    let faults = &content.report.faults;
    let errors: Vec<_> = faults
        .iter()
        .filter(|fault| fault.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    assert_eq!(content.points.points().len(), 13);
    assert!(
        common::content(DRIVE).points.is_empty(),
        "today's scenarios have none"
    );

    let (models, missing) = point_models(&content);
    assert!(missing.is_empty(), "{missing:?}");
    let of = |name: &str| {
        let points = content.points.points();
        let number = points
            .iter()
            .position(|point| point.name == name)
            .expect("it is there");
        let own = models.iter().filter(move |model| model.point == number);
        own.map(|model| &model.place).collect::<Vec<_>>()
    };
    assert_eq!(of("te_e_shp_a").len(), 1);
    assert!(of("te_e_blok_1").is_empty(), "a board stands there instead");
    // the encoder of a signal: a fixed balise and a switched one, 3 m from each other
    let balises = of("te_e_bg_c1");
    let [first, second] = [balises[0], balises[1]].map(|place| place.transform.w_axis.truncate());
    assert_eq!(balises.len(), 2);
    assert!((first.distance(second) - 3.0).abs() < 1e-6);
    assert_eq!(balises[0].path.as_deref(), Some("models/testowo/balisa"));
    assert_eq!(balises[0].farthest, 400.0);
    // it looks along the line, as it was made
    let ahead = balises[0].transform.transform_vector3(DVec3::Z);
    assert!(ahead.distance((second - first).normalize()) < 1e-6, "{ahead}");
}

/// The magnet of the distant signal at 2300 m, by an engine which has only the SHP.
#[test]
fn a_train_which_runs_over_a_magnet_gets_the_shp() {
    let mut simulation = Simulation::new(&content(ETCS), Rules::default());
    simulation.enter_alone("Test", DVec3::new(-5.2, 1.5, 30.0), 0.0);
    let text = "trainset none te_t1_2270 20 0.1
        node -1 0 GOSC dynamic testowo tek4_mieta tek4 0 headdriver 0 0 enddynamic
        endtrainset";
    assert_eq!(simulation.act(ME, &Action::Spawn(text.into())), Ok(()));
    let engine = vehicle(&simulation, "GOSC");
    let take = Action::TakeCab {
        vehicle: engine,
        cab: 1,
    };
    assert!(simulation.seat_person(walker_of(ME), engine, 1));
    simulation.act(ME, &take).expect("the cab is free");
    let lit = |simulation: &Simulation| {
        let security = &state(simulation, engine).security.protection.security;
        security.is_cab_signal_lit()
    };
    cab(&mut simulation, Command::BatteryEnable, [0.0; 2]);
    run(&mut simulation, 1.0);
    // it lights as the power comes too
    assert!(lit(&simulation));
    cab(&mut simulation, Command::AlerterAcknowledge, [0.0; 2]);
    run(&mut simulation, 0.1);
    let magnet = simulation
        .content()
        .points
        .find("te_e_shp_toa")
        .expect("it is there")
        .place;
    let network = simulation
        .content()
        .points
        .find("te_e_shp_toa")
        .expect("it is there")
        .way;
    // before it: how far the antenna, 0.5 m before the middle of the vehicle, still has to go
    let away = |simulation: &Simulation| {
        let vehicle = simulation.vehicles().vehicle(engine).expect("it is there");
        (magnet - vehicle.state.frame.position).dot(network) - 0.5
    };
    assert!(
        away(&simulation) > 5.0 && !lit(&simulation),
        "{}",
        away(&simulation)
    );
    simulation.push_train(engine, 15.0);
    let mut before = away(&simulation);
    for _ in 0..200 {
        simulation.step();
        let now = away(&simulation);
        if lit(&simulation) {
            // 15 m/s are 0.3 m in a frame; the lamp may be a step of the physics later
            assert!(now <= 1e-3 && before > -0.31, "{before} m before, {now} m after");
            return;
        }
        before = now;
    }
    panic!("nothing was read, {before} m from the magnet");
}

#[test]
fn a_train_goes_in_level_2_to_the_end_of_its_authority() {
    let (mut simulation, engine) = supervised();
    let way = Way::of(&simulation, engine);
    // the exit signal is still at stop: the authority ends there
    let to_end = |simulation: &Simulation| {
        let shown = display(simulation, engine);
        shown.speeds.last().expect("a profile").start
    };
    assert!(
        (to_end(&simulation) - (610.0 - START)).abs() < 1.5,
        "{}",
        to_end(&simulation)
    );
    while simulation.time() < 190.0 {
        run(&mut simulation, 1.0);
    }
    assert!(
        to_end(&simulation) > 2000.0,
        "the signal is clear: {}",
        to_end(&simulation)
    );

    let mut slowest_in_works = f64::MAX;
    let mut told = Vec::new();
    let mut saved = None;
    for _ in 0..600 {
        drive(&mut simulation, engine, 75.0);
        let front = way.front(&simulation, engine);
        let shown = display(&simulation, engine);
        assert_eq!(
            shown.mode,
            EtcsMode::FullSupervision,
            "at {front}: {:?}",
            shown.messages
        );
        assert_ne!(
            shown.brake,
            rsz_protection::etcs::BrakeShown::Emergency,
            "at {front}"
        );
        for message in &shown.messages {
            if !told.contains(&message.code) {
                told.push(message.code.clone());
            }
        }
        if (1160.0..1290.0).contains(&front) {
            slowest_in_works = slowest_in_works.min(shown.supervision.permitted);
        }
        if front > 1400.0 && saved.is_none() {
            saved = Some(
                simulation
                    .save()
                    .expect("it can be saved")
                    .to_bytes()
                    .expect("and written"),
            );
            // what was saved goes on the same way: both read the balises ahead alike
            let kept = Saved::from_bytes(saved.as_ref().expect("just now")).expect("read again");
            let mut again = Simulation::restore(&content(ETCS), &kept).expect("gone on from");
            for simulation in [&mut again, &mut simulation] {
                run(simulation, 8.0);
            }
            let bytes = [&mut again, &mut simulation]
                .map(|simulation| simulation.save().expect("saved").to_bytes().expect("written"));
            assert!(bytes[0] == bytes[1], "the runs went apart");
        }
        // the board where trains stop is 20 m before the end
        if END - front < 22.0 {
            break;
        }
    }
    halt(&mut simulation, engine);
    let front = way.front(&simulation, engine);
    assert!((END - 25.0..END).contains(&front), "it stands at {front}");
    let shown = display(&simulation, engine);
    assert_eq!(
        (shown.mode, shown.level),
        (EtcsMode::FullSupervision, Some(EtcsLevel::Level2))
    );
    assert!(
        (to_end(&simulation) - (END - front)).abs() < 2.0,
        "{} from {front}",
        to_end(&simulation)
    );
    assert_eq!(slowest_in_works, 50.0, "the works the balises told of");
    assert!(told.contains(&"text:Roboty na torze".to_owned()), "{told:?}");
}

/// The wagons are put on the open line, so the authority ends at the marker at 1950 m.
#[test]
fn a_train_which_runs_past_the_end_is_tripped() {
    let (mut simulation, engine) = supervised();
    let way = Way::of(&simulation, engine);
    // the exit signal clears only while the open line is free
    while simulation.time() < 190.0 {
        run(&mut simulation, 1.0);
    }
    let text = "trainset none te_t1_2270 40 0
        node -1 0 GOSC dynamic testowo twe1_rdza twe1 0 nobody 0 0 enddynamic
        endtrainset";
    assert_eq!(simulation.act(ME, &Action::Spawn(text.into())), Ok(()));
    // no works, no speed to be kept but that of the line
    launch(&mut simulation, "te_e_roboty_koniec");
    for _ in 0..600 {
        drive(&mut simulation, engine, 75.0);
        let front = way.front(&simulation, engine);
        if front > 1100.0 && front < 1300.0 {
            assert!(
                display(&simulation, engine).supervision.permitted > 70.0,
                "at {front}"
            );
        }
        if display(&simulation, engine).mode != EtcsMode::FullSupervision {
            break;
        }
        assert!(front < 1960.0, "it got to {front}");
    }
    let shown = display(&simulation, engine);
    let front = way.front(&simulation, engine);
    assert_eq!(shown.mode, EtcsMode::Trip, "at {front}: {:?}", shown.messages);
    assert!(
        shown
            .messages
            .iter()
            .any(|message| message.code == "trip_end_of_authority")
    );
    // at the release speed it was let past, and the brake holds it before the wagon
    for _ in 0..30 {
        run(&mut simulation, 1.0);
    }
    assert!(state(&simulation, engine).air.brake_pipe.pressure < 1.0);
    assert!(speed(&simulation, engine).abs() < 0.01);
    let front = way.front(&simulation, engine);
    assert!((1950.0..2000.0).contains(&front), "it stands at {front}");
    assert_eq!(
        display(&simulation, engine).acknowledgement,
        Some(Acknowledgement::Trip)
    );
}

#[test]
fn the_radio_block_centre_can_fall_silent_and_stop_a_train() {
    let (mut simulation, engine) = supervised();
    while simulation.time() < 190.0 {
        run(&mut simulation, 1.0);
    }
    for _ in 0..25 {
        drive(&mut simulation, engine, 40.0);
    }
    launch(&mut simulation, "te_e_rbc_cisza");
    // T_NVCONTACT, 20 s without a message: the service brake
    run(&mut simulation, 17.0);
    let is_lost = |simulation: &Simulation| {
        let messages = display(simulation, engine).messages;
        messages
            .iter()
            .any(|message| message.code == "communication_error")
    };
    assert!(!is_lost(&simulation));
    run(&mut simulation, 6.0);
    assert!(is_lost(&simulation));
    assert!(
        state(&simulation, engine)
            .security
            .protection
            .atp
            .demand()
            .service_brake
    );
    launch(&mut simulation, "te_e_rbc_czynne");
    run(&mut simulation, 2.5);
    assert!(!is_lost(&simulation), "it is there again");
    assert_eq!(etcs(&simulation, engine).mode(), EtcsMode::FullSupervision);
    launch(&mut simulation, "te_e_rbc_stop");
    run(&mut simulation, 2.5);
    assert_eq!(etcs(&simulation, engine).mode(), EtcsMode::Trip);
}

/// The program drives without a mission, on the SHP: the points on the line neither stop it nor bring it past a signal.
#[test]
fn the_computer_drives_the_scenario_to_its_end() {
    let mut simulation = Simulation::new(&content(ETCS), Rules::default());
    let engine = vehicle(&simulation, ENGINE);
    let begin = travelled(&simulation, engine);
    let (mut stops, mut dangers) = (Vec::new(), 0);
    for _ in 0..(720.0 / FRAME) as u64 {
        simulation.step();
        for happening in simulation.take_happenings() {
            match happening {
                rsz_sim::Happening::Driver(telling) if telling.by == engine => match telling.what {
                    rsz_ai::Told::Station(visit) => stops.push(format!("{:?} {}", visit.kind, visit.station)),
                    rsz_ai::Told::PassedAtDanger(_) => dangers += 1,
                    _ => {}
                },
                rsz_sim::Happening::Accident(accident) => panic!("{accident:?}"),
                _ => {}
            }
        }
    }
    assert_eq!(dangers, 0);
    assert!((travelled(&simulation, engine) - begin).abs() > 2500.0);
    assert!(stops.contains(&"Stopped Probowice".to_owned()), "{stops:?}");
}

/// The same in a session of several machines.
#[cfg(feature = "net")]
mod session {
    use rsz_net::virtual_net::LineQuality;

    use super::play::{Play, is_playing, push};
    use super::*;

    /// Works a device in the cab a guest of a session drives from, and lets the session go on.
    fn cab_of(play: &mut Play, index: usize, command: Command, value: [f64; 2]) {
        for phase in [Phase::Press, Phase::Release] {
            let action = Action::Cab {
                command,
                phase,
                value,
            };
            assert_eq!(play.act(index, &action), Ok(()));
        }
        play.run(0.2);
    }

    /// A guest drives over the magnet: their machine moves the train, so theirs reads it, and everybody sees the lamp.
    #[test]
    fn a_train_of_a_guest_gets_the_shp_for_all() {
        let train = "trainset none te_t1_2270 20 0.1
        node -1 0 GOSC dynamic testowo tek4_mieta tek4 0 headdriver 0 0 enddynamic
        endtrainset";
        let mut play = Play::on(ETCS, &[train]);
        let guest = play.join(LineQuality::GOOD);
        let other = play.join(LineQuality::GOOD);
        for index in [guest, other] {
            assert!(play.run_until(30.0, is_playing(index)));
        }
        let engine = vehicle(&play.simulation, "GOSC");
        play.take(guest, engine, 1);
        cab_of(&mut play, guest, Command::BatteryEnable, [0.0; 2]);
        play.run(1.0);
        cab_of(&mut play, guest, Command::AlerterAcknowledge, [0.0; 2]);
        let lit = |simulation: &Simulation| {
            let security = &state(simulation, engine).security.protection.security;
            security.is_cab_signal_lit()
        };
        assert!(!lit(play.of(guest)));
        let own = play.clients[guest].simulation_mut().expect("it plays");
        push(own, engine, 15.0);
        assert!(
            play.run_until(6.0, |play| lit(play.of(guest))),
            "nothing was read"
        );
        // the others are told of the lamp, not of the device behind it
        let lamp = |simulation: &Simulation| state(simulation, engine).security.outputs.cab_signal_lamp;
        let shown = |play: &Play| lamp(&play.simulation) && lamp(play.of(other));
        assert!(play.run_until(2.0, shown), "the others don't see it");
    }

    /// The mission of a guest: the radio block centre speaks to the machine which moves the train.
    #[test]
    fn a_guest_gets_an_authority_from_the_radio_block_centre() {
        let mut play = Play::on(ETCS, &[]);
        let guest = play.join(LineQuality::GOOD);
        assert!(play.run_until(30.0, is_playing(guest)));
        // the driver of the program makes the engine ready
        play.run(60.0);
        let engine = vehicle(&play.simulation, ENGINE);
        play.take(guest, engine, 1);
        cab_of(&mut play, guest, Command::TrainBrakeRelease, [0.0; 2]);
        play.run(10.0);
        for (request, value) in MISSION.iter().flat_map(|(_, entries)| *entries) {
            cab_of(
                &mut play,
                guest,
                Command::EtcsDmi,
                [(*request).into(), (*value).into()],
            );
        }
        let shown = |play: &Play| display(play.of(guest), engine);
        let passed = |play: &Play| shown(play).brake_test == BrakeTest::Passed;
        assert!(play.run_until(90.0, passed), "{:?}", shown(&play).messages);
        cab_of(&mut play, guest, Command::EtcsDmi, [10.0, 0.0]);
        let supervised = |play: &Play| shown(play).mode == EtcsMode::FullSupervision;
        assert!(play.run_until(5.0, supervised), "{:?}", shown(&play).mode);
        assert_eq!(shown(&play).level, Some(EtcsLevel::Level2));
    }
}
