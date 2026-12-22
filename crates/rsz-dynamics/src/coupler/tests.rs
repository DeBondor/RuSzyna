// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_coupler_physics.cpp
use super::spring::{bisect, force_range};
use super::*;
use crate::num::testing::approx;
use proptest::prelude::*;
use rsz_core::Rng;

/// One end of a wagon as the model takes it, with the play of a loose screw coupling.
fn wagon_end() -> EndParameters {
    EndParameters {
        buffers: SpringCurve::new(9.2e6, 0.11, 0.5),
        draw_gear: SpringCurve::new(4.5e6, 0.1, 0.3),
        slack: 0.05,
        buffers_unloading: 0.58,
        draw_gear_unloading: 0.58,
        link_stiffness: 850e3 / 0.003,
        crush_force: 2125e3,
        link: LinkStrength {
            yield_force: 680e3,
            ultimate: 850e3,
            hardening: 170e3 / 0.02,
            breakable: true,
        },
        ..EndParameters::default()
    }
}

fn at(gap: f64, coupled: bool) -> PairInput {
    PairInput {
        gap,
        coupled,
        damage: true,
        ..PairInput::default()
    }
}

/// The force between two such ends at the gap, the state of the pair fresh.
fn fresh_pair(gap: f64, coupled: bool, end: &EndParameters) -> PairResult {
    PairState::default().update(end, end, &at(gap, coupled))
}

#[test]
fn a_progressive_spring_is_soft_at_first_and_reaches_its_end_force_at_the_end_of_its_travel() {
    let buffers = SpringCurve::new(9.2e6, 0.11, 0.5);
    assert_eq!(buffers.force(0.0), 0.0);
    approx(buffers.force(0.11), buffers.end_force());
    approx(buffers.end_force(), 1012e3);
    // held at the end of the travel
    approx(buffers.force(0.2), buffers.end_force());
    assert!(buffers.force(0.055) < 0.5 * buffers.end_force());
    approx(buffers.energy(0.11), 1012e3 * 0.11 * (0.5 - 0.5 / 4.0));
    for deflection in [0.001, 0.01, 0.05, 0.1] {
        approx(buffers.deflection(buffers.force(deflection)), deflection);
    }
    approx(buffers.deflection(2.0 * buffers.end_force()), 0.11);

    let linear = SpringCurve::new(9.2e6, 0.11, 0.0);
    approx(linear.force(0.05), 9.2e6 * 0.05);
    approx(linear.deflection(9.2e6 * 0.05), 0.05);
}

#[test]
fn the_devices_of_both_ends_carry_the_same_force_their_deflections_add_up() {
    // alike, they share the deflection
    let draw = SpringCurve::new(4.5e6, 0.1, 0.3);
    let split = series(&draw, &draw, 0.1);
    approx(split.first, 0.05);
    approx(split.second, 0.05);
    approx(split.force, draw.force(0.05));

    // the softer one gives more
    let stiff = SpringCurve::new(9e6, 0.1, 0.3);
    let split = series(&draw, &stiff, 0.12);
    approx(split.first + split.second, 0.12);
    assert!(split.first > split.second);
    approx(draw.force(split.first), split.force);
    approx(stiff.force(split.second), split.force);
    // the same force whichever end asks
    assert_eq!(series(&stiff, &draw, 0.12).force, split.force);

    // past the travel of one, the other takes the rest
    let short_travel = SpringCurve::new(1e6, 0.02, 0.0);
    let long_travel = SpringCurve::new(1e6, 0.2, 0.0);
    let split = series(&short_travel, &long_travel, 0.1);
    approx(split.first, 0.02);
    approx(split.second, 0.08);
    approx(split.force, 80e3);
    // both solid
    approx(series(&short_travel, &long_travel, 0.3).force, 200e3);
}

