// SPDX-License-Identifier: MPL-2.0
//! What the parts of a model do by its components: variants, lamps and springs.
//!
//! The original reads these components, but nothing in it acts by them yet (`docs/eu07m-format.md`). What they mean is told by the format,
//! and what is done here follows from that.

use rsz_core::glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

use super::{Component, ComponentId, Rigged, Spring, SpringMode, Target};
use crate::animation::Surroundings;
use crate::model::SubmodelId;
use crate::rig::{Animator, Driven, Local, Pose};

/// The states somebody chose for the variants and the lamps of one instance of a model. Plain data, to be saved and sent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Choices {
    /// The number of a component in the table and the number of its state.
    variants: Vec<(u32, usize)>,
    /// The number of a slot and its state, as the events of lights have it.
    lamps: Vec<(u16, f32)>,
}

fn put<K: PartialEq, V>(list: &mut Vec<(K, V)>, key: K, value: V) {
    match list.iter_mut().find(|(known, _)| *known == key) {
        Some((_, old)) => *old = value,
        None => list.push((key, value)),
    }
}

fn got<K: PartialEq, V: Copy>(list: &[(K, V)], key: K) -> Option<V> {
    list.iter()
        .find(|(known, _)| *known == key)
        .map(|(_, value)| *value)
}

impl Choices {
    /// Shows a state of all variants of a name, both names in any case. Tells whether there is one.
    pub fn show(&mut self, model: &Rigged, variants: &str, state: &str) -> bool {
        let mut found = false;
        for (id, component) in model.of_kind(Component::as_variants) {
            let number = component
                .states()
                .position(|(name, _)| name.eq_ignore_ascii_case(state));
            if let Some(number) = number.filter(|_| component.name.eq_ignore_ascii_case(variants)) {
                put(&mut self.variants, id.0, number);
                found = true;
            }
        }
        found
    }

    /// Sets the lamps of a slot, by the number an event of lights would give.
    pub fn set_lamp(&mut self, slot: u16, state: f32) {
        put(&mut self.lamps, slot, state);
    }
}

/// A lamp of a model and what it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    /// Its number, by which the vertices of joined parts know it: see [`Rigged::light_vertices`].
    pub slot: u16,
    /// Its state, as the events of lights have it.
    pub state: f32,
    /// It is lit now.
    pub lit: bool,
    /// The colour of its lights in place of their own.
    pub colour: Option<Vec3>,
}

/// What is seen of a model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// Whether each submodel is shown, by its place in the table. One below a hidden one is hidden with it whatever stands here.
    pub submodels: Vec<bool>,
    /// The lamps.
    pub lamps: Vec<Lamp>,
}

/// How a pendulum hangs. There is one for each [`Spring`] of an instance: see [`Rigged::springs`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Swing {
    /// Where its weight is from its anchor, of length 1, in the frame of the model.
    hang: Vec3,
    /// How that changes in a second.
    rate: Vec3,
}

impl Default for Swing {
    fn default() -> Self {
        Self {
            hang: Vec3::NEG_Y,
            rate: Vec3::ZERO,
        }
    }
}

impl Swing {
    /// Whether it is at rest: it hardly moves, and hangs as it did a picture before.
    pub fn hardly_differs(&self, before: &Self) -> bool {
        let still = |swing: &Self| swing.rate.length_squared() < 1e-6;
        still(self) && still(before) && self.hang.abs_diff_eq(before.hang, 1e-5)
    }

    /// Lets it swing for some seconds. `pull` is what the weight feels in the frame of the model, m/s^2: gravity less how the model is
    /// accelerated. One which doesn't swing sideways stays square to `axis`.
    fn update(&mut self, spring: &Spring, axis: Vec3, pull: Vec3, dt: f32) {
        let length = spring.pendulum_length;
        if !(length > 0.0 && dt > 0.0 && pull.is_finite() && dt.is_finite()) {
            return;
        }
        // twenty steps for each radian of its swing keep it from gaining energy
        let steps = (dt * (pull.length() / length).sqrt() * 20.0)
            .ceil()
            .clamp(1.0, 1000.0);
        let step = dt / steps;
        let keep_flat = matches!(spring.mode, SpringMode::Pendulum { sideways: false });
        let flat = |v: Vec3| {
            if keep_flat {
                v.reject_from_normalized(axis)
            } else {
                v
            }
        };
        for _ in 0..steps as u32 {
            let along = flat(pull);
            let force = (along - self.hang * along.dot(self.hang)) / length;
            // the damping is put in at the end of the step, so that a strong one stops it and doesn't throw it back
            let damping = 1.0 + spring.pendulum_damping.max(0.0) * step;
            self.rate = (self.rate + force * step) / damping;
            self.hang = flat(self.hang + self.rate * step).normalize_or(self.hang);
            self.rate -= self.hang * self.rate.dot(self.hang);
        }
        if !(self.hang.is_finite() && self.rate.is_finite()) {
            *self = Self::default();
        }
    }
}

