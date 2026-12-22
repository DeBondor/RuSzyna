// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_collisions.cpp
use super::*;
use crate::num::testing::{approx, approx_eps};
use proptest::prelude::*;

const KMH: f64 = 1.0 / 3.6;

fn wagon_curve() -> CrushCurve {
    VehicleKind::Wagon.default_crush()
}

fn locomotive_curve() -> CrushCurve {
    VehicleKind::Locomotive.default_crush()
}

fn end(curve: CrushCurve, crush: f64) -> EndState {
    EndState { curve, crush }
}

#[test]
fn the_crush_curve_a_peak_a_plateau_packing_down_and_the_limit() {
    let curve = wagon_curve();
    approx(curve.force(0.0), 3.0e6);
    approx(curve.force(0.049), 3.0e6);
    approx(curve.force(0.05), 2.0e6);
    approx(curve.force(0.79), 2.0e6);
    // 2 / m past 0.8 m: half a metre further it's twice the plateau, the most it packs down to
    approx(curve.force(1.3), 2.0e6 * (1.0 + 2.0 * 0.5));
    approx(curve.ceiling, 2.0 * curve.plateau);
    approx(curve.force(2.5), curve.ceiling);
    assert!(!curve.force(curve.limit).is_finite());
    // the energy is the area under it
    approx(curve.energy(0.0, 0.05), 3.0e6 * 0.05);
    approx(curve.energy(0.0, 0.8), 3.0e6 * 0.05 + 2.0e6 * 0.75);
    approx(curve.energy(0.8, 1.3), 0.5 * (2.0e6 + 4.0e6) * 0.5);
    approx(curve.energy(1.0, 1.8), 0.5 * (2.8e6 + 4.0e6) * 0.3 + 4.0e6 * 0.5);
    approx(
        curve.energy(0.0, 0.3) + curve.energy(0.3, 1.0),
        curve.energy(0.0, 1.0),
    );
    approx(
        curve.energy(0.0, 1.1) + curve.energy(1.1, 2.0),
        curve.energy(0.0, 2.0),
    );
    // past the limit there's nothing more to crush
    assert_eq!(curve.energy(curve.limit, curve.limit + 1.0), 0.0);
    // without a crash zone the body behind the end crushes on for metres; a crash zone keeps the survival space
    let zone = VehicleKind::CrashZone.default_crush();
    assert!(curve.limit >= 3.0 && locomotive_curve().limit >= 3.0 && zone.limit < 1.5);
    // the kinds of vehicles; a crash zone gives a steady force with no peak
    assert!(locomotive_curve().peak > curve.peak);
    approx(zone.force(0.0), zone.force(0.5));

    // what's given overrides the defaults of the kind
    let given = EndDefinition {
        plateau: Some(1.0e6),
        crash_zone: Some(true),
        ..EndDefinition::default()
    };
    let own = crush_of(&given, VehicleKind::Coach);
    approx(own.plateau, 1.0e6);
    approx(own.densify, zone.densify);
    assert!(anticlimber_of(&given, VehicleKind::Coach));
    assert!(!anticlimber_of(
        &EndDefinition::default(),
        VehicleKind::Locomotive
    ));
    assert!(!own.ceiling.is_finite());
    // the ceiling goes with the plateau given, unless given itself
    let mut stronger = EndDefinition {
        plateau: Some(3.0e6),
        ..EndDefinition::default()
    };
    approx(crush_of(&stronger, VehicleKind::Coach).ceiling, 2.0 * 3.0e6);
    stronger.ceiling = Some(3.5e6);
    approx(crush_of(&stronger, VehicleKind::Coach).ceiling, 3.5e6);
    // nor does the ceiling take the peak down: a wagon given only a lower plateau keeps its peak of 3 MN, and so does one
    // given a ceiling under its peak
    let mut weaker = EndDefinition {
        plateau: Some(1.0e6),
        ..EndDefinition::default()
    };
    let lower = crush_of(&weaker, VehicleKind::Wagon);
    approx(lower.ceiling, 3.0e6);
    approx(lower.force(0.0), 3.0e6);
    approx(lower.force(0.5), 1.0e6);
    weaker.ceiling = Some(1.5e6);
    let capped = crush_of(&weaker, VehicleKind::Wagon);
    approx(capped.ceiling, 3.0e6);
    approx(capped.force(0.0), 3.0e6);
}

