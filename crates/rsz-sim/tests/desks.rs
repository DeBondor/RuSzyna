// SPDX-License-Identifier: MPL-2.0
//! The desks of cabs: another cab by the keys, the computer switched on and off at the desk, and a train changed from there, on two
//! locomotives and a wagon made up for it.

use std::path::Path;
use std::sync::Arc;

use rsz_ai::Orders;
use rsz_core::{End, Frame, PlayerId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_physics::VehicleState;
use rsz_physics::types::Horns;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::sim::desks::Moved;
use rsz_sim::{Action, FRAME, Leaving, Rules, Simulation, walker_of};
use rsz_vehicle_def::fiz::Couplings;
use rsz_vfs::{Layer, LayerSource, Vfs};

const LINE: &str = "node -1 0 line track normal 2000 1.435 0.25 25 20 0 flat unvis
  0 0 0 0  0 0 0  0 0 0  0 0 2000 0  0
endtrack
FirstInit
trainset none line 500 0
node -1 0 FIRST dynamic made none engine 0 headdriver 7 0 enddynamic
node -1 0 SECOND dynamic made none engine 0 nobody 3 0 enddynamic
node -1 0 WAGON dynamic made none wagon 0 nobody 0 20 coal enddynamic
endtrainset
";

fn content(name: &str) -> Arc<Content> {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("desks-{name}"));
    // of an earlier run
    let _ = std::fs::remove_dir_all(&root);
    // as long as the model and the cabs it gets here, and with the cable its couplers lack
    let engine = include_str!("../../rsz-physics/src/diesel/fixtures/diesel_shunter.fiz")
        .replace("L=6.94", "L=14.0")
        .replace("AllowedFlag=3", "AllowedFlag=127");
    let files = [
        ("dynamic/made/engine.fiz", engine.as_str()),
        (
            "dynamic/made/engine.mmd",
            include_str!("fixtures/script/engine.mmd"),
        ),
        (
            "dynamic/made/engine.t3d",
            include_str!("fixtures/script/engine.t3d"),
        ),
        (
            "dynamic/made/engine.walk.toml",
            include_str!("fixtures/script/engine.walk.toml"),
        ),
        (
            "dynamic/made/wagon.fiz",
            include_str!("fixtures/script/wagon.fiz"),
        ),
        ("dynamic/made/wagon.mmd", "models: wagon.t3d\nendmodels\n"),
        ("scenery/line.scn", LINE),
    ];
    for (file, text) in files {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder for tests");
        std::fs::write(path, text).expect("it can be written");
    }
    let layer = Layer::scan(LayerSource::installation(root)).expect("it was just written");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
    let wish = Wish {
        scenery: "line.scn".into(),
        seed: 7,
        ground: GroundDetail::None,
        vehicle_models: false,
        ..Wish::default()
    };
    Content::load(files, &wish, &Watch::new()).expect("it can be read")
}

struct Drive {
    simulation: Simulation,
    me: PlayerId,
    first: VehicleId,
    second: VehicleId,
}

