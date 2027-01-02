// SPDX-License-Identifier: MPL-2.0
//! A bus stops in the bay beside a road, opens its doors, and goes on when its time is over; the cars go by it. All of it made up.

use std::path::Path;
use std::sync::Arc;

use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{FRAME, Rules, Saved, Simulation};
use rsz_text::Severity;
use rsz_vfs::{Layer, LayerSource, Vfs};

/// A road of 1 km to the north with a bay beside it, the place for the buses from 298 to 318 m, and two vehicles on it.
const SCENERY: &str = "time 10:00 6:00 19:30 endtime
node -1 0 a road 0 0 0 0 0 0 0 0 0 0 0 0 200 0 0 velocity 50 endroad
node -1 0 b road 0 0 200 0 0 0 0 0 0 0 0 0 400 0 0 velocity 50 busbay right:108:24:20:12:3:2.5:none endroad
node -1 0 c road 0 0 400 0 0 0 0 0 0 0 0 0 1000 0 0 velocity 50 endroad
FirstInit
trainset none a:f1 100 40
node -1 0 first dynamic road none KIND 0 headdriver 0 0 enddynamic
endtrainset
trainset none a:f1 20 40
node -1 0 second dynamic road none car 0 headdriver 0 0 enddynamic
endtrainset
";

const CAR: &str = include_str!("fixtures/road/dynamic/testowo/auto.fiz");

fn begun(first: &str) -> (Arc<Content>, Simulation) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("bus-bay-{first}"));
    // of an earlier run
    let _ = std::fs::remove_dir_all(&root);
    let (vehicles, scenery) = (root.join("dynamic/road"), root.join("scenery"));
    for folder in [&vehicles, &scenery] {
        std::fs::create_dir_all(folder).expect("a folder for tests");
    }
    let bus = format!(
        "{}\nLoad: LoadAccepted=Passengers MaxLoad=60 LoadQ=tonns LoadSpeed=3 UnLoadSpeed=3\n\
         Doors: OpenCtrl=DriverCtrl CloseCtrl=DriverCtrl DoorOpenMethod=Shift DoorMaxShiftL=1 DoorMaxShiftR=1 \
         OpenSpeed=1 CloseSpeed=1\n",
        CAR.replace("L=4.2", "L=10").replace("Bd=2.6", "Bd=5.5")
    );
    for (name, text) in [("bus", bus.as_str()), ("car", CAR)] {
        std::fs::write(vehicles.join(format!("{name}.fiz")), text).expect("written");
        std::fs::write(vehicles.join(format!("{name}.mmd")), "models: none\nendmodels\n").expect("written");
    }
    std::fs::write(scenery.join("bay.scn"), SCENERY.replace("KIND", first)).expect("written");
    let layer = Layer::scan(LayerSource::installation(root)).expect("it was just written");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
    let wish = Wish {
        scenery: "bay.scn".into(),
        seed: 7,
        ground: GroundDetail::None,
        vehicle_models: false,
        ..Wish::default()
    };
    let content = Content::load(files, &wish, &Watch::new()).expect("it can be read");
    let faults = content.report.faults.iter();
    let errors: Vec<_> = faults
        .filter(|fault| fault.severity == Severity::Error)
        .map(ToString::to_string)
        .collect();
    assert_eq!(errors, [] as [String; 0]);
    let mut simulation = Simulation::new(&content, Rules::default());
    simulation.enter_alone("Somebody", DVec3::new(-20.0, 1.2, 300.0), 0.0);
    (content, simulation)
}

/// What a vehicle does at a moment: its place, its speed \[km/h\], and whether doors of it are open, to the left and to the right.
fn seen(simulation: &Simulation, name: &str) -> (DVec3, f64, [bool; 2]) {
    let id: VehicleId = simulation.vehicles().find(name).expect("it is there");
    let vehicle = simulation.vehicles().vehicle(id).expect("it is there");
    let body = simulation.vehicles().fleet().vehicle(id).expect("it is there");
    let doors = [rsz_physics::types::Side::Left, rsz_physics::types::Side::Right]
        .map(|side| body.state.doors.sides[side].position > 0.5);
    (vehicle.state.frame.position, body.state.body.speed, doors)
}

/// Seconds until something is so, at most so many.
fn until(simulation: &mut Simulation, most: f64, what: &dyn Fn(&Simulation) -> bool) -> f64 {
    let mut steps = 0;
    while !what(simulation) {
        simulation.step();
        steps += 1;
        assert!(
            f64::from(steps) * FRAME < most,
            "{:?} {:?}",
            seen(simulation, "first"),
            seen(simulation, "second")
        );
    }
    f64::from(steps) * FRAME
}

#[test]
fn a_bus_stops_in_the_bay_and_goes_on() {
    let (content, mut simulation) = begun("bus");
    let stands =
        |simulation: &Simulation| seen(simulation, "first").1 < 0.1 && seen(simulation, "first").0.z > 280.0;
    until(&mut simulation, 90.0, &stands);
    let (place, _, _) = seen(&simulation, "first");
    // its front short of the end of the place, 5 m to the right of the axis
    assert!((place.x + 5.0).abs() < 0.3, "{place}");
    assert!((300.0..317.0).contains(&(place.z + 5.0)), "{place}");
    until(&mut simulation, 10.0, &|simulation| {
        seen(simulation, "first").2 == [false, true]
    });
    // the car behind it goes by
    until(&mut simulation, 40.0, &|simulation| {
        seen(simulation, "second").0.z > 340.0
    });
    assert!((seen(&simulation, "second").0.x + 1.75).abs() < 0.3);
    assert!(stands(&simulation));
    // a drive saved now goes on in the same way
    let bytes = |simulation: &Simulation| {
        let saved = simulation.save().expect("it can be saved");
        saved.to_bytes().expect("it can be written")
    };
    let saved = Saved::from_bytes(&bytes(&simulation)).expect("it can be read");
    let mut later = Simulation::restore(&content, &saved).expect("it is the same scenery");
    let mut passed = until(&mut simulation, 62.0, &|simulation| {
        seen(simulation, "first").2 == [false; 2]
    });
    assert!(stands(&simulation), "the doors close first");
    passed += until(&mut simulation, 40.0, &|simulation| {
        seen(simulation, "first").0.z > 400.0
    });
    let (place, speed, _) = seen(&simulation, "first");
    assert!((place.x + 1.75).abs() < 0.3 && speed > 15.0, "{place} {speed}");
    for _ in 0..(passed / FRAME).round() as u32 {
        later.step();
    }
    assert!(bytes(&simulation) == bytes(&later), "they went apart");
}

#[test]
fn a_car_goes_past_the_bay() {
    let (_, mut simulation) = begun("car");
    until(&mut simulation, 60.0, &|simulation| {
        let (place, speed, _) = seen(simulation, "first");
        assert!(speed > 15.0 && (place.x + 1.75).abs() < 0.3, "{place} {speed}");
        place.z > 400.0
    });
}