#[test]
fn the_kinds_of_vehicles_and_the_height_of_their_buffers() {
    assert_eq!(VehicleKind::of(true, true, true), VehicleKind::CrashZone);
    assert_eq!(VehicleKind::of(true, true, false), VehicleKind::Coach);
    assert_eq!(VehicleKind::of(true, false, false), VehicleKind::Locomotive);
    assert_eq!(VehicleKind::of(false, false, false), VehicleKind::Wagon);
    let none = EndDefinition::default();
    // a wagon sinks by 125 mm on its springs, a locomotive doesn't
    approx(buffer_height(&none, VehicleKind::Wagon, 0.0), 1.065);
    approx(buffer_height(&none, VehicleKind::Wagon, 5.0), 0.940);
    approx(buffer_height(&none, VehicleKind::Locomotive, 1.0), 1.040);
}

#[test]
fn the_crush_reaches_the_running_gear_only_where_the_definition_places_it_behind_the_crush_zone() {
    const BUFFERS: f64 = 0.6;
    let (locomotive, wagon) = (locomotive_curve().densify, wagon_curve().densify);
    // the ET22 and the EP09 of Szczekociny, a coach 11xa: metres of the body before their bogies
    let reach = |length, pivots, base, zone| running_gear_reach(length, pivots, base, BUFFERS, zone);
    approx(reach(19.24, 10.30, 3.05, locomotive).unwrap(), 2.345);
    approx(reach(16.74, 7.97, 3.2, locomotive).unwrap(), 2.185);
    approx(reach(24.5, 17.2, 2.5, wagon).unwrap(), 1.8);
    // the SM41 (and the SM40): the pivots and the axle base fill the whole length, no room for the crush zone
    assert_eq!(reach(11.30, 10.3, 1.75, locomotive), None);
    // the Pt31 with its pivots and axle base swapped, the 409Va and the Eamnos: less than the crush zone
    assert_eq!(reach(14.3, 2.6, 12.22, locomotive), None);
    assert_eq!(reach(10.64, 8.5, 1.9, wagon), None);
    assert_eq!(reach(11.54, 9.0, 1.9, wagon), None);
    // a crush zone given as none still needs the running gear behind the buffers
    assert_eq!(reach(11.30, 10.3, 1.75, 0.0), None);
}

#[test]
fn the_buffers_of_en_15551_their_stroke_and_energy() {
    use BufferCategory::{A, B, C, L, Passenger};
    for category in [A, B, C, L, Passenger] {
        let rated = category.rating();
        for progression in [0.0, 0.5, 0.9] {
            let curve = buffer_curve(category, progression);
            approx(curve.travel, rated.stroke);
            // two buffers side by side
            approx(curve.energy(curve.travel), 2.0 * rated.energy);
        }
    }
    assert!(A.rating().energy < C.rating().energy);
    for (letter, category) in [('C', C), ('c', C), ('a', A), ('B', B), ('l', L), ('P', Passenger)] {
        assert_eq!(BufferCategory::from_letter(letter), Some(category));
    }
    assert_eq!(BufferCategory::from_letter('X'), None);
    // the triangle of category A: 2 x 30 kJ over 105 mm is about 1.1 MN at the end of the stroke, 570 kN a buffer
    approx(buffer_curve(A, 0.0).end_force(), 4.0 * 30.0e3 / 0.105);

    let none = EndDefinition::default();
    for kind in [VehicleKind::Wagon, VehicleKind::Locomotive, VehicleKind::Coach] {
        approx(buffer_capacity(&none, kind), 60.0e3);
    }
    assert_eq!(VehicleKind::Coach.default_buffers(), Passenger);
    let given = EndDefinition {
        buffers: Some(C),
        ..none
    };
    approx(buffer_capacity(&given, VehicleKind::Wagon), 140.0e3);
}

