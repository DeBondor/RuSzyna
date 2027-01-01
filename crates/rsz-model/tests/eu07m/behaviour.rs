// SPDX-License-Identifier: MPL-2.0
//! What the components of a model do.

use rsz_core::glam::{Mat4, Vec3};
use rsz_model::Surroundings;
use rsz_model::eu07m::*;
use rsz_model::rig::{Animator, Pose};

use super::models::{Maker, payload, sample, tube};
use super::rigged;

const NOBODY: u32 = NONE;

/// Nodes 1 to 3 under a root, each a metre farther along `x`, and 4 under the third.
fn nodes() -> Maker {
    let mut maker = Maker::default();
    let root = maker.node("root", -1);
    for (name, parent) in [("a", root), ("b", root), ("c", root), ("d", 3)] {
        maker.node(name, parent as i32);
    }
    for (node, x) in [(1, 1.0), (2, 2.0), (3, 3.0), (4, 0.5)] {
        maker.0.nodes[node].translation = [x, 0.0, 0.0];
    }
    maker
}

fn variants(maker: &mut Maker, name: &str, states: [(&str, &[u32]); 2], initial: u16) -> u32 {
    let name = maker.string(name);
    let names = states.map(|(name, _)| maker.string(name));
    let counts = states.map(|(_, nodes)| nodes.len() as u32);
    let mut data = payload().put(name).put([2_u16, initial]);
    data = data.put([names[0], 0, counts[0], names[1], counts[0], counts[1]]);
    for node in states.iter().flat_map(|(_, nodes)| *nodes) {
        data = data.put(*node);
    }
    maker.component(component::VARIANTS, target::MODEL, 0, &data)
}

fn channel(maker: &mut Maker, name: &str, kind: u32, component: u32) {
    let name = maker.string(name);
    let data = payload().put(name).put([0.0_f32, 9.0, 0.0]).put([1_u16, 0]);
    let data = data.put([kind, component]).put([1.0_f32, 0.0]);
    maker.component(component::CHANNEL, target::MODEL, 0, &data);
}

const DAY: &dyn Fn(u16, f32) -> bool = &|_, state| state == 1.0;

#[test]
fn one_state_of_the_variants_is_shown_at_a_time() {
    let mut maker = nodes();
    // b is in both states
    let first = [("Summer", &[1, 2][..]), ("Winter", &[2, 3][..])];
    variants(&mut maker, "Season", first, 1);
    let second = variants(&mut maker, "door", [("open", &[4][..]), ("shut", &[][..])], 0);
    channel(&mut maker, "doors", 2, second);
    let model = rigged(&maker.0);
    let (mut animator, mut choices) = (Animator::default(), Choices::default());
    let shown = |animator: &Animator, choices: &Choices| model.shown(animator, choices, DAY).submodels;
    assert_eq!(shown(&animator, &choices), [true, false, true, true, true]);
    assert!(choices.show(&model, "season", "SUMMER"));
    assert!(!choices.show(&model, "season", "autumn") && !choices.show(&model, "colour", "summer"));
    assert_eq!(shown(&animator, &choices), [true, true, true, false, true]);
    // a channel goes before what was chosen, and past the last state there is the last one
    assert!(choices.show(&model, "door", "open"));
    for (value, open) in [(0.4, true), (0.6, false), (9.0, false)] {
        assert!(animator.set_channel(&model.rig, "doors", value));
        assert_eq!(shown(&animator, &choices)[4], open, "{value}");
    }
}

#[test]
fn lamps_show_their_lit_parts_or_their_dark_ones() {
    let mut maker = nodes();
    let slot = payload()
        .put([5_u16, 0])
        .put([0.0_f32, 1.0, 0.5, 0.0])
        .put([1_u16, 1, 0, 0])
        .put([1_u32, 2]);
    let slot = maker.component(component::LIGHT_SLOT, target::MODEL, 0, &slot);
    let model = rigged(&maker.0);
    let (animator, mut choices) = (Animator::default(), Choices::default());
    let dark = model.shown(&animator, &choices, DAY);
    assert_eq!(dark.submodels, [true, false, true, true, true]);
    choices.set_lamp(5, 1.0);
    choices.set_lamp(4, 1.0);
    let lit = model.shown(&animator, &choices, DAY);
    assert_eq!(lit.submodels, [true, true, false, true, true]);
    let lamp = Lamp {
        slot: 5,
        state: 1.0,
        lit: true,
        colour: Some(Vec3::new(1.0, 0.5, 0.0)),
    };
    assert_eq!(lit.lamps, [lamp]);
    // a channel goes first
    channel(&mut maker, "beacon", 3, slot);
    let model = rigged(&maker.0);
    assert!(!model.shown(&animator, &choices, DAY).lamps[0].lit);
    // the lamp of the sample has a light on a node with a mesh, which doesn't vanish with it
    let model = rigged(&sample().0);
    assert!(!model.shown(&animator, &Choices::default(), DAY).lamps[0].lit);
}

