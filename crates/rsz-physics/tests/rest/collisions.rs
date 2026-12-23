// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_collisions.cpp
//! Vehicles running into each other. The curves of the crush, the climbing and the pushing off have their tests with
//! `rsz_dynamics::collision`; here they act on vehicles and trains.

use std::sync::Arc;

use rsz_core::End;
use rsz_dynamics::collision::{
    CRUSH_MARK, DRAW_GEAR_CRUSH, OVERRIDE_CRUSH, PushedEnd, PushedVehicle, buffer_capacity, pushed_ratio,
};
use rsz_dynamics::derailment::{CLIMBING_LIMIT, Outcome, Reason, TrackDamage};
use rsz_physics::collisions::{collision_kind, crush_curve_at, derail, is_road_wreck};
use rsz_physics::couplers::collision_speed;
use rsz_physics::settings::{CollisionModel, CouplerModel, DerailmentModel};
use rsz_physics::types::{CouplingSet as _, Damage, DerailReason, SAFE_COLLISION_SPEED};
use rsz_physics::{FrameTime, Movement, Settings, VehicleCommand, VehicleDefinition};
use rsz_vehicle_def::fiz::Couplings;

use crate::common::{crush, crush_between, is_derailed, load};
use crate::train::{FULL_COUPLING, Text, Train, changed, real};

const KMH: f64 = 1.0 / 3.6;
const APART: Couplings = Couplings(0);

fn with(collisions: CollisionModel) -> Settings {
    Settings {
        collisions,
        ..Settings::default()
    }
}

fn with_couplers(couplers: CouplerModel) -> Settings {
    Settings {
        couplers,
        ..Settings::default()
    }
}

/// The track of the original's tests: no limit of the speed, 0.15 of friction.
fn on_the_line(settings: Settings) -> Train {
    let mut train = Train::with(settings);
    train.rig.track.friction = 0.15;
    train.rig.track.max_speed = -1.0;
    train
}

/// The wagon of the original's tests with another mass \[t\], without the rotating ones.
fn coach(mass: f64) -> Arc<VehicleDefinition> {
    Text::wagon().set("Param.", "M", mass * 1000.0).read()
}

/// A coach with heating of the installation, of the given mass with its load \[t\].
fn heated_coach(mass: f64) -> Option<Arc<VehicleDefinition>> {
    changed("pkp/11xa_v2/93a", &[("Param.", "M", &format!("{}", mass * 1000.0))])
}

/// A coal wagon loaded to 80 t, with the buffers of a category.
fn heavy_wagon(buffers: Option<&str>) -> Option<Arc<VehicleDefinition>> {
    let mut changes = vec![("Param.", "M", "80000")];
    changes.extend(buffers.map(|letter| ("BuffCoupl.", "BufferCategory", letter)));
    changed("pkp/430w_v2/430w", &changes)
}

fn eu07() -> Option<Arc<VehicleDefinition>> {
    real("4e_v1/4e")
}

/// What came of a vehicle which ran into another one.
struct Contact {
    /// Of both ends \[m\].
    crush: f64,
    /// What the crush took \[J\].
    energy: f64,
    /// The energy of the hit past the buffers of EN 15551 \[J\].
    available: f64,
    derailed: bool,
}

/// The second vehicle runs into the rear end of the first one standing, so many metres short of the hit (less than 0: the
/// buffers pressed that far already), unbraked and alone on the track.
fn contact(
    settings: Settings,
    [front, back]: [&Arc<VehicleDefinition>; 2],
    speed: f64,
    gap: f64,
    seconds: f64,
    dt: f64,
) -> Contact {
    let mut train = on_the_line(settings);
    train.dt = dt;
    train.add(front.clone(), 0, APART, 0.0);
    train.add_apart(back.clone(), 0, APART, speed, gap);
    train.run(seconds);
    let energy = |definition: &VehicleDefinition, index, end| {
        crush_curve_at(definition, end).energy(0.0, crush(&train, index, end))
    };
    let capacity = |definition: &VehicleDefinition, end| {
        buffer_capacity(&definition.couplers[end].crush, collision_kind(definition))
    };
    let mass = |index| train.state(index).body.mass.total;
    let reduced = mass(0) * mass(1) / (mass(0) + mass(1));
    let hit = 0.5 * reduced * (speed * KMH).powi(2);
    Contact {
        crush: crush_between(&train, 0),
        energy: energy(front, 0, End::Rear) + energy(back, 1, End::Front),
        available: (hit - capacity(front, End::Rear) - capacity(back, End::Front)).max(0.0),
        derailed: is_derailed(&train, 0) || is_derailed(&train, 1),
    }
}

fn hit(pair: [&Arc<VehicleDefinition>; 2], speed: f64, gap: f64) -> Contact {
    contact(Settings::default(), pair, speed, gap, 5.0, 0.01)
}

#[track_caller]
fn assert_whole(contact: &Contact) {
    assert_eq!(contact.crush, 0.0);
    assert!(!contact.derailed);
}

