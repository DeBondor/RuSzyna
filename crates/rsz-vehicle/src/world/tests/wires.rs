// SPDX-License-Identifier: MPL-2.0
//! Pantographs under wires.

use std::sync::Arc;

use rsz_core::ByEnd;
use rsz_scenery::{Item, Name, Node, PowerSource, Traction};
use rsz_vehicle_def::VehicleDef;
use rsz_vehicle_def::fiz::{CurrentCollector, PantographKind, SourceDetails, SourceKind};
use rsz_vehicle_def::mmd::PantographFactors;

use super::*;
use crate::num::near_eps;

/// How high the wire is over the rails \[m\].
const WIRE: f64 = 5.6;

/// A line of 400 m with a wire over its first 200 m, zigzagging by 20 cm.
fn electrified(settings: Settings) -> Scene {
    under_wires(settings, [WIRE; 4])
}

/// The same with a height for each span of 50 m.
fn under_wires(settings: Settings, heights: [f64; 4]) -> Scene {
    let mut layout = Layout::default();
    layout.plain("line", at(0.0, 0.0), at(0.0, 400.0));
    layout.item(Item::PowerSource(PowerSource {
        node: Node {
            name: Some(Name::from("supply")),
            ..Node::default()
        },
        nominal_voltage: 3000.0,
        internal_resistance: 0.2,
        max_current: 5000.0,
        ..PowerSource::default()
    }));
    for (span, height) in heights.into_iter().enumerate() {
        let point = |x: f64, z: f64| DVec3::new(x, height, z);
        let (start, side) = (50.0 * span as f64, if span % 2 == 0 { 0.2 } else { -0.2 });
        layout.item(Item::Traction(Box::new(Traction {
            node: Node::default(),
            supply: Name::from("supply"),
            nominal_voltage: 3000.0,
            max_current: 1000.0,
            resistivity: 0.01,
            contact: [point(side, start), point(-side, start + 50.0)],
            messenger: [
                point(side, start) + DVec3::Y,
                point(-side, start + 50.0) + DVec3::Y,
            ],
            sections: 4,
            wires: 2,
            ..Traction::default()
        })));
    }
    // nobody sits in the engines of these tests: held by its brakes one would fall asleep, and its pantographs with it
    let physics = rsz_physics::Settings {
        rest_when_held: false,
        ..rsz_physics::Settings::default()
    };
    Scene::with(&layout, physics, settings)
}

/// A wagon with two pantographs of a common kind, 5 m off its middle, 4 m high.
fn electric() -> Arc<Stock> {
    let mut fiz = stock().definition.fiz.clone();
    fiz.power.engine.kind = SourceKind::CurrentCollector;
    fiz.power.engine.max_voltage = 3600.0;
    fiz.power.engine.details = SourceDetails::CurrentCollector(CurrentCollector {
        count: 2,
        min_voltage: 2000.0,
        max_voltage: 3600.0,
        layout: 3,
        contact_width: 1.27,
        max_pressure: 5.0,
        kind: PantographKind::Akp4e,
        ..CurrentCollector::default()
    });
    fiz.power.battery_voltage = 110.0;
    let mut mmd = rsz_vehicle_def::mmd::Mmd::default();
    mmd.models.animations.pantographs = 2;
    mmd.models.pantographs.lower_arms[0] = Some("arm".into());
    mmd.models.pantographs.factors = Some(PantographFactors {
        places: [5.0, -5.0],
        shoe_heights: [0.07; 2],
    });
    let definition = VehicleDef {
        folder: "test/".into(),
        type_name: "electric".into(),
        fiz,
        mmd,
    };
    Stock::new(definition, None).expect("it can be built")
}

/// Raises the pantographs by their switches: they have their air and their battery.
fn raise(scene: &mut Scene, id: VehicleId, up: [bool; 2]) {
    let electrics = &mut scene
        .world
        .fleet_mut()
        .vehicle_mut(id)
        .expect("there")
        .state
        .electrics;
    electrics.low_voltage.battery_on = true;
    let air = &mut electrics.pantograph_air;
    // a vehicle without any power doesn't reckon the pressure of the volume itself
    (air.volume, air.pressure) = (0.6, 5.0);
    (air.connected_to_main, air.valve.enabled) = (false, true);
    for (pantograph, up) in electrics.pantographs.0.iter_mut().zip(up) {
        (pantograph.valve.enabled, pantograph.valve.disabled) = (up, !up);
    }
}

fn run_raised(scene: &mut Scene, id: VehicleId, up: [bool; 2], time: f64) -> Report {
    let mut all = Report::default();
    for _ in 0..(time / 0.02) as usize {
        raise(scene, id, up);
        all.signs.append(&mut scene.frame().signs);
    }
    all
}

fn voltage(scene: &Scene, id: VehicleId) -> ByEnd<f64> {
    scene
        .world
        .vehicle(id)
        .expect("there")
        .state
        .input
        .pantograph_voltage
}

