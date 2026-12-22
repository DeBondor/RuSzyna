// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_bufferstop.cpp
use super::*;
use crate::collision::{BufferCategory, CRUSH_MARK, EndState, HitInput, VehicleKind, buffer_curve, hit};
use crate::coupler::SpringCurve;
use crate::num::testing::{approx, approx_eps};
use proptest::prelude::*;

const KMH: f64 = 1.0 / 3.6;

/// A vehicle end against a stop: its mass and crush curve, the buffers of EN 15551 category A.
fn vehicle_end(mass: f64, kind: VehicleKind) -> ContactInput {
    ContactInput {
        mass,
        vehicle_end: EndState {
            curve: kind.default_crush(),
            crush: 0.0,
        },
        buffers: buffer_curve(BufferCategory::A, 0.0),
        vehicle_capacity: 2.0 * BufferCategory::A.rating().energy,
        vehicle_height: 1.04,
        anticlimber: kind == VehicleKind::CrashZone,
        zone: kind.default_crush().densify,
        dt: 0.01,
        ..ContactInput::default()
    }
}

/// A rigid impactor, without buffers: as the FEM model of the stop has it.
fn impactor(mass: f64, kind: VehicleKind) -> ContactInput {
    ContactInput {
        buffers: SpringCurve::new(1.0, 0.0, 0.0),
        vehicle_capacity: 0.0,
        ..vehicle_end(mass, kind)
    }
}

#[derive(Default)]
struct Run {
    stop: StopState,
    worst: StopOutcome,
    /// The vehicle leaves at, towards the stop, m/s.
    velocity: f64,
    peak: f64,
    vehicle_crush: f64,
    work: f64,
    /// The most of the stroke used, m.
    absorber: f64,
    climbed: bool,
    /// The velocity the vehicle went on past the stop at, after riding up or through it, m/s.
    exit: f64,
}

/// The vehicle runs into the stop at the speed from 1 cm before it, step by step as the game steps it, until it leaves the
/// stop again, rides up it or goes on past it.
fn run(stop: &Definition, mut input: ContactInput, speed: f64) -> Run {
    let mut result = Run::default();
    input.closing = speed;
    input.penetration = -0.01;
    let mut touched = false;
    let steps = (120.0 / input.dt).ceil() as usize;
    for _ in 0..steps {
        let step = contact(stop, &mut result.stop, &input);
        result.worst = result.worst.worse(step.outcome);
        result.peak = result.peak.max(step.force);
        result.vehicle_crush += step.vehicle_crush;
        result.work += step.work;
        result.absorber = result.absorber.max(result.stop.absorber);
        input.closing = step.velocity;
        input.penetration += step.travel;
        input.vehicle_end.crush += step.vehicle_crush;
        if step.climbed || result.stop.is_spent() {
            result.climbed = step.climbed;
            result.exit = step.residual;
            break;
        }
        if touched && !step.touched && result.stop.absorber == 0.0 {
            // gone off the stop, the absorber of a hydraulic one following it out
            break;
        }
        touched = touched || step.touched;
    }
    result.velocity = input.closing;
    result
}

/// The lowest speed \[km/h\], in steps of a quarter, the vehicle rides up the stop at.
fn ride_up_speed(stop: &Definition, input: &ContactInput) -> Option<f64> {
    (16..=80)
        .map(|quarter| 0.25 * f64::from(quarter))
        .find(|speed| run(stop, *input, speed * KMH).climbed)
}

fn read(value: &str) -> Definition {
    Definition::from_attribute(value).unwrap()
}

#[test]
fn a_kind_alone_in_the_attribute_is_its_preset() {
    let stop = read("rigid");
    assert_eq!(stop, Definition::preset(StopKind::Rigid));
    assert_eq!(stop.setback, 0.0);
    approx(stop.height, 0.96);
    // none opts the end out
    assert_eq!(read("none").kind, StopKind::None);
    assert_eq!(read(" Buffered ; 30 ").buffer_energy, 30.0e3);
}

