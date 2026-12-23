// SPDX-License-Identifier: MPL-2.0
//! Ladder programs at work in vehicles.

use rsz_core::{End, VehicleId};
use rsz_physics::rig::Rig;
use rsz_physics::types::{Horns, Scope, Side};
use rsz_physics::{Fleet, VehicleCommand};
use rsz_script::ladder::vehicle::{BindError, Ladders, READINGS, SWITCHES, VehicleLadder};
use rsz_vehicle_def::fiz::Couplings;

fn program(text: &str) -> VehicleLadder {
    let (ladder, faults) = VehicleLadder::new(text).unwrap();
    assert_eq!(faults, []);
    ladder
}

struct Bench {
    fleet: Fleet,
    id: VehicleId,
}

impl Bench {
    fn new() -> Self {
        let mut rig = Rig::new();
        let id = rig.wagon("first");
        rig.wagon("second");
        rig.join_all(Couplings::COUPLER.with(Couplings::CONTROL));
        Self { fleet: rig.fleet, id }
    }

    fn cycle(&mut self, ladder: &mut VehicleLadder, dt: f64) -> Vec<VehicleCommand> {
        let vehicle = self.fleet.vehicle(self.id).unwrap();
        ladder.cycle(vehicle.definition(), &vehicle.state, dt)
    }
}

#[test]
fn a_value_goes_on_the_ladder_and_a_switch_follows() {
    let mut bench = Bench::new();
    let mut ladder = program(
        "ld in.battery
         ani in.speed>=5
         out t1 k200
         ld t1
         out out.compressor
         ld run
         set out.radio",
    );
    assert_eq!(bench.cycle(&mut ladder, 0.0), []);
    bench
        .fleet
        .vehicle_mut(bench.id)
        .unwrap()
        .state
        .electrics
        .low_voltage
        .power_24v = true;
    assert_eq!(bench.cycle(&mut ladder, 0.0), []);
    // the timer sees its input in the next cycle
    assert_eq!(bench.cycle(&mut ladder, 0.11), []);
    let on = |on| VehicleCommand::CompressorSwitch {
        on,
        scope: Scope::Consist,
    };
    assert_eq!(bench.cycle(&mut ladder, 0.1), [on(true)]);
    assert_eq!(bench.cycle(&mut ladder, 0.1), []);
    bench.fleet.vehicle_mut(bench.id).unwrap().state.body.speed = 5.0;
    assert_eq!(bench.cycle(&mut ladder, 0.1), [on(false)]);
}

#[test]
fn numbers_are_compared() {
    let mut bench = Bench::new();
    bench
        .fleet
        .vehicle_mut(bench.id)
        .unwrap()
        .state
        .controllers
        .direction = -1;
    let mut ladder = program(
        "ld in.direction\nout va\nld in.direction=-1\nout vb\nld in.direction>-1\nout vc\nld in.direction<-0.5\nout vd\n
         ld in.direction<=-1\nout ve\nld in.direction>=-1\nout vf\nld in.direction=1\nout vg",
    );
    bench.cycle(&mut ladder, 0.1);
    let controller = ladder.controller();
    let values = ["va", "vb", "vc", "vd", "ve", "vf", "vg"]
        .map(|name| controller.output(controller.find(name).unwrap()));
    assert_eq!(values, [1, 1, 0, 1, 1, 1, 0]);
}

#[test]
fn a_button_a_switch_of_one_vehicle_and_the_horns() {
    let mut bench = Bench::new();
    let mut ladder = program(
        "ldi a\nout a\nld a\nout out.masterup\nout out.battery.local\nld a\nout b\nld b\nani a\nout out.hornlow\nld a\nor b\nout out.hornhigh",
    );
    let battery = |on| VehicleCommand::BatterySwitch {
        on,
        scope: Scope::Local,
    };
    let horns = |horns| VehicleCommand::SetWarningSignal { horns };
    assert_eq!(
        bench.cycle(&mut ladder, 0.1),
        [
            VehicleCommand::IncMainCtrl { speed: 1 },
            battery(true),
            horns(Horns::HIGH)
        ]
    );
    assert_eq!(
        bench.cycle(&mut ladder, 0.1),
        [battery(false), horns(Horns::default())]
    );
}