/// 80 t into 80 t on steel of 140 kN/mm.
fn into_wagon(velocity: f64) -> HitInput {
    HitInput {
        velocity,
        mass1: 80.0e3,
        mass2: 80.0e3,
        stiffness: 1.4e8,
        ..HitInput::default()
    }
}

#[test]
fn a_hit_the_steel_takes_stays_elastic_a_harder_one_crushes_the_weaker_end() {
    let (wagon, locomotive) = (end(wagon_curve(), 0.0), end(locomotive_curve(), 0.0));
    // 40 t reduced: the steel takes 3 MN at 3 / sqrt(1.4e8 * 4e4) = 1.27 m/s
    assert_eq!(hit(&wagon, &wagon, &into_wagon(1.0)), None);
    let input = into_wagon(5.0);
    let result = hit(&locomotive, &wagon, &input).unwrap();
    // the wagon gives, the locomotive doesn't; at its peak force for the whole step
    assert_eq!(result.crush1, 0.0);
    assert!(result.crush2 > 0.0);
    approx(result.force, 3.0e6);
    approx(result.impulse, 3.0e6 * 0.01);
    approx(result.duration, 0.01);
    approx(result.velocity, 5.0 - 3.0e6 * 0.01 / 40.0e3);
    // with the springs carrying a part of the force, the hit adds the rest
    let sprung = HitInput {
        springs: 1.0e6,
        ..input
    };
    approx(hit(&locomotive, &wagon, &sprung).unwrap().impulse, 2.0e6 * 0.01);
    // two alike crush alike
    let alike = hit(&wagon, &wagon, &input).unwrap();
    approx(alike.crush1, alike.crush2);
    // a wall: the end crushed all the way doesn't give, the other one does
    let solid = end(wagon_curve(), wagon_curve().limit);
    let wall = hit(&solid, &wagon, &input).unwrap();
    assert_eq!(wall.crush1, 0.0);
    assert!(wall.crush2 > 0.0);
    // both crushed all the way: rigid, the elastic exchange
    assert_eq!(hit(&solid, &solid, &input), None);
    // no budget, no crush
    assert_eq!(hit(&wagon, &wagon, &HitInput { budget: 0.0, ..input }), None);
}

struct PairOutcome {
    crush1: f64,
    crush2: f64,
    velocity1: f64,
    velocity2: f64,
    peak: f64,
}

/// The hit of two masses on the stop of their buffers, the way the vehicles take it: the springs push over each step, and the
/// rest of the hit goes into the ends.
fn hit_pair(
    first: CrushCurve,
    second: CrushCurve,
    masses: (f64, f64),
    speed: f64,
    springs: f64,
    dt: f64,
) -> PairOutcome {
    let (mut first, mut second) = (end(first, 0.0), end(second, 0.0));
    let mut result = PairOutcome {
        crush1: 0.0,
        crush2: 0.0,
        velocity1: speed,
        velocity2: 0.0,
        peak: 0.0,
    };
    for _ in 0..100_000 {
        result.velocity1 -= springs * dt / masses.0;
        result.velocity2 += springs * dt / masses.1;
        let closing = result.velocity1 - result.velocity2;
        if closing <= 0.0 {
            break;
        }
        let input = HitInput {
            velocity: closing,
            mass1: masses.0,
            mass2: masses.1,
            stiffness: 1.4e8,
            springs,
            dt,
            ..HitInput::default()
        };
        let Some(hit) = hit(&first, &second, &input) else {
            let after = elastic_hit(
                result.velocity1,
                result.velocity2,
                masses.0,
                masses.1,
                1.0 - 0.2 * 0.2,
                false,
            );
            (result.velocity1, result.velocity2) = (after.velocity1, after.velocity2);
            break;
        };
        first.crush += hit.crush1;
        second.crush += hit.crush2;
        result.velocity1 -= hit.impulse / masses.0;
        result.velocity2 += hit.impulse / masses.1;
        result.peak = result.peak.max(hit.force);
        if hit.velocity <= 0.0 {
            break;
        }
    }
    result.crush1 = first.crush;
    result.crush2 = second.crush;
    result
}

