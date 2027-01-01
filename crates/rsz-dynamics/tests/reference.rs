// SPDX-License-Identifier: MPL-2.0
//! The port against the original: `reference/expected.txt` is what the C++ of MaSzyna gives for random inputs
//! (`reference/generate.cpp`), compared here value by value.
//!
//! With `RSZ_DYNAMICS_REFERENCE` set, that file is compared instead, made with more cases.

#[path = "reference/draws.rs"]
mod draws;
mod train;

use draws::Draw;
use rsz_core::{End, PHYSICS_DT};
use rsz_dynamics::adhesion::{AdhesionConfig, AdhesionInput, ForceShares, SpeedLaw, WheelsetAdhesion};
use rsz_dynamics::bufferstop::{ContactInput, Definition, StopState, after_override, contact};
use rsz_dynamics::collision::{
    ContactEnergy, ContactStep, EndDefinition, EndState, HitInput, OverrideInput, PushedEnd, PushedVehicle,
    anticlimber_of, buffer_curve, buffer_height, crush_of, hit, override_of, pushed_forces, pushed_ratio,
    running_gear_reach,
};
use rsz_dynamics::coupler::{
    Hysteresis, PairInput, PairState, SpringCurve, Stop, series, solid_hit_loss, strength_scatter,
    weaker_link,
};
use rsz_dynamics::derailment::{
    self, Monitor, Outcome, Suspension, VehicleClass, body_acceleration, climbing_speed, contact_spacing,
    coupling_angle, curve_speed, default_centre_of_gravity, flange_forces, limit_answers_for,
    limited_verdict, line_acceleration, line_curvature, loaded_centre_of_gravity, nadal_limit,
    overturning_speed, unloading_ratio,
};
use rsz_dynamics::diesel_cooling::{CoolingConfig, CoolingControl, CoolingInput, DieselCooling};
use rsz_dynamics::induction_motor::{
    Converter, DriveInput, DriveLimits, DriveOutput, InductionMotor, InductionMotorConfig, SwitchingRow,
    Traction, Winding,
};
use rsz_dynamics::joint_jolt::{self, Shake};
use rsz_dynamics::road_motion::{self, Demand, Limits};
use rsz_dynamics::series_motor::{Froelich, SeriesMotor, WindingHeat};
use rsz_dynamics::weather::{self, BrakeMaterial, BrakeState, BrakeWeather, Railhead, Settings, WireIce};
use std::f64::consts::PI;
use train::{Load, Train, wagon};

const EXPECTED: &str = include_str!("reference/expected.txt");
/// The relative difference the last bits of the functions of the two mathematical libraries may make.
const TOLERANCE: f64 = 1e-11;

/// The cases of a section: the port gives the values of each, in the order of the original.
fn check(section: &str, run: impl Fn(&mut Draw, &mut Vec<f64>)) {
    check_within(section, TOLERANCE, run);
}

fn check_within(section: &str, tolerance: f64, run: impl Fn(&mut Draw, &mut Vec<f64>)) {
    let other = std::env::var("RSZ_DYNAMICS_REFERENCE").ok();
    let text = other.map_or_else(
        || EXPECTED.to_owned(),
        |path| std::fs::read_to_string(path).expect("the file of RSZ_DYNAMICS_REFERENCE"),
    );
    let mut draw = Draw::new(section);
    let mut cases = 0;
    for line in text.lines() {
        let mut words = line.split(' ');
        if words.next() != Some(section) {
            continue;
        }
        let case = words.next().expect("the number of the case");
        let expected: Vec<f64> = words
            .map(|word| f64::from_bits(u64::from_str_radix(word, 16).expect("the bits of a number")))
            .collect();
        let mut actual = Vec::new();
        run(&mut draw, &mut actual);
        assert_eq!(
            actual.len(),
            expected.len(),
            "{section} {case}: the number of the values"
        );
        for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
            let same = actual == expected
                || (actual.is_nan() && expected.is_nan())
                || (actual - expected).abs() <= tolerance * actual.abs().max(expected.abs()).max(1e-3);
            assert!(
                same,
                "{section} {case}, value {index}: {actual:e}, the original {expected:e}"
            );
        }
        cases += 1;
    }
    assert!(cases > 0, "no case of {section}");
}