#[test]
fn a_friction_stop_in_the_attribute_has_the_elements_and_the_run_out_its_face_that_far_before_the_end() {
    let stop = read("friction;6;8");
    approx(stop.friction_force(0.0), 240.0e3);
    approx(stop.runout, 8.0);
    approx(stop.setback, 8.0);
    // a face nearer the end leaves less of the run-out
    approx(read("friction;6;8;5").runout, 5.0);
}

#[test]
fn a_hydraulic_stop_in_the_attribute_has_the_energy_over_the_stroke() {
    let stop = read("hydraulic;336;0.6");
    approx(stop.absorber_force, 560.0e3);
    approx(stop.absorber_stroke, 0.6);
    // the setback alone, past the end
    approx(read("rigid;;;-0.5").setback, -0.5);
}

#[test]
fn what_isnt_a_stop_in_the_attribute() {
    use AttributeError as E;
    let fails = |value: &str| Definition::from_attribute(value).unwrap_err();
    assert_eq!(fails("foo"), E::UnknownKind("foo".to_owned()));
    assert_eq!(fails(""), E::UnknownKind(String::new()));
    assert_eq!(fails("friction;6;-8"), E::NotPositive("-8".to_owned()));
    assert_eq!(fails("hydraulic;336;0"), E::NotPositive("0".to_owned()));
    assert_eq!(fails("friction;six;8"), E::NotANumber("six".to_owned()));
    assert_eq!(fails("rigid;;;x"), E::NotANumber("x".to_owned()));
    assert_eq!(fails("rigid;;;inf"), E::NotANumber("inf".to_owned()));
    assert_eq!(fails("rigid;1;2;3;4"), E::TooManyFields);
    assert_eq!(fails("buffered;1e308"), E::TooLarge);
    // a friction stop whose face stands at the end or past it has no run-out to slide over: it would hold as its base
    // frame, harder than a rigid stop
    assert_eq!(fails("friction;;;0"), E::NoRunout);
    assert_eq!(fails("friction;6;8;-0.5"), E::NoRunout);
    assert!(Definition::from_attribute("friction;6;8;0.5").is_ok());
}

#[test]
fn the_brake_elements_of_a_sliding_stop_hold_less_the_longer_it_slides() {
    let stop = Definition::preset(StopKind::Friction);
    for (slid, force) in [
        (0.0, 240.0e3),
        (4.9, 240.0e3),
        (6.0, 216.0e3),
        (10.0, 192.0e3),
        (14.0, 168.0e3),
    ] {
        approx(stop.friction_force(slid), force);
    }
    // over the 8 m of its run-out the 1848 kJ of the calculation of Rawie 10 EB
    let work: f64 = (0..8000)
        .map(|index| stop.friction_force((f64::from(index) + 0.5) * 0.001) * 0.001)
        .sum();
    approx_eps(work, 1848.0e3, 0.001);
}

#[test]
fn a_locomotive_shunting_into_a_rigid_stop() {
    let stop = Definition::preset(StopKind::Rigid);
    for speed in [3.0, 5.0] {
        let hit = run(&stop, vehicle_end(80.0e3, VehicleKind::Locomotive), speed * KMH);
        assert!(hit.stop.crush < CRUSH_MARK);
        assert_eq!(hit.vehicle_crush, 0.0);
        assert_eq!(hit.worst, StopOutcome::Held);
        assert!(!hit.climbed);
        // it bounces off its buffers, which take in at least half of the energy (EN 15551): at no more than 0.71 of its speed
        assert!(hit.velocity < 0.0);
        assert!(-hit.velocity <= 0.5_f64.sqrt() * speed * KMH);
        if speed == 3.0 {
            // its buffers take it all, under the force the stop gives at
            assert!(hit.peak < stop.frame.peak);
            assert_eq!(hit.stop.crush, 0.0);
        }
    }
}