impl Drive {
    /// A player at the front desk of the first locomotive.
    fn new(name: &str) -> Self {
        let rules = Rules {
            threads: Some(1),
            ..Rules::default()
        };
        let mut simulation = Simulation::new(&content(name), rules);
        let [first, second] = ["first", "second"].map(|name| {
            let vehicles = simulation.vehicles();
            let found = vehicles
                .find(name)
                .or_else(|| vehicles.find(&name.to_uppercase()));
            found.expect("the scenery has it")
        });
        simulation.desks_mut().settings.debug = true;
        let place = simulation
            .vehicles()
            .vehicle(first)
            .expect("there")
            .state
            .frame
            .position;
        let me = simulation.enter_alone("Player", place, 0.0);
        simulation.step();
        assert!(simulation.seat_person(walker_of(me), first, 1));
        simulation.step();
        let take = Action::TakeCab {
            vehicle: first,
            cab: 1,
        };
        assert_eq!(simulation.act(me, &take), Ok(()));
        Self {
            simulation,
            me,
            first,
            second,
        }
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds / FRAME).round() as u32 {
            self.simulation.step();
        }
    }

    /// Goes on until something has come about, a minute at the most.
    fn run_until(&mut self, what: &str, is_so: impl Fn(&Simulation) -> bool) {
        for _ in 0..(60.0 / FRAME) as u32 {
            if is_so(&self.simulation) {
                return;
            }
            self.simulation.step();
        }
        panic!("{what}: not within a minute");
    }

    fn click(&mut self, command: Command) {
        for phase in [Phase::Press, Phase::Release] {
            assert_eq!(self.simulation.act(self.me, &Action::cab(command, phase)), Ok(()));
        }
        self.simulation.step();
    }

    fn order(&mut self, text: &str, values: [f64; 2]) {
        let order = Action::Order {
            vehicle: self.first,
            text: text.to_owned(),
            values,
        };
        assert_eq!(self.simulation.act(self.me, &order), Ok(()));
    }

    fn state(&self, id: VehicleId) -> &VehicleState {
        &self
            .simulation
            .vehicles()
            .fleet()
            .vehicle(id)
            .expect("there")
            .state
    }

    fn place(&self) -> Option<(VehicleId, u8)> {
        let desks = self.simulation.desks();
        let vehicle = desks.of_player(self.me)?;
        Some((vehicle, desks.get(vehicle)?.place))
    }

    /// Whoever came to another desk is seated there, as the game does it.
    fn follow(&mut self) -> Vec<(VehicleId, u8)> {
        let moved = self.simulation.desks_mut().take_moved();
        for Moved { player, vehicle, cab } in &moved {
            assert!(self.simulation.seat_person(walker_of(*player), *vehicle, *cab));
        }
        self.simulation.step();
        moved
            .into_iter()
            .map(|moved| (moved.vehicle, moved.cab))
            .collect()
    }
}

#[test]
fn the_keys_for_the_other_cab_take_the_desk_along() {
    let mut drive = Drive::new("cabs");
    let first = drive.first;
    assert_eq!(drive.place(), Some((first, 1)));
    drive.click(Command::CabChangeBackward);
    assert_eq!(drive.state(first).cab.occupied, -1);
    assert_eq!(drive.place(), Some((first, 2)));
    assert_eq!(drive.follow(), [(first, 2)]);
    assert!(drive.simulation.is_at_controls(drive.me));
    drive.click(Command::CabChangeForward);
    assert_eq!(
        (drive.place(), drive.follow()),
        (Some((first, 1)), vec![(first, 1)])
    );
    // nothing more is told
    drive.run(0.2);
    assert_eq!(drive.follow(), []);
}

#[test]
fn a_train_uncoupled_from_the_desk_is_counted_again() {
    let mut drive = Drive::new("uncoupled");
    let first = drive.first;
    let count = |drive: &Drive| drive.simulation.driver(first).expect("me").train.vehicles;
    assert_eq!(count(&drive), 3);
    drive.click(Command::OccupiedCarCouplingDisconnectBack);
    assert_eq!(count(&drive), 1);
    let owner = |id| {
        drive
            .simulation
            .vehicles()
            .vehicle(id)
            .expect("there")
            .state
            .owner
    };
    assert_eq!((owner(first), owner(drive.second)), (Some(first), None));
}

#[test]
fn the_computer_switched_on_again_lets_go_and_drives_on() {
    let mut drive = Drive::new("again");
    let first = drive.first;
    drive.click(Command::AiDriverEnable);
    drive.order("Warning_signal", [60.0, 2.0]);
    drive.run(0.1);
    assert_eq!(drive.state(first).cab.horns, Horns(2));
    drive.click(Command::AiDriverEnable);
    assert_eq!(drive.state(first).cab.horns, Horns::NONE);
    assert!(!drive.simulation.driver(first).expect("it").person);
    drive.click(Command::AiDriverDisable);
    assert!(drive.simulation.driver(first).expect("me").person);
    assert_eq!(drive.place(), Some((first, 1)));
}

#[test]
fn the_computer_drives_on_as_it_did_when_who_looked_on_leaves() {
    let mut drive = Drive::new("left");
    let first = drive.first;
    drive.click(Command::AiDriverEnable);
    let way = |simulation: &Simulation| simulation.driver(first).expect("it").table.direction;
    drive.run_until("it looks ahead", |simulation| way(simulation) != 0);
    let before = way(&drive.simulation);
    let leave = Action::LeaveCab(Leaving::ToComputer);
    assert_eq!(drive.simulation.act(drive.me, &leave), Ok(()));
    assert_eq!((way(&drive.simulation), drive.place()), (before, None));
    assert!(!drive.simulation.driver(first).expect("it").person);
}