fn code(flags: [(bool, f64); 2]) -> f64 {
    flags
        .iter()
        .map(|(set, value)| if *set { *value } else { 0.0 })
        .sum()
}

#[test]
fn springs() {
    check("springs", |r, out| {
        let (a, b, deflection) = (r.spring(), r.spring(), r.range(0.0, 0.3));
        out.extend([
            a.force(deflection),
            a.deflection(a.force(deflection)),
            a.energy(deflection),
        ]);
        let split = series(&a, &b, deflection);
        out.extend([split.force, split.first, split.second]);
        let mut device = Hysteresis::default();
        let transition = 3.0 * a.end_force() / a.travel;
        let mut at = 0.0;
        for _ in 0..20 {
            at = f64::max(at + r.range(-0.02, 0.025), 0.0);
            out.push(device.update(at, a.force(at), 0.5 * a.force(at), transition));
        }
        for end in End::BOTH {
            out.push(strength_scatter(&format!("wagon{}", r.below(1000)), end));
        }
    });
}

#[test]
fn pairs() {
    check("pairs", |r, out| {
        let (a, b) = (r.end(), r.end());
        let mut state = PairState::default();
        let mut input = PairInput {
            coupled: r.unit() < 0.8,
            adapter: r.unit() < 0.2,
            damage: r.unit() < 0.8,
            ..PairInput::default()
        };
        let stop = |state: &PairState| match state.stop {
            Stop::None => 0.0,
            Stop::DrawGear => 1.0,
            Stop::Buffers => -1.0,
        };
        for _ in 0..25 {
            input.gap_rate = r.range(-2.0, 2.2);
            input.gap += input.gap_rate * 0.03;
            let result = state.update(&a, &b, &input);
            let flags = code([(result.overloaded, 10.0), (result.broken, 100.0)]);
            out.extend([
                result.force,
                result.buffers_deflection,
                state.elongation,
                stop(&state) + flags,
            ]);
        }
        let velocity = r.range(-0.5, 2.0);
        let mass = r.range(1e4, 1e5);
        let impact = state.impact(&a, &b, velocity, mass, 4e4);
        out.extend([
            impact.force,
            code([(impact.broken, 1.0), (impact.crushed, 2.0)]),
            state.stop_force,
        ]);
        out.extend([solid_hit_loss(&a, &b), weaker_link(&a, &b).ultimate]);
    });
}

fn draw_hit(r: &mut Draw, out: &mut Vec<f64>) {
    let mut end = || EndState {
        curve: r.kind().default_crush(),
        crush: r.zero_or(0.5, 0.0, 2.0),
    };
    let (a, b) = (end(), end());
    let velocity = r.range(0.0, 25.0);
    let mut input = HitInput {
        velocity,
        mass1: r.range(1e4, 1.2e5),
        mass2: if r.unit() < 0.2 { 1e12 } else { r.range(1e4, 1.2e5) },
        restitution: r.range(0.0, 0.5),
        stiffness: r.range(5e7, 3e8),
        springs: r.range(0.0, 2e6),
        dt: r.range(0.002, 0.03),
        start_velocity: if r.unit() < 0.5 {
            None
        } else {
            Some(velocity + r.range(0.0, 0.3))
        },
        ..HitInput::default()
    };
    let budget = r.range(0.0, 3e6);
    if r.flag() {
        input.budget = budget;
    }
    match hit(&a, &b, &input) {
        None => out.push(0.0),
        Some(hit) => {
            out.push(code([(true, 1.0), (hit.spent, 2.0)]));
            out.extend([
                hit.impulse,
                hit.velocity,
                hit.force,
                hit.duration,
                hit.crush1,
                hit.crush2,
                hit.work,
            ]);
        }
    }
    let from = r.range(0.0, 2.0);
    out.push(a.curve.energy(from, from + r.range(0.0, 2.0)));
}