#[test]
fn the_crush_doesnt_depend_on_the_step_and_it_takes_the_energy_of_the_hit() {
    let (locomotive, wagon) = (locomotive_curve(), wagon_curve());
    for (mass1, mass2, velocity, springs) in [
        (80.0e3, 80.0e3, 25.0 * KMH, 0.0),
        (80.0e3, 80.0e3, 40.0 * KMH, 1.0e6),
        (80.0e3, 12.0e3, 40.0 * KMH, 0.5e6),
        // past the densification
        (300.0e3, 80.0e3, 35.0 * KMH, 0.0),
    ] {
        let run = |dt| hit_pair(locomotive, wagon, (mass1, mass2), velocity, springs, dt);
        let fine = run(0.001);
        assert!(fine.crush2 > 0.05);
        assert_eq!(fine.crush1, 0.0);
        for dt in [0.005, 0.01, 0.05] {
            let coarse = run(dt);
            approx_eps(coarse.crush2, fine.crush2, 0.02);
            // the momentum stays with the pair
            approx(
                mass1 * coarse.velocity1 + mass2 * coarse.velocity2,
                mass1 * velocity,
            );
            // never past the force the wagon gives at: its peak, or what it packed down to
            assert!(coarse.peak <= wagon.peak.max(wagon.force(coarse.crush2)) * (1.0 + 1e-9));
        }
        if springs == 0.0 {
            // the energy of the relative motion goes into the crush, but for what the steel takes back
            let kinetic = 0.5 * reduced_mass(mass1, mass2) * velocity * velocity;
            let elastic = wagon.force(fine.crush2).powi(2) / (2.0 * 1.4e8);
            approx_eps(wagon.energy(0.0, fine.crush2), kinetic - elastic, 0.01);
        }
    }
}

#[test]
fn the_crush_of_two_pairs_of_masses_at_the_speeds_of_the_table() {
    // 80 t on 80 t: the steel takes the hit up to 1.3 m/s past the buffers; at 25 km/h the two ends alike crush by 0.4 m
    // between them, the 0.97 MJ at 3 MN to 0.05 m each and at 2 MN past it (the buffers aren't here)
    let run = |speed| {
        let result = hit_pair(wagon_curve(), wagon_curve(), (80.0e3, 80.0e3), speed, 0.0, 0.01);
        result.crush1 + result.crush2
    };
    assert_eq!(run(1.2), 0.0);
    let hard = run(25.0 * KMH);
    assert!(hard > 0.2 && hard < 0.5);
}

#[test]
fn the_elastic_hit_keeps_the_momentum_and_loses_the_energy_of_the_relative_motion() {
    let (m1, m2) = (80.0e3, 20.0e3);
    let relative = |v1: f64, v2: f64| 0.5 * reduced_mass(m1, m2) * (v1 - v2).powi(2);
    for loss in [0.0, 0.58, 0.96, 1.0, 3.0] {
        let after = elastic_hit(5.0, -1.0, m1, m2, loss, true);
        approx(m1 * after.velocity1 + m2 * after.velocity2, m1 * 5.0 - m2);
        let kept = 1.0 - f64::min(loss, 1.0);
        approx(
            relative(after.velocity1, after.velocity2),
            kept * relative(5.0, -1.0),
        );
    }
    // moving apart already
    let apart = elastic_hit(-1.0, 1.0, m1, m2, 0.5, true);
    assert_eq!(
        (apart.velocity1, apart.velocity2, apart.impulse),
        (-1.0, 1.0, 0.0)
    );
    assert_ne!(elastic_hit(-1.0, 1.0, m1, m2, 0.5, false).velocity1, -1.0);
}

