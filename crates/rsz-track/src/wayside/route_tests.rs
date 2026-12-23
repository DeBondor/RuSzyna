// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_etcs_compliance.cpp
//! The authority made of what lies along a route, and what the unit on board does with it.

use rsz_protection::AtpInputs;
use rsz_protection::etcs::{DriverRequest, EtcsConfig, EtcsLevel, EtcsMode, EtcsOnboard, TrainData};

use super::*;

fn sign(at: f64, sign: RouteSign) -> RouteEvent {
    RouteEvent { at, sign }
}

/// A signal by its two numbers.
fn signal(at: f64, first: f64, second: f64) -> RouteEvent {
    RouteEvent::of("SetVelocity", [first, second], at).unwrap()
}

fn step(start: f64, speed: f64) -> SpeedStep {
    SpeedStep { start, speed }
}

/// A route of 3000 m at 120 km/h.
fn route(events: &[RouteEvent]) -> RouteFacts {
    RouteFacts {
        track_speeds: vec![step(0.0, 120.0)],
        events: events.to_vec(),
        length: 3000.0,
        ..RouteFacts::default()
    }
}

const GROUP: Ask = Ask {
    ahead: 0.0,
    reach: 4000.0,
    signals: 3,
    release_speed: 20.0,
    overlap: 50.0,
    radio: false,
    group: true,
};

fn end(message: &EtcsMessage) -> (f64, f64) {
    let authority = message.authority.unwrap();
    (authority.end_of_authority, authority.danger_point)
}

#[test]
fn a_group_at_its_signal_at_stop() {
    let message = route(&[signal(10.0, 0.0, 0.0), signal(1500.0, -1.0, -1.0)]).message(&GROUP);
    assert_eq!(end(&message), (10.0, 50.0));
    assert!(message.stop_if_in_staff_responsible);
    // the antenna farther behind the head than the signal is ahead of it: the end is behind the head
    let ahead = Ask { ahead: 15.0, ..GROUP };
    assert_eq!(end(&route(&[signal(10.0, 0.0, 0.0)]).message(&ahead)).0, -5.0);
    // a group before its signal, the infill of it
    let infill = route(&[signal(700.0, 0.0, 0.0)]).message(&Ask::default());
    assert_eq!(end(&infill), (700.0, 50.0));
    assert!(!infill.stop_if_in_staff_responsible);
}

#[test]
fn the_commands_as_the_route_takes_them() {
    let of = |command, first, second| RouteEvent::of(command, [first, second], 600.0);
    let shunting = of("ShuntVelocity", 25.0, 0.0).unwrap();
    assert!(shunting.at_stop() && !shunting.lets_on() && shunting.at == 600.0);
    let disc = of("ShuntVelocity", 0.0, 0.0).unwrap();
    assert!(disc.sign == RouteSign::ShuntingStop && !disc.at_stop());
    assert!(!of("SetVelocity", -1.0, 100.0).unwrap().at_stop());
    assert_eq!(
        of("SectionVelocity", 60.0, 0.0).unwrap().sign,
        RouteSign::Speed(60.0)
    );
    assert_eq!(of("PassengerStopPoint:td", 0.0, 0.0), None);
    // the authority ends at the signal showing Ms2, and not at the disc
    let disc = RouteEvent { at: 300.0, ..disc };
    let message = route(&[signal(10.0, -1.0, -1.0), disc, shunting]).message(&Ask::default());
    assert_eq!(end(&message), (600.0, 50.0));
}