#[test]
fn hits() {
    check("hits", |r, out| {
        draw_hit(r, out);
        let mut contact = ContactEnergy::default();
        for _ in 0..20 {
            contact.update(&ContactStep {
                pressed: r.unit() < 0.95,
                solid: r.unit() < 0.2,
                closing: r.range(-1.0, 2.0),
                force: r.range(0.0, 1e6),
                compression: r.range(0.0, 0.1),
                dt: 0.01,
            });
        }
        out.extend([contact.absorbed(), contact.budget(4e4, r.range(0.0, 3.0), 6e4)]);

        let climbs = override_of(&OverrideInput {
            crush1: r.range(0.0, 1.0),
            crush2: r.range(0.0, 1.0),
            mass1: r.range(1e4, 1e5),
            mass2: r.range(1e4, 1e5),
            height1: r.range(0.94, 1.06),
            height2: r.range(0.94, 1.06),
            derailed1: r.unit() < 0.2,
            derailed2: r.unit() < 0.2,
            anticlimber1: r.flag(),
            anticlimber2: r.flag(),
            zone1: r.range(0.0, 1.0),
            zone2: r.range(0.0, 1.0),
        });
        out.push(code([(climbs.first, 1.0), (climbs.second, 2.0)]));

        let vehicle = PushedVehicle {
            mass: r.range(1e4, 1e5),
            axles: 2 * (1 + r.below(3)),
            length: r.range(9.0, 25.0),
            pivots: r.range(4.0, 17.0),
            axle_base: r.range(1.8, 6.0),
        };
        let end = PushedEnd {
            force: r.range(-1e5, 4e6),
            other_length: r.range(9.0, 25.0),
            crush: r.range(-0.5, 0.5),
        };
        let radius = r.zero_or(0.5, 150.0, 2000.0);
        let wheel = pushed_forces(&vehicle, &end, radius);
        out.extend([wheel.y, wheel.q, pushed_ratio(&vehicle, &end, radius)]);
    });
}

#[test]
fn definitions() {
    check("definitions", |r, out| {
        let flag = |r: &mut Draw| {
            let value = r.flag();
            r.flag().then_some(value)
        };
        let definition = EndDefinition {
            peak: r.maybe(-1e6, 5e6),
            plateau: r.maybe(-1e6, 4e6),
            onset: r.maybe(-0.1, 0.2),
            densify: r.maybe(-0.1, 1.5),
            hardening: r.maybe(-1.0, 4.0),
            ceiling: r.maybe(-1e6, 8e6),
            limit: r.maybe(-1.0, 4.0),
            crash_zone: flag(r),
            anticlimber: flag(r),
            buffer_height: r.maybe(-1.0, 1.2),
            buffers: None,
        };
        let kind = r.kind();
        let curve = crush_of(&definition, kind);
        out.extend([curve.peak, curve.plateau, curve.onset, curve.densify]);
        out.extend([curve.hardening, curve.ceiling, curve.limit]);
        out.push(f64::from(u8::from(anticlimber_of(&definition, kind))));
        out.push(buffer_height(&definition, kind, r.range(-0.2, 1.5)));
        let category = r.category();
        out.push(buffer_curve(category, r.range(0.0, 0.9)).stiffness);
        let (length, pivots) = (r.range(10.0, 25.0), r.range(2.0, 17.0));
        out.push(running_gear_reach(length, pivots, r.range(1.7, 6.0), 0.6, 0.8).unwrap_or(-1.0));
    });
}

fn outcome(outcome: Outcome) -> f64 {
    match outcome {
        Outcome::None => 0.0,
        Outcome::OffRails => 1.0,
        Outcome::Overturned => 2.0,
    }
}

