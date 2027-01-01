// SPDX-License-Identifier: MPL-2.0
//! What the components of a model of the format EU07M do in the picture: its variants, its lamps without the names of older models, its springs,
//! and its coarser shapes.
//!
//! A model which has none of them has no [`Behaviour`], and nothing here is called for it.

use std::collections::HashSet;

use rsz_core::glam::{DMat4, DVec3, Mat4, Vec3};
use rsz_model::eu07m::{Choices, Component, Lamp, Rigged, SpringMode, Swing, Target};
use rsz_model::rig::{Animator, Local, Pose};
use rsz_model::{Kind, Model, Motion, Submodel, SubmodelId, Surroundings};
use rsz_render::frame::SubmodelState;

/// The first coarser shape is drawn from so many times the radius of the finest one on, and each further one from twice the distance of the one
/// before it. The format gives no distances, and the original draws the finest shape at any. At 40 a thing is some fifty pixels wide.
const COARSER: f32 = 40.0;
/// What a weight feels at rest, m/s^2.
const GRAVITY: f64 = 9.81;

/// The pendulums of one instance of a model.
#[derive(Clone, Debug, Default)]
pub struct Hang {
    swings: Vec<Swing>,
    /// What their weights feel, in the frame of the model, m/s^2. Nothing: gravity in an upright model.
    pull: Option<Vec3>,
    /// How long it is since the last picture, s. 0: they stay as they are.
    dt: f32,
}

impl Hang {
    /// Lets so much time pass for a model which stands at `place` and is accelerated, m/s^2 in the world.
    pub fn pass(&mut self, place: &DMat4, acceleration: DVec3, dt: f32) {
        let felt = DVec3::NEG_Y * GRAVITY - acceleration;
        let own = place.inverse().transform_vector3(felt).normalize_or(DVec3::NEG_Y) * felt.length();
        self.pull = Some(own.as_vec3());
        self.dt = dt;
    }
}

/// What a model does by its components.
#[derive(Clone, Debug)]
pub struct Behaviour {
    /// Without triangles, and without what only the card needs.
    rigged: Rigged,
    /// The submodels in the states of its variants.
    variants: HashSet<u32>,
    /// Those its lamps show and hide.
    lamps: HashSet<u32>,
    /// The number after that of its last lamp.
    lamp_count: usize,
    /// Something in it hangs between other parts.
    has_springs: bool,
    /// Something in it swings.
    swings: bool,
}

impl Behaviour {
    /// Of a model whose tree without triangles is known. Nothing for one which does nothing.
    pub fn of(rigged: &Rigged, tree: &Model) -> Option<Self> {
        let (mut variants, mut lamps) = (HashSet::new(), HashSet::new());
        let mut lamp_count = 0;
        let number = |id: &SubmodelId| id.index() as u32;
        for attached in &rigged.components {
            match &attached.component {
                Component::Variants(own) => variants.extend(own.nodes().iter().map(number)),
                Component::LightSlot(slot) => {
                    lamps.extend(slot.lit.iter().chain(&slot.dark).map(number));
                    let lights = slot
                        .lights
                        .iter()
                        .filter_map(|light| rigged.components.get(light.index()));
                    lamps.extend(lights.filter_map(|light| match light.target {
                        Target::Submodel(id) => Some(number(&id)),
                        _ => None,
                    }));
                    lamp_count = lamp_count.max(usize::from(slot.slot) + 1);
                }
                _ => {}
            }
        }
        let swings = |mode| matches!(mode, SpringMode::Pendulum { .. });
        let has_springs = rigged.springs().next().is_some();
        if variants.is_empty() && lamp_count == 0 && !has_springs {
            return None;
        }
        let mut rig = rigged.rig.clone();
        (rig.skins, rig.skeletons, rig.details) = Default::default();
        Some(Self {
            swings: rigged.springs().any(|(_, spring)| swings(spring.mode)),
            has_springs,
            variants,
            lamps,
            lamp_count,
            rigged: Rigged {
                model: tree.clone(),
                rig,
                components: rigged.components.clone(),
                light_vertices: Vec::new(),
            },
        })
    }