#[test]
fn the_signal_of_a_group_for_a_shunting_movement() {
    let at = |command, first, at| RouteEvent::of(command, [first, 0.0], at).unwrap();
    let stop = |events: &[RouteEvent]| route(events).own_shunting_stop();
    assert_eq!(stop(&[at("ShuntVelocity", 0.0, 8.0)]), Some(true));
    assert_eq!(stop(&[at("SetVelocity", 0.0, 8.0)]), Some(true));
    assert_eq!(stop(&[at("ShuntVelocity", 25.0, 8.0)]), Some(false));
    assert_eq!(stop(&[at("SetVelocity", -1.0, 8.0)]), Some(false));
    assert_eq!(stop(&[at("ShuntVelocity", 0.0, 400.0)]), None);
    let two = [at("ShuntVelocity", 25.0, 5.0), at("SetVelocity", 0.0, 60.0)];
    assert_eq!(stop(&two), Some(false));
}

#[test]
fn the_crossing_of_a_warning_disc() {
    let disc = |command, first, second, at| RouteEvent::of(command, [first, second], at).unwrap();
    let crossing = |event| route(&[event]).own_crossing_disc(7);
    let osp1 = disc("PointVelocity", 20.0, 480.0, 30.0);
    assert!(!osp1.at_stop());
    let message = route(&[signal(10.0, -1.0, -1.0), osp1]).message(&Ask::default());
    assert_eq!(end(&message).0, 3000.0);
    let open = LevelCrossing {
        id: 7,
        start: 510.0,
        length: 10.0,
        protected: false,
        speed: 20.0,
        stop_area: None,
    };
    assert_eq!(crossing(osp1), Some(open));
    assert!(
        crossing(disc("PointVelocity", -1.0, 480.0, 30.0))
            .unwrap()
            .protected
    );
    assert_eq!(crossing(disc("PointVelocity", 20.0, 480.0, 400.0)), None);
    // the older template gives the distance first
    let older = crossing(disc("SetProximityVelocity", 500.0, 20.0, 30.0));
    assert_eq!(older, Some(LevelCrossing { start: 530.0, ..open }));
    // one with a signal at stop: the train stops before it, then passes at the release speed
    let stops = crossing(disc("SetProximityVelocity", 500.0, 0.0, 30.0)).unwrap();
    assert!(!stops.protected && stops.stop_area.is_some());
    assert_eq!(stops.speed, values::RELEASE_SPEED);
}

#[test]
fn a_signal_at_stop_which_lets_the_train_on() {
    // the group of an automatic block signal: on to the next signal, on sight from here
    let own = route(&[signal(10.0, 0.0, 20.0), signal(1200.0, 0.0, 0.0)]).message(&GROUP);
    assert_eq!(end(&own).0, 1200.0);
    assert!(!own.stop_if_in_staff_responsible);
    let area = |start, length, speed| ModeArea {
        mode: AreaMode::OnSight,
        start,
        length,
        speed,
    };
    assert_eq!(own.mode_areas, [area(0.0, 1200.0, 20.0)]);
    // the group of the signal before it
    let before = route(&[signal(900.0, 0.0, 20.0), signal(2000.0, 0.0, 0.0)]).message(&Ask::default());
    assert!(end(&before).0 == 900.0 && before.mode_areas.is_empty());
    let radio = Ask {
        radio: true,
        ..Ask::default()
    };
    let past = route(&[signal(900.0, 0.0, -1.0), signal(2000.0, 0.0, 0.0)]).message(&radio);
    assert_eq!(end(&past).0, 2000.0);
    assert_eq!(past.mode_areas, [area(900.0, 1100.0, values::ON_SIGHT_SPEED)]);
}

#[test]
fn the_authority_goes_past_so_many_signals() {
    let clear: Vec<_> = (1..=5)
        .map(|number| signal(f64::from(number) * 500.0, -1.0, -1.0))
        .collect();
    // the one it ends at shows proceed: no danger point
    assert_eq!(end(&route(&clear).message(&Ask::default())), (2000.0, 0.0));
}

