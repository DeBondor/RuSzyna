// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_couplers.cpp, tests/unit/test_couplers_trains.cpp
//! Vehicles meeting, joining and parting.

#[path = "couplers/hits.rs"]
mod hits;

use rsz_core::{End, VehicleId};
use rsz_dynamics::coupler::CouplerType;
use rsz_physics::couplers::collision_speed;
use rsz_physics::couplers::coupling::{Joining, Parting, compatible_coupling, parting};
use rsz_physics::couplers::damage::damage_coupler;
use rsz_physics::couplers::state::Adapter;
use rsz_physics::event::CouplerSound;
use rsz_physics::rig::{Rig, wagon};
use rsz_physics::types::{CouplingSet, Damage};
use rsz_physics::{Event, FrameTime, Placement, Settings, VehicleCommand, VehicleDefinition, VehicleState};
use rsz_vehicle_def::fiz::{CouplerKind, Couplings, EngineKind, FizDef};

const HOOK: Couplings = Couplings::COUPLER;
const HOOK_AND_HOSE: Couplings = Couplings::COUPLER.with(Couplings::BRAKE_HOSE);

/// The wagon of the original's tests: 42.2 t, 26.8 m, with its couplers and without a brake.
fn passenger(fiz: &mut FizDef) {
    fiz.body.empty_mass = 42_200.0;
    fiz.body.length = 26.8;
    for coupler in &mut fiz.couplers.0 {
        coupler.buffer_stiffness = 9200.0e3;
        coupler.buffer_travel = 0.11;
        coupler.buffer_force = 320.0e3;
        coupler.draw_stiffness = 4500.0e3;
        coupler.draw_travel = 0.1;
        coupler.draw_force = 850.0e3;
        coupler.beta = 0.58;
    }
}

fn automatic(couplings: Couplings) -> impl Fn(&mut FizDef) {
    move |fiz| {
        passenger(fiz);
        for coupler in &mut fiz.couplers.0 {
            coupler.kind = CouplerKind::Automatic;
            coupler.automatic = couplings;
        }
    }
}

/// Two wagons on the line, the front of the second one looking at the rear of the first one from so far \[m\], with their
/// speeds forwards \[km/h\].
fn pair(
    settings: Settings,
    (first, first_speed): (&dyn Fn(&mut FizDef), f64),
    (second, second_speed): (&dyn Fn(&mut FizDef), f64),
    gap: f64,
    turned: bool,
) -> (Rig, VehicleId, VehicleId) {
    let mut rig = Rig::with(settings, 1);
    let mut put = |name: &str, change: &dyn Fn(&mut FizDef), speed: f64, turned: bool| {
        let mut fiz = wagon();
        change(&mut fiz);
        let definition = VehicleDefinition::new(name, fiz).unwrap();
        let velocity = if turned { -speed } else { speed } / 3.6;
        rig.add(
            name,
            definition,
            &Placement {
                velocity,
                ready: true,
                ..Placement::default()
            },
            gap,
            turned,
        )
    };
    let first = put("first", first, first_speed, turned);
    let second = put("second", second, second_speed, false);
    (rig, first, second)
}

fn joined(rig: &Rig, id: VehicleId, end: End) -> Couplings {
    rig.state(id).couplers[end].couplings
}

fn sounds(rig: &mut Rig) -> Vec<CouplerSound> {
    let sound = |event: Event| {
        if let Event::CouplerSound { sound, .. } = event {
            Some(sound)
        } else {
            None
        }
    };
    rig.fleet
        .take_events()
        .into_iter()
        .filter_map(|event| sound(event.event))
        .collect()
}

fn attach(
    rig: &mut Rig,
    id: VehicleId,
    end: End,
    other: VehicleId,
    other_end: End,
    couplings: Couplings,
) -> bool {
    let command = VehicleCommand::Attach {
        end,
        other,
        other_end,
        couplings,
        enforce: false,
        audible: true,
    };
    rig.fleet.command(id, command).unwrap()
}

fn going(speed: f64) -> VehicleState {
    let (rig, id, _) = pair(
        Settings::default(),
        (&passenger, speed),
        (&passenger, 0.0),
        1.0,
        false,
    );
    rig.state(id).clone()
}