/// Two vehicles of 80 t alike, their structure 0.8 m deep, crushed so far.
fn alike(crush1: f64, crush2: f64) -> OverrideInput {
    OverrideInput {
        crush1,
        crush2,
        mass1: 80.0e3,
        mass2: 80.0e3,
        height1: 1.040,
        height2: 1.040,
        zone1: 0.8,
        zone2: 0.8,
        ..OverrideInput::default()
    }
}

#[test]
fn the_lighter_or_the_higher_vehicle_climbs_onto_the_other_one() {
    const NONE: (bool, bool) = (false, false);
    const FIRST: (bool, bool) = (true, false);
    const BOTH: (bool, bool) = (true, true);
    let of = |input: OverrideInput| {
        let result = override_of(&input);
        (result.first, result.second)
    };
    // a shallow crush holds
    assert_eq!(of(alike(0.3, 0.0)), NONE);
    // alike and level: crushed in line until the structure of an end packs down, then both climb
    assert_eq!(of(alike(0.4, 0.25)), NONE);
    assert_eq!(of(alike(0.79, 0.79)), NONE);
    assert_eq!(of(alike(0.8, 0.79)), BOTH);
    // a vehicle without a structure given packs down at once
    let without = OverrideInput {
        zone2: 0.0,
        ..alike(0.3, 0.1)
    };
    assert!(of(without).0);
    // the lighter one climbs past 0.35 m
    let light = OverrideInput {
        mass1: 12.0e3,
        ..alike(0.4, 0.0)
    };
    assert_eq!(of(light), FIRST);
    let other_light = OverrideInput {
        mass2: 12.0e3,
        ..alike(0.4, 0.0)
    };
    assert_eq!(of(other_light), (false, true));
    // 40 mm higher, the higher one climbs
    let higher = OverrideInput {
        height2: 1.000,
        ..alike(0.2, 0.2)
    };
    assert_eq!(of(higher), FIRST);
    // one off the rails sits lower: the one on the rails climbs onto it; both off the rails, level again
    let mut derailed = OverrideInput {
        derailed2: true,
        ..alike(0.2, 0.2)
    };
    assert_eq!(of(derailed), FIRST);
    derailed.derailed1 = true;
    assert_eq!(of(derailed), NONE);
    // interlocked anticlimbers hold them until the crush zone of an end is used up
    let mut interlocked = OverrideInput {
        anticlimber1: true,
        anticlimber2: true,
        height2: 1.000,
        mass1: 40.0e3,
        ..alike(0.5, 0.5)
    };
    assert_eq!(of(interlocked), NONE);
    interlocked.crush1 = 0.85;
    assert_eq!(of(interlocked), FIRST);
    // the anticlimber of one end alone holds until its own crush zone is used up
    let mut alone = OverrideInput {
        anticlimber1: true,
        mass1: 40.0e3,
        ..alike(0.5, 0.85)
    };
    assert_eq!(of(alone), NONE);
    alone.crush1 = 0.8;
    assert!(of(alone).0);
}