impl Component {
    fn as_variants(&self) -> Option<&super::Variants> {
        match self {
            Self::Variants(variants) => Some(variants),
            _ => None,
        }
    }

    fn as_light_slot(&self) -> Option<&super::LightSlot> {
        match self {
            Self::LightSlot(slot) => Some(slot),
            _ => None,
        }
    }
}

/// How long a spring is, kept within its travel. Without a rest length it goes by the length the model was made with.
fn length_of(spring: &Spring, now: f32, made: f32) -> (f32, f32) {
    let rest = if spring.rest_length > 0.0 {
        spring.rest_length
    } else {
        made
    };
    let (least, most) = spring.travel;
    let length = if least < most {
        now.clamp(rest + least, rest + most)
    } else {
        now
    };
    (length.max(0.0), rest)
}

impl Rigged {
    fn of_kind<'m, T: 'm>(
        &'m self,
        pick: impl Fn(&'m Component) -> Option<T> + 'm,
    ) -> impl Iterator<Item = (ComponentId, T)> + 'm {
        let all = self.components.iter().enumerate();
        all.filter_map(move |(at, attached)| Some((ComponentId(at as u32), pick(&attached.component)?)))
    }

    /// The value a channel gives a component, the last channel first, as it is applied last.
    fn driven(&self, animator: &Animator, is_it: impl Fn(&Driven) -> bool) -> Option<f32> {
        self.rig
            .channels
            .iter()
            .enumerate()
            .rev()
            .find_map(|(number, channel)| {
                let binding = channel
                    .bindings
                    .iter()
                    .rev()
                    .find(|binding| is_it(&binding.driven))?;
                Some(binding.value(animator.channel(&self.rig, number)?))
            })
    }

    /// What is seen of the model: the variants and the lamps in the states their channels have, or which were chosen, or which they begin
    /// in, in this order. `is_lit` tells by the number of a lamp and its state whether it shines now; a scenery
    /// has `LampState` for it.
    pub fn shown(&self, animator: &Animator, choices: &Choices, is_lit: &dyn Fn(u16, f32) -> bool) -> Shown {
        let mut submodels: Vec<bool> = self.model.iter().map(|(_, submodel)| submodel.visible).collect();
        let mut set = |id: SubmodelId, shown: bool| {
            if let Some(place) = submodels.get_mut(id.index()) {
                *place = shown;
            }
        };
        let mut lamps = Vec::new();
        for (id, slot) in self.of_kind(Component::as_light_slot) {
            let driven = self.driven(animator, |driven| *driven == Driven::LightSlot(id));
            let state = driven
                .or_else(|| got(&choices.lamps, slot.slot))
                .unwrap_or(slot.initial);
            let lit = is_lit(slot.slot, state);
            slot.lit.iter().for_each(|id| set(*id, lit));
            slot.dark.iter().for_each(|id| set(*id, !lit));
            for light in &slot.lights {
                if let Some(Target::Submodel(id)) = self.components.get(light.index()).map(|light| light.target)
                    // a light may be of a node with a mesh, which is there in the day too
                    && self.model.get(id).is_some_and(|submodel| submodel.geometry().is_none())
                {
                    set(id, lit);
                }
            }
            lamps.push(Lamp {
                slot: slot.slot,
                state,
                lit,
                colour: slot.colour,
            });
        }
        // the variants come last: a lamp of a variant which isn't there doesn't shine
        for (id, variants) in self.of_kind(Component::as_variants) {
            let states = variants.states().len();
            let driven = self.driven(animator, |driven| *driven == Driven::Variants(id));
            let number = driven.map(|value| value.round().max(0.0) as usize);
            let number = number
                .or_else(|| got(&choices.variants, id.0))
                .unwrap_or(variants.initial);
            let Some((_, there)) = variants.states().nth(number.min(states.saturating_sub(1))) else {
                continue;
            };
            let there: std::collections::HashSet<SubmodelId> = there.iter().copied().collect();
            for id in variants.nodes().iter().filter(|id| !there.contains(id)) {
                set(*id, false);
            }
        }
        Shown { submodels, lamps }
    }