#[test]
fn derailments() {
    check("derailments", |r, out| {
        let (vehicle, track) = (r.vehicle(), r.track());
        let velocity = r.range(-60.0, 60.0);
        let centre = vehicle.centre_of_gravity;
        let forces = flange_forces(&vehicle, &track, velocity);
        let acceleration = body_acceleration(&vehicle, &track, velocity);
        out.extend([forces.lateral, forces.y, forces.q, acceleration]);
        let spacing = contact_spacing(track.gauge);
        out.push(unloading_ratio(
            acceleration,
            centre,
            spacing,
            &Suspension::default(),
        ));
        out.extend([line_curvature(&track), line_acceleration(&track, velocity)]);
        out.push(coupling_angle(
            vehicle.length,
            vehicle.ends[End::Front].other_length,
            track.radius,
        ));
        out.push(overturning_speed(track.radius, track.cant, centre, track.gauge));
        out.push(climbing_speed(&vehicle, &track).unwrap_or(-1.0));
        out.push(curve_speed(&vehicle, &track, 60.0).unwrap_or(-1.0));
        let height = r.range(1.0, 5.0);
        let class = if r.flag() {
            VehicleClass::Powered
        } else {
            VehicleClass::Unpowered
        };
        let empty = default_centre_of_gravity(height, class);
        let load = r.range(0.0, 6e4);
        let (share, floor) = (r.range(0.0, 1.2), r.range(0.0, 1.3));
        out.extend([
            empty,
            loaded_centre_of_gravity(empty, 2e4, load, share, floor, height),
        ]);
        let angle = r.range(1.0, 1.4);
        out.push(nadal_limit(angle, r.range(0.1, 0.5)));

        let mut monitor = Monitor::default();
        let mut speed = velocity.abs();
        for _ in 0..6 {
            speed += r.range(-1.0, 3.0);
            let verdict = monitor.update(&vehicle, &track, speed, r.range(0.0, 1.0));
            let limit = r.range(-20.0, 160.0);
            let held = limit_answers_for(&verdict, &vehicle, &track, speed, limit);
            let left: derailment::Verdict = limited_verdict(&verdict, held, speed, limit);
            out.push(
                outcome(verdict.outcome) + 10.0 * f64::from(u8::from(held)) + 100.0 * outcome(left.outcome),
            );
            out.push(verdict.flange_ratio);
        }
    });
}

const STOPS: [&str; 8] = [
    "rigid",
    "buffered",
    "buffered;45",
    "hydraulic",
    "hydraulic;200;0.4",
    "friction",
    "friction;4;3;2",
    "friction;8;10",
];

fn draw_contact(r: &mut Draw) -> ContactInput {
    let kind = r.kind();
    let mass = r.range(1e4, 5e5);
    let crush = if r.unit() < 0.8 { 0.0 } else { r.range(0.0, 0.5) };
    let buffers = if r.unit() < 0.2 {
        SpringCurve::new(2.5e7, 0.02, 0.0)
    } else {
        buffer_curve(r.category(), 0.5)
    };
    let mut input = ContactInput {
        mass,
        vehicle_end: EndState {
            curve: kind.default_crush(),
            crush,
        },
        buffers,
        vehicle_capacity: buffers.energy(buffers.travel),
        vehicle_height: r.range(0.9, 1.1),
        anticlimber: r.unit() < 0.3,
        zone: r.range(0.0, 1.0),
        stiffness: r.range(5e7, 3e8),
        dt: r.range(0.004, 0.03),
        penetration: -0.01,
        ..ContactInput::default()
    };
    let budget = r.range(0.0, 1e6);
    if r.unit() < 0.3 {
        input.budget = budget;
    }
    input.closing = r.range(0.2, 14.0);
    input
}

