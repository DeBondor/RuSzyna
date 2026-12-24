// SPDX-License-Identifier: MPL-2.0

use rsz_core::{ByEnd, End, VehicleId};
use rsz_dynamics::bufferstop::{Definition, Installation, StopKind, StopState};
use rsz_vehicle_def::fiz::{Couplings, SourceDetails, SourceKind};

use super::groups::{Groups, pick, reach};
use super::*;
use crate::rig::Rig;

fn stop() -> Installation {
    Installation {
        stop: Definition::preset(StopKind::Rigid),
        now: StopState::default(),
        track: "siding".into(),
        end: 1,
        source: "test".into(),
    }
}

fn sizes(rig: &mut Rig) -> Vec<Vec<usize>> {
    rig.look_around();
    let groups = Groups::of(&rig.fleet.vehicles);
    let parts = groups.split(&mut rig.fleet.vehicles);
    parts
        .iter()
        .map(|part| part.iter().map(|vehicle| vehicle.id().index()).collect())
        .collect()
}

#[test]
fn vehicles_which_see_or_hold_each_other_are_one_group() {
    let mut rig = Rig::new();
    let definition = crate::rig::wagon_definition("wagon").unwrap();
    let placement = Placement::default();
    for (name, gap) in [("a", 0.0), ("b", 0.0), ("c", 500.0), ("d", 20.0), ("e", 500.0)] {
        rig.add(name, definition.clone(), &placement, gap, false);
    }
    assert_eq!(sizes(&mut rig), [vec![0, 1], vec![2, 3], vec![4]]);
    // a coupling joins them whatever is between them
    let joining = Joining {
        end: End::Rear,
        other: VehicleId(0),
        other_end: End::Front,
        couplings: Couplings::COUPLER,
        enforce: true,
        audible: false,
    };
    assert!(rig.fleet.join(VehicleId(4), &joining));
    assert_eq!(sizes(&mut rig), [vec![0, 1, 4], vec![2, 3]]);
    assert!(rig.fleet.remove(VehicleId(1)));
    assert!(!rig.fleet.remove(VehicleId(1)));
    assert_eq!(sizes(&mut rig), [vec![0, 4], vec![2, 3]]);
}

#[test]
fn a_group_is_picked_in_order_from_any_of_its_vehicles() {
    let mut rig = Rig::new();
    for name in ["a", "b", "c", "d"] {
        rig.wagon(name);
    }
    rig.fleet
        .join_line(&[VehicleId(3), VehicleId(1)], Couplings::COUPLER);
    let slots = &mut rig.fleet.vehicles;
    assert_eq!(reach(slots, &[VehicleId(1)]), [1, 3]);
    assert_eq!(reach(slots, &[VehicleId(3), VehicleId(0)]), [0, 1, 3]);
    assert!(reach(slots, &[VehicleId(9)]).is_empty());
    let picked: Vec<usize> = pick(slots, &[0, 1, 3])
        .iter()
        .map(|vehicle| vehicle.id().index())
        .collect();
    assert_eq!(picked, [0, 1, 3]);
}

#[test]
fn a_removed_vehicle_leaves_nothing_behind() {
    let mut rig = Rig::new();
    let ids = [rig.wagon("a"), rig.wagon("b"), rig.wagon("c")];
    assert_eq!(rig.join_all(Couplings::COUPLER), 2);
    rig.run(0.1);
    assert!(rig.fleet.are_coupled(ids[0], ids[1]));
    rig.fleet.remove(ids[1]);
    for id in [ids[0], ids[2]] {
        let state = rig.state(id);
        assert!(
            state
                .couplers
                .0
                .iter()
                .all(|coupler| coupler.coupled.is_none() && coupler.couplings.is_none())
        );
        assert_eq!(state.neighbours, ByEnd::default());
    }
    assert_eq!(rig.fleet.ids(), [ids[0], ids[2]]);
    // the next vehicle gets a new id
    let next = rig.wagon("d");
    assert_eq!(next, VehicleId(3));
}