    /// How many lamps it has, counting up to the last one.
    pub fn lamp_count(&self) -> usize {
        self.lamp_count
    }

    /// Something in it hangs between other parts.
    pub fn has_springs(&self) -> bool {
        self.has_springs
    }

    /// Something in it swings.
    pub fn swings(&self) -> bool {
        self.swings
    }

    /// The submodels it shows, hides or moves, which have to be drawn on their own.
    pub fn alone(&self) -> impl Iterator<Item = u32> {
        let springs = self.rigged.springs().map(|(id, _)| id.index() as u32);
        let shown = self.variants.iter().chain(&self.lamps).copied();
        shown.chain(springs)
    }

    /// Lets a submodel be moved.
    pub fn let_move(&mut self, id: SubmodelId) {
        if id.index() < self.rigged.model.len() {
            self.rigged.model[id].animated = true;
        }
    }

    /// The states of its lamps as the events of lights have them: as a channel has them, else as `given` by the scenery, else as the model
    /// begins. Those which aren't lamps of the components stay as they were given.
    pub fn lamp_states(&self, animator: &Animator, given: &[f32]) -> Vec<f32> {
        let mut choices = Choices::default();
        for (slot, state) in (0_u16..).zip(given) {
            choices.set_lamp(slot, *state);
        }
        let mut states = given.to_vec();
        for lamp in self.rigged.shown(animator, &choices, &|_, _| false).lamps {
            let slot = usize::from(lamp.slot);
            if states.len() <= slot {
                states.resize(slot + 1, 0.0);
            }
            states[slot] = lamp.state;
        }
        states
    }

    /// Shows and hides its parts. `is_lit` tells by the number of a lamp and its state whether it shines. What the lamps were told by others
    /// stays, but a part of a variant which isn't there is hidden whoever shows it. Gives the lamps with the parts seen while they are lit.
    pub fn show(
        &self,
        animator: &Animator,
        is_lit: &dyn Fn(u16, f32) -> bool,
        states: &mut Vec<SubmodelState>,
    ) -> Vec<(Lamp, Vec<u32>)> {
        let shown = self.rigged.shown(animator, &Choices::default(), is_lit);
        for submodel in self.variants.union(&self.lamps).copied() {
            let Some(visible) = shown.submodels.get(submodel as usize).copied() else {
                continue;
            };
            let hides = !visible && self.variants.contains(&submodel);
            match states.iter_mut().find(|state| state.submodel == submodel) {
                Some(state) if hides => state.visible = Some(false),
                Some(state) => state.visible = state.visible.or(Some(visible)),
                None => states.push(SubmodelState {
                    submodel,
                    visible: Some(visible),
                    ..SubmodelState::default()
                }),
            }
        }
        let parts = |lamp: &Lamp| {
            let slots = self.rigged.components.iter();
            let slots = slots.filter_map(|attached| match &attached.component {
                Component::LightSlot(slot) if slot.slot == lamp.slot => Some(slot),
                _ => None,
            });
            let own = slots.flat_map(|slot| {
                let lights = slot.lights.iter();
                let lights =
                    lights.filter_map(|light| match self.rigged.components.get(light.index())?.target {
                        Target::Submodel(id) => Some(id),
                        _ => None,
                    });
                slot.lit.iter().copied().chain(lights)
            });
            own.map(|id| id.index() as u32).collect()
        };
        shown.lamps.into_iter().map(|lamp| (lamp, parts(&lamp))).collect()
    }