#[test]
fn every_name_can_be_used() {
    let mut bench = Bench::new();
    let mut text = String::new();
    for (name, _) in READINGS {
        text += &format!("ld in.{name}>-1000000000\nout seen.{name}\n");
    }
    for (name, _) in SWITCHES {
        text += &format!("ldi never\nout out.{name}\n");
    }
    let mut ladder = program(&text);
    let commands = bench.cycle(&mut ladder, 0.01);
    // both horns are one command
    assert_eq!(commands.len(), SWITCHES.len() - 1);
    for (name, _) in READINGS {
        let element = ladder.controller().find(&format!("seen.{name}")).unwrap();
        assert_eq!(ladder.controller().output(element), 1, "{name}");
    }
    // the physics knows them all, though a wagon does few of them
    for command in commands {
        bench.fleet.command(bench.id, command).unwrap();
    }
    let mut names: Vec<_> = READINGS.iter().map(|(name, _)| name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), READINGS.len());
}

#[test]
fn a_command_goes_along_the_train() {
    let mut bench = Bench::new();
    let mut ladders = Ladders::default();
    ladders.put(bench.id, program("ldi x\nout out.doorpermitleft"));
    ladders.put(VehicleId(99), program("ldi x\nout out.radio"));
    assert_eq!(ladders.step(&mut bench.fleet, 0.1), []);
    for vehicle in bench.fleet.vehicles() {
        assert!(
            vehicle.state.doors.sides[Side::Left].open_permit,
            "{}",
            vehicle.name()
        );
        assert!(!vehicle.state.doors.sides[Side::Right].open_permit);
    }
    assert!(ladders.remove(VehicleId(99)).is_some() && ladders.get(VehicleId(99)).is_none());
}

#[test]
fn a_name_the_vehicle_does_not_have_is_told() {
    let error = |text: &str| VehicleLadder::new(text).unwrap_err();
    assert_eq!(
        error("ld in.batery"),
        BindError::UnknownReading("in.batery".into())
    );
    for wrong in [
        "in.speed>",
        "in.speed>x",
        "in.speed><5",
        "in.speed>inf",
        "in.",
        "in.>5",
    ] {
        assert_eq!(
            error(&format!("ld {wrong}")),
            BindError::UnknownReading(wrong.into()),
            "{wrong}"
        );
    }
    assert_eq!(
        error("ld a\nout out.batery"),
        BindError::UnknownSwitch("out.batery".into())
    );
    assert!(matches!(error(""), BindError::Program(_)));
    let (_, faults) = VehicleLadder::new("ld a\nfoo b").unwrap();
    assert_eq!(faults.len(), 1);
}

#[test]
fn a_saved_state_goes_on() {
    let text =
        "ldi stop\nout t1 k1000\nld t1\nout c1 k2\nld c1\nout out.radio\nld in.battery\nset out.battery";
    let mut bench = Bench::new();
    bench
        .fleet
        .vehicle_mut(bench.id)
        .unwrap()
        .state
        .electrics
        .low_voltage
        .power_24v = true;
    let mut ladders = Ladders::default();
    ladders.put(bench.id, program(text));
    for _ in 0..7 {
        ladders.step(&mut bench.fleet, 0.15);
    }
    let saved = postcard::to_stdvec(&ladders.state()).unwrap();
    let mut back = Ladders::default();
    back.put(bench.id, program(text));
    back.set_state(&postcard::from_bytes(&saved).unwrap()).unwrap();
    assert_eq!(back.state(), ladders.state());
    let vehicle = bench.fleet.vehicle(bench.id).unwrap();
    let mut one = ladders.remove(bench.id).unwrap();
    let mut other = back.remove(bench.id).unwrap();
    for _ in 0..20 {
        let commands = one.cycle(vehicle.definition(), &vehicle.state, 0.15);
        assert_eq!(other.cycle(vehicle.definition(), &vehicle.state, 0.15), commands);
        // the battery was switched on before
        assert!(
            !commands
                .iter()
                .any(|command| matches!(command, VehicleCommand::BatterySwitch { .. }))
        );
    }
    assert_eq!(one.state(), other.state());
}

proptest::proptest! {
    #[test]
    fn garbage_is_no_harm(
        words in proptest::collection::vec(proptest::sample::select(vec![
            "ld", "ldi", "and", "orb", "anb", "out", "set", "rst", "in.speed>5", "in.battery", "out.compressor", "out.hornlow.local",
            "t1", "c2", "k5", "-3", "x", "\n", "\n", "in.", "out.", ">", "end",
        ]), 0..40),
        dt: f64,
    ) {
        if let Ok((mut ladder, _)) = VehicleLadder::new(&words.join(" ")) {
            let mut bench = Bench::new();
            for _ in 0..3 {
                for command in bench.cycle(&mut ladder, dt) {
                    let _ = bench.fleet.command(bench.id, command);
                }
            }
            let state = ladder.state();
            if ladder.set_state(&state).is_ok() {
                proptest::prop_assert_eq!(ladder.state(), state);
            }
        }
        let _ = End::Front;
    }
}