#[test]
fn an_empty_two_axle_wagon_between_loaded_ones_in_a_curve_is_pushed_off_past_the_safe_push_of_en_15566() {
    // the 3WL empty (10.5 t, two axles 6 m apart), between 430W coal wagons
    let wagon = PushedVehicle {
        mass: 10.5e3,
        axles: 2,
        length: 9.87,
        pivots: 6.0,
        axle_base: 6.0,
    };
    let pushed = |force, crush| PushedEnd {
        force,
        other_length: 14.028,
        crush,
    };
    let ratio = |force, radius| pushed_ratio(&wagon, &pushed(force, 0.0), radius);
    // 250 kN on the pair of buffers in a curve of 150 m is safe (EN 15566, 4.2); 600 kN pushes it off
    assert!(ratio(250.0e3, 150.0) < 1.2 && ratio(250.0e3, 150.0) > 0.5);
    assert!(ratio(600.0e3, 150.0) > 1.2);
    // the wider the curve the more it takes; on a straight track the empty wagon lifts off past 1.5 MN: the force pitching
    // it takes the load off its leading wheels
    assert!(ratio(600.0e3, 500.0) < ratio(600.0e3, 150.0));
    assert!(ratio(600.0e3, 0.0) < 1.2);
    assert!(ratio(1.5e6, 0.0) < 1.2);
    assert!(ratio(2.5e6, 0.0) > 1.2);
    // a crushed end no longer holds the ends in line
    assert!(pushed_ratio(&wagon, &pushed(1.5e6, 0.5), 0.0) > 1.2);
    // the loaded wagon, four axles, takes it
    let heavy = PushedVehicle {
        mass: 80.0e3,
        axles: 4,
        length: 14.028,
        pivots: 8.6,
        axle_base: 2.0,
    };
    assert!(pushed_ratio(&heavy, &pushed(600.0e3, 0.0), 150.0) < 0.5);
    // past 3 MN on a straight track the push takes the whole load off its leading wheels: they lift off the rail
    assert!(!pushed_forces(&wagon, &pushed(600.0e3, 0.0), 0.0).lifted());
    assert!(pushed_forces(&wagon, &pushed(3.5e6, 0.0), 0.0).lifted());
    assert!(ratio(3.5e6, 0.0) > 1e8);
    // nothing pressing, nothing pushed
    assert_eq!(
        pushed_forces(&wagon, &pushed(-1.0, 0.0), 150.0),
        PushedWheel::default()
    );
}

#[test]
fn the_flange_climbs_while_the_wheels_roll_on_a_lifted_wheel_goes_in_a_short_time() {
    // Y / Q over the limit over 2 m rolled, however long the steps
    let mut monitor = PushedMonitor::default();
    assert!(!monitor.update(true, 0.7, false, 0.03));
    assert!(!monitor.update(true, 0.7, false, 0.03));
    approx(monitor.distance(), 1.4);
    assert!(monitor.update(true, 0.7, false, 0.03));
    // a break starts it over
    let mut monitor = PushedMonitor::default();
    assert!(!monitor.update(true, 1.5, false, 0.03));
    assert!(!monitor.update(false, 0.1, false, 0.03));
    assert!(!monitor.update(true, 1.5, false, 0.03));
    assert!(monitor.update(true, 0.5, false, 0.03));
    // standing, it never climbs, however long the push holds
    let mut monitor = PushedMonitor::default();
    assert!((0..100_000).all(|_| !monitor.update(true, 0.0, false, 0.01)));
    assert_eq!(monitor.distance(), 0.0);
    // the wheels lifted off the rail for 0.05 s, standing or not
    let mut monitor = PushedMonitor::default();
    assert!(!monitor.update(true, 0.0, true, 0.03));
    assert!(!monitor.update(false, 0.0, false, 0.01));
    assert!(!monitor.update(true, 0.0, true, 0.03));
    assert!(monitor.update(true, 0.0, true, 0.03));
    // a reset clears both
    let mut monitor = PushedMonitor::default();
    monitor.update(true, 1.9, true, 0.04);
    monitor.reset();
    assert_eq!((monitor.distance(), monitor.time()), (0.0, 0.0));
    assert!(!monitor.update(true, 0.05, true, 0.005));
}

fn pressed(closing: f64, force: f64, compression: f64, dt: f64) -> ContactStep {
    ContactStep {
        pressed: true,
        solid: false,
        closing,
        force,
        compression,
        dt,
    }
}