#[test]
fn a_category_of_the_buffers_comes_from_the_definition() {
    let wagon = Text::wagon().read();
    let capacity = |definition: &VehicleDefinition| {
        buffer_capacity(&definition.couplers[End::Front].crush, collision_kind(definition))
    };
    assert!((capacity(&wagon) - 60.0e3).abs() < 1.0);
    let better = Text::wagon().set("BuffCoupl.", "BufferCategory", "C").read();
    assert!((capacity(&better) - 140.0e3).abs() < 1.0);
}

#[test]
fn coaches_at_8_kmh_do_not_crush_nor_run_into_a_wall() {
    let (light, heavy) = (coach(34.3), coach(39.9));
    for speed in [5.0, 8.0] {
        // from a metre away, and with the buffers pressed all the way already
        for gap in [1.0, -0.25] {
            assert_whole(&hit([&light, &heavy], speed, gap));
        }
    }
    // one derailed as in the original is a wall the coach runs into
    for gap in [1.0, -0.25] {
        let mut train = on_the_line(Settings::default());
        train.add(light.clone(), 0, APART, 0.0);
        train.turn(0, |turn| derail(turn, DerailReason::EndOfTrack));
        assert!(is_derailed(&train, 0));
        train.add_apart(heavy.clone(), 0, APART, 5.0, gap);
        train.run(5.0);
        assert_eq!(crush_between(&train, 0), 0.0);
        assert_eq!(train.state(1).derailment.collision, DerailReason::None);
    }
}

#[test]
fn coaches_put_down_with_their_buffers_pressed_in_do_not_crush() {
    for couplers in [CouplerModel::Linear, CouplerModel::All] {
        for overlap in [0.1, 0.3, 0.6] {
            let pair = [&coach(34.3), &coach(39.9)];
            assert_whole(&contact(with_couplers(couplers), pair, 0.0, -overlap, 10.0, 0.01));
        }
    }
}

#[test]
fn automatic_couplers_hit_too_fast_do_not_catch_and_the_ends_crush() {
    let automatic = Text::wagon()
        .set("BuffCoupl.", "CType", "Automatic")
        .set("BuffCoupl.", "AutomaticFlag", 3)
        .read();
    for speed in [20.0, 30.0, 45.0] {
        let mut train = on_the_line(Settings::default());
        train.add(automatic.clone(), 0, APART, 0.0);
        train.add_apart(automatic.clone(), 0, APART, speed, 1.0);
        let joined = |train: &Train| !train.state(0).couplers[End::Rear].couplings.is_none();
        let (mut coupled, mut fast) = (false, false);
        for _ in 0..1000 {
            let closing = collision_speed(train.state(1), End::Front, train.state(0), End::Rear);
            train.step();
            fast |= joined(&train) && !coupled && closing > SAFE_COLLISION_SPEED;
            coupled |= joined(&train);
        }
        assert!(!fast, "{speed} km/h");
        let deepest = crush(&train, 1, End::Front).max(crush(&train, 0, End::Rear));
        assert!(deepest > 0.0);
        // crushed past the draw gear, the coupler is gone; short of it, the wagons may roll together again slowly after the hit,
        // and couple then
        if deepest >= DRAW_GEAR_CRUSH {
            assert!(!coupled);
            assert!(train.state(0).couplers[End::Rear].broken || train.state(1).couplers[End::Front].broken);
        }
        // the two alike: neither climbs onto the other until the structure of an end is used up, then both do
        assert_eq!(is_derailed(&train, 0), is_derailed(&train, 1));
        let zone = crush_curve_at(&automatic, End::Front).densify;
        assert_eq!(is_derailed(&train, 0), deepest >= zone, "{speed} km/h: {deepest} m");
    }
}

/// Two units of two coaches with crash zones at their ends, one running into the other standing: the crush between them, the
/// vehicles off the rails, and whether the first one of the running unit is.
fn units(anticlimbers: bool, speed: f64, offset: f64) -> (f64, usize, bool) {
    let unit = |height: f64| {
        Text::wagon()
            .set("BuffCoupl.", "CrashZone", "Yes")
            .set("BuffCoupl.", "AntiClimber", if anticlimbers { "Yes" } else { "No" })
            .set("BuffCoupl.", "BufferHeight", height)
            .read()
    };
    let mut train = on_the_line(Settings::default());
    train.add(unit(1.040), 0, FULL_COUPLING, 0.0);
    train.add(unit(1.040), 0, FULL_COUPLING, 0.0);
    train.add_apart(unit(1.040 + offset), 0, APART, speed, 1.0);
    train.add(unit(1.040 + offset), 0, FULL_COUPLING, speed);
    train.run(6.0);
    let derailed = (0..4).filter(|index| is_derailed(&train, *index)).count();
    (crush_between(&train, 1), derailed, is_derailed(&train, 2))
}

