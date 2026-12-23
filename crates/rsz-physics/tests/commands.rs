// SPDX-License-Identifier: MPL-2.0
//! The one way in for everything done to a vehicle: what is refused, what goes along the train, and that nothing which comes
//! from the network brings the physics down.

use proptest::prelude::*;
use rsz_core::{End, VehicleId};
use rsz_physics::commands::WireCommand;
use rsz_physics::rig::{Rig, wagon};
use rsz_physics::types::{Faults, LoadExchange, Scope};
use rsz_physics::{CommandError, Event, FrameTime, Placement, VehicleCommand as C, VehicleDefinition};
use rsz_vehicle_def::fiz::{AcceptedLoad, Couplings, Start};

/// Three wagons with a cable between them, the middle one turned round.
fn train(wagons: usize) -> (Rig, Vec<VehicleId>) {
    let mut fiz = wagon();
    fiz.load.accepted = vec![AcceptedLoad {
        name: "coal".to_owned(),
        min_offset: 0.0,
    }];
    fiz.load.max = 60.0;
    // blowers worked by a switch don't listen to the cable
    fiz.control.starts.motor_blowers = Start::Automatic;
    let definition = VehicleDefinition::new("wagon", fiz).unwrap();
    let mut rig = Rig::new();
    let place = Placement {
        ready: true,
        ..Placement::default()
    };
    let ids = (0..wagons)
        .map(|at| {
            rig.add(
                &format!("wagon{at}"),
                definition.clone(),
                &place,
                0.0,
                at % 3 == 1,
            )
        })
        .collect();
    rig.join_all(Couplings::COUPLER.with(Couplings::CONTROL));
    (rig, ids)
}

#[test]
fn numbers_out_of_range_are_refused() {
    let (mut rig, ids) = train(1);
    for command in [
        C::SetVelocity { velocity: f64::NAN },
        C::SetVelocity { velocity: 1e30 },
        C::SetAnPos { position: 1.5 },
        C::SetIndependentPosition { position: -0.1 },
        C::SetMainCtrlPos { position: 4 },
        C::SetScndCtrlPos { position: -1 },
        C::SpeedCtrlButton { button: 10 },
        C::UniversalResetButton {
            button: 3,
            scope: Scope::Local,
        },
        C::ToggleWiperCutOff { wiper: 200 },
        C::SwitchInverter { index: 0, on: true },
        C::BrakeLevelSet {
            position: f64::INFINITY,
        },
        C::LoadStep { amount: -1.0 },
        C::DieselHeatSet { value: f32::NAN },
    ] {
        let name = format!("{command:?}");
        let refused = rig.fleet.command(ids[0], command);
        assert!(
            matches!(refused, Err(CommandError::OutOfRange(_))),
            "{name}: {refused:?}"
        );
    }
    let nobody = VehicleId(9);
    let refused = rig.fleet.command(nobody, C::RepairDamage);
    assert_eq!(refused, Err(CommandError::NoVehicle(nobody)));
}

#[test]
fn loads_come_and_go() {
    let (mut rig, ids) = train(1);
    let mass = |rig: &Rig| rig.state(ids[0]).body.mass.total;
    let told = |rig: &mut Rig, command| {
        let done = rig.fleet.command(ids[0], command).unwrap();
        (
            done,
            rig.fleet
                .take_events()
                .into_iter()
                .map(|event| event.event)
                .collect::<Vec<_>>(),
        )
    };
    let empty = mass(&rig);
    assert_eq!(
        told(
            &mut rig,
            C::AssignLoad {
                name: "gravel".into(),
                amount: 10.0
            }
        ),
        (false, vec![])
    );
    let filled = told(
        &mut rig,
        C::AssignLoad {
            name: "coal".into(),
            amount: 100.0,
        },
    );
    assert_eq!(filled, (true, vec![Event::LoadTypeChanged]));
    // no more than it holds
    assert_eq!(rig.state(ids[0]).load.amount, 60.0);
    assert!(mass(&rig) > empty);
    told(&mut rig, C::UnloadStep { amount: 25.0 });
    assert_eq!(rig.state(ids[0]).load.amount, 35.0);
    assert!(rig.state(ids[0]).load.exchange.has(LoadExchange::UNLOADING));
    assert_eq!(
        told(&mut rig, C::FinishLoadExchange),
        (true, vec![Event::LoadExchanged])
    );
    assert!(told(&mut rig, C::AcknowledgeLoadExchange).0);
    assert!(!told(&mut rig, C::AcknowledgeLoadExchange).0);
}

