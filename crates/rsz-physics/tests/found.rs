// SPDX-License-Identifier: MPL-2.0
//! What was wrong until whole trains were compared with the original, on vehicles made in code: each of these stood between us
//! and the same bits.

use rsz_brakes::HandlePosition;
use rsz_core::{End, VehicleId};
use rsz_physics::rig::Rig;
use rsz_physics::types::{Operation, Scope};
use rsz_physics::{Event, FrameTime, Placement, Settings, VehicleCommand as C, VehicleDefinition};
use rsz_vehicle_def::fiz::{
    AcceptedLoad, Couplings, CurrentCollector, EngineKind, FizDef, HandleKind, SourceDetails, SourceKind,
    Start,
};

fn put_down(rig: &mut Rig, cab: i32, change: impl FnOnce(&mut FizDef)) -> VehicleId {
    let mut fiz = rsz_physics::rig::wagon();
    change(&mut fiz);
    let definition = VehicleDefinition::new("a vehicle", fiz).unwrap();
    let placement = Placement {
        ready: true,
        cab,
        ..Placement::default()
    };
    let name = format!("vehicle{}", rig.fleet.ids().len());
    rig.add(&name, definition, &placement, 0.0, false)
}

#[test]
fn the_cab_with_the_crew_decides_where_the_handle_is_put() {
    for cab in [0, 1, -1] {
        let mut rig = Rig::new();
        let id = put_down(&mut rig, cab, |fiz| {
            fiz.brakes.handle = HandleKind::FV4a;
            fiz.brakes.handle_positions = 6;
        });
        let brakes = &rig.state(id).air.brakes;
        let position = if cab == 0 {
            HandlePosition::CutOff
        } else {
            HandlePosition::Running
        };
        assert_eq!(
            f64::from(brakes.levers.handle),
            brakes.handle.position(position).floor(),
            "cab {cab}"
        );
    }
}

#[test]
fn a_preset_of_the_pantographs_weighs_nothing() {
    let mut rig = Rig::new();
    let id = put_down(&mut rig, 0, |fiz| {
        fiz.load.max = 7.0;
        fiz.load.accepted = vec![AcceptedLoad {
            name: "pantstate".to_owned(),
            ..AcceptedLoad::default()
        }];
    });
    let empty = rig.state(id).body.mass.total;
    let load = C::AssignLoad {
        name: "pantstate".to_owned(),
        amount: 3.0,
    };
    // without pantographs it does nothing at all
    assert_eq!(rig.fleet.command(id, load), Ok(false));
    assert_eq!(
        (rig.state(id).body.mass.total, rig.state(id).load.amount),
        (empty, 0.0)
    );
}

#[test]
fn a_car_without_power_has_no_pantographs_whatever_its_definition_says() {
    for (kind, works) in [
        (SourceKind::CurrentCollector, true),
        (SourceKind::NotDefined, false),
    ] {
        let mut rig = Rig::new();
        let id = put_down(&mut rig, 1, |fiz| {
            fiz.power.engine.kind = kind;
            fiz.power.engine.details = SourceDetails::CurrentCollector(CurrentCollector {
                count: 2,
                layout: 3,
                ..CurrentCollector::default()
            });
        });
        let up = C::OperatePantographValve {
            end: End::Rear,
            operation: Operation::Enable,
            scope: Scope::Local,
        };
        rig.fleet.command(id, up).unwrap();
        assert_eq!(
            rig.state(id).electrics.pantographs[End::Rear].valve.enabled,
            works,
            "{kind:?}"
        );
    }
}

#[test]
fn the_additional_gear_of_a_shunter_has_its_ratio_from_the_start() {
    let mut rig = Rig::new();
    let id = put_down(&mut rig, 1, |fiz| {
        fiz.engine.kind = EngineKind::DieselEngine;
        fiz.engine.shunt_mode = true;
        fiz.engine.shunt_mode_ratio = 1.8;
    });
    let controllers = &rig.state(id).controllers;
    assert_eq!((controllers.analog, controllers.shunt_mode_allowed), (1.8, true));
}