#[test]
fn the_closing_speed_goes_by_the_ends_which_meet() {
    use End::{Front, Rear};
    // km/h of the first, its end, of the second, its end, how fast they close in. both forwards along their own axes
    for (first, end, second, other_end, expected) in [
        (10.0, Front, 0.0, Rear, 10.0),
        (60.0, Front, 50.0, Rear, 10.0),
        (50.0, Rear, 60.0, Front, 10.0),
        (40.0, Front, 25.0, Rear, 15.0),
        (25.0, Rear, 40.0, Front, 15.0),
        // the wagons running ahead of each other are parting
        (25.0, Front, 40.0, Rear, -15.0),
        // backing up
        (-40.0, Rear, -25.0, Front, 15.0),
        (-25.0, Front, -40.0, Rear, 15.0),
        // head-on it is the sum
        (10.0, Front, 10.0, Front, 20.0),
        (-10.0, Rear, -10.0, Rear, 20.0),
        (10.0, Rear, 10.0, Rear, -20.0),
        // a standing vehicle, whichever way it faces
        (20.0, Front, 0.0, Front, 20.0),
        (0.0, Rear, 20.0, Front, 20.0),
        (0.0, Front, 20.0, Front, 20.0),
        (-20.0, Rear, 0.0, Front, 20.0),
        (-20.0, Rear, 0.0, Rear, 20.0),
        (20.0, Rear, 0.0, Front, -20.0),
    ] {
        let speed = collision_speed(&going(first), end, &going(second), other_end);
        assert!(
            (speed - expected).abs() < 1e-9,
            "{first} {end:?}, {second} {other_end:?}: {speed}"
        );
    }
}

#[test]
fn automatic_couplers_catch_up_to_the_safe_speed() {
    let made = automatic(HOOK_AND_HOSE);
    for (speed, damage, catch) in [
        (14.9, true, true),
        (15.1, true, false),
        (30.0, true, false),
        (30.0, false, true),
    ] {
        let settings = Settings {
            crash_damage: damage,
            ..Settings::default()
        };
        // the buffers pressed in already
        let (mut rig, first, second) = pair(settings, (&made, 0.0), (&made, speed), -0.02, false);
        rig.step(FrameTime::of_steps(1));
        let expected = if catch { HOOK_AND_HOSE } else { Couplings(0) };
        assert_eq!(joined(&rig, first, End::Rear), expected, "{speed} km/h");
        assert_eq!(joined(&rig, second, End::Front), expected, "{speed} km/h");
        // coupled or refused, they don't try again until they part
        assert!(!rig.state(first).couplers[End::Rear].automatic_allowed);
        assert!(!rig.state(second).couplers[End::Front].automatic_allowed);
    }
}

#[test]
fn a_wagon_rolling_slowly_into_a_standing_one_couples_with_it() {
    let made = automatic(HOOK_AND_HOSE);
    for turned in [false, true] {
        let (mut rig, standing, moving) = pair(Settings::default(), (&made, 0.0), (&made, 5.0), 1.0, turned);
        rig.run(3.0);
        let far = if turned { End::Front } else { End::Rear };
        assert_eq!(joined(&rig, moving, End::Front), HOOK_AND_HOSE);
        assert_eq!(joined(&rig, standing, far), HOOK_AND_HOSE);
        let events = rig.fleet.take_events();
        assert!(
            events
                .iter()
                .any(|event| matches!(event.event, Event::ConsistChanged { .. })),
            "{events:?}"
        );
        // coupled, they run on together, with the half of the speed each less what the resistance took
        rig.run(10.0);
        let speeds = [moving, standing].map(|id| rig.state(id).body.velocity.abs() * 3.6);
        assert!(
            (speeds[0] / speeds[1] - 1.0).abs() < 0.05 && speeds[0] > 1.5 && speeds[0] < 2.5,
            "{speeds:?}"
        );
        assert!(rig.position(standing) - rig.position(moving) - 26.8 < 0.2);
        // the force one takes from its coupler the other one takes back on the coupler of the pair, along its own axis:
        // with the same sign for vehicles facing each other. the far ends have none
        rig.step(FrameTime::of_steps(1));
        let force = |id: VehicleId, end: End| rig.state(id).couplers[end].force;
        let (own, back) = (force(moving, End::Front), force(standing, far));
        assert!(
            back != 0.0 && own == if turned { back } else { -back },
            "{own} and {back}"
        );
        assert_eq!(
            (force(moving, End::Rear), force(standing, far.other())),
            (0.0, 0.0)
        );
    }
}