#[test]
fn the_friction_of_a_spring_device_takes_energy_on_each_stroke() {
    let draw = SpringCurve::new(4.5e6, 0.1, 0.3);
    let unloading = 0.5;
    let transition = 3.0 * draw.end_force() / draw.travel;
    let mut device = Hysteresis::default();
    let mut work = 0.0;
    let mut deflection: f64 = 0.0;
    let mut move_to = |device: &mut Hysteresis, target: f64| {
        while (target - deflection).abs() > 1e-9 {
            let next = deflection + (target - deflection).clamp(-1e-4, 1e-4);
            let before = device.force;
            let after = device.update(next, draw.force(next), unloading * draw.force(next), transition);
            work += 0.5 * (before + after) * (next - deflection);
            deflection = next;
        }
    };

    move_to(&mut device, 0.08);
    // loading, along the loading curve
    approx(device.force, draw.force(0.08));
    move_to(&mut device, 0.06);
    // unloading, on the unloading one
    approx(device.force, unloading * draw.force(0.06));
    // loaded again, the friction holds the device stiff until it slips onto the loading curve
    let held = device.force;
    device.update(
        0.0601,
        draw.force(0.0601),
        unloading * draw.force(0.0601),
        transition,
    );
    approx(device.force, held + transition * 0.0001);
    device.update(0.06, draw.force(0.06), unloading * draw.force(0.06), transition);
    move_to(&mut device, 0.0);
    approx(device.force, 0.0);
    // the stroke took part of the energy of the loading curve, less than the unloading curve alone would have: the device
    // springs back stiffly at first, along the transition
    assert!(work > 0.3 * draw.energy(0.08));
    assert!(work < (1.0 - unloading) * draw.energy(0.08));
}

#[test]
fn the_link_stretches_for_good_past_its_yield_force_and_breaks_at_its_ultimate_one() {
    let link = LinkStrength {
        yield_force: 600e3,
        ultimate: 850e3,
        hardening: 250e3 / 0.02,
        breakable: true,
    };
    assert_eq!(link.plastic_elongation(500e3, 0.0), 0.0);
    approx(link.plastic_elongation(700e3, 0.0), 0.008);
    // it doesn't get shorter again
    approx(link.plastic_elongation(650e3, 0.008), 0.008);
    // an articulated joint holds whatever
    let joint = LinkStrength {
        breakable: false,
        ..link
    };
    assert_eq!(joint.plastic_elongation(700e3, 0.0), 0.0);

    // all the kinetic energy of the relative motion into the stop
    approx(impact_force(1.0, 1e8, 2e4, 2e4), 1e6);
    assert_eq!(impact_force(-1.0, 1e8, 2e4, 2e4), 0.0);

    for end in End::BOTH {
        let scatter = strength_scatter("wagon", end);
        assert!((1.0..=1.2).contains(&scatter));
        assert_eq!(strength_scatter("wagon", end), scatter);
    }
    assert_ne!(
        strength_scatter("wagon", End::Front),
        strength_scatter("wagon", End::Rear)
    );
}

#[test]
fn the_coupling_pulls_only_past_its_play_the_buffers_push() {
    let wagon = wagon_end();
    // the play of both ends: 0.1 m
    assert_eq!(fresh_pair(0.05, true, &wagon).force, 0.0);
    assert_eq!(fresh_pair(0.099, true, &wagon).force, 0.0);

    let pulled = fresh_pair(0.15, true, &wagon);
    assert!(pulled.force > 0.0);
    approx(
        pulled.tension,
        series(&wagon.draw_gear, &wagon.draw_gear, 0.05).force,
    );
    // uncoupled vehicles don't pull each other
    assert_eq!(fresh_pair(0.15, false, &wagon).force, 0.0);

    let pushed = fresh_pair(-0.05, true, &wagon);
    approx(pushed.force, -series(&wagon.buffers, &wagon.buffers, 0.05).force);
    approx(pushed.buffers_deflection, 0.025);
    assert_eq!(fresh_pair(-0.05, false, &wagon).force, pushed.force);

    // a tightened screw coupling presses the buffers in, both carry force at rest
    let tight = EndParameters {
        slack: -0.02,
        ..wagon
    };
    let at_rest = fresh_pair(-0.02, true, &tight);
    assert!(at_rest.tension > 0.0 && at_rest.compression > 0.0);
}