#[test]
fn the_fem_case_of_kowalczyk_50_t_at_10_8_kmh_into_a_rigid_stop() {
    let stop = Definition::preset(StopKind::Rigid);
    let speed = 10.8 * KMH;
    let hit = run(&stop, impactor(50.0e3, VehicleKind::Locomotive), speed);
    // the FEM: it deforms by 0.18 m, 85 % of the energy going into it
    assert!((0.15..=0.25).contains(&hit.stop.crush));
    let kinetic = 0.5 * 50.0e3 * speed * speed;
    assert!((0.80..=0.90).contains(&(hit.work / kinetic)));
    assert!(!hit.climbed);
    assert_eq!(hit.worst, StopOutcome::Damaged);
    assert_eq!(hit.vehicle_crush, 0.0);
}

#[test]
fn enfield_a_unit_of_140_t_at_12_kmh_rides_up_a_rigid_stop_and_comes_to_rest_on_it() {
    let stop = Definition::preset(StopKind::Rigid);
    let hit = run(&stop, vehicle_end(140.0e3, VehicleKind::CrashZone), 12.0 * KMH);
    assert!(hit.climbed);
    assert_eq!(hit.worst, StopOutcome::RodeUp);
    assert!(!hit.stop.demolished);
    assert_eq!((hit.exit, hit.velocity), (0.0, 0.0));
}

#[test]
fn kirkby_100_t_at_47_kmh_demolish_a_rigid_stop_and_go_on() {
    let stop = Definition::preset(StopKind::Rigid);
    let input = vehicle_end(100.0e3, VehicleKind::Coach);
    let hit = run(&stop, input, 47.0 * KMH);
    assert_eq!(hit.worst, StopOutcome::Demolished);
    assert!(hit.stop.demolished);
    assert!(hit.exit > 40.0 * KMH);
    // the wreck holds nothing any more
    let mut state = hit.stop;
    let again = ContactInput {
        closing: 10.0 * KMH,
        penetration: 0.5,
        ..input
    };
    let next = contact(&stop, &mut state, &again);
    assert!(!next.touched);
    assert_eq!((next.force, next.velocity), (0.0, again.closing));
    assert!(state.demolished);
}

#[test]
fn the_speed_a_vehicle_starts_to_ride_up_a_rigid_stop_at() {
    let stop = Definition::preset(StopKind::Rigid);
    // Enfield rode up at 12 km/h; the bands guard the tuning
    let unit = ride_up_speed(&stop, &vehicle_end(140.0e3, VehicleKind::CrashZone)).unwrap();
    assert!((7.0..=10.0).contains(&unit));
    let locomotive = ride_up_speed(&stop, &vehicle_end(80.0e3, VehicleKind::Locomotive)).unwrap();
    assert!((9.0..=13.0).contains(&locomotive));
    assert!(locomotive > unit);
}

#[test]
fn a_sliding_stop_holds_a_train_of_314_t_at_10_kmh_within_its_run_out() {
    let stop = Definition::preset(StopKind::Friction);
    let hit = run(&stop, vehicle_end(314.0e3, VehicleKind::Wagon), 10.0 * KMH);
    // 1.2 MJ at 240 kN: about 5 m of the 8
    assert!((4.8..=5.4).contains(&hit.stop.slid));
    assert_eq!(hit.worst, StopOutcome::Held);
    assert!(!hit.stop.overrun);
    assert_eq!((hit.vehicle_crush, hit.stop.crush), (0.0, 0.0));
    // never more than the brake elements hold it with
    assert!(hit.peak <= stop.friction_force(0.0) * (1.0 + 1e-9));
}

#[test]
fn a_train_of_314_t_at_15_kmh_overruns_a_sliding_stop() {
    let stop = Definition::preset(StopKind::Friction);
    let mass = 314.0e3;
    let speed = 15.0 * KMH;
    let hit = run(&stop, vehicle_end(mass, VehicleKind::Wagon), speed);
    assert_eq!(hit.worst, StopOutcome::Overrun);
    assert!(hit.stop.overrun);
    approx(hit.stop.slid, stop.runout);
    // the body of the stop takes its share of the momentum as it starts off, then the elements the work of the run-out
    let start = speed * mass / (mass + stop.body_mass);
    let expected = (start * start - 2.0 * 1848.0e3 / (mass + stop.body_mass)).sqrt();
    approx_eps(hit.velocity, expected, 0.02);
}

