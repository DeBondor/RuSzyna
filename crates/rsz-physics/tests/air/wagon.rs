// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_brakes.cpp, tests/unit/test_brake_rapid.cpp, tests/unit/test_est3al2_relay.cpp
//! The brakes of a lone wagon, whose pipe is held at a pressure the way a locomotive would hold it. The pipe has 5 bar; 1.5 bar
//! less is a full service application.

use rsz_brakes::BrakeDelays;
use rsz_physics::event::{Event, VehicleSound};
use rsz_physics::{Settings, VehicleCommand};
use rsz_vehicle_def::fiz::Couplings;

use crate::train::{Text, Train, assert_near};

#[test]
fn it_brakes_up_to_the_limit_of_an_empty_wagon_and_releases_again() {
    let mut wagon = Train::of(Text::wagon().read());
    wagon.hold_pipe(0, 5.0);
    wagon.run(60.0);
    assert!(wagon.cylinder(0) < 0.1);
    assert!(wagon.brakes(0).distributor.base().auxiliary_pressure() > 4.5);

    wagon.hold_pipe(0, 3.5);
    wagon.run(10.0);
    assert_near(wagon.cylinder(0), 2.3, 0.05);

    wagon.hold_pipe(0, 5.0);
    wagon.run(60.0);
    assert!(wagon.cylinder(0) < 0.1);
}

#[test]
fn the_deeper_the_pressure_falls_the_harder_it_brakes() {
    let applied = |pipe: f64| {
        let mut wagon = Train::of(Text::wagon().set("Brake:", "TareMaxBP", 3.8).read());
        wagon.hold_pipe(0, 5.0);
        wagon.run(60.0);
        wagon.hold_pipe(0, pipe);
        wagon.run(20.0);
        wagon.cylinder(0)
    };
    let (light, medium, full) = (applied(4.6), applied(4.2), applied(3.5));
    assert!(light > 0.1);
    assert!(light < medium);
    assert!(medium < full);
    assert!(full <= 3.8 + 0.1);
}

#[test]
fn every_kind_of_distributor_is_charged_brakes_and_releases() {
    for valve in [
        "W", "K", "KE", "ESt", "ESt3", "NESt3", "ESt4", "ESt3AL2", "LSt", "EStED", "EP1", "EP2", "CV1",
    ] {
        let definition = Text::wagon()
            .set("Brake:", "BrakeValve", valve)
            .set("Brake:", "Size", 16)
            .read();
        let mut wagon = Train::of(definition);
        wagon.hold_pipe(0, 5.0);
        wagon.run(90.0);
        assert!(wagon.cylinder(0) < 0.1, "{valve}: {}", wagon.cylinder(0));
        wagon.hold_pipe(0, 3.5);
        wagon.run(20.0);
        let braked = wagon.cylinder(0);
        assert!(braked > 1.0 && braked <= 3.8 + 0.1, "{valve}: {braked}");
        wagon.hold_pipe(0, 5.0);
        wagon.run(90.0);
        assert!(wagon.cylinder(0) < 0.1, "{valve}: {}", wagon.cylinder(0));
    }
}

#[test]
fn a_service_application_stops_a_wagon_and_keeps_it_stopped() {
    let mut wagon = Train::running(Text::wagon().read(), 60.0);
    wagon.hold_pipe(0, 5.0);
    wagon.run(10.0);
    assert!(wagon.speed(0) > 50.0);

    wagon.hold_pipe(0, 3.5);
    wagon.run(30.0);
    assert!(wagon.speed(0).abs() < 0.1);
    wagon.run(30.0);
    assert!(wagon.speed(0).abs() < 0.1);
}

#[test]
fn a_released_wagon_rolls_on() {
    let mut wagon = Train::running(Text::wagon().read(), 60.0);
    wagon.hold_pipe(0, 5.0);
    wagon.run(30.0);
    assert!(wagon.speed(0) > 50.0);
    assert!(wagon.speed(0) < 60.0);
}

#[test]
fn a_service_application_stops_a_heavier_wagon_too() {
    let mut wagon = Train::running(Text::wagon().set("Param.", "M", 60000).read(), 40.0);
    wagon.hold_pipe(0, 3.5);
    wagon.run(40.0);
    assert!(wagon.speed(0).abs() < 0.1);
}

/// A braked wagon standing on a slope which only its brakes hold it on, with vehicles held by their brakes let rest.
fn on_a_slope() -> Train {
    let mut wagon = Train::with(Settings {
        rest_when_held: true,
        ..Settings::default()
    });
    wagon.rig.shape.slope = 0.01;
    wagon.add(Text::wagon().read(), 0, Couplings::default(), 0.0);
    wagon
}