#[test]
fn raised_pantographs_touch_the_wire_and_take_its_voltage() {
    let mut scene = electrified(Settings::default());
    let id = scene.put_with("engine", "line", 60.0, |placing| placing.stock = electric());
    let report = run_raised(&mut scene, id, [true, true], 10.0);
    for index in 0..2 {
        let head = scene
            .world
            .vehicle(id)
            .expect("there")
            .pantograph_head(index)
            .expect("under the wire");
        assert!(near_eps(head.y, WIRE, 0.01), "{head}");
    }
    let now = voltage(&scene, id);
    assert!(
        (2900.0..3100.0).contains(&now[End::Front]) && (2900.0..3100.0).contains(&now[End::Rear]),
        "{now:?}"
    );
    let ups: Vec<_> = report.signs.iter().map(|(_, sign)| *sign).collect();
    assert_eq!(ups.len(), 2, "{ups:?}");
    assert!(ups.contains(&Sign::PantographUp(0)) && ups.contains(&Sign::PantographUp(1)));

    // the rear one down
    let report = run_raised(&mut scene, id, [true, false], 10.0);
    assert_eq!(report.signs, [(id, Sign::PantographDown(1))]);
    let now = voltage(&scene, id);
    assert!(now[End::Front] > 2900.0 && now[End::Rear] == 0.0, "{now:?}");
    assert!(
        scene
            .world
            .vehicle(id)
            .expect("there")
            .pantograph_head(1)
            .is_none()
    );
}

#[test]
fn a_pantograph_follows_the_wires_as_far_as_they_go() {
    let mut scene = electrified(Settings::default());
    let id = scene.put_with("engine", "line", 60.0, |placing| placing.stock = electric());
    run_raised(&mut scene, id, [true, false], 10.0);
    scene.push(&[id], 20.0);
    run_raised(&mut scene, id, [true, false], 5.0);
    assert!(voltage(&scene, id)[End::Front] > 2900.0);
    // past the last span
    run_raised(&mut scene, id, [true, false], 5.0);
    assert!(scene.place(id).z > 210.0);
    assert_eq!(voltage(&scene, id)[End::Front], 0.0);
    assert!(
        scene
            .world
            .vehicle(id)
            .expect("there")
            .pantograph_head(0)
            .is_none()
    );
}

#[test]
fn without_live_wires_a_raised_pantograph_has_its_voltage_anywhere() {
    let mut scene = electrified(Settings {
        live_wires: false,
        ..Settings::default()
    });
    let id = scene.put_with("engine", "line", 350.0, |placing| placing.stock = electric());
    run_raised(&mut scene, id, [false, true], 10.0);
    let now = voltage(&scene, id);
    assert_eq!((now[End::Front], now[End::Rear]), (0.0, 0.95 * 3600.0));
}

/// Rides under wires of these heights without its forces, is seen again, and has its pantograph at the wire there.
fn ride_far_away(heights: [f64; 4]) {
    let settings = Settings {
        kinematic_radius: 1000.0,
        ..Settings::default()
    };
    let mut scene = under_wires(settings, heights);
    let id = scene.put_with("engine", "line", 60.0, |placing| placing.stock = electric());
    run_raised(&mut scene, id, [true, false], 10.0);
    // the one who raised it goes far away
    scene.observers = vec![at(0.0, 90_000.0)];
    let plan = Plan {
        velocity: 30.0,
        next_velocity: 30.0,
        next_distance: 9e3,
        ..Plan::default()
    };
    scene.world.set_crew(
        id,
        Some(Crew {
            primary: true,
            direction: 1,
            plan: Some(plan),
            ..Crew::default()
        }),
    );
    scene.push(&[id], 30.0 / 3.6);
    run_raised(&mut scene, id, [true, false], 6.0);
    assert!(scene.world.vehicle(id).expect("there").state.kinematics.active);
    // the strip is where the wire was as nobody saw it any more
    scene.world.resume_pantographs(id);
    let strip = |scene: &Scene| scene.world.vehicle(id).expect("there").state.moves.pantographs[0].height;
    assert!(
        near_eps(strip(&scene), WIRE - 4.0 + 0.094, 0.2),
        "{}",
        strip(&scene)
    );
    // still under the wires, seen again
    scene.observers.clear();
    scene.observers.push(scene.place(id));
    let mut found = false;
    for _ in 0..PERIOD_AND_A_FEW {
        raise(&mut scene, id, [true, false]);
        scene.frame();
        if !scene.world.vehicle(id).expect("there").state.kinematics.active {
            found = true;
            break;
        }
    }
    assert!(found);
    raise(&mut scene, id, [true, false]);
    scene.frame();
    let vehicle = scene.world.vehicle(id).expect("there");
    assert!(
        !vehicle.state.moves.pantographs[0].is_broken(),
        "nothing tore it off"
    );
    let head = vehicle.pantograph_head(0).expect("under the wire");
    assert!(
        near_eps(head.y, heights[2], 0.02) && vehicle.state.moves.pantographs[0].at_wire(),
        "{head}"
    );
}