#[test]
fn a_locked_coupler_catches_again_once_the_vehicles_part() {
    let made = automatic(HOOK);
    for (gap, catch) in [(0.5, true), (-0.01, false)] {
        let (mut rig, standing, moving) = pair(Settings::default(), (&made, 0.0), (&made, 3.0), gap, false);
        // as a hit too fast or parting by hand leaves them
        rig.vehicle_mut(moving).state.couplers[End::Front].automatic_allowed = false;
        rig.vehicle_mut(standing).state.couplers[End::Rear].automatic_allowed = false;
        rig.step(FrameTime::of_steps(1));
        assert_eq!(rig.state(moving).couplers[End::Front].automatic_allowed, catch);
        for _ in 0..300 {
            rig.step(FrameTime::of_steps(1));
            let apart = rig.position(standing) - rig.position(moving) - 26.8;
            if !catch && apart > 0.05 {
                break;
            }
        }
        assert_eq!(joined(&rig, moving, End::Front) == HOOK, catch, "{gap} m");
    }
}

#[test]
fn couplers_of_different_kinds_and_controls_catch_what_they_can() {
    let all = HOOK_AND_HOSE.with(Couplings::CONTROL);
    let with_control = |name: &'static str| {
        move |fiz: &mut FizDef| {
            automatic(all)(fiz);
            for coupler in &mut fiz.couplers.0 {
                coupler.control_type = name.to_owned();
            }
        }
    };
    let caught = |first: &dyn Fn(&mut FizDef), second: &dyn Fn(&mut FizDef)| {
        let (mut rig, _, moving) = pair(Settings::default(), (first, 0.0), (second, 5.0), 0.5, false);
        rig.run(2.0);
        joined(&rig, moving, End::Front)
    };
    assert_eq!(caught(&passenger, &automatic(all)), Couplings(0));
    assert_eq!(caught(&with_control("first"), &with_control("first")), all);
    assert_eq!(
        caught(&with_control("second"), &with_control("first")),
        HOOK_AND_HOSE
    );
}

#[test]
fn an_adapter_on_a_screw_coupler_catches_an_automatic_one() {
    let (mut rig, standing, moving) = pair(
        Settings::default(),
        (&passenger, 0.0),
        (&automatic(HOOK), 5.0),
        0.3,
        false,
    );
    let adapter = Adapter {
        kind: CouplerType::Automatic,
        length: 0.0,
        height: 1.0,
    };
    let put = VehicleCommand::SetAdapter {
        end: End::Rear,
        adapter: Some(adapter),
    };
    assert_eq!(rig.fleet.command(standing, put), Ok(true));
    assert_eq!(sounds(&mut rig), [CouplerSound::AdapterAttached]);
    rig.run(1.0);
    // what both would couple: the screw coupler names nothing, so the hook alone
    assert!(joined(&rig, moving, End::Front).any(HOOK));
    // the buffers don't clash with an adapter
    let heard = sounds(&mut rig);
    assert!(
        heard
            .iter()
            .any(|sound| matches!(sound, CouplerSound::Attached(_))),
        "{heard:?}"
    );
}