#[test]
fn stops() {
    check("stops", |r, out| {
        let stop = Definition::from_attribute(STOPS[r.below(8) as usize]).unwrap();
        let mut input = draw_contact(r);
        let mut state = StopState::default();
        let push = r.range(0.0, 1e5) / input.mass;
        for step in 0..150 {
            let result = contact(&stop, &mut state, &input);
            if step < 40 && step % 4 == 0 {
                let flags = code([(result.touched, 10.0), (result.climbed, 100.0)]);
                let told = f64::from(result.outcome.code()) + flags;
                out.extend([result.velocity, result.force, result.impulse, told]);
            }
            input.vehicle_end.crush += result.vehicle_crush;
            input.penetration += result.travel;
            input.closing = result.velocity + push * input.dt;
            if result.climbed {
                out.push(result.residual);
                break;
            }
        }
        out.extend([input.closing, input.penetration, input.vehicle_end.crush]);
        out.extend([
            state.absorber,
            state.slid,
            state.crush,
            state.peak_force,
            state.absorbed,
        ]);
        let over = after_override(&stop, &mut StopState::default(), input.mass, r.range(-1.0, 15.0));
        out.extend([over.velocity, over.residual, f64::from(over.outcome.code())]);
    });
}

#[test]
fn rides() {
    check("rides", |r, out| {
        let v_max = r.range(0.0, 200.0);
        let speed = r.range(0.0, 220.0);
        let jolt = joint_jolt::strength(v_max, speed, r.below(140) as i32 - 5);
        out.extend([jolt, Shake::on_plain_track(jolt).vertical]);
        out.push(Shake::on_switch(jolt, r.below(4) as usize).horizontal);

        let limits = Limits::new(r.range(500.0, 20000.0), v_max);
        let mut velocity = r.range(0.0, 30.0);
        for _ in 0..12 {
            let demand = Demand {
                speed: r.zero_or(0.2, 0.0, 30.0),
                acceleration: r.range(-9.0, 3.0),
                power: r.flag(),
            };
            let outside = r.range(-1.5, 1.5);
            velocity += road_motion::acceleration(velocity, &demand, &limits, 0.5, outside) * 0.5;
            out.push(velocity);
        }
    });
}

#[test]
fn weather_in_the_physics() {
    use BrakeMaterial::{CastIron, Composite, Disc};
    let s = Settings::default();
    check("weather", |r, out| {
        let rail = Railhead {
            water: r.single(0.0, 1.0),
            dirt: r.single(0.0, 1.0),
            ice: r.single(0.0, 1.0),
            leaves: r.single(0.0, 1.0),
        };
        let snow = r.zero_or(0.5, 0.0, 0.04);
        let since = r.range(0.0, 3000.0);
        let factor = weather::adhesion_factor(&s, &rail, snow, r.flag().then_some(since));
        out.extend([
            factor,
            weather::sanded(&s, 0.15 * factor, 0.15, r.range(1.0, 1.5)),
        ]);
        let mut brakes = BrakeState::default();
        for _ in 0..40 {
            let weather = BrakeWeather {
                rain: r.zero_or(0.5, 0.0, 1.0),
                snow: r.zero_or(0.5, 0.0, 1.0),
                temperature: r.range(-15.0, 10.0),
            };
            let speed = r.range(0.0, 40.0);
            brakes.update(&weather, speed, r.zero_or(0.8, 0.0, 1e5), 4e4, 30.0);
        }
        let material = [CastIron, Composite, Disc][r.below(3) as usize];
        out.extend([brakes.water, brakes.ice, brakes.friction_factor(&s, material)]);
        let density = weather::air_density(r.range(-40.0, 50.0));
        let (velocity, along, across) = (r.range(-40.0, 40.0), r.range(-20.0, 20.0), r.range(-20.0, 20.0));
        let yaw = f64::from(s.wind_yaw);
        out.extend([
            density,
            weather::aerodynamic_force(3.0, velocity, along, across, density, yaw),
        ]);
        let length = r.range(30.0, 75.0);
        out.push(weather::wire_sway(
            &s,
            length,
            2.0 * across,
            r.range(0.0, 0.01),
            density,
        ));
        let wire = WireIce {
            glaze: r.range(-0.001, 0.005),
            rime_hard: r.range(-0.001, 0.005),
            rime_soft: r.range(-0.001, 0.005),
            wet_snow: r.range(-0.001, 0.005),
        };
        let ice = weather::contact_ice(&s, &wire);
        out.extend([ice, weather::arc_strength(r.range(-800.0, 800.0))]);
        out.push(weather::break_rate(
            &s,
            ice,
            r.range(0.0, 1.0),
            velocity,
            r.flag(),
        ));
        out.push(weather::break_length(&s, ice, r.range(0.0, 1.0)));
        let track = r.single(0.05, 0.4);
        out.push(weather::plain_friction(track, r.single(0.5, 1.5), 0.85));
    });
}

