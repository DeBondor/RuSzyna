// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_weatherphysics.cpp, tests/unit/test_wheelslip.cpp, tests/unit/test_physics_lod.cpp, tests/unit/test_queries.cpp, tests/unit/test_equipment_faults.cpp
//! The body on its wheels: resistance, weather, adhesion, slip, sand, brakes at the wheels, rest and the kinematic trains.

use rsz_core::VehicleId;
use rsz_physics::body::damage::{Condition, condition};
use rsz_physics::body::{adhesion, braking, resistance, sand};
use rsz_physics::rig::{Rig, wagon};
use rsz_physics::types::{Damage, Scope, WakeCause};
use rsz_physics::{
    Detail, Event, FrameTime, Placement, Settings, VehicleCommand, VehicleDefinition, Weather,
};
use rsz_vehicle_def::fiz::{AcceptedLoad, BrakeSystem, Couplings};

fn weather_on() -> Settings {
    let mut settings = Settings::default();
    settings.weather.enabled = true;
    settings
}

fn velocity(rig: &Rig, id: VehicleId) -> f64 {
    rig.state(id).body.velocity
}

#[test]
fn the_resistance_is_worked_out_from_the_mass_and_the_shape() {
    let mut rig = Rig::new();
    let id = rig.wagon("wagon");
    rig.step(FrameTime::of_steps(1));
    let mass = &rig.state(id).body.mass;
    // 20 t and 1.2 t of the rotating masses; 2.5 permil standing, 2.0 moving
    let weight = 21_200.0 * 9.81;
    assert_eq!(mass.weight, weight);
    assert!((mass.friction_standing - weight * 0.0025).abs() < 1e-9);
    assert!((mass.friction_moving - weight * 0.002).abs() < 1e-9);
    // 0.8 of 2.9 m x 4 m
    assert!((mass.drag - 9.28).abs() < 1e-12);
    assert!((mass.friction_square - (9.28 + weight * 0.015 / 10_000.0)).abs() < 1e-12);

    // in a curve the flanges rub: 500 gauges over the radius, permil
    rig.shape.radius = -300.0;
    // the constants of a frame come from the track as the frame before left it
    rig.step(FrameTime::of_steps(2));
    rig.step(FrameTime::of_steps(1));
    let curved = rig.state(id).body.mass.friction_moving;
    let expected =
        weight * (2.0 + 500.0 * rig.fleet.vehicle(id).unwrap().definition().gauge() / 300.0) * 0.001;
    assert!((curved - expected).abs() < 1e-9, "{curved} against {expected}");

    // a hot bearing and a vehicle ahead, which takes the air away
    let mut rig = Rig::new();
    let first = rig.wagon("first");
    let second = rig.wagon("second");
    rig.join_all(Couplings::COUPLER);
    rig.push(10.0);
    rig.vehicle_mut(second).state.body.damage.insert(Damage::BEARING);
    rig.step(FrameTime::of_steps(1));
    let of = |id: VehicleId| rig.state(id).body.mass.clone();
    assert!((of(first).drag - 9.28).abs() < 1e-12 && (of(second).drag - 0.15 * 9.28).abs() < 1e-12);
    assert!((of(second).friction_moving - weight * 0.0025).abs() < 1e-9);
}

#[test]
fn the_load_weighs_by_its_kind() {
    let mut fiz = wagon();
    fiz.load.accepted = ["coal", "cars"]
        .map(|name| AcceptedLoad {
            name: name.to_owned(),
            min_offset: 0.0,
        })
        .to_vec();
    fiz.load.max = 60.0;
    let with = |quantity: &str, load: &str, amount: f32, settings: &Settings| {
        let mut fiz = fiz.clone();
        quantity.clone_into(&mut fiz.load.quantity);
        let definition = VehicleDefinition::new("wagon", fiz).unwrap();
        let placement = Placement {
            load: load.to_owned(),
            amount,
            ..Placement::default()
        };
        let mut rig = Rig::with(settings.clone(), 1);
        let id = rig.add("wagon", definition, &placement, 0.0, false);
        rig.state(id).body.mass.total
    };
    let mut settings = Settings::default();
    settings.load_weights.insert("cars".to_owned(), 1500.0);
    assert_eq!(with("tonns", "coal", 40.0, &settings), 61_200.0);
    assert_eq!(with("pieces", "cars", 10.0, &settings), 36_200.0);
    // a piece of what nobody weighed is a tonne
    assert_eq!(with("pieces", "coal", 10.0, &settings), 31_200.0);
}