#[test]
fn after_a_ride_without_its_forces_the_pantograph_is_at_the_wire_at_once() {
    ride_far_away([WIRE; 4]);
}

#[test]
fn a_lower_wire_doesnt_tear_it_off_after_a_ride_without_its_forces() {
    ride_far_away([WIRE, WIRE, WIRE - 0.5, WIRE - 0.5]);
}

/// An engine at 30 km/h under the wires with its pantograph up, far from everybody.
fn far_engine() -> (Scene, VehicleId) {
    let settings = Settings {
        kinematic_radius: 1000.0,
        ..Settings::default()
    };
    let mut scene = under_wires(settings, [WIRE; 4]);
    let id = scene.put_with("engine", "line", 60.0, |placing| placing.stock = electric());
    run_raised(&mut scene, id, [true, false], 10.0);
    // the one who raised it goes far away
    scene.observers = vec![at(0.0, 90_000.0)];
    let plan = Plan {
        velocity: 30.0,
        next_velocity: 30.0,
        next_distance: 9e3,
        ..Plan::default()
    };
    let crew = Crew {
        primary: true,
        direction: 1,
        plan: Some(plan),
        ..Crew::default()
    };
    scene.world.set_crew(id, Some(crew));
    scene.push(&[id], 30.0 / 3.6);
    run_raised(&mut scene, id, [true, false], 2.0);
    (scene, id)
}

fn goes_without_forces(scene: &Scene, id: VehicleId) -> bool {
    scene.world.vehicle(id).expect("there").state.kinematics.active
}

#[test]
fn a_train_goes_by_its_forces_once_it_has_had_no_voltage_for_ten_seconds() {
    let (mut scene, id) = far_engine();
    assert!(goes_without_forces(&scene, id));
    // the front pantograph, 5 m before the middle, leaves the last span
    while scene.place(id).z < 195.0 {
        run_raised(&mut scene, id, [true, false], 0.1);
        assert!(goes_without_forces(&scene, id));
    }
    // a section so short is passed without the forces
    run_raised(&mut scene, id, [true, false], 7.0);
    assert!(goes_without_forces(&scene, id));
    // the wires are looked at once in a second or two, and the train is decided for as often
    run_raised(&mut scene, id, [true, false], 7.0);
    assert!(!goes_without_forces(&scene, id));
    // and it doesn't go so again while it has none
    run_raised(&mut scene, id, [true, false], 1.0);
    assert!(!goes_without_forces(&scene, id));
}

#[test]
fn a_running_train_without_an_engine_goes_by_its_forces() {
    let (mut scene, id) = far_engine();
    assert!(goes_without_forces(&scene, id));
    scene.world.set_engine_running(id, false);
    run_raised(&mut scene, id, [true, false], 1.0);
    assert!(!goes_without_forces(&scene, id));
    scene.world.set_engine_running(id, true);
    run_raised(&mut scene, id, [true, false], 1.0);
    assert!(goes_without_forces(&scene, id));
}

/// In so many frames every train is decided for at least once.
const PERIOD_AND_A_FEW: u32 = 15;

#[test]
fn a_wire_which_comes_in_low_breaks_the_pantograph_and_a_repair_folds_it() {
    let mut scene = electrified(Settings::default());
    let id = scene.put_with("engine", "line", 60.0, |placing| placing.stock = electric());
    run_raised(&mut scene, id, [true, false], 10.0);
    let arms = &mut scene
        .world
        .vehicle_mut(id)
        .expect("there")
        .state
        .moves
        .pantographs[0];
    arms.break_down();
    run_raised(&mut scene, id, [true, false], 1.0);
    assert_eq!(voltage(&scene, id)[End::Front], 0.0);

    // the machine of another player sees it so, and that it was repaired
    let mut elsewhere = electrified(Settings::default());
    let shown = elsewhere.put_with("engine", "line", 60.0, |placing| placing.stock = electric());
    elsewhere.world.set_replica(shown, true);
    let is_broken = |scene: &Scene, id| {
        let vehicle = scene.world.vehicle(id).expect("there");
        vehicle
            .state
            .moves
            .pantographs
            .iter()
            .map(|arms| arms.is_broken())
            .collect::<Vec<_>>()
    };
    assert!(elsewhere.world.show_switched(shown, &scene.world.switched(id)));
    assert_eq!(is_broken(&elsewhere, shown), [true, false]);

    assert!(scene.world.repair_train(id));
    assert!(elsewhere.world.show_switched(shown, &scene.world.switched(id)));
    assert_eq!(is_broken(&elsewhere, shown), [false, false]);
    run_raised(&mut scene, id, [true, false], 10.0);
    assert!(voltage(&scene, id)[End::Front] > 2900.0);
    assert!(!scene.world.repair_train(VehicleId(40)));
}