#[test]
fn units_built_to_the_crash_standard_crush_in_their_zones() {
    let (deep, derailed, _) = units(true, 36.0, 0.04);
    assert!(deep > 0.2 && deep < 2.0 * 0.8, "{deep}");
    assert_eq!(derailed, 0);
    // level, without the anticlimbers, they crush in line until the zones are used up
    assert_eq!(units(false, 36.0, 0.0).1, 0);
    assert!(units(false, 55.0, 0.0).1 >= 2);
    // slower, without the anticlimbers, the higher one climbs
    let (deep, derailed, higher) = units(false, 32.0, 0.04);
    assert!(deep > OVERRIDE_CRUSH && deep < 2.0 * 0.8, "{deep}");
    assert!(higher);
    assert_eq!(derailed, 1);
    assert_eq!(units(true, 32.0, 0.04).1, 0);
}

#[test]
fn units_of_two_cars_at_24_kmh_crush_their_cabs_and_stay_on_the_rails() {
    let car = Text::wagon()
        .set("Param.", "M", 36_000)
        .set("BuffCoupl.", "CType", "Automatic")
        .set("BuffCoupl.", "AutomaticFlag", 3)
        .read();
    let mut train = on_the_line(Settings::default());
    train.add(car.clone(), 0, FULL_COUPLING, 0.0);
    train.add(car.clone(), 0, FULL_COUPLING, 0.0);
    train.add_apart(car.clone(), 0, APART, 24.0, 1.0);
    train.add(car, 0, FULL_COUPLING, 24.0);
    train.run(6.0);
    assert!(crush_between(&train, 1) > 0.05);
    assert!((0..4).all(|index| !is_derailed(&train, index)));
}