#[test]
fn a_buffer_stop_belongs_to_the_vehicle_ahead_of_it_during_a_frame() {
    let mut rig = Rig::new();
    let id = rig.wagon("a");
    rig.fleet.set_buffer_stops(vec![stop(); 2]);
    assert!(rig.fleet.set_track_end(id, End::Front, Some((1, 12.5))));
    rig.fleet.begin_frame();
    let contact = &rig.state(id).track_ends[End::Front];
    assert_eq!((contact.stop, contact.gap), (Some(1), 12.5));
    assert!(contact.installation.is_some());
    let lent = rig.vehicle_mut(id).state.track_ends[End::Front]
        .installation
        .as_mut()
        .unwrap();
    let mut worn = stop();
    worn.now.crush = 0.25;
    **lent = worn.clone();
    rig.fleet.finish_frame(FrameTime::of_steps(1));
    assert_eq!(rig.fleet.buffer_stops(), [stop(), worn]);
    assert!(rig.state(id).track_ends[End::Front].installation.is_none());

    // the hit is over as soon as another stop is ahead
    rig.vehicle_mut(id).state.track_ends[End::Front].touching = true;
    rig.fleet.set_track_end(id, End::Front, Some((1, 0.1)));
    assert!(rig.state(id).track_ends[End::Front].touching);
    rig.fleet.set_track_end(id, End::Front, Some((0, 5.0)));
    assert!(!rig.state(id).track_ends[End::Front].touching);
    rig.fleet.set_track_end(id, End::Front, None);
    assert_eq!(rig.state(id).track_ends[End::Front].gap, 10_000.0);
    // a stop there isn't is no stop
    rig.fleet.set_track_end(id, End::Front, Some((7, 1.0)));
    rig.fleet.begin_frame();
    assert!(rig.state(id).track_ends[End::Front].installation.is_none());
}

#[test]
fn a_short_gap_in_the_wire_goes_unnoticed() {
    let mut rig = Rig::new();
    let id = rig.add_with("electric", |fiz| {
        fiz.power.engine.kind = SourceKind::CurrentCollector;
        fiz.power.engine.details = SourceDetails::CurrentCollector(Default::default());
        fiz.power.engine.max_voltage = 3600.0;
    });
    // held awake by its crew
    rig.vehicle_mut(id).state.cab.active = 1;
    rig.vehicle_mut(id).state.electrics.pantographs[End::Rear].active = true;
    rig.voltage = 3300.0;
    let frame = FrameTime::of_steps(10);
    let voltage = |rig: &Rig| rig.state(id).electrics.pantograph_circuit.supply_voltage;
    rig.step(frame);
    assert_eq!(voltage(&rig), 3300.0);
    assert_eq!(rig.state(id).body.catenary.voltage, 3300.0);
    rig.voltage = 0.0;
    rig.step(frame);
    assert_eq!(voltage(&rig), 3300.0);
    for _ in 0..2 {
        rig.step(frame);
    }
    assert_eq!(voltage(&rig), 0.0);
}

#[test]
fn a_vehicle_without_pantographs_has_the_voltage_of_its_source() {
    let mut rig = Rig::new();
    let id = rig.add_with("diesel", |fiz| fiz.power.engine.max_voltage = 1000.0);
    rig.push(1.0);
    rig.run(0.01);
    assert_eq!(rig.state(id).electrics.pantograph_circuit.supply_voltage, 950.0);
}

#[test]
fn the_pressure_in_the_pipe_is_the_mean_over_the_train() {
    let mut rig = Rig::new();
    let ids = [
        rig.wagon("a"),
        rig.add_with("long", |fiz| fiz.body.length = 28.0),
        rig.wagon("c"),
        rig.wagon("d"),
    ];
    rig.fleet
        .join_line(&ids[..3], Couplings::BRAKE_HOSE.with(Couplings::COUPLER));
    rig.fleet.join_line(&ids[2..], Couplings::COUPLER);
    for (id, pressure) in ids.into_iter().zip([5.0, 4.0, 3.0, 0.0]) {
        rig.vehicle_mut(id).state.air.brake_pipe.pressure = pressure;
    }
    rig.fleet.set_driver(
        ids[1],
        Some(Driver {
            person: false,
            primary: true,
        }),
    );
    let frame = FrameTime::of_steps(1);
    rig.look_around();
    rig.fleet.begin_frame();
    rig.fleet.run_steps(frame);
    assert!(rig.fleet.prepare_movement(ids[1], frame));
    // (5 * 14 + 4 * 28 + 3 * 14) / 56
    assert_eq!(rig.state(ids[1]).air.brakes.equivalent_pipe_pressure, 4.0);
}

