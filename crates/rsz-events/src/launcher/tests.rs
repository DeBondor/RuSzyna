// SPDX-License-Identifier: MPL-2.0
//! What sets the launchers off.

use super::*;
use crate::events::Moment;
use crate::testing::{Yard, start};

const LOG: &str = "node -1 0 log memcell 0 0 0 - 0 0 none endmemcell
    event a updatevalues 0 log a * * endevent
    event b updatevalues 0 log b * * endevent ";

/// A launcher at the start of the world, by what follows its place.
fn launcher(definition: &str) -> String {
    format!("{LOG} node -1 0 l eventlauncher 0 0 0 {definition} end")
}

fn at(x: f64) -> Observer {
    Observer {
        position: DVec3::new(x, 0.0, 0.0),
        ..Observer::default()
    }
}

fn holding(key: u8, shift: bool) -> Observer {
    Observer {
        keys: vec![key],
        shift,
        ..Observer::default()
    }
}

/// Steps of half a second; the clock of the day stands still.
fn steps(events: &mut Events, world: &mut Yard, count: u32, clock: (i32, i32), observers: &[Observer]) {
    for _ in 0..count {
        let moment = Moment {
            now: events.state().moment.now + 0.5,
            dt: 0.5,
            hour: clock.0,
            minute: clock.1,
            second: 0.0,
        };
        events.begin_step(world, moment);
        events.finish_step(world, observers);
    }
}

/// How often the launcher goes off in twenty steps, and with which event.
fn went_off(definition: &str, observers: &[Observer]) -> String {
    let (mut events, mut world) = (start(&launcher(definition)), Yard::default());
    steps(&mut events, &mut world, 20, (12, 0), observers);
    world.texts_of("log").concat()
}

#[test]
fn a_launcher_goes_off_within_its_radius() {
    for (radius, x, near) in [
        ("50", 49.9, true),
        ("50", 50.0, false),
        ("0", 0.0, false),
        ("-1", 900.0, true),
        // one without a limit is only looked at from the neighbourhood
        ("-1", 5000.0, false),
        ("3000", 2900.0, false),
        ("1500", 1400.0, true),
    ] {
        let expected = if near { "a" } else { "" };
        let definition = format!("{radius} none -10000 a");
        assert_eq!(went_off(&definition, &[at(x)]), expected, "{definition} from {x}");
    }
    assert_eq!(went_off("50 none -10000 a", &[]), "");
}

#[test]
fn a_launcher_goes_off_again_after_its_time() {
    let (mut events, mut world) = (start(&launcher("50 none -2 a")), Yard::default());
    // half a second at a time it has more than two after five steps, and then begins from nothing
    steps(&mut events, &mut world, 5, (12, 0), &[at(0.0)]);
    assert!(events.state().posted.is_empty());
    steps(&mut events, &mut world, 1, (12, 0), &[at(0.0)]);
    assert_eq!(events.state().posted.len(), 1);
    assert!(world.cells.is_empty());
    // it goes into the queue in the next step
    steps(&mut events, &mut world, 2, (12, 0), &[at(0.0)]);
    assert_eq!(world.texts_of("log"), ["a"]);
    // the time stands still while nobody is near
    steps(&mut events, &mut world, 50, (12, 0), &[at(60.0)]);
    assert_eq!(world.texts_of("log"), ["a"]);
    steps(&mut events, &mut world, 6, (12, 0), &[at(0.0)]);
    assert_eq!(world.texts_of("log"), ["a", "a"]);
}

#[test]
fn a_launcher_goes_off_once_an_hour_at_its_time() {
    for radius in ["50", "-1"] {
        let definition = format!("{radius} none 1215 a");
        let (mut events, mut world) = (start(&launcher(&definition)), Yard::default());
        let mut count = |clock| {
            steps(&mut events, &mut world, 10, clock, &[at(0.0)]);
            world.cells.len()
        };
        assert_eq!(count((12, 14)), 0);
        assert_eq!(count((12, 15)), 1);
        assert_eq!(count((12, 15)), 1);
        assert_eq!(count((12, 16)), 1);
        assert_eq!(count((13, 15)), 1);
        // the next day
        assert_eq!(count((12, 15)), 2, "{definition}");
    }
    // the one without a limit needs nobody near it
    let (mut events, mut world) = (start(&launcher("-1 none 1215 a")), Yard::default());
    steps(&mut events, &mut world, 4, (12, 15), &[]);
    assert_eq!(world.cells.len(), 1);
}

#[test]
fn keys() {
    // while the key is held it goes off in every step, but the event of the step before is still in the queue then
    assert_eq!(went_off("50 k 0 a b", &[holding(b'K', false)]), "a".repeat(9));
    assert_eq!(went_off("50 k 0 a b", &[holding(b'L', false)]), "");
    assert_eq!(went_off("50 k 0 a", &[]), "");
    let with_shift = went_off("50 k 0 a b", &[holding(b'K', true)]);
    assert!(with_shift.starts_with("bb") && !with_shift.contains('a'));
    // without a second event shift changes nothing
    assert!(went_off("50 k 0 a", &[holding(b'K', true)]).starts_with("aa"));
    // the code of a capital letter asks for shift
    assert_eq!(went_off("50 75 0 a b", &[holding(b'K', false)]), "");
    assert!(went_off("50 75 0 a b", &[holding(b'K', true)]).starts_with("bb"));
}