#[test]
fn coupled_by_hand_touching_or_apart() {
    use Couplings as C;
    let (mut rig, first, second) = pair(
        Settings::default(),
        (&passenger, 0.0),
        (&passenger, 0.0),
        0.0,
        false,
    );
    rig.step(FrameTime::of_steps(1));
    // nothing to couple to, or nothing to couple
    let nobody = Joining {
        end: End::Rear,
        other: VehicleId(77),
        other_end: End::Front,
        couplings: HOOK,
        enforce: true,
        audible: true,
    };
    assert!(!rig.fleet.join(first, &nobody));
    assert!(!attach(
        &mut rig,
        first,
        End::Rear,
        second,
        End::Front,
        Couplings(0)
    ));
    // the hook first: the coupler alone, which sounds
    assert!(attach(&mut rig, first, End::Rear, second, End::Front, HOOK));
    assert!(rig.fleet.are_coupled(first, second));
    assert_eq!(joined(&rig, second, End::Front), HOOK);
    assert_eq!(sounds(&mut rig), [CouplerSound::Attached(HOOK)]);
    // then the hoses: only what changes sounds
    let hoses = HOOK_AND_HOSE.with(C::MAIN_HOSE);
    assert!(attach(&mut rig, first, End::Rear, second, End::Front, hoses));
    assert_eq!(
        sounds(&mut rig),
        [CouplerSound::Attached(C::BRAKE_HOSE.with(C::MAIN_HOSE))]
    );
    // and again, quietly, from the other side
    let quiet = Joining {
        end: End::Front,
        other: first,
        other_end: End::Rear,
        couplings: HOOK_AND_HOSE,
        enforce: false,
        audible: false,
    };
    assert!(rig.fleet.join(second, &quiet));
    assert_eq!(joined(&rig, first, End::Rear), HOOK_AND_HOSE);
    assert_eq!(sounds(&mut rig), []);

    // a screw coupler with the buffers pressed together comes apart whole
    rig.step(FrameTime::of_steps(1));
    let state = |rig: &mut Rig| {
        rig.fleet
            .with_turn(first, |turn| parting(turn, End::Rear))
            .unwrap()
    };
    assert_eq!(state(&mut rig), Parting::Possible);
    assert_eq!(
        rig.fleet
            .command(first, VehicleCommand::Dettach { end: End::Rear }),
        Ok(true)
    );
    assert!(!rig.fleet.are_coupled(first, second));
    assert_eq!(rig.state(second).couplers[End::Front].coupled, None);
    assert_eq!(sounds(&mut rig), [CouplerSound::Detached(HOOK_AND_HOSE)]);
    assert_eq!(state(&mut rig), Parting::Apart);
    assert_eq!(
        rig.fleet
            .command(first, VehicleCommand::Dettach { end: End::Rear }),
        Ok(true)
    );
}

#[test]
fn a_screw_coupler_comes_apart_whole_only_when_it_is_loose() {
    for (name, gap, couplings, damaged, apart) in [
        ("stretched a little", 0.1, HOOK_AND_HOSE, false, false),
        ("stretched far", 0.3, HOOK_AND_HOSE, false, true),
        ("hoses alone", 0.1, Couplings::BRAKE_HOSE, false, true),
        ("broken", 0.1, HOOK_AND_HOSE, true, true),
    ] {
        let (mut rig, first, second) = pair(
            Settings::default(),
            (&passenger, 0.0),
            (&passenger, 0.0),
            gap,
            false,
        );
        assert!(rig.join_last(couplings));
        if damaged {
            rig.vehicle_mut(first).state.body.damage.insert(Damage::COUPLING);
        }
        rig.step(FrameTime::of_steps(1));
        let state = rig
            .fleet
            .with_turn(first, |turn| parting(turn, End::Rear))
            .unwrap();
        assert_eq!(state == Parting::Possible, apart, "{name}");
        assert_eq!(
            rig.fleet
                .command(first, VehicleCommand::Dettach { end: End::Rear }),
            Ok(apart),
            "{name}"
        );
        // what's left when it doesn't come apart is the coupler, the hoses taken off
        let left = if apart { Couplings(0) } else { HOOK };
        assert_eq!(
            (joined(&rig, first, End::Rear), joined(&rig, second, End::Front)),
            (left, left),
            "{name}"
        );
    }
    // couplers of different kinds, or too far apart, don't couple, unless forced
    let made = automatic(HOOK);
    let (mut rig, first, second) = pair(Settings::default(), (&passenger, 0.0), (&made, 0.0), 0.0, false);
    assert!(!attach(&mut rig, first, End::Rear, second, End::Front, HOOK));
    assert!(rig.join_last(HOOK));
    let (mut rig, first, second) = pair(
        Settings::default(),
        (&passenger, 0.0),
        (&passenger, 0.0),
        0.05,
        false,
    );
    assert!(!attach(&mut rig, first, End::Rear, second, End::Front, HOOK));
}