#[test]
fn the_repair_of_a_coupler_rebuilds_its_end() {
    let mut train = Train::of(Text::wagon().read());
    let state = &mut train.vehicle_mut(0).state;
    let coupler = &mut state.couplers[End::Rear];
    coupler.crush = 0.3;
    coupler.broken = true;
    coupler.hit_force = 2.0e6;
    state.body.damage.insert(Damage::COUPLING);
    assert!(train.command(0, VehicleCommand::RepairCoupler { end: End::Rear }));
    let state = train.state(0);
    let coupler = &state.couplers[End::Rear];
    assert_eq!((coupler.crush, coupler.hit_force, coupler.broken), (0.0, 0.0, false));
    assert!(!state.body.damage.has(Damage::COUPLING));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_repaired_vehicle_has_its_ends_rebuilt_and_is_back_on_the_rails() {
    let (Some(wagon), Some(locomotive)) = (real("430w_v2/430w"), eu07()) else { return };
    let mut train = on_the_line(Settings::default());
    train.add(wagon, 0, APART, 0.0);
    load(&mut train, 0, "coal", 59.5);
    train.add_apart(locomotive, 0, APART, 30.0, 0.5);
    train.run(3.0);
    assert!(crush_between(&train, 0) > OVERRIDE_CRUSH);
    assert!(is_derailed(&train, 0) || is_derailed(&train, 1));
    for index in 0..2 {
        train.command(index, VehicleCommand::RepairDamage);
        let state = train.state(index);
        assert!(state.body.damage.is_none());
        assert_eq!(state.derailment.outcome, Outcome::None);
        assert_eq!(state.derailment.collision, DerailReason::None);
        assert_eq!(state.derailment.pushed_off.distance(), 0.0);
        assert_eq!(state.derailment.pushed_off.time(), 0.0);
        for end in End::BOTH {
            let coupler = &state.couplers[end];
            assert_eq!((coupler.crush, coupler.hit_force), (0.0, 0.0));
            assert_eq!((coupler.contact.absorbed(), coupler.contact.crush_work()), (0.0, 0.0));
            assert!(!coupler.hit_handled && !coupler.crush_monitored && !coupler.inside_reported);
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_old_rule_and_the_crush() {
    let (Some(wagon), Some(locomotive)) = (real("3wl_v2/3wl"), eu07()) else { return };
    // the ones off the rails by the old rule and by the crush. the old rule weighs the hit over 15 km/h by the ratio of the masses;
    // past the buffers the light wagon is crushed deep and climbs onto the locomotive at 60 km/h, and two locomotives at 25 km/h
    // crush their ends and stay on the rails
    let cases = [
        (&wagon, 60.0, [true, false], [true, false]),
        (&locomotive, 25.0, [true, true], [false, false]),
        (&locomotive, 50.0, [true, true], [true, true]),
    ];
    for (front, speed, by_the_old, by_the_crush) in cases {
        for model in [CollisionModel::Old, CollisionModel::Physical, CollisionModel::Monitor] {
            let mut train = on_the_line(with(model));
            train.add(front.clone(), 0, APART, 0.0);
            train.add_apart(locomotive.clone(), 0, APART, speed, 20.0);
            train.run(10.0);
            let derailed = [is_derailed(&train, 0), is_derailed(&train, 1)];
            let deep = crush_between(&train, 0);
            let reports: i32 = (0..2).map(|index| train.state(index).derailment.crush_reports).sum();
            if model == CollisionModel::Physical {
                assert_eq!(derailed, by_the_crush, "{speed} km/h");
                assert!(deep > 0.05);
            } else {
                assert_eq!(derailed, by_the_old, "{speed} km/h, {model:?}");
                assert_eq!(deep, 0.0);
            }
            // the monitor tells of each hit once
            assert_eq!(reports, i32::from(model == CollisionModel::Monitor), "{speed} km/h, {model:?}");
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_model_of_the_collisions_goes_apart_from_the_one_of_the_derailment() {
    let Some(locomotive) = eu07() else { return };
    for derailment in [DerailmentModel::Old, DerailmentModel::Physical] {
        for collisions in [CollisionModel::Old, CollisionModel::Physical] {
            let mut train = on_the_line(Settings {
                derailment,
                ..with(collisions)
            });
            train.add(locomotive.clone(), 0, APART, 0.0);
            train.add_apart(locomotive.clone(), 0, APART, 25.0, 20.0);
            train.run(10.0);
            assert_eq!(crush_between(&train, 0) > 0.05, collisions == CollisionModel::Physical);
        }
    }
}

/// A locomotive running into a loaded coal wagon standing free: the crush of the pair \[m\].
fn locomotive_into_wagon(couplers: CouplerModel, speed: f64, dt: f64) -> Option<f64> {
    let mut train = on_the_line(with_couplers(couplers));
    train.dt = dt;
    train.add(real("430w_v2/430w")?, 0, APART, 0.0);
    load(&mut train, 0, "coal", 59.5);
    train.add_apart(eu07()?, 0, APART, speed, 0.5);
    train.run(3.0);
    Some(crush_between(&train, 0))
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_crush_does_not_depend_on_the_step_nor_on_the_model_of_the_coupling() {
    let near = |value: f64, wanted: f64, share: f64| (value - wanted).abs() < share * (1.0 + value.max(wanted));
    let crush = |couplers, speed, dt| locomotive_into_wagon(couplers, speed, dt);
    if crush(CouplerModel::Linear, 5.0, 0.01).is_none() {
        return;
    }
    let at_30 = |couplers, dt| crush(couplers, 30.0, dt).unwrap_or(f64::NAN);
    for couplers in [CouplerModel::Linear, CouplerModel::All] {
        let [fine, game, coarse] = [0.001, 0.01, 0.05].map(|dt| at_30(couplers, dt));
        println!("{couplers:?}: crush {fine:.3} / {game:.3} / {coarse:.3} m");
        assert!(fine > 0.05);
        assert!(near(game, fine, 0.1));
        assert!(near(coarse, fine, 0.5));
    }
    // the models of the coupling differ in their buffers, not past them
    assert!(near(at_30(CouplerModel::All, 0.01), at_30(CouplerModel::Linear, 0.01), 0.3));
    // slow enough, the buffers take it all
    assert_eq!(crush(CouplerModel::Linear, 5.0, 0.01), Some(0.0));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn road_vehicles_keep_the_old_rule_or_make_wrecks() {
    let Some(car) = changed("road/man/nl293", &[]) else { return };
    let meet = |settings: Settings, speed: f64, gap: f64, count: usize| {
        let mut road = on_the_line(settings);
        road.add(car.clone(), 0, APART, 0.0);
        for _ in 1..count {
            road.add_apart(car.clone(), 0, APART, speed, gap);
        }
        road.run(5.0);
        road
    };
    for model in [CollisionModel::Old, CollisionModel::Physical, CollisionModel::Monitor] {
        let road = meet(with(model), 40.0, 5.0, 2);
        assert!(is_derailed(&road, 0) && is_derailed(&road, 1), "{model:?}");
        assert_eq!(crush(&road, 0, End::Rear), 0.0);
        assert_eq!(road.state(1).derailment.collision, DerailReason::None);
        let reports: i32 = (0..2).map(|index| road.state(index).derailment.crush_reports).sum();
        assert_eq!(reports, 0);
    }
    // at 10 km/h they bump and stay on the road
    let road = meet(Settings::default(), 10.0, 2.0, 2);
    assert!(!is_derailed(&road, 0) && !is_derailed(&road, 1));
    // at 30 km/h both are wrecks, whatever their masses
    let road = meet(Settings::default(), 30.0, 2.0, 2);
    assert!(is_road_wreck(road.state(0)) && is_road_wreck(road.state(1)));
    assert_eq!(road.state(0).derailment.reason, Reason::RoadCollision);
    // a queue standing touching
    let road = meet(Settings::default(), 0.0, 0.0, 3);
    assert!((0..3).all(|index| !is_derailed(&road, index)));
    // without `physics.collisions.road`
    let old = Settings {
        road_collisions: false,
        ..Settings::default()
    };
    let road = meet(old, 30.0, 2.0, 2);
    assert!(is_derailed(&road, 0) && !is_road_wreck(road.state(0)));
    assert_eq!(road.state(0).derailment.reason, Reason::Collision);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn two_locomotives_at_walking_speed_do_not_crush() {
    let (Some(shunter), Some(line)) = (real("sm42_v1/6d1"), real("su45_v2/301d")) else { return };
    let pair = [&shunter, &line];
    for couplers in [CouplerModel::Linear, CouplerModel::All] {
        for speed in [5.0, 5.8, 6.0] {
            assert_whole(&contact(with_couplers(couplers), pair, speed, 1.0, 5.0, 0.01));
            for overlap in [0.1, 0.4, 1.0] {
                assert_whole(&contact(with_couplers(couplers), pair, speed, -overlap, 10.0, 0.01));
            }
        }
    }
    // put down inside each other they don't crush, whatever their springs make of them
    for speed in [0.0, 10.0, 15.0] {
        assert_whole(&contact(Settings::default(), pair, speed, -3.0, 10.0, 0.01));
    }
    // from a distance at 20 km/h they do
    assert!(hit(pair, 20.0, 0.5).crush > 0.0);
    // the monitor goes by the energy of the hit too
    for gap in [1.0, -0.4] {
        let mut train = on_the_line(with(CollisionModel::Monitor));
        train.add(shunter.clone(), 0, APART, 0.0);
        train.add_apart(line.clone(), 0, APART, 5.8, gap);
        train.run(5.0);
        assert!((0..2).all(|index| train.state(index).derailment.crush_reports == 0));
    }
    // the crush stays until a repair: vehicles put down against crushed ends aren't in a hit either
    for speed in [0.0, 10.0, 15.0] {
        let mut train = on_the_line(Settings::default());
        train.add(shunter.clone(), 0, APART, 0.0);
        train.add_apart(line.clone(), 0, APART, speed, -3.0);
        train.vehicle_mut(0).state.couplers[End::Rear].crush = 0.2;
        train.vehicle_mut(1).state.couplers[End::Front].crush = 0.2;
        train.run(10.0);
        assert!((crush_between(&train, 0) - 0.4).abs() < 1e-12);
        assert!(!is_derailed(&train, 0) && !is_derailed(&train, 1));
    }
}

/// The crush of the pair at each speed is within the energy of the hit past the buffers.
fn within_the_energy(front: Option<Arc<VehicleDefinition>>, back: Option<Arc<VehicleDefinition>>) {
    let (Some(front), Some(back)) = (front, back) else { return };
    for speed in [2.0, 5.0, 10.0, 15.0, 20.0, 30.0, 45.0, 60.0] {
        for dt in [0.001, 0.01, 0.03] {
            // with steps so long the movement past the stop gives the hit energy of its own
            if dt > 0.02 && speed > 50.0 {
                continue;
            }
            let result = contact(Settings::default(), [&front, &back], speed, 0.5, 4.0, dt);
            let room = if dt > 0.02 { 1.15 } else { 1.05 };
            assert!(
                result.energy <= result.available * room + 5.0e3,
                "{speed} km/h, {dt} s: {} J of {} J",
                result.energy,
                result.available,
            );
            if result.available <= 0.0 {
                assert_eq!(result.crush, 0.0);
            }
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn two_locomotives_crush_within_the_energy_of_the_hit() {
    within_the_energy(eu07(), eu07());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn two_diesel_locomotives_do_too() {
    within_the_energy(real("sm42_v1/6d1"), real("su45_v2/301d"));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_locomotive_and_a_wagon_do_too() {
    within_the_energy(real("430w_v2/430w"), eu07());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_vehicle_off_the_rails_stays_in_the_chain_of_forces() {
    let (Some(wagon), Some(locomotive)) = (real("430w_v2/430w"), eu07()) else { return };
    let mut train = on_the_line(Settings::default());
    train.add(wagon, 0, APART, 0.0);
    train.add_apart(locomotive, 0, APART, 10.0, 0.5);
    // the hit from the side leaves the same state as a push off the track by the force at an end
    let flank = VehicleCommand::DerailFlank {
        side: 1,
        acceleration: 0.0,
        why: String::new(),
    };
    assert!(train.command(0, flank));
    let momentum = |train: &Train| -> f64 {
        (0..2)
            .map(|index| train.state(index).body.mass.total * train.state(index).body.velocity)
            .sum()
    };
    let before = momentum(&train);
    train.run(1.0);
    let after = momentum(&train);
    // pushed along, not a wall the locomotive bounces off
    assert!(train.speed(0) > 1.0 && train.speed(1) > 0.0);
    assert!(after < before && after > 0.5 * before);
    // and it slides on with the friction of the ballast, stopping before long
    train.run(10.0);
    assert!(train.speed(0).abs() < 0.1);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_bands_of_the_accident_reports() {
    let (Some(coach), Some(wagon), Some(better)) = (heated_coach(45.0), heavy_wagon(None), heavy_wagon(Some("C"))) else {
        return;
    };
    let locomotive = eu07().unwrap();
    // hits of shunting up to 5 km/h crush nothing
    for pair in [[&coach, &coach], [&wagon, &wagon], [&wagon, &locomotive]] {
        assert_whole(&hit(pair, 5.0, 0.5));
    }
    // coaches buff at 10 km/h, heavy wagons with buffers of category C at 12 km/h
    assert_whole(&hit([&coach, &coach], 10.0, 0.5));
    assert_whole(&hit([&better, &better], 12.0, 0.5));
    // with those of category A they start to crush about there
    assert!(!hit([&wagon, &wagon], 12.0, 0.5).derailed);
    // a railbus with a crash zone at 36 km/h against the buffers of a wagon doesn't climb
    let unit = Text::wagon().set("BuffCoupl.", "CrashZone", "Yes").read();
    let result = contact(Settings::default(), [&wagon, &unit], 36.0, 0.5, 6.0, 0.01);
    assert!(result.crush > 0.2 && !result.derailed);
    // a definition which puts the running gear at the headstock doesn't lose the body at a small crush
    let steam = Text::wagon()
        .set("Param.", "M", 100_000)
        .set("Dimensions:", "L", 14.3)
        .set("Wheels:", "Ad", 12.22)
        .set("Wheels:", "Bd", 2.6)
        .read();
    for back in [&real("sm40_v1/sm40").unwrap(), &steam] {
        for speed in [15.0, 20.0] {
            let result = hit([&wagon, back], speed, 0.5);
            assert!(result.crush > 0.0 && result.crush < 0.5, "{speed} km/h: {} m", result.crush);
            assert!(!result.derailed);
        }
    }
}

/// Y / Q of the leading wheel of a vehicle at the end pressed in by its coupling, as the check of the push takes it.
fn ratio(train: &Train, index: usize, end: End, other_length: f64, radius: f64) -> f64 {
    let (definition, state) = (train.vehicle(index).definition(), train.state(index));
    let wheels = &definition.fiz.wheels;
    let coupler = &state.couplers[end];
    let pushed = PushedVehicle {
        mass: state.body.mass.total - definition.fiz.body.rotating_mass,
        axles: u32::try_from(wheels.axles).unwrap(),
        length: definition.length(),
        pivots: wheels.bogie_distance,
        axle_base: if wheels.bogie_axle_distance > 0.0 {
            wheels.bogie_axle_distance
        } else {
            wheels.bogie_distance
        },
        ..PushedVehicle::default()
    };
    let end = PushedEnd {
        force: (-end.sign() * coupler.force).max(0.0),
        other_length,
        crush: coupler.crush,
    };
    pushed_ratio(&pushed, &end, radius)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_peak_of_the_springs_does_not_push_an_empty_wagon_off() {
    let (Some(empty), Some(locomotive)) = (real("3wl_v2/3wl"), eu07()) else { return };
    let mut train = on_the_line(Settings::default());
    train.rig.shape.radius = 150.0;
    let length = locomotive.length();
    train.add(empty, 0, APART, 0.0);
    train.add_apart(locomotive, 0, APART, 9.0, 0.5);
    let mut over = 0;
    for _ in 0..500 {
        train.step();
        over += i32::from(ratio(&train, 0, End::Rear, length, 150.0) >= CLIMBING_LIMIT);
    }
    println!("{over} steps past the limit, the wagon at {:.1} km/h", train.speed(0));
    // past the climbing limit for some 0.06 s, while the wagon rolls a few centimetres
    assert!(over >= 5);
    assert!(!is_derailed(&train, 0) && !is_derailed(&train, 1));
}

/// Adds a coal wagon with its full load.
fn add_loaded(train: &mut Train, couplings: Couplings, speed: f64) -> usize {
    let index = train.add(real("430w_v2/430w").unwrap(), 0, couplings, speed);
    load(train, index, "coal", 59.5);
    index
}

/// Four loaded coal wagons braked in emergency once their brakes are charged.
fn braked_rake(train: &mut Train) {
    for _ in 0..4 {
        let index = add_loaded(train, FULL_COUPLING, 0.0);
        train.hold_pipe(index, 5.0);
    }
    train.run(90.0);
    for index in 0..4 {
        train.hold_pipe(index, 0.0);
    }
    train.run(30.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_train_propelling_an_empty_wagon_into_a_braked_one_pushes_it_off() {
    let Some(empty) = real("3wl_v2/3wl") else { return };
    let mut train = on_the_line(Settings::default());
    train.rig.shape.radius = 150.0;
    braked_rake(&mut train);
    let light = train.add_apart(empty, 0, APART, 15.0, 1.0);
    train.add(eu07().unwrap(), 0, FULL_COUPLING, 15.0);
    for _ in 0..6 {
        add_loaded(&mut train, FULL_COUPLING, 15.0);
    }
    train.run(10.0);
    assert_eq!(train.state(light).derailment.collision, DerailReason::CollisionPushedOff);
}

/// A locomotive with 12 mixed wagons running into the rear of 8 of them standing braked in emergency: the vehicles off the rails
/// and the ends crushed.
fn freight_crash(speed: f64, radius: f64) -> Option<(usize, usize)> {
    let (light, heavy, locomotive) = (real("3wl_v2/3wl")?, real("430w_v2/430w")?, eu07()?);
    let mut train = on_the_line(Settings::default());
    train.rig.shape.radius = radius;
    // every third wagon is an empty one of two axles, the others are loaded full
    let add = |train: &mut Train, place: usize, speed: f64| {
        let empty = place % 3 == 1;
        let definition = if empty { &light } else { &heavy };
        let index = train.add(definition.clone(), 0, FULL_COUPLING, speed);
        if !empty {
            load(train, index, "coal", 59.5);
        }
        index
    };
    for place in (0..8).rev() {
        let index = add(&mut train, place, 0.0);
        train.hold_pipe(index, 5.0);
    }
    train.run(90.0);
    for index in 0..8 {
        train.hold_pipe(index, 0.0);
    }
    train.run(30.0);
    train.add_apart(locomotive, 0, APART, speed, 1.0);
    for place in 0..12 {
        add(&mut train, place, speed);
    }
    train.run(12.0);
    let vehicles = 0..train.ids.len();
    let derailed = vehicles.clone().filter(|index| is_derailed(&train, *index)).count();
    let crushed = vehicles
        .flat_map(|index| End::BOTH.map(|end| (index, end)))
        .filter(|(index, end)| crush(&train, *index, *end) >= CRUSH_MARK)
        .count();
    println!("{speed} km/h, R {radius}: {derailed} off the rails, {crushed} ends crushed");
    Some((derailed, crushed))
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_freight_train_into_a_standing_one_at_10_kmh_is_taken_by_the_buffers() {
    assert!(matches!(freight_crash(10.0, 0.0), None | Some((0, 0))));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_freight_train_into_a_standing_one_at_40_kmh_is_a_wreck() {
    if let Some((derailed, crushed)) = freight_crash(40.0, 190.0) {
        assert!(derailed > 0 && crushed > 0);
    }
}

/// A train derailed as in the original comes to a stop with its first vehicle, and nothing in it runs into anything.
#[track_caller]
fn assert_no_hit(train: &Train) {
    for index in 0..train.ids.len() {
        let state = train.state(index);
        for end in End::BOTH {
            assert!(state.couplers[end].crush < CRUSH_MARK, "vehicle {index}");
        }
        assert_eq!(state.derailment.collision, DerailReason::None);
        assert!(index + 1 == train.ids.len() || !state.couplers[End::Rear].broken);
        assert_eq!(is_derailed(train, index), index == 0);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_speed_lost_in_a_derailment_of_the_original_is_no_hit_inside_the_train() {
    let (Some(diesel), Some(electric)) = (real("su46_v2/303d"), eu07()) else { return };
    for couplers in [CouplerModel::Linear, CouplerModel::All] {
        for (locomotive, speed) in [(&diesel, 95.0), (&electric, 48.0)] {
            for reason in [DerailReason::TooFast, DerailReason::EndOfTrack] {
                let mut train = on_the_line(with_couplers(couplers));
                train.add(locomotive.clone(), 0, APART, speed);
                for _ in 0..3 {
                    train.add(coach(41.0), 0, FULL_COUPLING, speed);
                }
                train.run(2.0);
                train.turn(0, |turn| derail(turn, reason));
                train.step();
                assert!(is_derailed(&train, 0));
                for index in 1..4 {
                    let (own, first) = (train.speed(index), train.speed(0));
                    assert!((own - first).abs() < 0.03 * (1.0 + first), "{own} of {first} km/h");
                }
                train.run(15.0);
                assert_no_hit(&train);
            }
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_train_behind_a_vehicle_off_the_end_of_the_track_does_not_crush_into_it() {
    let (Some(pulling), Some(pushing)) = (real("st44_v2/m62-1151"), real("sm42_v1/6d1")) else { return };
    let wagon = real("430w_v2/430w").unwrap();
    for couplers in [CouplerModel::Linear, CouplerModel::All] {
        for pushed in [false, true] {
            let speed = if pushed { 33.0 } else { 30.0 };
            let mut train = on_the_line(with_couplers(couplers));
            if !pushed {
                train.add(pulling.clone(), 0, APART, speed);
            }
            for _ in 0..6 {
                let index = train.add(wagon.clone(), 0, FULL_COUPLING, speed);
                if pushed {
                    load(&mut train, index, "coal", 12.0);
                }
            }
            if pushed {
                train.add(pushing.clone(), 0, FULL_COUPLING, speed);
            }
            train.run(2.0);
            crate::common::step_with(&mut train, 0, |input| {
                input.track.damage = TrackDamage::NO_RAIL;
            });
            train.run(20.0);
            assert_no_hit(&train);
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_pair_parting_at_the_start_of_the_step_is_not_crushed() {
    let Some(wagon) = real("430w_v2/430w") else { return };
    for parting in [true, false] {
        let mut train = on_the_line(Settings::default());
        train.add(wagon.clone(), 0, APART, 0.0);
        // with the buffers pressed to their stop, moving back away from it, or standing
        train.add_apart(wagon.clone(), 0, APART, if parting { -3.0 } else { 0.0 }, -0.3);
        let time = FrameTime::of_steps(1);
        train.rig.look_around();
        let fleet = &mut train.rig.fleet;
        fleet.begin_frame();
        fleet.run_steps(time);
        for id in fleet.ids() {
            fleet.prepare_movement(id, time);
        }
        assert_eq!(train.state(0).couplers[End::Rear].closing < 0.0, parting);
        // knocked forwards between the forces and the movement, as by a hit of another vehicle in the step
        train.vehicle_mut(1).state.body.velocity = 25.0 * KMH;
        train.rig.fleet.finish_frame(time);
        if parting {
            assert_eq!(crush_between(&train, 0), 0.0);
            // the collision of the original pushed them apart
            assert!(train.state(1).body.velocity < 25.0 * KMH);
        } else {
            // closing in from a stand, the knock is a hit past the energy of the buffers
            assert!(crush_between(&train, 0) > 0.0);
        }
    }
}

/// Moves a vehicle along the line between two steps, as a frame of the game which let it run on unchecked does.
fn shift(train: &mut Train, index: usize, distance: f64) {
    let vehicle = train.ids[index];
    train.rig.carry(&[Movement { vehicle, distance }]);
    // the distances are taken from where the vehicles were in their last step
    train.vehicle_mut(index).state.body.location.z += distance;
}

fn inside(train: &Train) -> bool {
    train.state(0).couplers[End::Rear].inside_reported || train.state(1).couplers[End::Front].inside_reported
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn vehicles_which_ran_into_each_other_are_not_put_down_inside_each_other() {
    let Some(coach) = heated_coach(44.0) else { return };
    let pair = |speed: f64, gap: f64| {
        let mut train = on_the_line(Settings::default());
        train.add(coach.clone(), 0, APART, 0.0);
        train.add_apart(coach.clone(), 0, APART, speed, gap);
        train.run(0.1);
        train
    };
    // seen apart, closing in; then a frame takes the coach behind on into the one ahead, with no crush to tell of a hit
    let mut train = pair(6.0, 0.2);
    shift(&mut train, 1, 1.5);
    train.run(0.1);
    assert!(!inside(&train));
    // put down inside each other
    assert!(inside(&pair(3.0, -1.6)));
    // the repair rebuilds the ends of one vehicle alone, the other one still remembers the pair meeting: it was put down all the
    // same, whichever of the two looks at the pair first
    for repaired in 0..2 {
        let mut train = pair(30.0, 1.5);
        train.command(repaired, VehicleCommand::RepairDamage);
        shift(&mut train, 1, 2.5);
        train.run(0.1);
        assert!(inside(&train), "{repaired}");
        assert_eq!(crush_between(&train, 0), 0.0);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_locomotives_of_a_head_on_collision_crush_for_metres_and_the_last_coaches_stay_on_the_rails() {
    // Szczekociny 2012: two trains on one track at 98 and 40 km/h, both unbraked here
    let (Some(first), Some(second)) = (real("et22_v3/201e-w"), real("ep09_v2/104e")) else { return };
    let mut train = on_the_line(Settings::default());
    // the slower one from its last coach to its locomotive, running backwards towards the other one behind it
    for _ in 0..4 {
        train.add(heated_coach(45.0).unwrap(), 0, FULL_COUPLING, -40.0);
    }
    train.add(first, 0, FULL_COUPLING, -40.0);
    train.add_apart(second, 0, APART, 98.0, 1.0);
    for _ in 0..7 {
        train.add(heated_coach(44.0).unwrap(), 0, FULL_COUPLING, 98.0);
    }
    train.run(10.0);
    assert!(crush_between(&train, 4) > 2.0);
    let derailed: Vec<bool> = (0..13).map(|index| is_derailed(&train, index)).collect();
    println!("{derailed:?}");
    // both locomotives, the first coach of the slower train and the first two of the faster one
    assert!([3, 4, 5, 6, 7].iter().all(|index| derailed[*index]));
    // the last three of either train stay on the rails
    assert!([0, 1, 2, 10, 11, 12].iter().all(|index| !derailed[*index]));
    // those of the slower one hardly crush past their buffers
    assert!((0..3).all(|index| crush(&train, index, End::Rear) < 0.1));
    // and the last five of the faster one stay coupled
    assert!((8..12).all(|index| !train.state(index).couplers[End::Rear].couplings.is_none()));
}