/// A battery in each of two vehicles, joined by a coupler and by more.
fn pair(couplings: Couplings) -> (Rig, [VehicleId; 2]) {
    let mut rig = Rig::new();
    let ids = [(); 2].map(|()| {
        put_down(&mut rig, 0, |fiz| {
            fiz.control.starts.converter = Start::Manual;
        })
    });
    assert!(rig.fleet.join_line(&ids, couplings) == 1);
    (rig, ids)
}

#[test]
fn the_first_command_of_an_event_goes_by_the_control_cable_only() {
    for (cable, arrives) in [(Couplings(0), false), (Couplings::CONTROL, true)] {
        let (mut rig, [first, second]) = pair(Couplings::COUPLER.with(cable));
        let command = |text: &str| C::PutCommand {
            text: text.to_owned(),
            value1: 1.0,
            value2: 1.0,
            location: Default::default(),
        };
        rig.fleet.command(first, command("ConverterSwitch")).unwrap();
        rig.run(0.05);
        let allowed = |rig: &Rig, id| rig.state(id).electrics.converter.allowed;
        assert!(allowed(&rig, first));
        assert_eq!(allowed(&rig, second), arrives, "{cable:?}");
    }
}

#[test]
fn a_pair_whose_coupler_broke_is_not_parted_again() {
    let (mut rig, [first, second]) = pair(Couplings::COUPLER);
    for id in [first, second] {
        for end in End::BOTH {
            rig.vehicle_mut(id).state.couplers[end].couplings = Couplings(0);
        }
    }
    assert_eq!(rig.fleet.command(first, C::Dettach { end: End::Rear }), Ok(false));
    // the original goes on remembering whom it was joined with
    let coupled = rig.state(first).couplers[End::Rear].coupled;
    assert_eq!(coupled.map(|other| other.vehicle), Some(second));
    // with nobody there it is apart already
    assert_eq!(rig.fleet.command(first, C::Dettach { end: End::Front }), Ok(true));
}

#[test]
fn a_hand_trolley_between_wagons_stays_on_the_ground() {
    for couplers in [
        rsz_physics::settings::CouplerModel::Linear,
        rsz_physics::settings::CouplerModel::All,
    ] {
        let mut rig = Rig::with(
            Settings {
                couplers,
                ..Settings::default()
            },
            1,
        );
        let ids = [0.0, 150.0, 0.0].map(|mass| {
            put_down(&mut rig, 0, |fiz| {
                if mass > 0.0 {
                    (fiz.body.empty_mass, fiz.body.rotating_mass) = (mass, 0.0);
                    fiz.body.length = 2.0;
                }
            })
        });
        assert_eq!(rig.fleet.join_line(&ids, Couplings::COUPLER), 2);
        rig.push(10.0);
        rig.vehicle_mut(ids[2]).state.body.velocity = 12.0;
        for _ in 0..1000 {
            rig.step(FrameTime::of_steps(1));
            for id in ids {
                let velocity = rig.state(id).body.velocity;
                assert!((-20.0..40.0).contains(&velocity), "{couplers:?}: {velocity} m/s");
            }
        }
    }
}

#[test]
fn a_derailment_says_why() {
    let mut rig = Rig::new();
    let id = put_down(&mut rig, 0, |_| {});
    let command = C::DerailForked {
        side: 1,
        why: "a switch moved under it ".repeat(100),
    };
    assert_eq!(rig.fleet.command(id, command), Ok(true));
    let events = rig.fleet.take_events();
    let why = events.iter().find_map(|told| match &told.event {
        Event::Message(message) => Some(message.why.as_str()),
        _ => None,
    });
    let why = why.unwrap();
    assert!(
        why.starts_with("a switch moved") && why.chars().count() == 200,
        "{why}"
    );
}
