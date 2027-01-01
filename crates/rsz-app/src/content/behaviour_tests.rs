// SPDX-License-Identifier: MPL-2.0
use rsz_model::eu07m::{Attached, Level, LightSlot, Size, Spring, Variants};
use rsz_model::{Aabb, Geometry};

use super::*;
use crate::content::models::ModelInfo;

fn attached(component: Component) -> Attached {
    Attached {
        target: Target::Model,
        component,
    }
}

/// A model with these parts, each a metre farther along `x`.
fn parts(names: &[&str]) -> (Rigged, Vec<SubmodelId>) {
    let mut rigged = Rigged::default();
    let ids = (names.iter().zip(0_u8..)).map(|(name, number)| {
        let mut part = Submodel::new(*name, Kind::Group);
        part.transform = Mat4::from_translation(Vec3::X * f32::from(number));
        rigged.model.add(None, part)
    });
    let ids = ids.collect();
    (rigged, ids)
}

fn spring(mode: SpringMode, ends: [SubmodelId; 2], on: SubmodelId) -> Attached {
    Attached {
        target: Target::Submodel(on),
        component: Component::Spring(Spring {
            mode,
            anchors: ends.map(|end| (Some(end), None)),
            axis: Vec3::X,
            rest_length: 0.0,
            travel: (0.0, 0.0),
            pendulum_length: 0.5,
            pendulum_damping: 0.2,
        }),
    }
}

fn seen(states: &[SubmodelState], id: SubmodelId) -> Option<bool> {
    let state = states.iter().find(|state| state.submodel == id.index() as u32);
    state.and_then(|state| state.visible)
}

#[test]
fn a_model_without_components_has_nothing_to_do() {
    let (rigged, _) = parts(&["a", "b"]);
    let info = ModelInfo::rigged(&rigged);
    assert!(info.behaviour.is_none() && info.is_still());
}

#[test]
fn variants_and_lamps_show_their_parts() {
    let (mut rigged, ids) = parts(&["summer", "winter", "lit", "dark", "wall"]);
    let states = [("summer", &ids[..1]), ("winter", &ids[1..2])];
    let variants = Variants::new("season", 1, states);
    let slot = LightSlot {
        slot: 2,
        initial: 0.0,
        colour: None,
        lit: vec![ids[2]],
        dark: vec![ids[3]],
        lights: Vec::new(),
    };
    rigged.components = vec![
        attached(Component::Variants(variants)),
        attached(Component::LightSlot(slot)),
    ];
    let info = ModelInfo::rigged(&rigged);
    assert!(!info.is_still() && info.light_count == 3);
    let behaviour = info.behaviour.as_ref().expect("it does something");
    let animator = Animator::default();
    let show = |is_lit: bool, before: Vec<SubmodelState>| {
        let mut states = before;
        behaviour.show(&animator, &|_, _| is_lit, &mut states);
        states
    };
    let states = show(false, Vec::new());
    assert_eq!(
        [0, 1, 2, 3, 4].map(|part| seen(&states, ids[part])),
        [Some(false), Some(true), Some(false), Some(true), None]
    );
    let states = show(true, Vec::new());
    assert_eq!(
        [2, 3].map(|part| seen(&states, ids[part])),
        [Some(true), Some(false)]
    );
    // who shows a part of a variant which isn't there doesn't bring it back, and what is hidden by others stays hidden
    let given = |part: usize, visible| SubmodelState {
        submodel: ids[part].index() as u32,
        visible: Some(visible),
        ..SubmodelState::default()
    };
    let states = show(true, vec![given(0, true), given(1, false)]);
    assert_eq!([0, 1].map(|part| seen(&states, ids[part])), [Some(false); 2]);
    assert_eq!(states.len(), 4, "each has one state");

    assert_eq!(behaviour.lamp_states(&animator, &[1.0]), [1.0, 0.0, 0.0]);
    assert_eq!(
        behaviour.lamp_states(&animator, &[0.0, 0.0, 2.0]),
        [0.0, 0.0, 2.0]
    );
}