    /// Where its submodels are with what hangs between others put where these are. `motion` is what everything else does.
    pub fn pose(
        &self,
        tree: &Model,
        now: &Surroundings,
        motion: impl Fn(SubmodelId) -> Motion,
        hang: &mut Hang,
    ) -> Vec<Mat4> {
        if !self.has_springs {
            return tree.pose(now, motion);
        }
        let mut pose = Pose::new(tree);
        for (id, submodel) in tree.iter() {
            let motion = motion(id);
            if motion != Motion::None {
                pose.set(id, Local::Matrix(motion.apply(submodel.transform)));
            }
        }
        let pull = hang.pull.unwrap_or(Vec3::NEG_Y * GRAVITY as f32);
        self.rigged
            .apply_springs(&mut pose, now, &mut hang.swings, pull, hang.dt);
        hang.dt = 0.0;
        tree.pose(now, |id| pose.motion(id))
    }

    /// Whether its pendulums have come to rest since `before`.
    pub fn is_calm(&self, before: &Hang, now: &Hang) -> bool {
        before.swings.len() == now.swings.len()
            && before
                .swings
                .iter()
                .zip(&now.swings)
                .all(|(before, now)| now.hardly_differs(before))
    }
}

/// Makes a model which was just read ready for what its components do: what hangs between others can be moved, and the coarser shapes of the
/// file become submodels which are drawn from afar in place of the finest ones.
pub fn make_ready(rigged: &mut Rigged) {
    let springs: Vec<SubmodelId> = rigged.springs().map(|(id, _)| id).collect();
    for id in springs {
        rigged.model[id].animated = true;
    }
    let details = std::mem::take(&mut rigged.rig.details);
    let mut owners: Vec<SubmodelId> = details.levels.iter().map(|level| level.of).collect();
    owners.sort_unstable();
    owners.dedup();
    for of in owners {
        let Some(submodel) = rigged.model.get(of) else {
            continue;
        };
        let further = submodel.children().iter().copied();
        let further =
            further.filter(|id| rigged.model[*id].name.is_empty() && rigged.model[*id].geometry().is_some());
        let further: Vec<SubmodelId> = further.collect();
        // the coarser shapes have neither bones nor parts of lamps, so what has them keeps its own
        let is_special = std::iter::once(of).chain(further.iter().copied()).any(|id| {
            rigged.rig.skins.iter().any(|(mesh, _)| *mesh == id)
                || rigged.light_vertices.iter().any(|(mesh, _)| *mesh == id)
        });
        let size = details.sizes.get(of.index()).copied().flatten();
        let Some(radius) = size.map(|size| size.radius).filter(|radius| *radius > 0.0) else {
            continue;
        };
        if is_special || submodel.geometry().is_none() {
            continue;
        }
        let from = |number: usize| {
            let distance = radius * COARSER * (1_u32 << number.min(16)) as f32;
            distance * distance
        };
        let mut numbers: Vec<u8> = details
            .levels
            .iter()
            .filter(|level| level.of == of)
            .map(|level| level.level)
            .collect();
        numbers.sort_unstable();
        numbers.dedup();
        let (nearest, farthest) = (submodel.min_distance_squared, submodel.max_distance_squared);
        let within = |shape: &mut Submodel, from: f32, to: f32| {
            shape.min_distance_squared = shape.min_distance_squared.max(from);
            shape.max_distance_squared = shape.max_distance_squared.min(to);
        };
        // what hangs on the submodel is drawn as far as before, so its own mesh has to hang on it too
        let mut own = submodel.clone();
        (own.name, own.transform, own.animated) = (String::new(), Mat4::IDENTITY, false);
        (own.animation, own.visible) = (rsz_model::Animation::None, true);
        within(&mut own, nearest, from(0));
        for id in further {
            within(&mut rigged.model[id], nearest, from(0));
        }
        rigged.model[of].kind = Kind::Group;
        rigged.model.add(Some(of), own);
        for (number, level) in numbers.iter().enumerate() {
            let to = if number + 1 < numbers.len() {
                from(number + 1)
            } else {
                farthest
            };
            for shape in details.shapes_of(of, *level) {
                let mut shape = shape.clone();
                within(&mut shape, from(number), to);
                rigged.model.add(Some(of), shape);
            }
        }
    }
    rigged.rig.details = details;
}

#[cfg(test)]
#[path = "behaviour_tests.rs"]
mod tests;
