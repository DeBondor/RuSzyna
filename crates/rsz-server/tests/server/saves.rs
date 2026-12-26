// SPDX-License-Identifier: MPL-2.0
//! Saving, going on from a save, and players who come back to it.

use std::time::{Duration, Instant};

use rsz_net::code::Invitation;
use rsz_server::persistence::{list_autosaves, write_atomic};
use rsz_server::server::StartOptions;
use rsz_server::{RunningServer, ServerError};

use crate::common::{config, content, engine, guest, order, seen_in, start, until};

fn frame(server: &RunningServer) -> u64 {
    let time = order(server, "time");
    time.split("frame=").nth(1).unwrap().trim().parse().unwrap()
}

#[test]
fn a_state_is_saved_and_gone_on_from_with_a_player_who_drives() {
    let dir = tempfile::tempdir().unwrap();
    let server = start(config(dir.path()));
    order(&server, &format!("train put {}", engine("NEAR-1", 80)));
    order(&server, &format!("train put {}", engine("EXTRA-1", 110)));
    let mut driver = guest(&server, "Driver", None);
    let key = driver.client.key();
    let train = driver.drive("NEAR-1", 1);
    driver.simulation_mut().push_train(train, -4.0);
    driver.play(2.0);
    order(&server, "save evening");
    assert!(dir.path().join("saves/evening.rszsave").is_file());
    let saved_at = frame(&server);
    let place = |guest: &crate::common::Guest| {
        let vehicle = guest.simulation().unwrap().vehicles().vehicle(train).unwrap();
        vehicle.state.frame.position
    };
    let there = place(&driver);
    order(&server, "train remove EXTRA-1");
    driver.play(3.0);

    let told = order(&server, "load evening");
    assert!(told.contains("evening.rszsave"), "{told}");
    until(10, "everybody is sent out", || {
        driver.step();
        driver.is_out()
    });
    assert!(frame(&server) < saved_at + 200);
    assert!(
        seen_in(&order(&server, "train list"), "EXTRA-1").is_some(),
        "it's there again"
    );
    // by the same link, and the train stands where it was and can be driven on
    let mut back = guest(&server, "Driver", Some(key));
    assert!(place(&back).distance(there) < 5.0, "{} and {there}", place(&back));
    assert_eq!(
        back.simulation().unwrap().folk().players().count(),
        1,
        "nobody of the save is left"
    );
    back.drive("NEAR-1", 1);
    back.simulation_mut().push_train(train, -5.0);
    let before = place(&back);
    back.play(2.0);
    assert!(place(&back).distance(before) > 5.0);
    back.client.close();
    // left on foot of the save: the server moves it again
    until(20, "the train is the server's", || {
        seen_in(&order(&server, "train list"), "NEAR-1").unwrap().1 == "nobody"
    });
    until(60, "and is braked", || {
        seen_in(&order(&server, "train list"), "NEAR-1").unwrap().0 < 0.5
    });
    server.stop();
}

/// The system may keep the port for a moment after the last session, or another program has it by then.
#[test]
fn a_port_which_is_taken_for_a_while_does_not_stop_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let server = start(config(dir.path()));
    let Invitation::Direct { addresses, .. } = &server.invitation else {
        panic!("a link with addresses");
    };
    let address = addresses[0];
    order(&server, "save evening");
    let taker = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if let Ok(socket) = std::net::UdpSocket::bind(address) {
                std::thread::sleep(Duration::from_millis(1500));
                drop(socket);
                return true;
            }
        }
        false
    });
    // on a busy computer the server may be the faster one, and the next time it isn't
    for _ in 0..50 {
        if taker.is_finished() {
            break;
        }
        order(&server, "load evening");
    }
    assert!(taker.join().unwrap(), "the port was free for a moment");
    // the link still holds
    let mut guest = guest(&server, "Guest", None);
    guest.play(0.5);
    assert!(guest.is_playing());
    server.stop();
}

#[test]
fn autosaves_are_made_and_the_oldest_go() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path());
    config.autosave.interval_seconds = 1;
    let saves = config.autosave.dir.clone();
    let server = start(config.clone());
    std::thread::sleep(Duration::from_millis(4500));
    let at_stop = frame(&server);
    let summary = server.stop();
    assert!(summary.autosaves >= 4, "{summary:?}");
    assert_eq!(list_autosaves(&saves).len(), 3);

    // a stop as it should be isn't a crash: the scenery begins anew, unless one asks for the last state
    let anew = start(config.clone());
    assert!(!anew.restored_from_crash && frame(&anew) < at_stop);
    // a second server doesn't get the folder
    let options = StartOptions {
        content: Some(content()),
        ..StartOptions::default()
    };
    let second = RunningServer::start(config.clone(), options);
    assert!(matches!(second, Err(ServerError::Persist(_))));
    anew.stop();

    // the newest is spoilt: the one before it counts
    write_atomic(&saves.join("autosave-999999999999-000001.rszsave"), b"spoilt").unwrap();
    let options = StartOptions {
        load_save: Some("latest".into()),
        content: Some(content()),
        ..StartOptions::default()
    };
    let on = RunningServer::start(config, options).unwrap();
    assert!(on.command("status").unwrap().ok);
    on.stop();
}