#[test]
fn wheelsets() {
    check("wheelsets", |r, out| {
        let config = AdhesionConfig {
            pivot_height: Some(r.zero_or(0.5, 0.5, 1.0)),
            speed: Some(SpeedLaw {
                a: 0.161,
                b: if r.flag() { 0.0 } else { 7.5 },
                c: 44.0,
            }),
            ..AdhesionConfig::default()
        };
        let mut input = AdhesionInput {
            radius: r.range(0.4, 0.65),
            inertia: r.range(80.0, 400.0),
            weight: r.range(2e5, 1.2e6),
            ..AdhesionInput::default()
        };
        let count = 1 + r.below(8);
        input.wheelsets = count as usize;
        input.powered = 1 + r.below(count) as usize;
        input.dt = 0.01;
        input.pivot_base = r.range(6.0, 12.0);
        input.bogie_base = r.range(2.0, 4.0);
        let shares = vec![2.0; input.wheelsets];
        if r.unit() < 0.3 {
            input.force_shares = Some(ForceShares {
                shares: &shares,
                divisor: 2.0 * f64::from(count),
            });
        }
        input.rail = config.rail(r.range(0.0, 0.2), r.flag());
        input.speed = r.range(-5.0, 40.0);
        input.tractive_force = r.range(-2e5, 5e5);
        input.brake_force = r.zero_or(0.5, 0.0, 4e5);
        let mut adhesion = WheelsetAdhesion::default();
        for step in 0..60 {
            let force = adhesion.update(&config, &input);
            if step % 10 == 0 {
                out.push(force);
            }
        }
        out.extend([
            adhesion.rim_speed(input.speed),
            f64::from(u8::from(adhesion.is_slipping())),
        ]);
        out.push(config.speed_factor(input.speed));
        out.extend(adhesion.wheelsets().iter().map(|wheelset| wheelset.load));
    });
}

#[test]
fn cooling() {
    let config = CoolingConfig::default();
    check("cooling", |r, out| {
        let mut cooling = DieselCooling::at(r.range(0.0, 90.0));
        let mut input = CoolingInput {
            ambient: r.range(-30.0, 40.0),
            dt: r.range(0.01, 5.0),
            ..CoolingInput::default()
        };
        for _ in 0..4 {
            input.fuel = r.range(0.0, 0.12);
            input.shaft_power = r.range(-1e4, 1.5e6);
            input.engine_rpm = r.zero_or(0.2, 300.0, 800.0);
            input.speed = r.range(-30.0, 30.0);
            let automatic = r.unit() < 0.7;
            let manual = CoolingControl::Manual {
                water_shutters: r.flag(),
                oil_shutters: r.flag(),
                fan: r.flag(),
            };
            input.control = if automatic {
                CoolingControl::Automatic
            } else {
                manual
            };
            input.air = r.unit() < 0.9;
            input.heater = r.unit() < 0.3;
            for _ in 0..60 {
                cooling.update(&config, &input);
            }
            out.extend([cooling.engine_water, cooling.oil, cooling.oil_water]);
            out.extend([cooling.fan_rpm, cooling.fan_power(&config)]);
            out.push(code([
                (cooling.engine_shutters, 1.0),
                (cooling.oil_shutters, 2.0),
            ]));
        }
    });
}