#[test]
fn a_fault_is_set_once() {
    let (mut rig, ids) = train(1);
    let faults = Faults(0x2A);
    assert!(
        faults.has(
            Faults::CONTROL
                .with(Faults::COMPRESSOR)
                .with(Faults::EMERGENCY_BRAKE)
        )
    );
    assert!(
        !faults.any(
            Faults::DIFFERENTIAL_RELAY
                .with(Faults::CONVERTER)
                .with(Faults::CAMSHAFT)
        )
    );
    assert_eq!(
        rig.fleet.command(ids[0], C::SetEquipmentFaults { faults }),
        Ok(true)
    );
    assert_eq!(
        rig.fleet.command(ids[0], C::SetEquipmentFaults { faults }),
        Ok(false)
    );
    assert_eq!(rig.state(ids[0]).body.faults, faults);
}

#[test]
fn a_command_goes_along_the_cable_in_the_step_it_is_given_in() {
    // more vehicles than a call goes along at once
    let (mut rig, ids) = train(600);
    for id in &ids {
        let state = &mut rig.vehicle_mut(*id).state;
        state.controllers.direction = 1;
    }
    // out of the rear end, away from an active front cab; the original hands this command on, unlike that of the sand
    let send = |direction: f64| C::SendCtrlToNext {
        command: WireCommand::MotorBlowersFrontSwitch,
        value: 1.0,
        direction,
        couplings: Couplings::CONTROL,
    };
    assert_eq!(rig.fleet.command(ids[0], send(1.0)), Ok(true));
    assert!(rig.state(ids[2]).traction.blowers[End::Front].enabled);
    // the train is longer than a call goes: whoever waits for its end tries again in the next steps
    for _ in 0..3 {
        rig.step(FrameTime::of_steps(1));
    }
    for id in &ids[1..] {
        assert!(rig.state(*id).traction.blowers[End::Front].enabled);
        assert!(rig.state(*id).pending_command.command.is_none());
    }
    assert!(!rig.state(ids[0]).traction.blowers[End::Front].enabled);
    // nobody is there out of the front end, nor by a coupling which isn't joined
    assert_eq!(rig.fleet.command(ids[0], send(-1.0)), Ok(true));
    let mut heating = send(1.0);
    if let C::SendCtrlToNext { couplings, .. } = &mut heating {
        *couplings = Couplings::HEATING;
    }
    assert_eq!(rig.fleet.command(ids[0], heating), Ok(true));
}

#[test]
fn an_event_of_the_scenery_gives_its_command_by_name() {
    let (mut rig, ids) = train(1);
    let put = |text: &str| C::PutCommand {
        text: text.to_owned(),
        value1: 1.0,
        value2: 0.0,
        location: glam::DVec3::X,
    };
    // that of a driver, not of a vehicle: nobody does it, and it waits till the next one comes, as in the original
    assert_eq!(rig.fleet.command(ids[0], put("SetVelocity")), Ok(true));
    assert_eq!(
        rig.state(ids[0]).pending_command.command,
        Some(WireCommand::Unknown)
    );
    assert_eq!(rig.fleet.command(ids[0], put("Load=Coal")), Ok(true));
    let waiting = &rig.state(ids[0]).pending_command;
    assert_eq!(
        (waiting.command, waiting.argument.as_str()),
        (Some(WireCommand::Load), "Coal")
    );
    assert_eq!(rig.fleet.command(ids[0], C::ClearPendingCommand), Ok(true));
    assert_eq!(rig.state(ids[0]).pending_command.command, None);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    /// Whatever bytes come as a command, the vehicle takes it or refuses it, and can be stepped after.
    #[test]
    fn no_command_brings_the_physics_down(kind in 0_u8..140, bytes in proptest::collection::vec(any::<u8>(), 0..60)) {
        let mut data = vec![kind];
        // variants past the 127th take two bytes
        if kind >= 0x80 {
            data.push(1);
        }
        data.extend(bytes);
        if let Ok(command) = postcard::from_bytes::<C>(&data) {
            let again: C = postcard::from_bytes(&postcard::to_stdvec(&command).unwrap()).unwrap();
            // not a number is not equal to itself, so the texts are compared
            prop_assert_eq!(format!("{again:?}"), format!("{command:?}"));
            let (mut rig, ids) = train(3);
            rig.push(3.0);
            let _ = rig.fleet.command(ids[1], command);
            for _ in 0..3 {
                rig.step(FrameTime::of_steps(2));
            }
        }
    }
}

#[test]
fn the_preset_of_the_pantographs_is_kept_for_each_cab() {
    let (mut rig, ids) = train(1);
    let choose = |end, preset| C::SetPantographPreset { end, preset };
    // four of them without any in the definition: 0, 1, 3 and 2
    assert_eq!(rig.fleet.command(ids[0], choose(End::Rear, 3)), Ok(true));
    assert_eq!(rig.fleet.command(ids[0], choose(End::Rear, 3)), Ok(false));
    for preset in [4, -1] {
        let refused = rig.fleet.command(ids[0], choose(End::Front, preset));
        assert!(matches!(refused, Err(CommandError::OutOfRange(_))), "{preset}");
    }
    let presets = &rig.state(ids[0]).electrics.pantograph_circuit.presets;
    assert_eq!((presets[End::Front], presets[End::Rear]), (0, 3));
}