#[test]
fn the_weather_pushes_only_when_it_isnt_calm() {
    let mut rig = Rig::with(weather_on(), 1);
    let id = rig.wagon("wagon");
    rig.push(20.0);
    rig.step(FrameTime::of_steps(1));
    let settings = weather_on();
    let force = |weather: Weather| {
        let mut state = rig.state(id).clone();
        state.body.weather = weather;
        resistance::weather_drag_force(&state, &settings)
    };
    assert_eq!(force(Weather::default()), 0.0);
    // a wind from ahead, and the dense air of a frost, hold it back; a wind from behind pushes
    assert!(
        force(Weather {
            wind_along: -10.0,
            ..Weather::default()
        }) < 0.0
    );
    assert!(
        force(Weather {
            air_density: 1.1,
            ..Weather::default()
        }) < 0.0
    );
    assert!(
        force(Weather {
            wind_along: 10.0,
            ..Weather::default()
        }) > 0.0
    );
}

/// A wagon braked by hand from 60 km/h in a weather: its speed after a while and what became of its brakes.
fn braked_in(settings: Settings, weather: Weather) -> (f64, f64, f64) {
    let mut rig = Rig::with(settings, 1);
    let id = rig.add_with("wagon", |fiz| fiz.brakes.max_force = 5.0);
    rig.weather = weather;
    rig.push(60.0 / 3.6);
    rig.run(30.0);
    let factor = rig.state(id).air.brakes.distributor.base().weather_factor;
    let wet = rig.state(id).body.brake_weather;
    rig.fleet
        .command(id, VehicleCommand::IncManualBrakeLevel { speed: 10 })
        .unwrap();
    rig.run(5.0);
    (velocity(&rig, id), factor, wet.water + wet.ice)
}

#[test]
fn without_the_weather_model_a_foul_day_changes_nothing() {
    let foul = Weather {
        rain: 0.8,
        snow: 0.4,
        temperature: -4.0,
        wind_along: -15.0,
        wind_across: 10.0,
        air_density: 1.08,
    };
    let calm = braked_in(Settings::default(), Weather::default());
    assert_eq!(braked_in(Settings::default(), foul), calm);
    assert_eq!((calm.1, calm.2), (1.0, 0.0));
    assert!(calm.0 > 0.0 && calm.0 < 60.0 / 3.6);
    let weathered = braked_in(weather_on(), foul);
    assert!(
        weathered.2 > 0.0 && weathered.1 < 1.0 && weathered.0 < calm.0,
        "{weathered:?}"
    );
}

#[test]
fn the_sand_gives_a_quarter_more_or_a_share_of_the_dry_rail() {
    let mut rig = Rig::new();
    let id = rig.wagon("wagon");
    let strew = |rig: &mut Rig| {
        rig.fleet
            .with_turn(id, |turn| sand::sandbox(turn, true, Scope::Local))
            .unwrap()
    };
    // no sand in the box, no direction, both
    rig.vehicle_mut(id).state.body.sand.amount = 0.0;
    assert!(!strew(&mut rig));
    rig.vehicle_mut(id).state.body.sand.amount = 100.0;
    assert!(!strew(&mut rig));
    rig.vehicle_mut(id).state.controllers.direction = 1;
    assert!(strew(&mut rig) && !strew(&mut rig));
    let vehicle = rig.vehicle_mut(id);
    vehicle.state.body.track.friction_dry = 0.15;
    let slippery = 0.03;
    let taken =
        |settings: &Settings| adhesion::adhesive(vehicle.definition(), &vehicle.state, settings, slippery);
    // at a stand, no slip: the adhesion is twice the friction, the sand adds a quarter to it
    assert!((taken(&Settings::default()) - slippery * 2.0 * 1.25).abs() < 1e-12);
    // with the weather, the sand gives back a share of the dry rail
    let on = weather_on();
    let expected = 0.15 * f64::from(on.weather.sand) * 2.0;
    assert!((taken(&on) - expected).abs() < 1e-9);

    // the switch of the driver and the one of the vehicle: off once neither strews
    let command = |rig: &mut Rig, command| rig.fleet.command(id, command);
    let manual = |on| VehicleCommand::SandboxManual {
        on,
        scope: Scope::Local,
    };
    assert_eq!(command(&mut rig, manual(true)), Ok(true));
    let by_itself = |rig: &mut Rig, on| {
        rig.fleet
            .with_turn(id, |turn| sand::sandbox_auto(turn, on, Scope::Local))
            .unwrap()
    };
    assert_eq!(
        command(&mut rig, VehicleCommand::SandboxAutoAllow { on: false }),
        Ok(true)
    );
    assert!(!by_itself(&mut rig, true));
    assert_eq!(
        command(&mut rig, VehicleCommand::SandboxAutoAllow { on: true }),
        Ok(true)
    );
    assert!(by_itself(&mut rig, true));
    assert_eq!(command(&mut rig, manual(false)), Ok(true));
    assert!(rig.state(id).body.sand.dosing);
    assert!(by_itself(&mut rig, false) && !rig.state(id).body.sand.dosing);
}