#[test]
fn a_wagon_held_by_its_brakes_rests_and_rolls_away_once_they_release() {
    let mut wagon = on_a_slope();
    // the brakes of a vehicle at rest go on in the one the player is in; the original's test steps them so too
    wagon.vehicle_mut(0).state.attended = true;
    wagon.release_hand_brake(0);
    wagon.hold_pipe(0, 3.5);
    wagon.run(30.0);
    assert!(wagon.cylinder(0) > 1.0);
    assert!(wagon.speed(0).abs() < 0.01);
    assert!(!wagon.state(0).body.awake);

    // with the brakes as they are it isn't woken once in two minutes
    for _ in 0..12_000 {
        wagon.step();
        assert!(!wagon.state(0).body.awake);
    }
    assert!(wagon.speed(0).abs() < 0.01);

    wagon.hold_pipe(0, 5.0);
    wagon.run(60.0);
    assert!(wagon.cylinder(0) < 0.1);
    assert!(wagon.force(0) < 1.0);
    assert!(wagon.speed(0).abs() > 1.0);
    assert!(wagon.state(0).body.awake);
}

#[test]
fn a_wagon_held_by_its_hand_brake_rolls_away_once_that_is_released() {
    let mut wagon = on_a_slope();
    wagon.vehicle_mut(0).state.attended = true;
    assert_eq!(wagon.brakes(0).levers.hand_brake, 20);
    wagon.hold_pipe(0, 5.0);
    wagon.run(90.0);
    assert!(wagon.cylinder(0) < 0.1);
    assert!(wagon.speed(0).abs() < 0.01);
    assert!(!wagon.state(0).body.awake);

    wagon.release_hand_brake(0);
    wagon.run(30.0);
    assert!(wagon.force(0) < 1.0);
    assert!(wagon.speed(0).abs() > 1.0);
}

/// The pressure in the cylinders of a wagon in the setting R braked from 120 km/h: while it still runs fast, and once it has
/// slowed down well below the speed of the rapid step.
fn braked_from_120(material: &str) -> (f64, f64) {
    let definition = Text::wagon()
        .set("Brake:", "BM", material)
        .set("Brake:", "RM", 1.4)
        .set("Cntrl.", "BrakeDelays", "PR")
        .read();
    let mut wagon = Train::running(definition, 120.0);
    assert_eq!(wagon.brakes(0).delay_setting, BrakeDelays::R);
    wagon.hold_pipe(0, 5.0);
    wagon.run(5.0);
    wagon.hold_pipe(0, 3.5);
    wagon.run(10.0);
    assert!(wagon.speed(0) > 80.0);
    let fast = wagon.cylinder(0);
    for _ in 0..120 {
        if wagon.speed(0) > 20.0 {
            wagon.run(1.0);
        }
    }
    assert!(wagon.speed(0) <= 20.0);
    (fast, wagon.cylinder(0))
}

#[test]
fn the_rapid_step_ends_at_low_speed_with_iron_shoes_and_stays_with_discs() {
    let (iron, disc) = (braked_from_120("P10-Bg"), braked_from_120("Disk1"));
    assert!(iron.0 > 1.0);
    assert_near(iron.0, disc.0, 0.05);
    assert!(iron.1 < 0.9 * iron.0);
    assert_near(disc.1, disc.0, 0.05);
}

/// A Fas 413S four-axle freight wagon: ESt3 with the AL2 relay, a lever for empty, half and loaded.
fn freight_wagon() -> Text {
    let changes = [
        ("Param.", "M", "25300"),
        ("Param.", "Vmax", "100"),
        ("Load:", "MaxLoad", "56"),
        ("Load:", "LoadQ", "tonns"),
        ("Load:", "LoadAccepted", "coal,gravel"),
        ("Dimensions:", "L", "14.4"),
        ("Wheels:", "D", "0.92"),
        ("Wheels:", "Axle", "2'2'"),
        ("Wheels:", "Ad", "2.0"),
        ("Wheels:", "Bd", "8.5"),
        ("Brake:", "BrakeValve", "ESt3AL2"),
        ("Brake:", "Size", "100"),
        ("Brake:", "MBF", "144"),
        ("Brake:", "MaxBP", "3.8"),
        ("Brake:", "TareMaxBP", "1.5"),
        ("Brake:", "MedMaxBP", "2.6"),
        ("Brake:", "BCN", "1"),
        ("Brake:", "BCR", "0.2032"),
        ("Brake:", "BCD", "0.14"),
        ("Brake:", "BCM", "11.75"),
        ("Brake:", "NBpA", "4"),
        ("Brake:", "BM", "P10-Bg"),
        ("Brake:", "BCS", "2.7"),
        ("Brake:", "BSA", "16.0"),
        ("Brake:", "BVV", "100"),
        ("Brake:", "BRE", "0.8"),
        ("Cntrl.", "BrakeDelays", "GP"),
    ];
    let text = Text::wagon().without("Cntrl.", "MaxBPMass");
    changes
        .into_iter()
        .fold(text, |text, (section, key, value)| text.set(section, key, value))
}

