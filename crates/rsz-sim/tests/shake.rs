// SPDX-License-Identifier: MPL-2.0
//! Cab and interior shake in a simulation: at rest, at speed, across saves, across thread counts, and in a session.

mod common;

use common::{DRIVE, content, run, vehicle};
use rsz_core::Frame;
use rsz_core::glam::DVec3;
use rsz_sim::{Rules, Saved, ShakePose, Simulation, walker_of};

fn max_shake(simulation: &mut Simulation, id: rsz_core::VehicleId, seconds: f64) -> (f64, f64) {
    let steps = (seconds / rsz_sim::FRAME).round() as u64;
    let mut max_offset = 0.0_f64;
    let mut max_angle = 0.0_f64;
    for _ in 0..steps {
        simulation.step();
        let shake = simulation
            .view()
            .vehicle(id)
            .expect("the vehicle is there")
            .shake(1.0);
        max_offset = max_offset.max(shake.offset.length());
        max_angle = max_angle.max(shake.roll.abs().max(shake.pitch.abs()));
    }
    (max_offset, max_angle)
}

#[test]
fn at_rest_a_manned_cab_does_not_shake() {
    let mut simulation = Simulation::new(&content(DRIVE), Rules::default());
    let engine = vehicle(&simulation, "TEK4-007");
    let me = simulation.enter_alone("Driver", DVec3::ZERO, 0.0);
    assert!(simulation.seat_person(walker_of(me), engine, 1));
    let (offset, angle) = max_shake(&mut simulation, engine, 2.0);
    assert_eq!(offset, 0.0);
    assert_eq!(angle, 0.0);
}

#[test]
fn at_speed_occupied_vehicles_shake_and_save_restores_to_the_bit() {
    let scenery = content(DRIVE);
    let mut simulation = Simulation::new(
        &scenery,
        Rules {
            threads: Some(1),
            ..Rules::default()
        },
    );
    let engine = vehicle(&simulation, "TEK4-007");
    let coach = vehicle(&simulation, "TWP2-011");
    let me = simulation.enter_alone("Driver", DVec3::ZERO, 0.0);
    assert!(simulation.seat_person(walker_of(me), engine, 1));
    simulation.push_train(engine, 80.0 / 3.6);

    let (offset, angle) = max_shake(&mut simulation, engine, 4.0);
    assert!(
        offset > 1e-4 && offset < 0.25,
        "unexpected engine shake offset {offset} m"
    );
    assert!(
        angle > 1e-4 && angle < 0.25,
        "unexpected engine shake angle {angle} rad"
    );
    assert_eq!(
        simulation.view().vehicle(coach).expect("coach").shake(1.0),
        ShakePose::default(),
        "an empty coach stays still"
    );

    // save and restore continues to the bit
    let bytes = simulation.save().expect("saved").to_bytes().expect("encoded");
    let mut restored =
        Simulation::restore(&scenery, &Saved::from_bytes(&bytes).expect("decoded")).expect("restored");
    for _ in 0..50 {
        simulation.step();
        restored.step();
        let one = simulation.view().vehicle(engine).expect("engine").shake(1.0);
        let other = restored.view().vehicle(engine).expect("engine").shake(1.0);
        assert_eq!(one.offset.x.to_bits(), other.offset.x.to_bits());
        assert_eq!(one.offset.y.to_bits(), other.offset.y.to_bits());
        assert_eq!(one.offset.z.to_bits(), other.offset.z.to_bits());
        assert_eq!(one.roll.to_bits(), other.roll.to_bits());
        assert_eq!(one.pitch.to_bits(), other.pitch.to_bits());
    }

    // moving into the coach shakes the coach and clears the vacated locomotive
    assert!(simulation.seat_person(walker_of(me), coach, 1));
    let (coach_offset, _) = max_shake(&mut simulation, coach, 3.0);
    assert!(coach_offset > 1e-4, "coach shake offset {coach_offset} m");
    assert_eq!(
        simulation.view().vehicle(engine).expect("engine").shake(1.0),
        ShakePose::default(),
        "a vacated vehicle clears its shake"
    );

    // leaving the vehicle to the ground clears the coach too
    let outside = simulation.view().vehicle(coach).expect("coach").pose.position + DVec3::new(3.0, 0.0, 0.0);
    simulation.place_person(walker_of(me), Frame::World, outside, 0.0);
    simulation.step();
    assert_eq!(
        simulation.view().vehicle(coach).expect("coach").shake(1.0),
        ShakePose::default()
    );
}

#[test]
fn shake_is_identical_across_thread_counts() {
    let scenery = content(DRIVE);
    let mut single = Simulation::new(
        &scenery,
        Rules {
            threads: Some(1),
            ..Rules::default()
        },
    );
    let mut multi = Simulation::new(
        &scenery,
        Rules {
            threads: Some(4),
            ..Rules::default()
        },
    );
    let engine = vehicle(&single, "TEK4-007");
    for sim in [&mut single, &mut multi] {
        let me = sim.enter_alone("Driver", DVec3::ZERO, 0.0);
        assert!(sim.seat_person(walker_of(me), engine, 1));
        sim.push_train(engine, 80.0 / 3.6);
    }
    let mut saw_motion = false;
    for _ in 0..150 {
        single.step();
        multi.step();
        let a = single.view().vehicle(engine).expect("engine").shake(0.5);
        let b = multi.view().vehicle(engine).expect("engine").shake(0.5);
        assert_eq!(a.offset.x.to_bits(), b.offset.x.to_bits());
        assert_eq!(a.offset.y.to_bits(), b.offset.y.to_bits());
        assert_eq!(a.offset.z.to_bits(), b.offset.z.to_bits());
        assert_eq!(a.roll.to_bits(), b.roll.to_bits());
        assert_eq!(a.pitch.to_bits(), b.pitch.to_bits());
        saw_motion |= a.offset.length() > 1e-4;
    }
    assert!(saw_motion, "expected non-zero cab shake");
}