#[test]
fn the_springs_of_a_pair_go_solid_at_the_end_of_their_travel() {
    let mut state = PairState::default();
    let wagon = wagon_end();
    state.update(&wagon, &wagon, &at(0.1 + 0.2, true));
    assert_eq!(state.stop, Stop::DrawGear);
    approx(state.stop_force, 450e3);
    state.update(&wagon, &wagon, &at(-0.25, true));
    assert_eq!(state.stop, Stop::Buffers);
    approx(state.stop_force, 1012e3);
    state.update(&wagon, &wagon, &at(0.0, true));
    assert_eq!(state.stop, Stop::None);
}

#[test]
fn a_pull_past_the_ultimate_force_breaks_the_coupling_past_the_yield_force_stretches_it() {
    let weak = EndParameters {
        link: LinkStrength {
            yield_force: 300e3,
            ultimate: 400e3,
            hardening: 100e3 / 0.02,
            breakable: true,
        },
        ..wagon_end()
    };
    let pull = at(0.1 + 0.19, true);

    // broken, with crash damage
    let result = PairState::default().update(&weak, &weak, &pull);
    assert!(result.broken);
    assert_eq!((result.tension, result.force), (0.0, 0.0));

    // held, without it
    let mut state = PairState::default();
    let result = state.update(
        &weak,
        &weak,
        &PairInput {
            damage: false,
            ..pull
        },
    );
    assert!(!result.broken);
    assert!(result.tension > 400e3);
    assert_eq!(state.elongation, 0.0);

    // stretched for good, which eases the pull
    let mut stronger = weak;
    stronger.link.ultimate = 1000e3;
    let mut state = PairState::default();
    let first = state.update(&stronger, &stronger, &pull);
    assert!(first.overloaded);
    approx(
        state.elongation,
        (first.tension - 300e3) / stronger.link.hardening,
    );
    let second = state.update(&stronger, &stronger, &pull);
    assert!(second.tension < first.tension);

    // coupled anew it's as made
    state.couple();
    assert_eq!((state.elongation, state.draw_gear), (0.0, Hysteresis::default()));
}

#[test]
fn a_jerk_on_the_solid_draw_gear_breaks_the_coupling_by_the_force_of_the_hit() {
    const MASS: f64 = 42200.0;
    let wagon = wagon_end();
    let hit = |gap: f64, coupled: bool, velocity: f64| {
        let mut state = PairState::default();
        state.update(&wagon, &wagon, &at(gap, coupled));
        (state.impact(&wagon, &wagon, velocity, MASS, MASS), state)
    };

    let (hard, _) = hit(0.1 + 0.21, true, 1.0);
    // 450 kN of the springs and about 1.7 MN of the hit
    approx(hard.force, 450e3 + (850e3 / 0.003 / 2.0 * MASS / 2.0_f64).sqrt());
    assert!(hard.broken);

    let (gentle, state) = hit(0.1 + 0.21, true, 0.1);
    assert!(!gentle.broken);
    assert_eq!(state.elongation, 0.0);

    let (yielding, state) = hit(0.1 + 0.21, true, 0.15);
    assert!(!yielding.broken);
    assert!(yielding.force > 680e3);
    assert!(state.elongation > 0.0);

    // the buffers crushed by a hit past their travel
    assert!(!hit(-0.25, false, 0.1).0.crushed);
    assert!(hit(-0.25, false, 1.0).0.crushed);
    // nothing without a stop reached
    assert_eq!(hit(0.0, true, 1.0).0, ImpactResult::default());
}