/// What a freight wagon does with its pipe emptied at once and filled again at once.
struct Times {
    /// In the cylinders after charging \[bar\].
    charged: f64,
    /// In the cylinders a minute after the emergency application \[bar\].
    applied: f64,
    /// Until 95 % of that \[s\].
    fill: f64,
    /// Until 0.4 bar \[s\].
    release: f64,
}

fn times(delay: BrakeDelays, lever: i32) -> Times {
    let mut wagon = Train::of(freight_wagon().read());
    wagon.delay(0, delay);
    // an empty wagon starts with its lever at empty
    assert_eq!(wagon.brakes(0).load_setting, 1);
    while wagon.brakes(0).load_setting < lever {
        assert!(wagon.command(0, VehicleCommand::IncBrakeMult));
    }
    wagon.hold_pipe(0, 5.0);
    wagon.run(180.0);
    let charged = wagon.cylinder(0);

    wagon.hold_pipe(0, 0.0);
    let mut filling = |_| {
        wagon.step();
        wagon.cylinder(0)
    };
    let cylinder: Vec<f64> = (0..6000).map(&mut filling).collect();
    let applied = cylinder[5999];
    let seconds = |steps: usize| (steps + 1) as f64 * 0.01;
    let fill = cylinder.iter().position(|&pressure| pressure >= 0.95 * applied);

    wagon.hold_pipe(0, 5.0);
    let release = (0..18_000).position(|_| {
        wagon.step();
        wagon.cylinder(0) <= 0.4
    });
    Times {
        charged,
        applied,
        fill: fill.map_or(-1.0, seconds),
        release: release.map_or(-1.0, seconds),
    }
}

#[test]
fn a_freight_wagon_fills_and_empties_its_cylinder_in_the_times_of_the_original() {
    let wanted = [
        (BrakeDelays::G, 1, 1.736, 22.81, 33.89),
        (BrakeDelays::G, 2, 2.870, 21.98, 40.82),
        (BrakeDelays::G, 3, 3.991, 21.15, 43.98),
        (BrakeDelays::P, 1, 1.737, 3.84, 10.98),
        (BrakeDelays::P, 2, 2.871, 3.71, 13.18),
        (BrakeDelays::P, 3, 3.995, 3.62, 14.19),
    ];
    for (delay, lever, applied, fill, release) in wanted {
        let times = times(delay, lever);
        assert!(times.charged < 0.05);
        assert_near(times.applied, applied, 0.01);
        assert_near(times.fill, fill, 0.05);
        assert_near(times.release, release, 0.05);
    }
}

/// How often the accelerator of a distributor is told of while the pipe goes up and down.
fn gulps(valve: &str) -> usize {
    let definition = Text::wagon()
        .set("Brake:", "BrakeValve", valve)
        .set("Brake:", "Size", 14)
        .read();
    let mut wagon = Train::of(definition);
    let mut heard = 0;
    let mut pipe: f64 = 5.0;
    for (wanted, seconds) in [
        (5.0, 60),
        (4.4, 20),
        (4.0, 20),
        (5.0, 120),
        (3.5, 20),
        (5.0, 120),
        (0.0, 20),
        (5.0, 200),
    ] {
        for _ in 0..seconds * 100 {
            // an emergency braking empties it no faster
            pipe += (wanted - pipe).clamp(-0.05, 0.05);
            wagon.hold_pipe(0, pipe);
            wagon.step();
            let events = wagon.rig.fleet.take_events();
            let gulps = events.iter().filter(|told| {
                matches!(
                    told.event,
                    Event::Sound {
                        sound: VehicleSound::BrakeAccelerator,
                        ..
                    }
                )
            });
            heard += gulps.count();
        }
    }
    heard
}

#[test]
fn the_accelerator_is_told_of_once_for_each_braking_and_only_by_a_distributor_with_one() {
    for valve in ["NESt3", "ESt3", "ESt3AL2", "ESt4", "EStED", "KE"] {
        assert_eq!(gulps(valve), 3, "{valve}");
    }
    for valve in ["W", "K", "CV1", "EP1", "EP2"] {
        assert_eq!(gulps(valve), 0, "{valve}");
    }
}