#[test]
fn a_hydraulic_stop_takes_220_t_at_6_kmh_within_its_stroke_and_recovers() {
    let stop = Definition::preset(StopKind::Hydraulic);
    let hit = run(&stop, vehicle_end(220.0e3, VehicleKind::Wagon), 6.0 * KMH);
    assert!(hit.absorber > 0.3 && hit.absorber < stop.absorber_stroke);
    assert_eq!((hit.stop.crush, hit.vehicle_crush), (0.0, 0.0));
    assert_eq!(hit.worst, StopOutcome::Held);
    // the vehicle gone, the absorber is out again
    assert_eq!(hit.stop.absorber, 0.0);
}

#[test]
fn past_its_stroke_a_hydraulic_stop_passes_the_hit_to_the_end_of_the_coach() {
    let stop = Definition::preset(StopKind::Hydraulic);
    let hit = run(&stop, vehicle_end(300.0e3, VehicleKind::Coach), 8.0 * KMH);
    approx(hit.absorber, stop.absorber_stroke);
    // the coach end, 3 MN at its peak and 2 MN past it, gives before the base of the stop
    assert!(hit.vehicle_crush > CRUSH_MARK);
    assert!(hit.stop.crush < CRUSH_MARK);
}

#[test]
fn the_hits_dont_depend_on_the_step() {
    let rigid = Definition::preset(StopKind::Rigid);
    let friction = Definition::preset(StopKind::Friction);
    let at = |input: ContactInput, dt| ContactInput { dt, ..input };
    let fem = |dt| {
        run(
            &rigid,
            at(impactor(50.0e3, VehicleKind::Locomotive), dt),
            10.8 * KMH,
        )
    };
    let enfield = |dt| {
        run(
            &rigid,
            at(vehicle_end(140.0e3, VehicleKind::CrashZone), dt),
            12.0 * KMH,
        )
    };
    let sliding = |dt| {
        run(
            &friction,
            at(vehicle_end(314.0e3, VehicleKind::Wagon), dt),
            10.0 * KMH,
        )
    };
    let (fem1, enfield1, sliding1) = (fem(0.01), enfield(0.01), sliding(0.01));
    for dt in [0.005, 0.0025] {
        let finer = fem(dt);
        approx_eps(finer.stop.crush, fem1.stop.crush, 0.02);
        approx_eps(finer.work, fem1.work, 0.02);
        let climbing = enfield(dt);
        assert_eq!(climbing.climbed, enfield1.climbed);
        approx_eps(climbing.stop.crush, enfield1.stop.crush, 0.02);
        approx_eps(sliding(dt).stop.slid, sliding1.stop.slid, 0.02);
    }
}

#[test]
fn a_unit_with_a_central_coupler_crushes_the_stop_sooner_than_a_vehicle_with_buffers() {
    let stop = Definition::preset(StopKind::Rigid);
    let buffered = vehicle_end(80.0e3, VehicleKind::Locomotive);
    // the draft gear of the coupler: 20 mm, 500 kN; no buffers of EN 15551 at the side
    let central = ContactInput {
        buffers: SpringCurve::new(500.0e3 / 0.02, 0.02, 0.0),
        vehicle_capacity: 0.0,
        ..buffered
    };
    for speed in [6.0, 9.0] {
        assert!(run(&stop, central, speed * KMH).stop.crush > run(&stop, buffered, speed * KMH).stop.crush);
    }
}

