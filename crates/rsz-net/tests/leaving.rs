// SPDX-License-Identifier: MPL-2.0
//! Trains whose driver leaves them: their last state comes once, and to whoever has them then.

mod common;

use common::*;
use rsz_core::{End, VehicleId};
use rsz_net::crew::HOST;
use rsz_net::fleet::Coupling;
use rsz_net::host::{HostConfig, HostEvent, HostOutput};
use rsz_net::message::*;
use rsz_net::roles::Role;
use rsz_net::session::{ConnId, PeerAddress};
use rsz_net::virtual_net::LineQuality;

/// The state of one vehicle in the games of these tests.
fn state(vehicle: u32, place: f64, speed: f64) -> Vec<u8> {
    let mut bytes = vehicle.to_le_bytes().to_vec();
    bytes.extend(place.to_le_bytes());
    bytes.extend(speed.to_le_bytes());
    bytes
}

fn states(play: &Play) -> usize {
    let is_state = |event: &&HostEvent| matches!(event, HostEvent::TrainState { .. });
    play.host_log.iter().filter(is_state).count()
}

#[test]
fn who_has_left_a_train_moves_it_no_more() {
    let mut play = Play::new(config(), trains(1, 1), 1);
    let one = play.enter(1, LineQuality::GOOD);
    play.take(one, 0);
    play.set_speed(Some(one), 0, 5.0);
    play.run(2.0);
    play.leave(one, LeaveMode::Braked);
    play.run(0.5);
    let left = play.host.vehicles[&VehicleId(0)];
    assert_eq!(left.1, 5.0, "the state they left it in has come");
    for _ in 0..3 {
        let old = state(0, 5000.0, 30.0);
        assert!(play.session(one).hand_over(&[VehicleId(0)], old));
        play.run(0.5);
    }
    assert_eq!((states(&play), play.host.vehicles[&VehicleId(0)].1), (0, 5.0));
}

#[test]
fn who_has_lost_a_wagon_gives_its_state_once() {
    let mut play = Play::new(config(), trains(1, 2), 1);
    let one = play.enter(1, LineQuality::GOOD);
    play.take(one, 0);
    play.set_speed(Some(one), 0, 5.0);
    play.run(1.0);
    let part = WorldChange::Coupling(CouplingChange::Parted {
        vehicle: VehicleId(0),
        end: End::Rear,
        broken: false,
    });
    for times in 1..=2 {
        // the wagon goes to the host with its state
        play.session(one).change(part.clone());
        play.run(0.5);
        assert_eq!((states(&play), play.host.vehicles.len()), (times, 1));
        assert_eq!(play.host.vehicles[&VehicleId(1)].1, 5.0);
        // and that was all
        play.session(one)
            .hand_over(&[VehicleId(1)], state(1, 5000.0, 30.0));
        play.run(0.5);
        assert_eq!(states(&play), times);
        // coupled on again it is theirs again, and may be lost again
        let with = Coupling {
            other: VehicleId(1),
            other_end: End::Front,
            flags: 1,
        };
        let join = WorldChange::Coupling(CouplingChange::Joined {
            vehicle: VehicleId(0),
            end: End::Rear,
            with,
        });
        play.session(one).change(join);
        assert!(play.run_until(2.0, |play| play.games[one].vehicles.len() == 2));
    }
}

/// Somebody gets up just as another player, whose seat is older, couples on to their train.
#[test]
fn a_train_left_while_somebody_couples_on_goes_over_with_its_state() {
    let host = HostConfig {
        role: Role::Moderator,
        ..config()
    };
    let mut play = Play::new(host, trains(2, 1), 1);
    let (old, young) = (play.enter(1, LineQuality::GOOD), play.enter(2, LineQuality::BAD));
    play.take(old, 0);
    play.take(young, 1);
    play.set_speed(Some(old), 0, 10.0);
    play.run(6.0);
    play.set_speed(Some(old), 0, 0.0);
    play.run(1.0);
    play.set_speed(Some(young), 1, 3.0);
    play.run(0.5);
    let with = Coupling {
        other: VehicleId(1),
        other_end: End::Front,
        flags: 1,
    };
    let join = WorldChange::Coupling(CouplingChange::Joined {
        vehicle: VehicleId(0),
        end: End::Rear,
        with,
    });
    play.session(old).change(join);
    // the host has it, and the one who loses the train doesn't know yet
    assert!(play.run_until(1.0, |play| play.net.host.fleet().members(VehicleId(0)).len() == 2));
    assert!(play.session(young).is_own(VehicleId(1)));
    play.leave(young, LeaveMode::Braked);
    play.run(3.0);
    assert_eq!(play.net.host.simulator(VehicleId(1)), play.player(old));
    assert_eq!(play.net.host.seats().len(), 1);
    assert_eq!(play.empty_states, 0);
    assert_eq!(play.games[old].vehicles[&VehicleId(1)].1, 3.0);
    assert_ne!(play.player(old), HOST);
}

/// A kilobyte on the line which is a megabyte unpacked, again and again.
#[test]
fn what_is_unpacked_counts_as_well() {
    let mut play = Play::new(config(), trains(1, 1), 1);
    let one = play.enter(1, LineQuality::GOOD);
    play.take(one, 0);
    // a long train every five seconds is a real one
    let long = vec![0; 600_000];
    for _ in 0..12 {
        assert!(play.session(one).checkpoint(long.clone()));
        play.run(5.0);
    }
    assert_eq!(play.net.host.players().len(), 2);

    let conn = ConnId(777);
    let peer = PeerAddress {
        identity: [77; 32],
        place: Some([77; 16]),
    };
    let now = play.net.now;
    let host = &mut play.net.host;
    host.connected(conn, peer, now);
    let hello = Hello {
        build: Default::default(),
        name: Default::default(),
        password: None,
        resume: None,
    };
    host.receive(conn, &ClientMessage::Hello(hello).encode(), now);
    host.receive(conn, &ClientMessage::Ready(manifest("1")).encode(), now);
    play.run(0.1);
    let now = play.net.now;
    let host = &mut play.net.host;
    host.receive(
        conn,
        &ClientMessage::StateWanted(Default::default()).encode(),
        now,
    );
    let mut sender = rsz_net::blob::BlobSender::default();
    let mut taken = 0;
    for _ in 0..100 {
        let kind = BlobKind::Checkpoint {
            vehicles: Default::default(),
            at: 0.0,
        };
        assert!(sender.add(kind, &vec![0; rsz_net::blob::MAX_TRAIN]));
        while let Some(piece) = sender.next_piece() {
            let message = match piece {
                rsz_net::blob::BlobPiece::Begin(begin) => ClientMessage::BlobBegin(begin),
                rsz_net::blob::BlobPiece::Part(part) => ClientMessage::BlobPart(part),
            };
            host.receive(conn, &message.encode(), now);
        }
        taken += 1;
        let mut outputs = std::iter::from_fn(|| host.next_output());
        if outputs.any(|output| matches!(output, HostOutput::Close { conn: one, .. } if one == conn)) {
            break;
        }
    }
    assert_eq!(taken, 4, "megabytes at once");
}