#[test]
fn the_budget_of_a_contact_by_what_the_hit_brings_to_the_buffers() {
    let mut contact = ContactEnergy::default();
    let apart = ContactStep {
        closing: 1.0,
        dt: 0.01,
        ..ContactStep::default()
    };
    // not touching: nothing
    contact.update(&apart);
    assert_eq!(contact.absorbed(), 0.0);
    // pressed in, closing: the springs take in their work
    contact.update(&pressed(1.0, 1.0e6, 0.05, 0.01));
    approx(contact.absorbed(), 10.0e3);
    // pressed all the way, they take in nothing more
    contact.update(&ContactStep {
        solid: true,
        ..pressed(1.0, 1.4e6, 0.3, 0.01)
    });
    approx(contact.absorbed(), 10.0e3);
    // the kinetic energy and what the buffers took, past their capacity
    approx(
        contact.budget(40.0e3, 2.0, 60.0e3),
        0.5 * 40.0e3 * 4.0 + 10.0e3 - 60.0e3,
    );
    // the springs of the definition taking in more than the buffers of EN 15551: no more than the kinetic energy
    approx(contact.budget(40.0e3, 2.0, 5.0e3), 0.5 * 40.0e3 * 4.0);
    // springing back they hold no more than their springs pressed in
    contact.update(&pressed(-0.5, 0.2e6, 0.02, 0.01));
    approx(contact.absorbed(), 0.5 * 0.2e6 * 0.02);
    // a train pushing at a stand: the oscillation of the pair never builds the energy up
    for i in 0..6000 {
        let closing = 0.05 * (f64::from(i) * 0.3).sin();
        contact.update(&pressed(closing, 0.3e6 + 1.0e6 * closing, 0.03, 0.01));
    }
    assert!(contact.absorbed() < 0.5 * 0.35e6 * 0.03 + 0.35e6 * 0.05 * 0.01 * 12.0);
    // parted: a new contact
    contact.crushed(5.0e3);
    approx(contact.crush_work(), 5.0e3);
    contact.update(&apart);
    assert_eq!((contact.absorbed(), contact.crush_work()), (0.0, 0.0));
}

#[test]
fn the_buffers_of_vehicles_found_inside_each_other_take_in_nothing_for_the_budget_of_the_crush() {
    let mut contact = ContactEnergy::default();
    // pressed in at 2 m/s under 1 MN for 0.1 s: 200 kJ, past the 120 kJ the buffers of both ends take
    let press = pressed(2.0, 1.0e6, 0.1, 0.1);
    contact.update(&press);
    approx(contact.absorbed(), 200.0e3);
    assert!(contact.budget(11.0e3, 1.7, 120.0e3) > 0.0);
    // found inside each other: what their springs made of it is no hit
    contact.inside();
    assert_eq!(contact.absorbed(), 0.0);
    contact.update(&press);
    assert_eq!(contact.absorbed(), 0.0);
    assert!(contact.budget(11.0e3, 1.7, 120.0e3) < 0.0);
    // the buffers apart, the next contact is a hit again
    contact.update(&ContactStep::default());
    contact.update(&press);
    approx(contact.absorbed(), 200.0e3);
}