#[test]
fn a_launcher_for_a_train_looks_at_the_train() {
    let train = |camera: f64, head: f64, velocity| Observer {
        train: Some(TrainPlace {
            head: DVec3::new(head, 0.0, 0.0),
            velocity,
        }),
        ..at(camera)
    };
    let by_train = |definition: &str, observer| went_off(definition, &[observer]);
    assert_eq!(
        by_train("50 none -10000 a traintriggered", train(200.0, 10.0, 0.0)),
        "a"
    );
    assert_eq!(
        by_train("50 none -10000 a traintriggered", train(10.0, 200.0, 0.0)),
        ""
    );
    // with no train the camera counts
    assert_eq!(by_train("50 none -10000 a traintriggered", at(10.0)), "a");
    // the others always look at the camera
    assert_eq!(by_train("50 none -10000 a", train(10.0, 200.0, 0.0)), "a");
    // without a limit it goes off for a train which moves forward
    for (velocity, expected) in [(10.0, "a"), (0.0, ""), (-10.0, "")] {
        let observer = train(0.0, 500.0, velocity);
        assert_eq!(by_train("-1 none -10000 a traintriggered", observer), expected);
    }
}

#[test]
fn a_launcher_asks_a_cell() {
    let ask = |condition: &str| went_off(&format!("50 none -10000 a condition {condition}"), &[at(0.0)]);
    assert_eq!(ask("log - 0 0"), "a");
    assert_eq!(ask("log x * *"), "");
    assert_eq!(ask("log * 1 *"), "");
    assert_eq!(ask("log * * *"), "a");
    assert_eq!(ask("nothing x * *"), "a");
}

#[test]
fn with_two_players_a_launcher_goes_off_once_for_both() {
    assert_eq!(went_off("50 none -10000 a", &[at(0.0), at(10.0)]), "a");
    assert_eq!(went_off("50 none -10000 a", &[at(4000.0), at(10.0)]), "a");
    let one = went_off("50 none -2 a", &[at(0.0)]);
    assert_eq!(went_off("50 none -2 a", &[at(0.0), at(10.0)]), one);
    // the shift of the one who holds the key counts
    let pressed = went_off("50 k 0 a b", &[at(0.0), holding(b'K', true)]);
    assert!(pressed.starts_with("bb"));
}

#[test]
fn a_radio_message_reaches_the_launchers_which_hear_it() {
    let text = format!(
        "{LOG} node -1 0 r eventlauncher 0 0 0 100 radio_call1 0 a end
         node -1 0 s eventlauncher 0 0 0 -1 radio_call3 0 b end"
    );
    let (mut events, mut world) = (start(&text), Yard::default());
    let mut send = |message, x| {
        events.radio(&mut world, message, DVec3::new(x, 0.0, 0.0));
        steps(&mut events, &mut world, 2, (12, 0), &[at(0.0)]);
        let texts = world.texts_of("log").concat();
        world.cells.clear();
        texts
    };
    assert_eq!(send(-1, 99.0), "a");
    assert_eq!(send(-1, 101.0), "");
    assert_eq!(send(-3, 9000.0), "b");
    assert_eq!(send(-2, 0.0), "");
}

#[test]
fn a_click_on_a_model_sets_its_launchers_off() {
    let text = format!(
        "{LOG} node -1 0 door model 600 0 600 0 door.t3d none endmodel
         node -1 0 gate model 600 0 600 0 gate.t3d none endmodel
         node -1 0 door eventlauncher 601 0 600 5 none 0 a b end
         node -1 0 door eventlauncher 610 0 600 5 none 0 a b end
         node -1 0 wall eventlauncher 600 0 600 5 none 0 a b end"
    );
    let (mut events, mut world) = (start(&text), Yard::default());
    for (model, shift) in [(0, false), (0, true), (1, false), (7, false)] {
        events.click(&mut world, InstanceId(model), shift);
    }
    steps(&mut events, &mut world, 2, (12, 0), &[]);
    assert_eq!(world.texts_of("log"), ["a", "b"]);
}

#[test]
fn launchers_are_found_in_the_order_of_their_places() {
    let places = [
        (700.0, 0.0),
        (-300.0, 0.0),
        (0.0, 400.0),
        (0.0, -700.0),
        (10.0, 400.0),
    ];
    let launchers = places.iter().enumerate().map(|(index, (x, z))| {
        let place = DVec3::new(*x, 0.0, *z);
        (LauncherId(index as u32), place, 10.0)
    });
    let grid = Grid::new(launchers);
    let near = |x: f64, z: f64| {
        let mut found = Vec::new();
        grid.near(DVec3::new(x, 0.0, z), |id| found.push(id.0));
        found
    };
    // by the rows of the sections, then their columns, then the same for the cells
    assert_eq!(near(0.0, 0.0), [3, 1, 0, 2, 4]);
    assert!(near(30_000.0, 0.0).is_empty());
    // from places out of any range it is only empty
    for far in [f64::NAN, f64::INFINITY, -1e300] {
        assert!(near(far, 0.0).is_empty());
    }
}