#[test]
fn the_hit_on_the_frame_is_the_hit_of_the_end_against_the_stop_immovable() {
    let stop = Definition::preset(StopKind::Rigid);
    let state = StopState {
        crush: 0.02,
        ..StopState::default()
    };
    let mut input = vehicle_end(80.0e3, VehicleKind::Locomotive);
    input.vehicle_end.crush = 0.01;
    input.stiffness = 2.0e8;
    let adapted = frame_hit(&stop, &state, &input, 3.0, 1.1e6, 0.01, 200.0e3).unwrap();

    let hand = HitInput {
        velocity: 3.0,
        mass1: 80.0e3,
        mass2: 1e12,
        restitution: 0.4,
        // the steel of the end in series with the structure of the stop
        stiffness: 2.0e8 * 17.5e6 / (2.0e8 + 17.5e6),
        springs: 1.1e6,
        dt: 0.01,
        start_velocity: Some(3.0),
        budget: 200.0e3,
    };
    let end = EndState {
        curve: VehicleKind::Locomotive.default_crush(),
        crush: 0.01,
    };
    let frame = EndState {
        curve: stop.frame,
        crush: 0.02,
    };
    let direct = hit(&end, &frame, &hand).unwrap();
    assert_eq!(adapted.spent, direct.spent);
    for (adapted, direct) in [
        (adapted.impulse, direct.impulse),
        (adapted.velocity, direct.velocity),
        (adapted.force, direct.force),
        (adapted.crush1, direct.crush1),
        (adapted.crush2, direct.crush2),
        (adapted.work, direct.work),
    ] {
        approx(adapted, direct);
    }
}

#[test]
fn the_models_of_the_stops_by_the_name_of_the_file() {
    let rules = default_rules();
    let kind = |file: &str| match_model(file, &rules).map(|stop| stop.kind);
    assert_eq!(kind("kolejowe/koziolbeton.t3d"), Some(StopKind::Rigid));
    assert_eq!(
        kind("models/kolejowe/koziol_lublin.e3d"),
        Some(StopKind::Buffered)
    );
    assert_eq!(kind("KOLEJOWE\\KozioLOporowy"), Some(StopKind::Rigid));
    assert_eq!(kind("wiejskie/wiatrak_kozlak.t3d"), None);
    assert_eq!(kind("eng/mostymw/odbojnice_p10m_1.e3d"), None);
    assert_eq!(kind("kolejowe/semafor_2k.t3d"), None);
    assert_eq!(kind(""), None);
}

#[test]
fn the_rules_of_a_text() {
    let (own, faults) =
        read_rules("// mine\n!*pad*\r\nstop_* hydraulic 0.5\nbad_* nokind 0\nworse_* rigid far\nplain\n");
    let excluded = ModelRule {
        pattern: "*pad*".to_owned(),
        stop: None,
    };
    assert_eq!(own.len(), 3);
    assert_eq!(own[0], excluded);
    assert_eq!(match_model("x/stop_pad.t3d", &own), None);
    let stop = match_model("x/stop_a.t3d", &own).unwrap();
    assert_eq!(stop.kind, StopKind::Hydraulic);
    approx(stop.face, 0.5);
    assert_eq!(match_model("plain.t3d", &own).unwrap().kind, StopKind::Rigid);
    let told: Vec<_> = faults.iter().map(|fault| (fault.line, fault.kind)).collect();
    assert_eq!(
        told,
        [(4, RuleFaultKind::UnknownKind), (5, RuleFaultKind::NotANumber)]
    );
    assert!(wildcard("*oporow*", "kozioloporowy"));
    assert!(wildcard("a*b*c", "axxbyybc"));
    assert!(wildcard("", ""));
    assert!(!wildcard("", "a"));
    assert!(!wildcard("koziol*", "wiatrak_kozlak"));
}

#[test]
fn where_the_model_stands_at_the_end() {
    // the end at the origin, the track going out of it along +z
    let place = |x, z| Placement::new([0.0, 0.0], [0.0, 1.0], [x, z]);
    let rigid = StopModel {
        kind: StopKind::Rigid,
        face: 0.0,
    };
    let behind = place(0.3, 1.2);
    approx(behind.along, 1.2);
    assert!(behind.at_end());
    approx(behind.setback(&rigid), -1.0);
    approx(place(0.0, 0.02).setback(&rigid), -0.02);
    // a parallel track 4.5 m off, or one 5 m on
    assert!(!place(4.5, 0.0).at_end());
    assert!(!place(0.0, 5.0).at_end());
    assert!(!place(0.0, -3.5).at_end());
}