/// Brakes a wagon by hand from 40 km/h to a stop and leaves it on a slope. Whether it skidded, the speed it has there, the
/// flats and whether it slips.
fn stopped_on(friction: f64) -> (bool, f64, f64, bool) {
    let mut rig = Rig::new();
    let id = rig.add_with("wagon", |fiz| fiz.brakes.max_force = 9.0);
    rig.track.friction = friction;
    rig.push(40.0 / 3.6);
    rig.fleet
        .command(id, VehicleCommand::IncManualBrakeLevel { speed: 20 })
        .unwrap();
    let mut skidded = false;
    for _ in 0..60_000 {
        rig.step(FrameTime::of_steps(1));
        skidded |= rig.state(id).body.wheels.slipping;
        if velocity(&rig, id).abs() < 0.1 / 3.6 {
            break;
        }
    }
    // held only by the brakes: the sliding adhesion is too low for the slope
    rig.track.friction = 0.02;
    rig.shape.slope = 0.08;
    rig.run(30.0);
    let wheels = &rig.state(id).body.wheels;
    (skidded, velocity(&rig, id), wheels.flat, wheels.slipping)
}

#[test]
fn a_wagon_which_stopped_in_a_skid_holds_like_any_other() {
    assert_eq!(stopped_on(0.25), (false, 0.0, 0.0, false));
    let (skidded, speed, flat, slipping) = stopped_on(0.02);
    assert!(skidded && flat > 0.0 && !slipping, "{flat} mm");
    assert_eq!(speed, 0.0);
}

#[test]
fn each_wheelset_has_its_own_adhesion_with_the_law_of_polach() {
    let run = |friction: f64| {
        let mut rig = Rig::new();
        let id = rig.add_with("wagon", |fiz| {
            fiz.brakes.max_force = 9.0;
            fiz.wheels.polach.enabled = true;
        });
        rig.track.friction = friction;
        rig.push(15.0);
        rig.fleet
            .command(id, VehicleCommand::IncManualBrakeLevel { speed: 20 })
            .unwrap();
        rig.run(10.0);
        (velocity(&rig, id), rig.state(id).body.wheels.slipping)
    };
    let (good, slippery) = (run(0.3), run(0.03));
    assert!(!good.1 && slippery.1, "{good:?} {slippery:?}");
    assert!(good.0 < slippery.0 && slippery.0 < 15.0, "{good:?} {slippery:?}");
}

#[test]
fn the_force_of_the_brakes_comes_from_the_cylinders() {
    let mut rig = Rig::new();
    let id = rig.add_with("wagon", |fiz| {
        fiz.brakes.system = BrakeSystem::Pneumatic;
        fiz.brakes.blocks_per_axle = 2;
        fiz.brakes.cylinders.count = 1;
        fiz.brakes.cylinders.rigging_efficiency = 1.0;
        fiz.brakes.cylinders.spring_force = 1.0;
        fiz.brakes.cylinders.slack_adjuster_force = 0.0;
        fiz.brakes.pressure_to_force = 10.0;
        fiz.brakes.hand_brake = false;
    });
    let vehicle = rig.vehicle_mut(id);
    vehicle.state.air.brakes.lever_ratio = 8.0;
    vehicle.state.air.brakes.cylinder_pressure = 3.0;
    let definition = vehicle.definition().clone();
    // (3 bar x 10 kN - 1 kN) x 8 on eight shoes
    let shoe = 29.0;
    let friction = vehicle
        .state
        .air
        .brakes
        .distributor
        .base()
        .friction_coefficient(0.0, shoe);
    let force = braking::brake_force(&definition, &mut vehicle.state);
    assert!((force - friction * shoe * 8.0 * 1000.0).abs() < 1e-6, "{force}");
    assert!((force - braking::force_at_pressure(&definition, &vehicle.state, 3.0, 0.0)).abs() < 1e-6);
    // an empty cylinder has only its spring, which doesn't push the train
    vehicle.state.air.brakes.cylinder_pressure = 0.0;
    vehicle.state.body.forces.shoes = 0.0;
    assert_eq!(braking::brake_force(&definition, &mut vehicle.state), 0.0);
}