#[cfg(feature = "net")]
#[test]
fn in_a_session_host_and_guest_in_the_same_vehicle_both_feel_shake() {
    use common::{WALK, wish};
    use rsz_net::content::Manifest;
    use rsz_net::roles::Role;
    use rsz_net::virtual_net::{LineQuality, VirtualNet};
    use rsz_net::{ClientConfig, ClientStage, HostConfig, HostSession};
    use rsz_sim::net::{ClientBridge, HostBridge, Terms, channels};

    let rules = Rules {
        threads: Some(1),
        ..Rules::default().for_session()
    };
    let scenery = content(WALK);
    let mut simulation = Simulation::new(&scenery, rules.clone());
    let start = (DVec3::new(-4.1, 1.2, 53.0), 0.0);
    run(&mut simulation, 1.0);
    let host_player = simulation.enter_alone("Host", start.0, start.1);
    simulation.step();

    let terms = Terms::of(&wish(WALK), &rules, simulation.frames());
    let host_config = HostConfig {
        identity: [200; 32],
        session: 91,
        player: Some("Host".into()),
        players: 4,
        role: Role::Moderator,
        scenario: WALK.into(),
        settings: terms.to_bytes(),
        channels: channels(),
        ..HostConfig::default()
    };
    let mut host_session = HostSession::new(host_config, 0.0);
    let mut host = HostBridge::new(&mut simulation, &mut host_session, terms, start);
    host.pack_at_once();
    let mut net = VirtualNet::new(host_session, 1);

    let guest_index = net.join(
        ClientConfig {
            name: "Guest".into(),
            identity: [1; 32],
            host: [200; 32],
            channels: channels(),
            ..ClientConfig::default()
        },
        LineQuality::GOOD,
    );
    for _ in 0..3000 {
        net.step(0.01);
        host.step(&mut simulation, &mut net.host);
        if net.clients[guest_index].session.stage() == ClientStage::Loading {
            break;
        }
    }
    let welcome = net.clients[guest_index].session.welcome().expect("welcome");
    let client_terms = Terms::from_bytes(&welcome.settings).expect("terms");
    let mut client = ClientBridge::new(content(WALK), client_terms);
    net.clients[guest_index].session.ready(Manifest::default());

    for _ in 0..2000 {
        net.step(0.01);
        host.step(&mut simulation, &mut net.host);
        client.step(&mut net.clients[guest_index].session);
        if net.clients[guest_index].session.stage() == ClientStage::Playing && client.simulation().is_some() {
            break;
        }
    }

    let engine = vehicle(&simulation, "TEK4-007");
    let guest_player = net.clients[guest_index].session.player();
    assert!(simulation.seat_person(walker_of(host_player), engine, 1));
    assert!(simulation.seat_person(walker_of(guest_player), engine, 1));
    assert!(
        client
            .simulation_mut()
            .expect("playing")
            .seat_person(walker_of(guest_player), engine, 1)
    );
    simulation.push_train(engine, 75.0 / 3.6);

    let mut host_peak = 0.0_f64;
    let mut guest_peak = 0.0_f64;
    let mut host_angle = 0.0_f64;
    let mut guest_angle = 0.0_f64;
    // what the host felt in each frame, and how far the guest was from it in the same one: early and late
    let mut felt = std::collections::BTreeMap::new();
    let mut apart = Vec::new();
    for _ in 0..400 {
        net.step(0.01);
        host.step(&mut simulation, &mut net.host);
        client.step(&mut net.clients[guest_index].session);
        let h = simulation.view().vehicle(engine).expect("host").shake(1.0);
        let g = client
            .simulation()
            .expect("client")
            .view()
            .vehicle(engine)
            .expect("guest")
            .shake(1.0);
        felt.insert(simulation.frames(), h.offset);
        let guest_frame = client.simulation().expect("client").frames();
        if let Some(own) = felt.get(&guest_frame) {
            apart.push(own.distance(g.offset));
        }
        host_peak = host_peak.max(h.offset.length());
        guest_peak = guest_peak.max(g.offset.length());
        host_angle = host_angle.max(h.roll.abs().max(h.pitch.abs()));
        guest_angle = guest_angle.max(g.roll.abs().max(g.pitch.abs()));
    }
    assert!(
        host_peak > 1e-4 && guest_peak > 1e-4,
        "host={host_peak}, guest={guest_peak}"
    );
    assert!(
        host_angle > 1e-4 && guest_angle > 1e-4,
        "host_angle={host_angle}, guest_angle={guest_angle}"
    );
    // both feel the same at the same moment; what differed as the guest sat down later fades with the spring
    let quarter = apart.len() / 4;
    assert!(quarter > 50, "only {} frames compared", apart.len());
    let most = |part: &[f64]| part.iter().copied().fold(0.0, f64::max);
    let (early, late) = (most(&apart[..quarter]), most(&apart[apart.len() - quarter..]));
    println!("host {host_peak:.4} m, guest {guest_peak:.4} m, apart by {early:.5} m, then {late:.5} m");
    assert!(
        late < 0.1 * host_peak && late < 0.5 * early,
        "{early} m apart, then {late} m"
    );
}