#[test]
fn motors() {
    check("motors", |r, out| {
        let mut m = SeriesMotor {
            flux_saturation: r.range(2.0, 6.0),
            flux_knee: r.range(200.0, 600.0),
            flux_slope: r.range(0.0, 0.002),
            armature_reaction: r.range(0.0, 0.1),
            resistance: r.range(0.02, 0.2),
            idle_loss: r.range(0.0, 8e3),
            load_loss: r.range(0.0, 5e3),
            rated_speed: r.range(400.0, 1000.0),
            rated_current: r.range(300.0, 900.0),
            ..SeriesMotor::default()
        };
        if r.flag() {
            m.froelich = Some(Froelich {
                slope: 0.012,
                bend: 0.002,
            });
            m.flux_residual = 0.05;
        }
        let current = r.range(-1200.0, 1200.0);
        let share = r.range(0.2, 1.0);
        let omega = r.range(-150.0, 150.0);
        let temperature = r.range(-20.0, 150.0);
        out.extend([m.flux(current, share), m.flux_slope_at(current, share)]);
        out.extend([m.field_flux(current), m.field_flux_slope(current)]);
        out.extend([
            m.armature_resistance(temperature),
            m.field_resistance(temperature),
        ]);
        out.extend([m.resistance(share, temperature), m.brush_drop(current)]);
        out.extend([
            m.losses(omega, current, share),
            m.loss_moment(omega, current, share),
        ]);
        out.push(m.moment(current, omega, share));
        out.push(m.heat(temperature, current, share, 20.0, r.flag(), 0.5));
        out.push(m.heat_winding(&WindingHeat {
            temperature,
            heat: 7e3,
            rated_heat: 9e3,
            rise: 110.0,
            ambient: 20.0,
            cooling: 0.25,
            dt: 1.0,
        }));
    });
}

fn draw_drive(r: &mut Draw) -> InductionMotorConfig {
    let mut config = InductionMotorConfig {
        winding: Winding {
            current_per_slip: r.range(50.0, 200.0),
            max_slip_frequency: r.range(1.0, 5.0),
            pole_pairs: 2.0,
            volts_per_hertz: r.range(15.0, 40.0),
            torque_per_current: r.range(20.0, 60.0),
            field_current_ratio: r.range(1.0, 2.0),
        },
        converter: Converter {
            max_link_voltage: r.range(1000.0, 3000.0),
            braking_link_voltage: r.range(1000.0, 3000.0),
            voltage_drop: r.range(0.0, 50.0),
            no_load_current: r.range(0.0, 30.0),
            volts_per_hertz: r.range(15.0, 40.0),
            braking_volts_per_hertz: r.range(15.0, 40.0),
        },
        traction: Traction {
            starting_force: r.range(100.0, 400.0),
            force_drop_per_speed: r.range(0.0, 1.0),
            max_power: r.range(1000.0, 7000.0),
            max_current: r.range(500.0, 5000.0),
            ..Traction::default()
        },
        ..InductionMotorConfig::default()
    };
    config.braking.max_force = r.range(50.0, 250.0);
    config.braking.max_power = r.range(1000.0, 6000.0);
    config.log_force = r.flag();
    config.inverter_count = 1 + r.below(4);
    config
}