#[test]
fn what_the_scenery_is_told() {
    let mut notice = StopNotice {
        vehicle: "loco".to_owned(),
        track: "stub".to_owned(),
        outcome: StopOutcome::RodeUp,
        velocity: 12.0,
    };
    assert_eq!(notice.cell_text(), "loco rode_up stub");
    notice.track.clear();
    assert_eq!(notice.cell_text(), "loco rode_up none");
    assert_eq!(cell_name("stub"), "stub:bufferstop");
    assert_eq!(StopOutcome::Demolished.code(), 4);
    assert_eq!(StopOutcome::Held.worse(StopOutcome::RodeUp), StopOutcome::RodeUp);
    assert_eq!(
        StopOutcome::Demolished.worse(StopOutcome::Damaged),
        StopOutcome::Demolished
    );
}

proptest! {
    #[test]
    fn any_attribute_gives_a_stop_or_an_error(text in ".{0,60}", a: f64, b: f64, c: f64, kind in 0_usize..5) {
        let _ = Definition::from_attribute(&text);
        let name = StopKind::ALL[kind].name();
        if let Ok(stop) = Definition::from_attribute(&format!("{name};{a};{b};{c}")) {
            prop_assert!(stop.absorber_force.is_finite() && stop.buffer_energy.is_finite() && stop.setback.is_finite());
            // whatever it is, a vehicle hitting it comes to an end
            let mut state = StopState::default();
            for penetration in [0.05, 0.2, 1.0] {
                let input = ContactInput { closing: 5.0, penetration, ..vehicle_end(80.0e3, VehicleKind::Wagon) };
                contact(&stop, &mut state, &input);
            }
        }
    }

    #[test]
    fn any_rules_and_names_are_read(text in "(?s).{0,200}", pattern in "[a*]{0,12}", name in "[ab/.\\\\]{0,24}") {
        let (rules, _) = read_rules(&text);
        let _ = match_model(&name, &rules);
        let _ = wildcard(&pattern, &name);
    }

    #[test]
    fn a_vehicle_never_leaves_a_stop_faster_than_it_came(
        kind in 1_usize..5, mass in 5.0e3_f64..3.0e6, speed in 0.1_f64..40.0, vehicle in 0_usize..4, dt in 0.002_f64..0.05,
    ) {
        let kinds = [VehicleKind::Wagon, VehicleKind::Coach, VehicleKind::Locomotive, VehicleKind::CrashZone];
        let input = ContactInput { dt, ..vehicle_end(mass, kinds[vehicle]) };
        let hit = run(&Definition::preset(StopKind::ALL[kind]), input, speed);
        prop_assert!(hit.velocity.is_finite() && hit.velocity.abs() <= speed * (1.0 + 1e-9));
        prop_assert!(hit.exit.is_finite() && hit.exit <= speed * (1.0 + 1e-9));
        prop_assert!(hit.stop.crush.is_finite() && hit.vehicle_crush.is_finite());
    }

    #[test]
    fn no_figures_make_a_contact_panic_or_hang(kind in 0_usize..5, v: [f64; 9], dt in prop_oneof![0.0_f64..0.1, any::<f64>()]) {
        let base = vehicle_end(80.0e3, VehicleKind::Wagon);
        let input = ContactInput {
            closing: v[0], penetration: v[1], mass: v[2], vehicle_capacity: v[3], vehicle_height: v[4], zone: v[5],
            stiffness: v[6], budget: v[7], buffers: SpringCurve::new(v[8], v[0], v[1]), dt, ..base
        };
        let mut state = StopState::default();
        contact(&Definition::preset(StopKind::ALL[kind]), &mut state, &input);
        let input = ContactInput { closing: v[0], penetration: v[1], mass: v[2], dt, ..base };
        contact(&Definition::preset(StopKind::ALL[kind]), &mut state, &input);
    }
}
