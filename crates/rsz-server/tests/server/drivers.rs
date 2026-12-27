// SPDX-License-Identifier: MPL-2.0
//! What becomes of the train of somebody who is lost or leaves.

use rsz_server::RunningServer;
use rsz_server::config::DriverLeavePolicy;
use rsz_sim::{Action, Leaving};

use crate::common::{Guest, config, engine, guest, order, seen_in, start, until};

const ENGINE: &str = "NEAR-1";

/// A server, and somebody who drives at about 29 km/h.
fn at_speed(policy: DriverLeavePolicy, kept_for: f64) -> (tempfile::TempDir, RunningServer, Guest) {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path());
    config.session.on_driver_leave = policy;
    config.session.kept_for_seconds = kept_for;
    let server = start(config);
    order(&server, &format!("train put {}", engine(ENGINE, 84)));
    let mut driver = guest(&server, "Driver", None);
    let train = driver.drive(ENGINE, 1);
    driver.simulation_mut().push_train(train, 8.0);
    until(10, "the server sees it go", || {
        driver.step();
        let (speed, by) = seen_in(&order(&server, "train list"), ENGINE).unwrap();
        speed > 15.0 && by.starts_with("player#")
    });
    (dir, server, driver)
}

fn state(server: &RunningServer) -> Option<(f64, String)> {
    seen_in(&order(server, "train list"), ENGINE)
}

/// The line is cut without a word, as if the computer were switched off.
fn lose(driver: Guest) {
    drop(driver);
}

#[test]
fn the_train_of_a_lost_driver_is_braked() {
    let (_dir, server, driver) = at_speed(DriverLeavePolicy::Brake, 60.0);
    lose(driver);
    until(30, "the server has it", || state(&server).unwrap().1 == "nobody");
    until(60, "it stands", || state(&server).unwrap().0 < 0.5);
    server.stop();
}

#[test]
fn the_computer_drives_on_for_a_lost_driver_who_gets_it_back() {
    let (_dir, server, driver) = at_speed(DriverLeavePolicy::Ai, 60.0);
    let key = driver.client.key();
    lose(driver);
    until(30, "the computer has it", || {
        state(&server).unwrap().1 == "computer"
    });
    let mut back = guest(&server, "Driver", Some(key));
    let engine = back.vehicle(ENGINE);
    until(20, "the driver has it again", || {
        back.step();
        back.has(engine)
    });
    server.stop();
}

#[test]
fn an_abandoned_train_is_taken_away_once_nobody_can_come_back_to_it() {
    let (_dir, server, driver) = at_speed(DriverLeavePolicy::Remove, 5.0);
    let mut other = guest(&server, "Other", None);
    lose(driver);
    until(30, "the server has it", || {
        other.step();
        state(&server).unwrap().1 == "nobody"
    });
    until(40, "it's gone", || {
        other.step();
        state(&server).is_none()
    });
    other.play(1.0);
    let vehicles = other.simulation().unwrap().vehicles();
    assert!(
        vehicles
            .vehicles()
            .all(|vehicle| !vehicle.name().eq_ignore_ascii_case(ENGINE)),
        "for the others too"
    );
    server.stop();
}

#[test]
fn who_leaves_a_train_to_the_computer_is_asked_by_the_policy() {
    for (policy, by) in [
        (DriverLeavePolicy::PlayerChoice, "computer"),
        (DriverLeavePolicy::Brake, "nobody"),
    ] {
        let (_dir, server, mut driver) = at_speed(policy, 60.0);
        assert_eq!(driver.act(&Action::LeaveCab(Leaving::ToComputer)), Ok(()));
        // for a frame or two it may be nobody's before the computer has it
        let begin = std::time::Instant::now();
        let mut seen = Vec::new();
        while state(&server).unwrap().1 != by {
            driver.step();
            let now = state(&server).unwrap();
            if seen.last().is_none_or(|(_, last): &(f64, String)| *last != now.1) {
                seen.push((begin.elapsed().as_secs_f64(), now.1));
            }
            assert!(
                begin.elapsed().as_secs() < 10,
                "{policy:?}: {seen:?}, {:?}",
                driver.client.lock().stage()
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        driver.play(1.0);
        assert_eq!(state(&server).unwrap().1, by);
        server.stop();
    }
}

#[test]
fn a_radio_stop_stops_the_trains_of_the_computer() {
    let dir = tempfile::tempdir().unwrap();
    let server = start(config(dir.path()));
    let express = |server: &RunningServer| seen_in(&order(server, "train list"), "TEK4-007").unwrap().0;
    // it leaves at 10:13
    order(&server, "time 10:12:50");
    order(&server, "time speed 10");
    until(60, "it's on its way", || express(&server) > 25.0);
    order(&server, "radio-stop");
    until(20, "it stands", || express(&server) < 0.5);
    server.stop();
}