#[test]
fn a_broken_coupler_tears_the_hose_and_can_be_repaired() {
    let (mut rig, first, second) = pair(
        Settings::default(),
        (&passenger, 0.0),
        (&passenger, 0.0),
        0.0,
        false,
    );
    assert!(rig.join_last(HOOK_AND_HOSE));
    let damage = |rig: &mut Rig, id| {
        rig.fleet
            .with_turn(id, |turn| damage_coupler(turn, End::Rear))
            .unwrap()
    };
    damage(&mut rig, first);
    assert!(rig.state(first).body.damage.has(Damage::COUPLING));
    assert!(rig.state(first).air.brakes.alarm_chain);
    assert_eq!(
        (joined(&rig, first, End::Rear), joined(&rig, second, End::Front)),
        (Couplings(0), Couplings(0))
    );
    let events: Vec<Event> = rig
        .fleet
        .take_events()
        .into_iter()
        .map(|event| event.event)
        .collect();
    assert!(
        events.contains(&Event::CouplerBroke { end: End::Rear }) && events.contains(&Event::OutOfTheOrdinary)
    );
    // the front coupler of the second one, broken on its own: no hose to tear
    damage(&mut rig, second);
    assert!(rig.state(second).body.damage.has(Damage::COUPLING));
    assert!(!rig.state(second).air.brakes.alarm_chain);
    // repaired, together with the one it was joined with
    let repaired = rig
        .fleet
        .command(first, VehicleCommand::RepairCoupler { end: End::Rear });
    assert_eq!(repaired, Ok(true));
    let state = rig.state(first);
    assert!(!state.body.damage.has(Damage::COUPLING) && !state.air.brakes.alarm_chain);
    assert!(!rig.state(second).couplers[End::Front].broken && rig.state(second).couplers[End::Rear].broken);
    assert_eq!(
        rig.fleet
            .command(first, VehicleCommand::RepairCoupler { end: End::Rear }),
        Ok(false)
    );

    // articulated couplers don't break
    let articulated = |fiz: &mut FizDef| {
        passenger(fiz);
        for coupler in &mut fiz.couplers.0 {
            coupler.kind = CouplerKind::Articulated;
        }
    };
    let (mut rig, first, _) = pair(
        Settings::default(),
        (&articulated, 0.0),
        (&articulated, 0.0),
        0.0,
        false,
    );
    assert!(rig.join_last(HOOK));
    damage(&mut rig, first);
    assert!(!rig.state(first).body.damage.has(Damage::COUPLING));
    assert_eq!(joined(&rig, first, End::Rear), HOOK);
}

#[test]
fn a_vehicle_repaired_whole_mends_the_other_half_of_its_torn_coupling() {
    let (mut rig, first, second) = pair(
        Settings::default(),
        (&passenger, 0.0),
        (&passenger, 0.0),
        0.0,
        false,
    );
    assert!(rig.join_last(HOOK_AND_HOSE));
    let third = rig.add_with("third", passenger);
    assert!(rig.join_last(HOOK_AND_HOSE));
    for end in End::BOTH {
        rig.fleet
            .with_turn(second, |turn| damage_coupler(turn, end))
            .unwrap();
    }
    let broken = |rig: &Rig, id: VehicleId, end: End| rig.state(id).couplers[end].broken;
    assert!(broken(&rig, first, End::Rear) && broken(&rig, third, End::Front));
    // the first one alone, as the part of the train left on its side of the torn coupling
    rig.fleet.command(first, VehicleCommand::RepairDamage).unwrap();
    assert!(!broken(&rig, first, End::Rear) && !broken(&rig, second, End::Front));
    // the other coupling isn't its
    assert!(broken(&rig, second, End::Rear) && broken(&rig, third, End::Front));
    assert!(rig.state(second).body.damage.has(Damage::COUPLING));
    rig.fleet.command(third, VehicleCommand::RepairDamage).unwrap();
    assert!(!broken(&rig, second, End::Rear));
    assert!(!rig.state(second).body.damage.has(Damage::COUPLING));
}