struct SpringOf {
    mode: u8,
    sideways: u8,
    axis: Vec3,
    /// The rest length, the travel, the length of the pendulum and its damping.
    numbers: [f32; 5],
}

/// The nodes with a spring on `d`, from `a` to `b`.
fn sprung(spring: &SpringOf) -> Rigged {
    let mut maker = nodes();
    let data = payload()
        .put([spring.mode, spring.sideways, 0, 0])
        .put([1, NOBODY, 2, NOBODY])
        .put(spring.axis.to_array())
        .put(spring.numbers);
    maker.component(component::SPRING, target::NODE, 4, &data);
    rigged(&maker.0)
}

/// Where a point of `d` is in the model once `b` was moved there.
fn moved(model: &Rigged, b: Vec3, point: Vec3) -> Vec3 {
    let mut pose = Pose::new(&model.model);
    let id = |name: &str| model.model.find(name).expect("it is there");
    pose.set(id("b"), rsz_model::rig::Local::Matrix(Mat4::from_translation(b)));
    let around = Surroundings::default();
    model.apply_springs(&mut pose, &around, &mut Vec::new(), Vec3::NEG_Y * 9.81, 0.0);
    let at = model.model.pose(&around, |id| pose.motion(id));
    at[id("d").index()].transform_point3(point)
}

fn near(found: Vec3, expected: [f32; 3]) {
    assert!(
        found.abs_diff_eq(expected.into(), 1e-5),
        "{found} isn't {expected:?}"
    );
}

#[test]
fn springs_follow_both_their_ends() {
    let spring = |mode, numbers| SpringOf {
        mode,
        sideways: 0,
        axis: Vec3::X,
        numbers,
    };
    // d stands at x = 3.5, its ends at 1 and 2
    let still = [3.5, 0.0, 0.0];
    for mode in 0..3 {
        near(
            moved(&sprung(&spring(mode, [0.0; 5])), Vec3::X * 2.0, Vec3::ZERO),
            still,
        );
    }
    let follow = sprung(&spring(0, [0.0; 5]));
    near(
        moved(&follow, Vec3::new(2.0, 1.0, 0.0), Vec3::ZERO),
        [3.5, 0.5, 0.0],
    );
    // from a, 2.5 m and the point 0.5 m aside: turned a quarter towards y
    let aim = sprung(&spring(2, [0.0; 5]));
    near(
        moved(&aim, Vec3::new(1.0, 3.0, 0.0), Vec3::Z * 0.5),
        [1.0, 2.5, 0.5],
    );
    // three times as long, and as wide as before
    let stretch = sprung(&spring(1, [0.0; 5]));
    near(
        moved(&stretch, Vec3::new(1.0, 3.0, 0.0), Vec3::Z * 0.5),
        [1.0, 7.5, 0.5],
    );
    // a longer rest makes less of the same, and the travel ends it: 2 m at most, of 2 m
    let limited = sprung(&spring(1, [2.0, -1.0, 0.0, 0.0, 0.0]));
    near(
        moved(&limited, Vec3::new(1.0, 3.0, 0.0), Vec3::ZERO),
        [1.0, 2.5, 0.0],
    );
    // both ends in one place say nothing
    near(moved(&stretch, Vec3::X, Vec3::ZERO), still);
}