/// The coupler of the wagon of the unit tests of the original.
fn wagon_rating() -> Rating {
    Rating {
        kind: CouplerType::Screw,
        buffer_stiffness: 9200e3,
        buffer_travel: 0.11,
        buffer_force: 320e3,
        draw_stiffness: 4500e3,
        draw_travel: 0.1,
        draw_force: 850e3,
        beta: 0.58,
    }
}

#[test]
fn the_play_of_the_coupling_and_the_parameters_of_the_model_come_from_the_vehicle_definition() {
    let given = EndOverrides {
        slack: Some(0.05),
        ..EndOverrides::default()
    };
    let end = EndParameters::from_rating(&wagon_rating(), &given);
    approx(end.slack, 0.05);
    approx(end.buffers.stiffness, 9200e3);
    approx(end.buffers.travel, 0.11);
    approx(end.draw_gear.end_force(), 450e3);
    approx(end.buffers_unloading, 0.58);
    // the rated breaking force, and a little more for the coupling as made
    let link = end.link.scaled(strength_scatter("loose", End::Front));
    assert!((850e3..=1020e3).contains(&link.ultimate));
    approx(link.yield_force, 0.8 * link.ultimate);
    assert!(link.breakable);
    // the damping of the legacy model
    approx(end.damping, 0.1 * (850e3 + 320e3) * 0.58);
    approx(end.crush_force, 2.5 * 850e3);

    let plain = |kind| {
        EndParameters::from_rating(
            &Rating {
                kind,
                ..wagon_rating()
            },
            &EndOverrides::default(),
        )
    };
    assert_eq!(plain(CouplerType::Screw).slack, 0.0);
    approx(plain(CouplerType::Automatic).slack, 0.005);
    approx(plain(CouplerType::Chain).slack, 0.05);
    assert!(!plain(CouplerType::Articulated).link.breakable);

    // only a screw coupling can be tightened, and not past the travel of the buffers
    let tight = EndOverrides {
        slack: Some(-1.0),
        crush_force: Some(0.0),
        solid_restitution: Some(3.0),
        ..EndOverrides::default()
    };
    let end = EndParameters::from_rating(&wagon_rating(), &tight);
    approx(end.slack, -0.11);
    // a force of 0 isn't one, a restitution is held within its range
    approx(end.crush_force, 2.5 * 850e3);
    approx(end.solid_restitution, 0.95);
    let chain = Rating {
        kind: CouplerType::Chain,
        ..wagon_rating()
    };
    assert_eq!(EndParameters::from_rating(&chain, &tight).slack, 0.0);
}

#[test]
fn the_weaker_link_gives_and_a_joint_holds() {
    let strong = wagon_end();
    let mut weak = strong;
    weak.link.ultimate = 500e3;
    assert_eq!(weaker_link(&strong, &weak), weaker_link(&weak, &strong));
    assert_eq!(weaker_link(&strong, &weak).ultimate, 500e3);
    weak.link.breakable = false;
    assert!(!weaker_link(&strong, &weak).breakable);
    // the loss of a hit: 1 - 0.2^2, and the bounds
    approx(solid_hit_loss(&strong, &strong), 0.96);
    let bouncy = EndParameters {
        solid_restitution: 2.0,
        ..strong
    };
    approx(solid_hit_loss(&bouncy, &bouncy), 1.0 - 0.95 * 0.95);
}

#[test]
fn with_an_adapter_the_shorter_device_takes_the_push_alone() {
    let wagon = wagon_end();
    let coupler = EndParameters {
        buffers: SpringCurve::new(1e7, 0.06, 0.0),
        ..wagon
    };
    let push = PairInput {
        adapter: true,
        ..at(-0.05, true)
    };
    let result = PairState::default().update(&wagon, &coupler, &push);
    approx(result.compression, coupler.buffers.force(0.05));
    assert_eq!(result.buffers_deflection, 0.0);
}

