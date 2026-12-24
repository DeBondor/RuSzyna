// SPDX-License-Identifier: MPL-2.0
//! Eight players for a minute, with the server in a process of its own, so that its memory and its frames are those of a server.

use std::time::{Duration, Instant};

use rsz_walk::WalkInput;

use crate::common::{EXTRA, Guest, seen_in, testowo, until};
use crate::program::Program;

/// How fast the time goes.
const SPEED: f64 = 2.0;

fn step_all(guests: &mut [Option<Guest>]) {
    guests.iter_mut().flatten().for_each(Guest::step);
}

fn bytes(guests: &[Option<Guest>]) -> Vec<(u64, u64)> {
    let of = |guest: &Option<Guest>| guest.as_ref().map_or((0, 0), |guest| guest.client.traffic());
    guests.iter().map(of).collect()
}

#[test]
#[ignore = "a minute of real time with eight players"]
fn eight_players_for_a_minute() {
    let dir = tempfile::tempdir().unwrap();
    let every = ["--autosave-interval", "10"];
    let mut server = Program::start(dir.path(), &testowo(), "testowo_spacer.scn", &every);
    server.order(&format!("train put {EXTRA}"));
    let mut guests: Vec<Option<Guest>> = (1..=8)
        .map(|number| Some(Guest::join(&server.invitation, &format!("P{number}"), None)))
        .collect();
    until(60, "all play", || {
        step_all(&mut guests);
        guests.iter().flatten().all(Guest::is_playing)
    });
    for (guest, name, cab) in [(0, "TEK4-007", 1), (1, "TEK4-012", 2), (2, "EXTRA-1", 1)] {
        guests[guest].as_mut().unwrap().drive(name, cab);
        step_all(&mut guests);
    }
    for (guest, name, speed) in [(0, "TEK4-007", 7.0), (2, "EXTRA-1", 5.0)] {
        let guest = guests[guest].as_mut().unwrap();
        let engine = guest.vehicle(name);
        guest.simulation_mut().push_train(engine, speed);
    }
    for guest in guests[3..].iter_mut().flatten() {
        let (me, forward) = (
            rsz_core::PlayerId(guest.number()),
            WalkInput {
                forward: 1.0,
                ..WalkInput::default()
            },
        );
        guest.simulation_mut().walk(me, forward);
    }
    server.order(&format!("time speed {SPEED}"));

    let begun = Instant::now();
    let at = |begun: Instant| begun.elapsed().as_secs_f64();
    let (mut from, mut is_saved) = (None, false);
    while at(begun) < 60.0 {
        step_all(&mut guests);
        if from.is_none() && at(begun) >= 5.0 {
            from = Some((Instant::now(), bytes(&guests)));
        }
        if guests[0].is_some() && at(begun) >= 25.0 {
            // switched off without a word
            guests[0] = None;
        }
        if !is_saved && at(begun) >= 40.0 {
            server.order("save soak");
            is_saved = true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let (since, before) = from.unwrap();
    let seconds = since.elapsed().as_secs_f64();
    let rates: Vec<String> = bytes(&guests)
        .iter()
        .zip(&before)
        .skip(1)
        .map(|(now, then)| {
            let rate = |now: u64, then: u64| now.saturating_sub(then) as f64 / seconds / 1024.0;
            // what a player gets is what the server sends
            format!("{:.1}/{:.1}", rate(now.1, then.1), rate(now.0, then.0))
        })
        .collect();
    let list = server.order("train list");
    let (speed, driver) = seen_in(&list, "TEK4-007").unwrap();
    println!("to/from each player, KiB/s: {}", rates.join(" "));
    println!("{}", server.order("status"));
    println!("{list}");
    assert_eq!(driver, "nobody", "the train of the lost driver is the server's");
    assert!(speed < 0.5, "and stands, not {speed} km/h");
    for guest in guests.iter().flatten() {
        assert!(guest.is_playing(), "{:?}", guest.ended);
        let place = |name: &str| {
            let id = guest.vehicle(name);
            guest
                .simulation()
                .unwrap()
                .vehicles()
                .vehicle(id)
                .unwrap()
                .state
                .frame
                .position
        };
        let first = guests[1].as_ref().unwrap();
        let id = first.vehicle("TEK4-007");
        let other = first.simulation().unwrap().vehicles().vehicle(id).unwrap();
        let apart = other.state.frame.position.distance(place("TEK4-007"));
        assert!(apart < 0.5, "two players see the same train {apart} m apart");
    }

    // all go on from the save
    server.order("load soak");
    until(15, "all are sent out", || {
        step_all(&mut guests);
        guests.iter().flatten().all(Guest::is_out)
    });
    let mut back: Vec<Option<Guest>> = (1..=8)
        .map(|number| Some(Guest::join(&server.invitation, &format!("P{number}"), None)))
        .collect();
    until(60, "all are back", || {
        step_all(&mut back);
        back.iter().flatten().all(Guest::is_playing)
    });
    server.type_in("stop");
    assert_eq!(server.end(), Some(0));
}
