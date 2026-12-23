// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_brake_handles.cpp
//! The driver's valves in their vehicles: what each position does to the pipe, the buttons, the electropneumatic brake.

use rsz_brakes::{HandleKind, HandlePosition, LOCAL_BRAKE_POSITIONS, UniversalButtons};
use rsz_physics::VehicleCommand;
use rsz_physics::air::controls::ep_brake_control_powered;
use rsz_physics::types::Scope;
use rsz_vehicle_def::fiz::Couplings;

use crate::driven::Driven;
use crate::real::VEHICLES;
use crate::train::{FULL_COUPLING, Text, Train, assert_near, changed, real};

/// A locomotive with a valve: a main reservoir kept full, nobody in the cab.
fn with_reservoir(train: &mut Train) {
    let top = train.vehicle(0).definition().fiz.air.compressor.max_pressure;
    train.hold_reservoir(0, top.max(8.0));
}

fn set_buttons(train: &mut Train, buttons: UniversalButtons) {
    train.vehicle_mut(0).state.air.brakes.handle.base_mut().buttons = buttons;
}

/// Puts the valve to a position for a time. Returns the pressure of the pipe then.
fn pipe_after(train: &mut Train, position: f64, seconds: f64) -> f64 {
    train.handle(0, position);
    train.run(seconds);
    train.pipe(0)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
#[expect(
    clippy::excessive_precision,
    reason = "the numbers as the tests of the original have them"
)]
fn the_pressures_of_a_knorr_st113_over_an_application_and_a_release() {
    use HandlePosition as P;
    // the control chamber of the handle, the brake pipe, the cylinder, the electropneumatic brake it asks for: after each
    // time of the holds below, as the original gave them
    let wanted: [[f64; 4]; 20] = [
        [4.9984786171489723, 4.9985239614132073, 3.8589217414374479, -1.0],
        [4.9987671731417445, 4.9988125312381184, 0.0, -1.0],
        [4.9991258752288621, 4.9991713394295099, 0.0, -1.0],
        [4.9533680060376426, 4.9530025463238161, 0.0, 0.0],
        [4.8311329228109479, 4.8310446333333399, 0.0, 0.0],
        [4.7310321436160523, 4.7325637973526726, 0.0, 0.0],
        [4.5872331917154092, 4.5890657213751611, 0.0, 0.0],
        [4.1778305377419631, 4.1793406294291415, 1.6739519661380537, 0.0],
        [3.355298669598576, 3.3569433138107754, 2.5006765921012648, 0.0],
        [3.340608574818968, 3.3406062128010463, 2.5006765921012648, 0.0],
        [4.9982940431020717, 4.9983393759288948, 1.805897475684926, -1.0],
        [4.9983349224059745, 4.9983802579817755, 0.096548127644583259, -1.0],
        [4.9984201641741199, 4.9984655050733862, 0.062980447840665657, -1.0],
        [4.9987011353434028, 4.998746490639209, 0.0, -1.0],
        [
            0.005419548331438478,
            0.0049542946616295885,
            2.0688047473966584,
            0.0,
        ],
        [0.0, 0.0, 2.5210994451474482, 0.0],
        [7.9894372542519436, 7.9895176172361353, 1.9107481967960043, 0.0],
        [7.9894891501326404, 7.9895615214846529, 0.36406880055594204, 0.0],
        [6.2299691431411732, 6.2285260180794131, 0.068969473862745739, -1.0],
        [4.9988917107669719, 4.9989370736220264, 0.0, -1.0],
    ];
    let holds: [(P, &[f64]); 9] = [
        (P::Running, &[1.0, 30.0, 30.0]),
        (P::FirstStep, &[1.0, 5.0]),
        (P::FullService, &[1.0, 2.0, 5.0, 10.0]),
        (P::CutOff, &[5.0]),
        (P::Running, &[1.0, 5.0, 10.0, 30.0]),
        (P::Emergency, &[1.0, 5.0]),
        (P::FillingStroke, &[1.0, 3.0]),
        (P::Running, &[10.0]),
        (P::Running, &[60.0]),
    ];
    let Some(definition) = real("en57_v1/6bai") else {
        return;
    };
    assert_eq!(definition.brakes.handle, HandleKind::St113);
    let mut train = Train::of(definition);
    with_reservoir(&mut train);
    let sample = |train: &Train| {
        let brakes = train.brakes(0);
        [
            brakes.handle.control_pressure(),
            train.pipe(0),
            brakes.cylinder_pressure,
            brakes.handle.ep(),
        ]
    };
    assert_eq!(sample(&train), [0.0, 3.5, 6.0, 0.0]);
    let mut samples = Vec::new();
    for (position, times) in holds {
        train.handle_to(0, position);
        for &seconds in times {
            train.run(seconds);
            samples.push(sample(&train));
        }
    }
    assert_eq!(samples.len(), wanted.len());
    for (ours, theirs) in samples.iter().zip(&wanted) {
        for (ours, theirs) in ours.iter().zip(theirs) {
            assert_near(*ours, *theirs, 1e-9);
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_positions_of_a_knorr_d2() {
    use HandlePosition as P;
    let changes = [("Cntrl.", "BrakeHandle", "D2")];
    let Some(definition) = changed("pkp/4e_v1/4e", &changes) else {
        return;
    };
    let mut train = Train::of(definition);
    train.hold_reservoir(0, 8.0);
    let at = |position: P| Train::position(&train, 0, position);
    let positions = [
        P::FillingStroke,
        P::Running,
        P::CutOff,
        P::FirstStep,
        P::FullService,
        P::Emergency,
    ]
    .map(at);
    assert_eq!(positions, [-1.0, 0.0, 1.0, 2.0, 10.0, 11.0]);
    let [filling, running, cut_off, first, _, emergency] = positions;

    assert_near(pipe_after(&mut train, running, 90.0), 5.0, 0.005);
    for step in 0..9 {
        let step = f64::from(step);
        assert_near(
            pipe_after(&mut train, first + step, 20.0),
            4.6 - 0.15 * step,
            0.01,
        );
    }
    assert!(train.cylinder(0) > 1.0);
    // with the pipe cut off nothing makes up its leaks any more
    let applied = train.pipe(0);
    let leaking = pipe_after(&mut train, cut_off, 20.0);
    assert!(leaking < applied && leaking > applied - 0.1);
    assert_near(pipe_after(&mut train, running, 60.0), 5.0, 0.005);
    assert!(pipe_after(&mut train, emergency, 10.0) < 0.1);
    assert_near(pipe_after(&mut train, running, 90.0), 5.0, 0.005);

    // the filling stroke overcharges the pipe, and running lets that out slowly
    assert!(pipe_after(&mut train, filling, 3.0) > 5.5);
    let overcharged = pipe_after(&mut train, running, 10.0);
    assert!(overcharged > 5.1);
    assert!(pipe_after(&mut train, running, 30.0) < overcharged);
    assert_near(pipe_after(&mut train, running, 120.0), 5.0, 0.005);

    // the button of the overload does the same in running, and nothing in a service step or cut off
    set_buttons(&mut train, UniversalButtons::OVERLOAD);
    assert!(pipe_after(&mut train, running, 3.0) > 5.5);
    set_buttons(&mut train, UniversalButtons::NONE);
    assert!(pipe_after(&mut train, running, 10.0) > 5.1);
    assert_near(pipe_after(&mut train, running, 150.0), 5.0, 0.005);
    set_buttons(&mut train, UniversalButtons::OVERLOAD);
    assert_near(pipe_after(&mut train, first + 4.0, 20.0), 4.0, 0.01);
    let held = train.pipe(0);
    let leaking = pipe_after(&mut train, cut_off, 20.0);
    assert!(leaking < held && leaking > held - 0.1);
    set_buttons(&mut train, UniversalButtons::NONE);
    assert_near(pipe_after(&mut train, running, 90.0), 5.0, 0.005);
}

/// Goes through every position of a valve with the main reservoir kept full, running in between. The original keeps traces of
/// this, which aren't in its repository: here the pipe has to stay within what a valve can give.
fn every_position(name: &str, train: &mut Train) {
    use HandlePosition as P;
    let hold = |train: &mut Train, position: f64, seconds: f64| {
        train.handle(0, position);
        assert_eq!(train.brakes(0).levers.handle_real, position, "{name}");
        train.run(seconds);
        let pipe = train.pipe(0);
        assert!((-1e-9..=10.0).contains(&pipe), "{name} at {position}: {pipe}");
    };
    with_reservoir(train);
    let running = train.position(0, P::Running);
    hold(train, running, 90.0);
    let (lowest, highest) = (train.position(0, P::Min), train.position(0, P::Max));
    for position in lowest.ceil() as i32..=highest.floor() as i32 {
        hold(train, f64::from(position), 15.0);
        hold(train, running, 30.0);
    }
    let others = [
        (P::FillingStroke, 10.0),
        (P::CutOff, 20.0),
        (P::FirstStep, 20.0),
        (P::FullService, 20.0),
        (P::EpRelease, 10.0),
        (P::EpHold, 10.0),
        (P::EpBrake, 10.0),
        (P::Running, 60.0),
    ];
    for (position, seconds) in others {
        let position = train.position(0, position);
        train.handle(0, position);
        train.run(seconds);
        let pipe = train.pipe(0);
        assert!((-1e-9..=10.0).contains(&pipe), "{name} at {position}: {pipe}");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_position_of_the_valve_of_every_vehicle() {
    let mut tried = 0;
    for path in VEHICLES {
        let Some(definition) = changed(path, &[]) else {
            return;
        };
        if definition.fiz.brakes.handle_positions <= 1 {
            continue;
        }
        let valve = definition.brakes.handle != HandleKind::NoHandle;
        let mut train = Train::of(definition);
        every_position(path, &mut train);
        if valve {
            // the emergency position empties the pipe of each of them
            train.handle_to(0, HandlePosition::Emergency);
            train.run(15.0);
            assert!(train.pipe(0) < 1.0, "{path}: {}", train.pipe(0));
        }
        tried += 1;
    }
    assert!(tried > 30, "{tried}");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_valves_no_vehicle_of_the_game_has() {
    for name in [
        "test",
        "D2",
        "Westinghouse",
        "MHZ_EN57",
        "St113",
        "no such handle",
    ] {
        let changes = [("Cntrl.", "BrakeHandle", name)];
        let Some(definition) = changed("pkp/4e_v1/4e", &changes) else {
            return;
        };
        every_position(name, &mut Train::of(definition));
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_buttons_of_the_mhz_valves_overcharge_the_pipe() {
    // the EU07's own unit doesn't charge the pipe alone
    let with_mhz = [("Cntrl.", "BrakeHandle", "MHZ_EN57")];
    let trains = [
        ("pkp/e186_v2/eu47", &[][..]),
        ("pkp/e6act_v2/e6acta", &[]),
        ("pkp/4e_v1/4e", &with_mhz),
    ];
    for (path, changes) in trains {
        let Some(definition) = changed(path, changes) else {
            return;
        };
        let mut driven = Driven::alone(definition);
        driven.cab(VehicleCommand::BatterySwitch {
            on: true,
            scope: Scope::Consist,
        });
        driven.cab(VehicleCommand::CabActivisation { enforce: false });
        with_reservoir(&mut driven.train);
        let after =
            |driven: &mut Driven, buttons: UniversalButtons, position: HandlePosition, seconds: u32| {
                set_buttons(&mut driven.train, buttons);
                driven.brake(position, seconds);
                driven.train.pipe(0)
            };
        let running = after(&mut driven, UniversalButtons::NONE, HandlePosition::Running, 60);
        let overloaded = after(
            &mut driven,
            UniversalButtons::OVERLOAD,
            HandlePosition::Running,
            30,
        );
        let decayed = after(&mut driven, UniversalButtons::NONE, HandlePosition::Running, 240);
        let filled = after(
            &mut driven,
            UniversalButtons::HIGH_PRESSURE,
            HandlePosition::FillingStroke,
            10,
        );
        after(&mut driven, UniversalButtons::NONE, HandlePosition::Running, 120);
        assert_near(running, 5.0, 0.01);
        assert!(overloaded > running + 0.3, "{path}: {overloaded}");
        assert!(decayed < overloaded, "{path}: {decayed}");
        assert!(filled >= decayed - 0.05, "{path}: {filled}");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_independent_brake_of_every_locomotive() {
    let (mut tried, mut braked) = (0, 0);
    for path in VEHICLES {
        let Some(definition) = changed(path, &[]) else {
            return;
        };
        if definition.fiz.brakes.handle_positions <= 1 {
            continue;
        }
        let has_one = definition.brakes.independent_handle != HandleKind::NoHandle;
        let mut train = Train::of(definition);
        with_reservoir(&mut train);
        train.handle_to(0, HandlePosition::Running);
        train.run(60.0);
        let mut pressures = Vec::new();
        for position in [0.25, 0.5, 1.0, 0.5, 0.0] {
            train.vehicle_mut(0).state.air.brakes.levers.independent = position;
            train.run(15.0);
            pressures.push(train.brakes(0).independent_cylinder_pressure);
        }
        println!("{path}: {pressures:.2?}");
        if has_one && pressures[2] > 0.5 {
            braked += 1;
            assert!(
                pressures[0] <= pressures[1] + 0.05 && pressures[1] <= pressures[2] + 0.05,
                "{path}"
            );
            assert!(pressures[4] < 0.2, "{path}");
        }
        tried += 1;
    }
    println!("{braked} of {tried} vehicles");
    assert!(braked > 20);
}

/// The front car of the EN57-001 driven from its cab, with its motor car, which has the battery of the two.
fn ready_knorr() -> Option<Train> {
    let mut train = Train::new();
    train.add(real("en57_v1/6bai")?, 1, FULL_COUPLING, 0.0);
    train.add(real("en57_v1/5bgb")?, 0, FULL_COUPLING, 0.0);
    let battery = VehicleCommand::BatterySwitch {
        on: true,
        scope: Scope::Consist,
    };
    train.command(0, battery);
    train.command(0, VehicleCommand::CabActivisation { enforce: false });
    train.hold_pipe(0, 5.0);
    train.handle_to(0, HandlePosition::Running);
    train.run(60.0);
    Some(train)
}

/// Presses the button of the electropneumatic brake in a position of the handle. Returns the pressure in the cylinders after a
/// time.
fn press_ep(train: &mut Train, position: f64, seconds: f64) -> f64 {
    train.handle(0, position);
    train.run(0.1);
    train.command(0, VehicleCommand::SwitchEpBrake { on: true });
    train.run(seconds);
    train.cylinder(0)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_positions_of_the_electropneumatic_brake_of_a_st113() {
    use HandlePosition as P;
    let Some(mut train) = ready_knorr() else { return };
    let middle = f64::from(train.vehicle(0).definition().fiz.brakes.handle_positions / 2);
    let [full, release, brake] = [P::FullService, P::EpRelease, P::EpBrake].map(|at| train.position(0, at));
    for (position, wanted) in [
        (0.0, -1.0),
        (1.0, 1.0),
        (middle, 0.0),
        (full, 0.0),
        (release, -1.0),
        (brake, 1.0),
    ] {
        train.handle(0, position);
        train.run(0.1);
        assert_eq!(train.brakes(0).handle.ep(), wanted, "{position}");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_electropneumatic_brake_of_a_st113_needs_its_control_powered() {
    let battery_off = VehicleCommand::BatterySwitch {
        on: false,
        scope: Scope::Consist,
    };
    for cut in [
        VehicleCommand::DirectionBackward,
        VehicleCommand::EpFuseSwitch { on: false },
        battery_off,
    ] {
        let Some(mut train) = ready_knorr() else { return };
        train.command(0, VehicleCommand::DirectionForward);
        train.run(1.0);
        assert!(ep_brake_control_powered(train.state(0)));
        train.command(0, cut);
        train.run(1.0);
        assert!(!ep_brake_control_powered(train.state(0)));
        // the button does nothing in the position of the brake
        assert!(press_ep(&mut train, 1.0, 5.0) < 0.1);
        assert_eq!(train.brakes(0).ep_force, 0.0);
    }

    let Some(mut train) = ready_knorr() else { return };
    train.command(0, VehicleCommand::DirectionForward);
    train.run(1.0);
    assert!(press_ep(&mut train, 1.0, 2.0) > 0.5);
    // with the reverser in the middle it drops out and holds what it applied
    train.command(0, VehicleCommand::DirectionBackward);
    train.run(0.1);
    assert_eq!(train.brakes(0).ep_force, 0.0);
    let held = train.cylinder(0);
    train.run(5.0);
    assert!(train.cylinder(0) < held + 0.05);
    assert!(train.cylinder(0) > 0.2);
    // and doesn't release until it has its power again
    assert!(press_ep(&mut train, 0.0, 5.0) > 0.2);
    train.command(0, VehicleCommand::SwitchEpBrake { on: false });
    train.command(0, VehicleCommand::DirectionForward);
    train.run(0.1);
    assert!(press_ep(&mut train, 0.0, 10.0) < 0.1);
}

/// A vehicle with a driver's valve and a main reservoir, of the wagon of the tests: its pipe is fed by the valve alone.
fn valve_wagon(handle: &str) -> Text {
    Text::wagon()
        .set("Brake:", "Vv", 1.0)
        .set("Brake:", "MinCP", 7.0)
        .set("Brake:", "MaxCP", 8.0)
        .set("Cntrl.", "BCPN", 6)
        .set("Cntrl.", "BrakeHandle", handle)
}

#[test]
fn a_valve_feeds_the_pipe_and_lets_it_out() {
    use HandlePosition as P;
    let mut train = Train::of(valve_wagon("FV4a").read());
    assert_eq!(train.vehicle(0).definition().brakes.handle, HandleKind::FV4a);
    train.hold_reservoir(0, 8.0);
    let running = train.position(0, P::Running);
    let full = train.position(0, P::FullService);
    let emergency = train.position(0, P::Emergency);
    assert_near(pipe_after(&mut train, running, 60.0), 5.0, 0.01);
    assert!(train.cylinder(0) < 0.1);
    let braked = pipe_after(&mut train, full, 30.0);
    assert!((3.0..4.0).contains(&braked), "{braked}");
    assert!(train.cylinder(0) > 2.0);
    assert!(pipe_after(&mut train, emergency, 10.0) < 0.2);
    assert_near(pipe_after(&mut train, running, 90.0), 5.0, 0.01);
    assert!(train.cylinder(0) < 0.1);
}

#[test]
fn a_handle_goes_no_further_than_its_ends() {
    let mut train = Train::of(valve_wagon("FV4a").read());
    let (lowest, highest) = (
        train.position(0, HandlePosition::Min),
        train.position(0, HandlePosition::Max),
    );
    train.handle(0, 100.0);
    assert_eq!(train.brakes(0).levers.handle_real, highest);
    assert!(train.command(0, VehicleCommand::BrakeLevelAdd { delta: -0.5 }));
    assert_eq!(train.brakes(0).levers.handle_real, highest - 0.5);
    // between two positions it has the lower one
    assert_eq!(f64::from(train.brakes(0).levers.handle), (highest - 0.5).floor());
    train.handle(0, -100.0);
    assert_eq!(train.brakes(0).levers.handle_real, lowest);
    assert!(!train.command(0, VehicleCommand::BrakeLevelAdd { delta: -1.0 }));
    // at the end already
    assert!(!train.command(0, VehicleCommand::BrakeLevelSet { position: lowest }));
}

#[test]
fn a_locked_pipe_is_filled_only_with_the_button_or_below_the_position() {
    use HandlePosition as P;
    let text = valve_wagon("FV4a")
        .set("Brake:", "LPOn", 2.0)
        .set("Brake:", "LPOff", 3.0);
    let mut train = Train::of(text.read());
    train.hold_reservoir(0, 8.0);
    let (running, emergency) = (train.position(0, P::Running), train.position(0, P::Emergency));
    pipe_after(&mut train, running, 60.0);
    pipe_after(&mut train, emergency, 10.0);
    assert!(train.brakes(0).pipe_lock.locked);
    assert!(pipe_after(&mut train, running, 20.0) < 0.5);
    // the button of the driver, held
    train.vehicle_mut(0).state.air.brakes.pipe_lock.unlock_pressed = true;
    train.run(20.0);
    train.vehicle_mut(0).state.air.brakes.pipe_lock.unlock_pressed = false;
    assert!(!train.brakes(0).pipe_lock.locked);
    train.run(40.0);
    assert_near(train.pipe(0), 5.0, 0.01);
}

#[test]
fn the_independent_brake_works_without_the_pipe() {
    let text = valve_wagon("FV4a")
        .set("Brake:", "BrakeValve", "LSt")
        .set("Brake:", "Size", 16)
        .set("Cntrl.", "LocBrakeHandle", "FD1")
        .set("Cntrl.", "LocalBrake", "PneumaticBrake");
    let mut train = Train::of(text.read());
    train.hold_reservoir(0, 8.0);
    train.handle_to(0, HandlePosition::Running);
    train.run(60.0);
    assert!(train.cylinder(0) < 0.1);
    let step = |on: bool, speed: f32| {
        if on {
            VehicleCommand::IncLocalBrakeLevel { speed }
        } else {
            VehicleCommand::DecLocalBrakeLevel { speed }
        }
    };
    // a position a tenth of the way
    assert!(train.command(0, step(true, 1.0)));
    assert_near(
        train.brakes(0).levers.independent,
        1.0 / f64::from(LOCAL_BRAKE_POSITIONS),
        1e-6,
    );
    assert!(train.command(0, step(true, 100.0)));
    assert!(!train.command(0, step(true, 1.0)));
    train.run(10.0);
    assert!(train.cylinder(0) > 2.0, "{}", train.cylinder(0));
    assert_near(train.pipe(0), 5.0, 0.01);
    assert!(train.command(0, step(false, 100.0)));
    assert!(!train.command(0, step(false, 1.0)));
    train.run(10.0);
    assert!(train.cylinder(0) < 0.1);
}

#[test]
fn a_lone_wagon_without_a_valve_keeps_its_pipe() {
    // the pipe of a vehicle without a handle is fed by nothing: it only leaks
    let mut train = Train::running(Text::wagon().read(), 0.1);
    let before = train.pipe(0);
    train.handle(0, 3.0);
    train.run(10.0);
    assert!(train.pipe(0) > before - 0.1 && train.pipe(0) < before);
    assert_eq!(
        train.vehicle(0).definition().fiz.couplers[rsz_core::End::Front].allowed,
        Couplings(115)
    );
}