#[test]
fn a_paused_frame_changes_nothing() {
    let mut rig = Rig::new();
    let id = rig.wagon("a");
    rig.push(10.0);
    let before = rig.fleet.snapshot();
    for frame in [
        FrameTime::of_steps(0),
        FrameTime { dt: 0.0, steps: 3 },
        FrameTime {
            dt: f64::NAN,
            steps: 1,
        },
    ] {
        assert!(rig.fleet.step(frame).is_empty());
    }
    let after = rig.fleet.snapshot();
    // the masses are worked out all the same
    assert_eq!(
        after.vehicles[0].1.body.velocity,
        before.vehicles[0].1.body.velocity
    );
    assert_eq!(rig.position(id), 0.0);
}

#[test]
fn vehicles_there_are_not_are_refused() {
    let mut rig = Rig::new();
    let there = rig.wagon("a");
    let nobody = VehicleId(5);
    let fleet = &mut rig.fleet;
    assert_eq!(
        fleet.command(nobody, VehicleCommand::SpringBrakeRelease),
        Err(CommandError::NoVehicle(nobody))
    );
    let attach = VehicleCommand::Attach {
        end: End::Rear,
        other: nobody,
        other_end: End::Front,
        couplings: Couplings::COUPLER,
        enforce: true,
        audible: false,
    };
    assert_eq!(fleet.command(there, attach), Err(CommandError::NoVehicle(nobody)));
    assert!(!fleet.set_input(nobody, VehicleInput::default()));
    assert!(!fleet.set_neighbours(nobody, ByEnd::default()));
    assert!(!fleet.set_attended(nobody, true));
    assert!(fleet.vehicle(nobody).is_none());
    // a neighbour which is gone is seen by nobody
    assert!(fleet.set_neighbours(
        there,
        ByEnd::new(Some(Neighbour::along(nobody, End::Rear, 1.0)), None)
    ));
    fleet.step(FrameTime::of_steps(3));
    assert_eq!(
        fleet.with_turn(there, |turn| turn.neighbour(End::Front).is_none()),
        Some(true)
    );
}

#[test]
fn a_snapshot_fits_its_own_vehicles_only() {
    let mut rig = Rig::new();
    rig.wagon("a");
    let one = rig.fleet.snapshot();
    rig.wagon("b");
    let error = rig.fleet.restore(&one).unwrap_err();
    assert_eq!(
        error,
        RestoreError::OtherVehicles {
            expected: 2,
            found: 1,
            at: 1
        }
    );
    rig.fleet.set_buffer_stops(vec![stop()]);
    let mut two = rig.fleet.snapshot();
    assert_eq!(rig.fleet.restore(&two), Ok(()));
    two.stops.clear();
    assert_eq!(
        rig.fleet.restore(&two),
        Err(RestoreError::OtherStops {
            expected: 1,
            found: 0
        })
    );
}

#[test]
fn a_turn_finds_its_train_with_and_without_the_groups_at_hand() {
    let mut rig = Rig::new();
    let ids: Vec<_> = ["a", "b", "c"].into_iter().map(|name| rig.wagon(name)).collect();
    rig.join_all(Couplings::COUPLER);
    let definition = crate::rig::wagon_definition("wagon").unwrap();
    let lone = rig.add("d", definition, &Placement::default(), 900.0, false);
    let seen = |rig: &mut Rig, id: VehicleId| {
        rig.fleet
            .with_turn(id, |turn| {
                let group = turn
                    .group_mut()
                    .iter()
                    .map(|vehicle| vehicle.id())
                    .collect::<Vec<_>>();
                (turn.id(), group)
            })
            .expect("it is there")
    };
    // before the first frame the groups are searched for, after it they are known
    for _ in 0..2 {
        for id in &ids {
            assert_eq!(seen(&mut rig, *id), (*id, ids.clone()));
        }
        assert_eq!(seen(&mut rig, lone), (lone, vec![lone]));
        rig.run(0.05);
        assert!(rig.fleet.groups.is_some());
    }
    // parted, each finds only those it is still joined with or sees
    let parts = rig.fleet.groups.as_ref().expect("known");
    assert_eq!(parts.members(1), Some(&[0, 1, 2][..]));
    assert_eq!(parts.members(3), Some(&[3][..]));
    assert_eq!(parts.members(9), None);
    let alone = rig
        .fleet
        .with_own_turn(ids[1], |turn| (turn.id(), turn.coupled(End::Front).is_none()));
    assert_eq!(alone, Some((ids[1], true)));
    assert_eq!(rig.fleet.with_own_turn(VehicleId(77), |_| ()), None);
}