#[test]
fn a_coupler_pulled_over_its_strength_breaks_after_a_while() {
    // the draw gear is overstretched for as long as the wagons stand: the gap is held by hand
    let run = |settings: Settings, held: f64| {
        let weak = |fiz: &mut FizDef| {
            passenger(fiz);
            fiz.couplers
                .0
                .iter_mut()
                .for_each(|coupler| coupler.draw_force = 100.0e3);
        };
        let (mut rig, first, second) = pair(settings, (&weak, 0.0), (&weak, 0.0), 0.09, false);
        assert!(rig.join_last(HOOK));
        for step in 0..(held / 0.01) as u32 {
            for id in [first, second] {
                rig.vehicle_mut(id).state.body.velocity = 0.0;
                rig.vehicle_mut(id).state.body.moved = 0.0;
            }
            rig.look_around();
            // the vehicles aren't moved, so the gap stays
            let _ = rig.fleet.step(FrameTime::of_steps(1));
            if rig.state(first).couplers[End::Rear].broken {
                return Some(f64::from(step) * 0.01);
            }
        }
        None
    };
    let broke = run(
        Settings {
            crash_damage: true,
            ..Settings::default()
        },
        12.0,
    )
    .unwrap();
    assert!(broke > 1.0, "{broke}");
    assert_eq!(
        run(
            Settings {
                crash_damage: false,
                ..Settings::default()
            },
            12.0
        ),
        None
    );
}

#[test]
fn an_electric_and_a_diesel_locomotive_dont_share_their_control() {
    let all = HOOK_AND_HOSE.with(Couplings::MAIN_HOSE).with(Couplings::CONTROL);
    let engine = |kind: EngineKind, control: &'static str| {
        move |fiz: &mut FizDef| {
            fiz.engine.kind = kind;
            fiz.couplers
                .0
                .iter_mut()
                .for_each(|coupler| coupler.control_type = control.to_owned());
        }
    };
    let made = |change: &dyn Fn(&mut FizDef)| {
        let mut fiz = wagon();
        change(&mut fiz);
        // the definitions of the engines are none of these tests' business: they need not add up
        VehicleDefinition::new("vehicle", fiz).unwrap()
    };
    let electric = made(&engine(EngineKind::ElectricInductionMotor, ""));
    let other = made(&engine(EngineKind::ElectricSeriesMotor, ""));
    let diesel = made(&engine(EngineKind::DieselElectric, "own"));
    let mechanical = made(&engine(EngineKind::DieselEngine, ""));
    let car = made(&engine(EngineKind::None, ""));
    let shared = [EngineKind::ElectricInductionMotor, EngineKind::DieselEngine]
        .map(|kind| made(&engine(kind, "shared")));
    let settings = Settings {
        control_coupling_check: true,
        ..Settings::default()
    };
    let got = |one: &VehicleDefinition, two: &VehicleDefinition, couplings| {
        compatible_coupling(&settings, (one, End::Rear), (two, End::Front), couplings)
    };
    assert_eq!(got(&electric, &diesel, all), all.without(Couplings::CONTROL));
    assert_eq!(got(&mechanical, &electric, all), all.without(Couplings::CONTROL));
    assert_eq!(got(&electric, &other, all), all);
    assert_eq!(got(&mechanical, &diesel, all), all);
    assert_eq!(got(&diesel, &car, all), all);
    // both name the same control
    assert_eq!(got(&shared[0], &shared[1], all), all);
    // one unit, coupled for good
    let forever = all.with(Couplings::PERMANENT);
    assert_eq!(got(&electric, &diesel, forever), forever);
    // nothing to take away without the control asked for
    assert_eq!(got(&electric, &diesel, HOOK), HOOK);
    let unchecked = Settings {
        control_coupling_check: false,
        ..Settings::default()
    };
    assert_eq!(
        compatible_coupling(&unchecked, (&electric, End::Rear), (&diesel, End::Front), all),
        all
    );
}