#[test]
fn induction() {
    let rows = |r: &mut Draw, count: u32, apart: f64| -> Vec<SwitchingRow> {
        let row = |index| SwitchingRow {
            supply: apart * f64::from(index),
            switching: r.range(200.0, 1500.0),
        };
        let rows = (0..count).map(row);
        // behind a table with all its rows counted the original has an empty one
        rows.chain((count > 0).then(SwitchingRow::default)).collect()
    };
    check("induction", |r, out| {
        let mut config = draw_drive(r);
        let mut motor = InductionMotor::new(&config);
        motor.inverters[0].fails_driving = r.unit() < 0.2;
        let count = 1 + r.below(5);
        config.switching = rows(r, count, 15.0);
        let count = if r.flag() { 0 } else { 2 };
        config.braking_switching = rows(r, count, 30.0);
        let (gear_ratio, transmission_efficiency) = (r.range(2.0, 6.0), r.range(0.9, 1.0));
        let wheel_diameter = r.range(0.8, 1.25);
        let powered_axles = 2 + 2 * r.below(2);
        let direction = if r.flag() { 1.0 } else { -1.0 };
        let genset_power_limit = if r.unit() < 0.8 {
            None
        } else {
            Some(r.range(100.0, 2000.0))
        };
        let mut velocity = r.range(-50.0, 50.0);
        for _ in 0..4 {
            let voltage = r.range(1500.0, 3600.0);
            let braking = r.flag();
            let share = if braking { -r.unit() } else { r.unit() };
            let slipping = r.unit() < 0.1;
            let mut output = DriveOutput::default();
            for _ in 0..100 {
                velocity += 0.002 * if braking { -1.0 } else { 1.0 };
                motor.follow(&config, share, braking, slipping, 0.01);
                output = motor.update(
                    &config,
                    &DriveInput {
                        voltage,
                        braking,
                        velocity,
                        speed: velocity.abs() * 3.6,
                        direction,
                        direction_active: direction,
                        turns: velocity / (PI * wheel_diameter) * gear_ratio,
                        gear_ratio,
                        transmission_efficiency,
                        powered_axles,
                        wheel_diameter,
                        genset_power_limit,
                        limits: DriveLimits::default(),
                    },
                );
            }
            let state = &motor.state;
            // this older original counts the power of the inverters which are out too (MaSzyna-EU07/maszyna#1347)
            let of_all = if motor.inverter_ratio > 0.0 {
                output.engine_power / motor.inverter_ratio
            } else {
                output.engine_power
            };
            out.extend([output.force, output.motor_current, of_all, output.wheel_moment]);
            out.extend([
                motor.force_share,
                state.full_force,
                state.max_force,
                state.force,
                state.line_current,
            ]);
            out.extend([
                state.supply_frequency,
                state.flux,
                state.power_limit,
                state.mechanical_power,
            ]);
            out.extend([state.efficiency, motor.switching_frequency]);
        }
    });
}

/// 40 wagons pulled for 15 s and braked for 15 s more, or the first five of them running into the others. The rounding of
/// the two compilers grows through 3000 steps of the hysteresis of 39 couplings, hence the wider tolerance.
#[test]
fn a_train() {
    check_within("train", 1e-6, |r, out| {
        let start = r.range(0.0, 15.0);
        let struck = r.flag();
        let wagons = (0..40)
            .map(|_| {
                let mass = r.range(1.5e4, 8e4);
                let mut wagon = wagon(mass, r.range(10.0, 20.0));
                for end in End::BOTH {
                    wagon.ends[end].damping = r.range(3e4, 8e4);
                }
                wagon
            })
            .collect();
        let mut train = Train::new(wagons, if struck { -start } else { start }, 0.02);
        let mut pull = 0.0;
        if struck {
            train.part_behind(4, 5.0 - 0.02);
            for wagon in &mut train.wagons[5..] {
                wagon.velocity = 0.0;
            }
        } else {
            pull = r.range(5e4, 4e5);
        }
        let brake = r.range(0.0, 0.8);
        for step in 0..3000 {
            let braking = step >= 1500;
            train.step(|index| {
                // the brakes come on along the train at 250 m/s
                let since = (f64::from(step) - 1500.0) * PHYSICS_DT - index as f64 * 15.0 / 250.0;
                let share = if braking {
                    (since / 3.0).clamp(0.0, 1.0) * brake
                } else {
                    0.0
                };
                Load {
                    push: if index == 0 && !braking { pull } else { 0.0 },
                    retardation: 0.02 + share,
                }
            });
            if step % 300 == 299 {
                out.extend([train.momentum(), train.wagons[0].x, train.wagons[39].x]);
                out.extend([train.joints[20].state.draw_gear.force, train.crushed()]);
            }
        }
    });
}