#[test]
fn stop_markers_before_an_occupied_block() {
    let events = [
        sign(400.0, RouteSign::Marker),
        sign(900.0, RouteSign::Marker),
        sign(1300.0, RouteSign::Occupied),
        sign(1400.0, RouteSign::Marker),
    ];
    let radio = Ask {
        radio: true,
        ..Ask::default()
    };
    assert_eq!(end(&route(&events).message(&radio)), (900.0, 50.0));
    // without markers the signals decide
    assert_eq!(end(&route(&events[2..3]).message(&radio)).0, 3000.0);
}

#[test]
fn the_signal_of_a_group_at_stop() {
    let own = |events: &[RouteEvent]| route(events).own_signal_at_stop();
    assert_eq!(own(&[signal(3.5, 0.0, 0.0), signal(900.0, 0.0, 0.0)]), Some(3.5));
    for other in [
        signal(3.5, -1.0, -1.0),
        signal(3.5, 0.0, 20.0),
        signal(150.0, 0.0, 0.0),
    ] {
        assert_eq!(own(&[other]), None);
    }
}

/// The points of a straight route, one a metre.
fn straight(from: i32, to: i32) -> Vec<DVec3> {
    (from..=to)
        .map(|along| DVec3::new(f64::from(along), 0.0, 0.0))
        .collect()
}

#[test]
fn a_signal_is_where_the_route_passes_its_memory_cell() {
    let samples = straight(-150, 150);
    let nearest = |x| samples[nearest_sample(&samples, 150, DVec3::new(x, 0.0, 3.5))].x;
    assert_eq!([42.0, -20.0, 0.0].map(nearest), [42.0, -20.0, 0.0]);
    // the route bends back past the cell farther on: the signal is by the first stretch
    let mut samples = straight(0, 60);
    samples.extend((61..=120).map(|along| DVec3::new(120.0 - f64::from(along), 0.0, 10.0)));
    assert_eq!(nearest_sample(&samples, 0, DVec3::new(5.0, 0.0, 9.0)), 5);
    assert_eq!(nearest_sample(&[], 0, DVec3::ZERO), 0);
}

/// A signal showing 40 at 500 m, the next one at 2000 m.
fn at_forty(speeds: &[(f64, f64)], diverging: &[f64]) -> RouteFacts {
    let mut facts = route(&[signal(500.0, 40.0, 40.0), signal(2000.0, -1.0, -1.0)]);
    facts
        .track_speeds
        .extend(speeds.iter().map(|(start, speed)| step(*start, *speed)));
    facts.diverging_switches = diverging.to_vec();
    facts
}

fn profile(facts: &RouteFacts) -> Vec<(f64, f64)> {
    let message = facts.message(&Ask::default());
    message
        .speed_profile
        .iter()
        .map(|step| (step.start, step.speed))
        .collect()
}

#[test]
fn the_speed_of_a_signal_comes_in_at_the_switch_which_has_it() {
    let facts = at_forty(&[(800.0, 40.0), (830.0, 120.0)], &[800.0]);
    let from_the_switch = [(0.0, 120.0), (800.0, 40.0), (830.0, 120.0)];
    assert_eq!(profile(&facts), from_the_switch);
    // a switch slower than the signal shows
    let mut faster = facts.clone();
    faster.events[0] = signal(500.0, 60.0, 40.0);
    assert_eq!(profile(&faster), from_the_switch);
    // no speed of the tracks: from the signal to the next one
    let held = [(0.0, 120.0), (500.0, 40.0), (2000.0, 120.0)];
    assert_eq!(profile(&at_forty(&[], &[])), held);
    // a switch past the next signal
    let mut farther = facts;
    farther.events[1].at = 700.0;
    assert_eq!(profile(&farther)[1], (500.0, 40.0));
}