    /// The springs with the submodels they move, in the order of the table. An instance keeps a [`Swing`] for each of them.
    pub fn springs(&self) -> impl Iterator<Item = (SubmodelId, &Spring)> {
        self.components
            .iter()
            .filter_map(|attached| match (attached.target, &attached.component) {
                (Target::Submodel(id), Component::Spring(spring)) => Some((id, spring)),
                _ => None,
            })
    }

    /// Where an end of a spring is.
    fn anchor(&self, (node, socket): (Option<SubmodelId>, Option<ComponentId>), at: &[Mat4]) -> Option<Vec3> {
        let node = at.get(node?.index())?;
        let place = match socket.and_then(|socket| self.component(socket)) {
            Some(Component::Socket(socket)) => socket.position,
            _ => Vec3::ZERO,
        };
        Some(node.transform_point3(place))
    }

    /// Puts what hangs between two other parts where these are, after the [`Animator`] has made the pose. `pull` is what a weight feels in
    /// the frame of the model, m/s^2, `dt` how long it is since the last time, s; with 0 nothing swings. `swings` gets as long as there
    /// are springs. A spring which hangs on another one goes by where that was without its own spring.
    pub fn apply_springs(
        &self,
        pose: &mut Pose,
        surroundings: &Surroundings,
        swings: &mut Vec<Swing>,
        pull: Vec3,
        dt: f32,
    ) {
        let count = self.springs().count();
        if count == 0 {
            return;
        }
        swings.resize(count, Swing::default());
        let made = self.model.rest_transforms();
        let now = self.model.pose(surroundings, |id| pose.motion(id));
        for ((id, spring), swing) in self.springs().zip(swings) {
            let [first, second] = spring.anchors;
            let ends = |at: &[Mat4]| (self.anchor(first, at), self.anchor(second, at));
            let ((Some(from), to), (Some(from_made), to_made)) = (ends(&now), ends(&made)) else {
                continue;
            };
            let node = made[id.index()];
            // about its anchor as it was made, then to the anchor as it is
            let about =
                |turn: Mat4| Mat4::from_translation(from) * turn * Mat4::from_translation(-from_made) * node;
            let whole = match (spring.mode, to, to_made) {
                (SpringMode::Pendulum { .. }, ..) => {
                    let axis = node.transform_vector3(spring.axis).normalize_or(Vec3::X);
                    swing.update(spring, axis, pull, dt);
                    about(Mat4::from_quat(Quat::from_rotation_arc(Vec3::NEG_Y, swing.hang)))
                }
                (SpringMode::Follow, Some(to), Some(to_made)) => {
                    let shift = ((from - from_made) + (to - to_made)) * 0.5;
                    Mat4::from_translation(shift) * node
                }
                (SpringMode::Stretch | SpringMode::Aim, Some(to), Some(to_made)) => {
                    let (way, way_made) = (to - from, to_made - from_made);
                    // two ends in one place say no direction: the axis of the node does
                    let axis = node.transform_vector3(spring.axis).normalize_or_zero();
                    let direction = way_made.normalize_or(axis);
                    let Some(goal) = way.try_normalize().filter(|_| direction != Vec3::ZERO) else {
                        continue;
                    };
                    let turn = Mat4::from_quat(Quat::from_rotation_arc(direction, goal));
                    let (length, rest) = length_of(spring, way.length(), way_made.length());
                    if spring.mode == SpringMode::Aim || rest <= 0.0 {
                        about(turn)
                    } else {
                        about(turn * stretched(direction, length / rest))
                    }
                }
                _ => continue,
            };
            let parent = self.model[id]
                .parent()
                .map_or(Mat4::IDENTITY, |parent| now[parent.index()]);
            let local = parent.inverse() * whole;
            if local.is_finite() {
                pose.set(id, Local::Matrix(local));
            }
        }
    }
}

/// Longer by a factor along a direction of length 1, and as wide as before.
fn stretched(way: Vec3, by: f32) -> Mat4 {
    let along = |axis: Vec3| (axis + way * (way.dot(axis) * (by - 1.0))).extend(0.0);
    let mut matrix = Mat4::IDENTITY;
    (matrix.x_axis, matrix.y_axis, matrix.z_axis) = (along(Vec3::X), along(Vec3::Y), along(Vec3::Z));
    matrix
}