#[test]
fn a_spring_goes_with_what_it_hangs_between() {
    let (mut rigged, ids) = parts(&["frame", "axle", "spring"]);
    rigged.components = vec![spring(SpringMode::Follow, [ids[0], ids[1]], ids[2])];
    make_ready(&mut rigged);
    assert!(rigged.model[ids[2]].animated);
    rigged.model[ids[1]].animated = true;
    let info = ModelInfo::rigged(&rigged);
    let behaviour = info.behaviour.as_ref().expect("it hangs");
    assert!(behaviour.has_springs() && !behaviour.swings());
    let at = |up: f32| {
        let motion = |id| {
            if id == ids[1] {
                Motion::Translate(Vec3::Y * up)
            } else {
                Motion::None
            }
        };
        let pose = behaviour.pose(&info.tree, &Surroundings::default(), motion, &mut Hang::default());
        pose[ids[2].index()].w_axis.truncate()
    };
    let moved = at(0.4) - at(0.0);
    assert!(moved.y > 0.1, "it goes up with the axle: {moved}");
}

#[test]
fn a_pendulum_swings_and_comes_to_rest() {
    let (mut rigged, ids) = parts(&["hook", "other", "lamp"]);
    let mode = SpringMode::Pendulum { sideways: false };
    rigged.components = vec![spring(mode, [ids[0], ids[1]], ids[2])];
    make_ready(&mut rigged);
    let info = ModelInfo::rigged(&rigged);
    let behaviour = info.behaviour.as_ref().expect("it hangs");
    assert!(behaviour.swings());
    let mut hang = Hang::default();
    let look = |hang: &mut Hang, pushed: f64, dt: f32| {
        hang.pass(&DMat4::IDENTITY, DVec3::new(pushed, 0.0, pushed), dt);
        behaviour.pose(&info.tree, &Surroundings::default(), |_| Motion::None, hang)[ids[2].index()]
    };
    let still = look(&mut hang, 0.0, 0.02);
    for _ in 0..20 {
        look(&mut hang, 3.0, 0.02);
    }
    let before = hang.clone();
    let pushed = look(&mut hang, 3.0, 0.02);
    assert!(!pushed.abs_diff_eq(still, 1e-3), "the braking swings it");
    assert!(!behaviour.is_calm(&before, &hang));
    for _ in 0..5000 {
        look(&mut hang, 0.0, 0.02);
    }
    let before = hang.clone();
    assert!(look(&mut hang, 0.0, 0.02).abs_diff_eq(still, 1e-2));
    assert!(behaviour.is_calm(&before, &hang));
}

#[test]
fn the_coarser_shapes_are_drawn_from_afar() {
    let (mut rigged, ids) = parts(&["body"]);
    let mesh = || Kind::Mesh(Geometry::default());
    rigged.model[ids[0]].kind = mesh();
    let handle = rigged.model.add(Some(ids[0]), Submodel::new("handle", mesh()));
    rigged.rig.details.sizes = vec![Some(Size {
        bounds: Aabb {
            min: Vec3::splat(-1.0),
            max: Vec3::splat(1.0),
        },
        radius: 2.0,
    })];
    rigged.rig.details.levels = [1, 2]
        .map(|level| Level {
            of: ids[0],
            level,
            submodel: Submodel::new(format!("coarse{level}"), mesh()),
        })
        .into();
    make_ready(&mut rigged);
    let drawn = |distance: f32| -> Vec<&str> {
        let model = &rigged.model;
        let shapes = model.iter().filter(|(_, shape)| shape.geometry().is_some());
        shapes
            .filter(|(_, shape)| shape.drawn_at(distance * distance))
            .map(|(_, shape)| shape.name.as_str())
            .collect()
    };
    // its own shape has no name any more; what has a name hangs on it at any distance
    assert_eq!(drawn(10.0), ["handle", ""]);
    assert_eq!(drawn(79.0), ["handle", ""]);
    assert_eq!(drawn(81.0), ["handle", "coarse1"]);
    assert_eq!(drawn(161.0), ["handle", "coarse2"]);
    assert_eq!(drawn(5000.0), ["handle", "coarse2"]);
    assert_eq!(rigged.model[handle].parent(), Some(ids[0]));
    assert!(rigged.model[ids[0]].geometry().is_none() && rigged.model[ids[0]].name == "body");
}