#[test]
fn a_switch_without_a_speed_leaves_the_signal_to_limit_from_where_it_stands() {
    let held = [(0.0, 120.0), (500.0, 40.0), (2000.0, 120.0)];
    for (speeds, diverging) in [
        // before slower tracks, which hold on past the next signal
        (&[(800.0, 0.0), (830.0, 120.0), (900.0, 40.0)][..], &[800.0][..]),
        // after slower tracks
        (&[(500.0, 40.0), (600.0, 120.0), (800.0, 0.0)], &[800.0]),
        // the second one of two
        (
            &[(800.0, 40.0), (830.0, 120.0), (900.0, 0.0), (930.0, 120.0)],
            &[800.0, 900.0],
        ),
        // past one taken along its main path at the speed of the signal
        (&[(700.0, 40.0), (730.0, 120.0), (800.0, 0.0)], &[800.0]),
    ] {
        let profile = profile(&at_forty(speeds, diverging));
        assert_eq!(profile[..2], held[..2]);
        assert!(
            !profile
                .iter()
                .any(|(start, speed)| (500.1..2000.0).contains(start) && *speed > 40.0)
        );
    }
    let both = at_forty(
        &[(800.0, 40.0), (830.0, 120.0), (900.0, 40.0), (930.0, 120.0)],
        &[800.0, 900.0],
    );
    assert_eq!(
        profile(&both),
        [
            (0.0, 120.0),
            (800.0, 40.0),
            (830.0, 120.0),
            (900.0, 40.0),
            (930.0, 120.0)
        ]
    );
}

fn on_board(antenna: f64) -> EtcsOnboard {
    let mut unit = EtcsOnboard::new(EtcsConfig {
        level1: true,
        level2: true,
        national_system: true,
        max_speed: 160.0,
        antenna,
        ..EtcsConfig::default()
    });
    let train = TrainData {
        length: 300.0,
        brake_percentage: 100.0,
        max_speed: 160.0,
        ..TrainData::default()
    };
    unit.start_directly(EtcsLevel::Level1, train);
    unit
}

/// Runs the unit at a speed, km/h. Whether it applies the emergency brake at the end.
fn run(unit: &mut EtcsOnboard, seconds: f64, speed: f64) -> bool {
    const STEP: f64 = 0.1;
    let mut brakes = false;
    for _ in 0..(seconds / STEP).round() as usize {
        let inputs = AtpInputs {
            velocity: speed,
            powered: true,
            cab: Some(rsz_core::End::Front),
            moved: speed / 3.6 * STEP,
            brake_pipe: 5.0,
            ..AtpInputs::default()
        };
        brakes = unit.update(&inputs, STEP).emergency_brake;
    }
    brakes
}

#[test]
fn a_signal_back_at_stop_trips_the_train_which_had_an_authority_past_it() {
    let mut unit = on_board(5.0);
    run(&mut unit, 1.0, 0.0);
    // the infill group while the signal showed proceed
    let infill = route(&[signal(2000.0, 0.0, 0.0)]).message(&Ask::default());
    assert!(unit.read(&infill));
    assert_eq!(unit.mode(), EtcsMode::FullSupervision);
    run(&mut unit, 5.0, 60.0);
    // its own group, 3.5 m before it, read by the antenna 5 m behind the head
    let ask = Ask { ahead: 5.0, ..GROUP };
    assert!(unit.read(&route(&[signal(3.5, 0.0, 0.0), signal(1500.0, -1.0, -1.0)]).message(&ask)));
    assert_eq!(unit.mode(), EtcsMode::FullSupervision);
    assert!(run(&mut unit, 1.0, 60.0));
    assert_eq!(unit.mode(), EtcsMode::Trip);
}

#[test]
fn past_a_signal_at_stop_by_the_override() {
    let mut unit = on_board(0.0);
    run(&mut unit, 1.0, 0.0);
    unit.request(DriverRequest::Override);
    run(&mut unit, 1.0, 20.0);
    assert!(unit.read(&route(&[signal(10.0, 0.0, 0.0)]).message(&GROUP)));
    assert_eq!(unit.mode(), EtcsMode::StaffResponsible);
    assert!(!run(&mut unit, 50.0, 20.0));
    assert_eq!(unit.mode(), EtcsMode::StaffResponsible);
}