/// The original halves the range to the end and calculates every step of it. The known range only leaves out what comes to the
/// same: the force has to be that one, to the bit.
#[test]
fn the_short_cut_of_two_springs_in_series_changes_no_bit() {
    let original = |first: &SpringCurve, second: &SpringCurve, deflection: f64, top: f64| {
        let (mut low, mut high) = (0.0, top);
        for _ in 0..60 {
            let middle = 0.5 * (low + high);
            if first.deflection(middle) + second.deflection(middle) < deflection {
                low = middle;
            } else {
                high = middle;
            }
        }
        0.5 * (low + high)
    };
    let mut rng = Rng::named(1, "springs in series");
    let mut found = 0;
    const CASES: u32 = 200_000;
    for case in 0..CASES {
        let mut curve = || {
            // every other pair at the edges: springs with no linear part, straight ones, travels a hundredfold apart
            let progression = match case % 4 {
                0 => 1.0,
                1 => rng.range(-0.2, 1.2),
                2 => 0.0,
                _ => rng.range(0.0, 1.0),
            };
            let stiffness = 10.0_f64.powf(rng.range(4.0, 9.0));
            SpringCurve::new(stiffness, 10.0_f64.powf(rng.range(-3.0, 0.0)), progression)
        };
        let (first, second) = (curve(), curve());
        let share = if case % 3 == 0 {
            10.0_f64.powf(rng.range(-9.0, 0.0))
        } else {
            rng.range(0.0, 1.0)
        };
        let deflection = share * (first.travel + second.travel);
        let top = first.end_force().max(second.end_force());
        let range = force_range(&first, &second, deflection, top);
        found += u32::from(range.0.is_finite());
        let plain = original(&first, &second, deflection, top);
        let short = bisect(&first, &second, deflection, top, range);
        assert_eq!(
            plain.to_bits(),
            short.to_bits(),
            "{first:?} {second:?} {deflection}"
        );
    }
    // and the short cut is taken
    assert!(found > CASES / 2, "{found} of {CASES}");
}

proptest! {
    #[test]
    fn any_pair_gives_a_finite_force_the_same_either_way_round(
        k in 1e4_f64..1e8, travel in 0.0_f64..0.5, p in 0.0_f64..0.9, slack in -0.1_f64..0.2,
        gaps in proptest::collection::vec((-1.0_f64..1.0, -5.0_f64..5.0), 1..40), coupled: bool, damage: bool,
    ) {
        let one = wagon_end();
        let other = EndParameters {
            buffers: SpringCurve::new(k, travel, p),
            draw_gear: SpringCurve::new(k, travel, p),
            slack,
            damping: 1e4,
            ..one
        };
        let (mut there, mut back) = (PairState::default(), PairState::default());
        for (gap, gap_rate) in gaps {
            let input = PairInput { gap_rate, damage, ..at(gap, coupled) };
            let a = there.update(&one, &other, &input);
            let b = back.update(&other, &one, &input);
            prop_assert!(a.force.is_finite());
            prop_assert!(a.tension >= 0.0 && a.compression >= 0.0);
            prop_assert_eq!(a.force, b.force);
            prop_assert_eq!(there, back);
        }
    }

    #[test]
    fn no_figures_make_it_panic(a: [f64; 8], b: [f64; 8]) {
        let end = |v: [f64; 8]| EndParameters {
            buffers: SpringCurve::new(v[0], v[1], v[2]),
            draw_gear: SpringCurve::new(v[3], v[4], v[5]),
            slack: v[6],
            damping: v[7],
            ..wagon_end()
        };
        let (one, other) = (end(a), end(b));
        let mut state = PairState::default();
        for gap in [a[0], b[0], 0.1, -0.1] {
            state.update(&one, &other, &at(gap, true));
            state.impact(&one, &other, a[1], a[2], b[2]);
        }
    }
}