#[test]
fn a_locomotive_joined_on_foot_goes_the_way_of_who_sits_down() {
    let mut drive = Drive::new("joined");
    let (first, second, me) = (drive.first, drive.second, drive.me);
    let ways = |drive: &Drive| [first, second].map(|id| drive.state(id).controllers.direction);
    // beside the joint of the two, on the ground
    let step_out = |drive: &mut Drive| {
        let vehicle = drive.simulation.vehicles().vehicle(first).expect("there");
        let place = vehicle.end(End::Rear) + vehicle.state.frame.left * 2.2;
        drive
            .simulation
            .place_person(walker_of(me), Frame::World, place, 0.0);
    };
    let take = Action::TakeCab {
        vehicle: first,
        cab: 1,
    };
    let sit_down = |drive: &mut Drive| {
        assert!(drive.simulation.seat_person(walker_of(me), first, 1));
        drive.simulation.step();
        assert_eq!(drive.simulation.act(me, &take), Ok(()));
    };
    let leave = Action::LeaveCab(Leaving::Braked);
    let joint = (first, End::Rear);
    assert_eq!(drive.simulation.act(me, &leave), Ok(()));
    step_out(&mut drive);
    let part = Action::Disconnect {
        vehicle: joint.0,
        end: joint.1,
        what: Couplings::CONTROL,
    };
    assert_eq!(drive.simulation.act(me, &part), Ok(()));
    sit_down(&mut drive);
    let before = ways(&drive)[1];
    drive.click(Command::ReverserForward);
    assert_ne!(before, 1);
    assert_eq!(ways(&drive), [1, before]);
    // a cab the computer has is active already: nothing is sent along the train as somebody sits down there
    let hand_over = Action::LeaveCab(Leaving::ToComputer);
    assert_eq!(drive.simulation.act(me, &hand_over), Ok(()));
    step_out(&mut drive);
    let couple = Action::Couple {
        vehicle: joint.0,
        end: joint.1,
    };
    assert_ne!(ways(&drive)[0], ways(&drive)[1]);
    // the main hose first, then the cable
    for _ in 0..2 {
        assert_eq!(drive.simulation.act(me, &couple), Ok(()));
    }
    let cable = drive
        .simulation
        .vehicles()
        .joined(first, End::Rear, Couplings::CONTROL);
    assert!(cable.is_some());
    let ahead = ways(&drive)[0];
    assert_eq!(
        ahead,
        ways(&drive)[1],
        "the driver brings them in line as the cable is joined"
    );
    sit_down(&mut drive);
    assert_eq!(ways(&drive), [ahead, ahead]);
}

#[test]
fn who_looks_on_goes_with_the_computer_to_the_other_end() {
    let mut drive = Drive::new("turning");
    let (first, second) = (drive.first, drive.second);
    drive.click(Command::AiDriverEnable);
    // it has to be ready, and to know which way it goes, before it can go the other one
    drive.run_until("it prepares the engine", |simulation| {
        let orders = &simulation.driver(first).expect("it").assignment;
        orders.direction != 0 && orders.list.current() == Orders::SHUNT
    });
    assert_eq!(drive.follow(), []);
    drive.order("Change_direction", [0.0, 0.0]);
    drive.run_until("it goes to the other locomotive", |simulation| {
        simulation.driver(first).is_none()
    });
    drive.simulation.step();
    assert!(!drive.simulation.driver(second).expect("it").person);
    let (vehicle, cab) = drive.place().expect("I have the desk still");
    assert_eq!(vehicle, second);
    let occupied = drive.state(second).cab.occupied;
    assert_eq!((occupied, cab), (-1, 2));
    assert_eq!(drive.follow().last(), Some(&(second, 2)));
    // and has the train from there
    drive.click(Command::AiDriverDisable);
    assert!(drive.simulation.driver(second).expect("me").person);
}

#[test]
fn the_debug_keys_move_the_train_along() {
    let mut drive = Drive::new("along");
    let place = |drive: &Drive| {
        let vehicles = drive.simulation.vehicles();
        [drive.first, drive.second].map(|id| vehicles.vehicle(id).expect("there").state.frame.position.z)
    };
    let before = place(&drive);
    drive.click(Command::VehicleMoveForwards);
    let after = place(&drive);
    for at in 0..2 {
        assert!(
            (after[at] - before[at] - 100.0).abs() < 0.5,
            "{before:?} {after:?}"
        );
    }
    drive.click(Command::VehicleMoveBackwards);
    assert!((place(&drive)[0] - before[0]).abs() < 0.5);
}