#[test]
fn a_resting_vehicle_wakes_when_something_comes() {
    // without this setting a standing vehicle never rests: the resistance gives it an acceleration it doesn't move by, as in
    // the original
    let mut rig = Rig::with(
        Settings {
            rest_when_held: true,
            ..Settings::default()
        },
        1,
    );
    let first = rig.wagon("first");
    let id = rig.add_with("second", |fiz| fiz.brakes.max_force = 5.0);
    rig.join_all(Couplings::COUPLER);
    rig.run(4.0);
    assert!(rig.state(id).body.awake);
    rig.run(2.0);
    assert!(!rig.state(id).body.awake && !rig.state(first).body.awake);
    rig.fleet.take_events();
    // the hand brake wakes it for a while
    rig.fleet
        .command(id, VehicleCommand::IncManualBrakeLevel { speed: 3 })
        .unwrap();
    rig.run(0.02);
    assert!(rig.state(id).body.awake);
    rig.run(6.0);
    assert!(!rig.state(id).body.awake);
    rig.fleet.take_events();
    // and one which moves next to it
    rig.vehicle_mut(first).state.body.velocity = 0.5;
    rig.run(0.05);
    assert!(rig.state(id).body.awake && rig.state(first).body.awake);
    let woken = |event: &Event| matches!(event, Event::Woke(cause) if *cause != WakeCause::Other);
    let events = rig.fleet.take_events();
    assert!(
        events
            .iter()
            .any(|event| event.vehicle == id && woken(&event.event)),
        "{events:?}"
    );
}

#[test]
fn a_kinematic_step_goes_by_the_speed_alone() {
    let mut rig = Rig::new();
    let id = rig.wagon("wagon");
    rig.fleet.set_detail(id, Detail::Kinematic);
    rig.fleet.set_consist_motion(id, -10.0, 0.0);
    let state = rig.state(id);
    assert_eq!(state.body.speed, 36.0);
    assert!(state.body.wheels.revolutions * state.body.velocity > 0.0);
    // the step passes the speed limit of the track under it to the driver, as the full step does
    for limit in [50.0, 90.0] {
        rig.track.max_speed = limit;
        rig.look_around();
        assert_eq!(rig.fleet.move_kinematically(id, 2.0), Some(-20.0));
        assert_eq!(rig.state(id).body.track.max_speed, limit);
    }
    assert!((rig.state(id).body.distance - 0.04).abs() < 1e-12);
    rig.fleet.set_consist_motion(id, 0.0, 0.0);
    assert_eq!(rig.fleet.move_kinematically(id, 1.0), Some(0.0));
}

#[test]
fn a_locomotive_and_a_wagon_read_some_of_the_damage_differently() {
    let mut rig = Rig::new();
    let wagon = rig.wagon("wagon");
    let locomotive = rig.add_with("locomotive", |fiz| fiz.body.power = 2000.0);
    use Condition as C;
    for (damage, of_engine, of_wagon) in [
        (Damage::NONE, C::Good, C::Good),
        (Damage::THIN_WHEEL, C::ThinWheel, C::LoadShifted),
        (Damage::WHEEL_WEAR, C::WheelWear, C::WheelWear),
        (Damage::BEARING, C::BearingDamaged, C::BearingDamaged),
        (Damage::COUPLING, C::CouplerBroken, C::CouplerBroken),
        (Damage::FANS, C::VentilatorDamaged, C::LoadDamaged),
        (Damage::ENGINE, C::EngineDamaged, C::LoadDestroyed),
        (Damage::AXLE, C::AxleBroken, C::AxleBroken),
        (Damage::DERAILED, C::Derailed, C::Derailed),
        // the last one of the list wins
        (Damage::BEARING.with(Damage::AXLE), C::AxleBroken, C::AxleBroken),
        (Damage(255), C::Wrecked, C::Wrecked),
    ] {
        for (id, expected) in [(locomotive, of_engine), (wagon, of_wagon)] {
            let vehicle = rig.vehicle_mut(id);
            vehicle.state.body.damage = damage;
            assert_eq!(
                condition(vehicle.definition(), &vehicle.state),
                expected,
                "{damage:?}"
            );
        }
    }
    // flat wheels count as worn ones
    let vehicle = rig.vehicle_mut(wagon);
    vehicle.state.body.damage = Damage::NONE;
    vehicle.state.body.wheels.flat = 6.0;
    assert_eq!(condition(vehicle.definition(), &vehicle.state), C::WheelWear);
}