#[test]
fn pendulums_swing_at_their_pace_and_come_to_rest() {
    let make = |sideways, damping| {
        sprung(&SpringOf {
            mode: 3,
            sideways,
            axis: Vec3::X,
            numbers: [0.0, 0.0, 0.0, 1.0, damping],
        })
    };
    let run = |model: &Rigged, pulls: &[(Vec3, f32)]| {
        let (mut pose, mut swings) = (Pose::new(&model.model), Vec::new());
        for (pull, seconds) in pulls {
            for _ in 0..(seconds * 100.0) as usize {
                pose.reset();
                model.apply_springs(&mut pose, &Surroundings::default(), &mut swings, *pull, 0.01);
            }
        }
        let at = model.model.pose(&Surroundings::default(), |id| pose.motion(id));
        // a metre under its anchor
        at[4].transform_point3(Vec3::new(-2.5, -1.0, 0.0)) - Vec3::X
    };
    let down = Vec3::NEG_Y * 9.81;
    near(run(&make(0, 0.5), &[(down, 1.0)]), [0.0, -1.0, 0.0]);
    // it leans as the train slows down: along z, square to the axis; never along the axis
    let braking = down + Vec3::Z * 9.81;
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let settled = run(&make(0, 3.0), &[(braking, 20.0)]);
    assert!(
        settled.abs_diff_eq(Vec3::new(0.0, -half, half), 1e-3),
        "{settled}"
    );
    near(
        run(&make(0, 3.0), &[(down + Vec3::X * 9.81, 20.0)]),
        [0.0, -1.0, 0.0],
    );
    let aside = run(&make(1, 3.0), &[(down + Vec3::X * 9.81, 20.0)]);
    assert!(aside.abs_diff_eq(Vec3::new(half, -half, 0.0), 1e-3), "{aside}");
    // a small swing of 1 m takes 2 pi sqrt(1 / 9.81) = 2.006 s: after half of it the weight is as far on the other side
    let pushed = (down + Vec3::Z * 0.5, 20.0);
    let start = run(&make(0, 0.0), &[(down + Vec3::Z * 0.5, 0.0)]);
    near(start, [0.0, -1.0, 0.0]);
    let damped = make(0, 2.0);
    let leaning = run(&damped, &[pushed]).z;
    let free = make(0, 0.0);
    let most = run(&free, &[(pushed.0, 1.0)]).z;
    // without damping it goes twice as far as where it would come to rest, in that half
    assert!((most / leaning - 2.0).abs() < 0.02, "{most} {leaning}");
    assert!(run(&free, &[(pushed.0, 2.0)]).z.abs() < 0.002);
}

#[test]
fn sizes_coarser_shapes_and_named_vertices_are_there() {
    // the boxes of a file are taken as they are; those of the sample are empty
    let model = rigged(&sample().0);
    assert_eq!(
        (model.rig.details.whole, model.rig.details.sizes[1]),
        (None, None)
    );
    let group = model
        .rig
        .details
        .group("RIGID HEAD")
        .expect("its vertices have a name");
    assert_eq!(
        (group.mesh, group.vertices.as_slice(), &group.weights),
        (1, std::slice::from_ref(&(4..6)), &None)
    );

    // without them they are worked out: a quad of 1 m whose node stands at 1, 2, 3
    let mut maker = sample();
    maker.0.bounds.clear();
    let model = rigged(&maker.0);
    let size = model.rig.details.sizes[1].expect("the body has a mesh");
    assert_eq!(
        (size.bounds.min, size.bounds.max),
        (Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0))
    );
    assert!((size.radius - 0.5_f32.sqrt()).abs() < 1e-6);
    // and the hose of 2 m in the origin
    let whole = model.rig.details.whole.expect("it has meshes");
    assert_eq!(
        (whole.bounds.min, whole.bounds.max),
        (Vec3::ZERO, Vec3::new(2.0, 3.0, 3.0))
    );

    // a coarse shape isn't drawn as a part of the model
    let mut maker = tube();
    let fine = rigged(&maker.0);
    let mut coarse = maker.0.primitives[0];
    coarse.flags |= 2 << primitive_flag::LEVEL_SHIFT;
    coarse.index_count = 6;
    maker.0.primitives.push(coarse);
    maker.0.meshes[0].primitive_count = 2;
    let model = rigged(&maker.0);
    assert_eq!(model.model, fine.model);
    let tube = model.model.find("tube").expect("it is there");
    let shapes = |wanted| model.rig.details.shapes_of(tube, wanted).count();
    assert_eq!([0, 1, 2, 9].map(shapes), [0, 0, 1, 1]);
    let shape = model.rig.details.shapes_of(tube, 2).next().expect("it is there");
    assert_eq!(shape.geometry().expect("a mesh").indices().len(), 6);
    assert_eq!(shape.diffuse, model.model[tube].diffuse);
}