/// The hit of the first mass into the second at the speed \[km/h\], stepped by `dt`: every step of it and the whole of it
/// crush no more than the hit has past the buffers.
fn check_crush_of_two_masses(mass1: f64, mass2: f64, speed: f64, dt: f64) {
    const CAPACITY: f64 = 120.0e3;
    const SPRINGS: f64 = 1.2e6;
    let reduced = reduced_mass(mass1, mass2);
    let mut first = end(locomotive_curve(), 0.0);
    let mut second = end(wagon_curve(), 0.0);
    let (mut velocity1, mut velocity2) = (speed * KMH, 0.0);
    let mut work = 0.0;
    for _ in 0..100_000 {
        let start = velocity1 - velocity2;
        velocity1 -= SPRINGS * dt / mass1;
        velocity2 += SPRINGS * dt / mass2;
        let closing = velocity1 - velocity2;
        if closing <= 0.0 {
            break;
        }
        let input = HitInput {
            velocity: closing,
            mass1,
            mass2,
            stiffness: 1.4e8,
            springs: SPRINGS,
            dt,
            start_velocity: Some(start),
            budget: 0.5 * reduced * start * start - CAPACITY,
            ..HitInput::default()
        };
        let Some(hit) = hit(&first, &second, &input) else {
            break;
        };
        assert!(hit.work <= input.budget * (1.0 + 1e-9) + 1e-6);
        work += hit.work;
        first.crush += hit.crush1;
        second.crush += hit.crush2;
        velocity1 -= hit.impulse / mass1;
        velocity2 += hit.impulse / mass2;
        if hit.velocity <= 0.0 {
            break;
        }
    }
    let available = (0.5 * reduced * (speed * KMH) * (speed * KMH) - CAPACITY).max(0.0);
    let crushed = first.curve.energy(0.0, first.crush) + second.curve.energy(0.0, second.crush);
    assert!(work <= available + 1.0);
    assert!(crushed <= available * 1.001 + 1.0);
    if available <= 0.0 {
        assert_eq!(first.crush + second.crush, 0.0);
    }
}

#[test]
fn the_crush_of_a_hit_takes_no_more_than_its_energy_past_the_buffers_with_any_step() {
    for (mass1, mass2) in [
        (80.0e3, 80.0e3),
        (117.0e3, 84.0e3),
        (300.0e3, 20.0e3),
        (36.0e3, 41.6e3),
    ] {
        for speed in [2.0, 5.0, 8.0, 12.0, 20.0, 30.0, 45.0, 60.0] {
            for dt in [0.001, 0.003, 0.01, 0.02, 0.03] {
                check_crush_of_two_masses(mass1, mass2, speed, dt);
            }
        }
    }
}

proptest! {
    #[test]
    fn any_hit_comes_to_an_end_and_keeps_within_its_budget(
        velocity in 0.0_f64..60.0, mass1 in 1e3_f64..1e6, mass2 in 1e3_f64..1e12, springs in 0.0_f64..5e6,
        dt in 0.0001_f64..0.5, budget in 0.0_f64..1e8, crush1 in 0.0_f64..5.0, crush2 in 0.0_f64..5.0,
    ) {
        let input = HitInput { velocity, mass1, mass2, springs, dt, budget, ..HitInput::default() };
        if let Some(hit) = hit(&end(locomotive_curve(), crush1), &end(wagon_curve(), crush2), &input) {
            prop_assert!(hit.work <= budget * (1.0 + 1e-9) + 1e-6);
            prop_assert!(hit.crush1 >= 0.0 && hit.crush2 >= 0.0);
            prop_assert!(hit.impulse.is_finite() && hit.velocity.is_finite() && hit.force.is_finite());
        }
    }

    #[test]
    fn no_figures_make_it_panic_or_hang(v: [f64; 9], c: [f64; 7]) {
        let input = HitInput {
            velocity: v[0], mass1: v[1], mass2: v[2], restitution: v[3], stiffness: v[4], springs: v[5], dt: v[6],
            start_velocity: Some(v[7]), budget: v[8],
        };
        let curve = CrushCurve {
            peak: c[0], plateau: c[1], onset: c[2], densify: c[3], hardening: c[4], ceiling: c[5], limit: c[6],
        };
        hit(&end(curve, v[0]), &end(wagon_curve(), 0.0), &input);
        hit(&end(curve, 0.0), &end(curve, 0.0), &HitInput { velocity: 5.0, mass1: 8e4, mass2: 8e4, ..input });
        curve.energy(v[0], v[1]);
    }
}
