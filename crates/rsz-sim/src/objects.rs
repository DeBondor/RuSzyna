// SPDX-License-Identifier: MPL-2.0
//! How the models of the scenery are now, where that differs from what the scenery says.

use std::collections::BTreeMap;
use std::sync::Arc;

use rsz_core::InstanceId;
use rsz_core::glam::{DVec3, Vec3};
use rsz_events::{Effect, Events, MovedPart, SceneNode, Standing};
use rsz_scenery::{Animation, Name};
use serde::{Deserialize, Serialize};

use crate::movement::Movement;

/// A submodel which events turned or shifted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartPose {
    /// Its name.
    pub submodel: Name,
    /// How it is turned about the axes of the event \[deg\].
    pub angles: Vec3,
    /// How it is shifted \[m\].
    pub shift: DVec3,
    /// It is on the move.
    pub moving: bool,
}

/// A model of the scenery which isn't as the scenery has it any more.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ObjectState {
    /// The states of its lights; nothing for those which are as before.
    pub lights: [Option<f32>; 8],
    /// Its skins, from the first on.
    pub skins: [Option<Name>; 4],
    /// Whether it is seen, if an event said so.
    pub visible: Option<bool>,
    /// The submodels which were moved.
    pub parts: Vec<PartPose>,
    /// Its clips and channels, for whoever has its bones.
    pub movement: Movement,
}

/// The states of the models which changed. Each has its own `Arc`: who draws them holds the whole, and a barrier which turns is to cost
/// a copy of its own state and not of all.
pub type States = BTreeMap<InstanceId, Arc<ObjectState>>;

/// The models which changed, and all else the events did to the scenery which lasts.
#[derive(Clone, Debug, Default)]
pub struct Objects {
    standing: Standing,
    states: Arc<States>,
    /// Parts moved by the machine which leads the scenery.
    remote: bool,
    /// The time of the simulation, s: clips started now begin with it.
    now: f64,
}

impl Objects {
    /// Takes note of an effect of an event.
    pub(crate) fn record(&mut self, effect: &Effect) {
        self.standing.record(effect);
        self.show(effect);
    }

    fn show(&mut self, effect: &Effect) {
        match effect {
            Effect::Lights { model, lights } => {
                let state = self.state_mut(*model);
                for (own, new) in state.lights.iter_mut().zip(lights) {
                    *own = new.or(*own);
                }
            }
            Effect::Skin { model, slot, skin } => {
                if let Some(own) = usize::from(*slot)
                    .checked_sub(1)
                    .and_then(|slot| self.state_mut(*model).skins.get_mut(slot))
                {
                    *own = Some(skin.clone());
                }
            }
            Effect::Visible {
                node: SceneNode::Model(model),
                visible,
            } => self.state_mut(*model).visible = Some(*visible),
            _ => {}
        }
    }

    /// What is recorded from now on happens at this time of the simulation, s.
    pub(crate) fn at(&mut self, now: f64) {
        self.now = now;
    }

    /// An event started or stopped clips of a model or set a channel. Only the machine which leads the scenery says when.
    pub(crate) fn animate(&mut self, model: InstanceId, animation: &Animation) {
        let now = self.now;
        if matches!(animation, Animation::Clip { .. } | Animation::Channel { .. }) {
            self.state_mut(model).movement.take(animation, now);
        }
    }

    /// The clips and channels of the models which have any, to be saved.
    pub(crate) fn movements(&self) -> BTreeMap<InstanceId, Movement> {
        let moved = self.states.iter().filter(|(_, state)| !state.movement.is_empty());
        moved
            .map(|(model, state)| (*model, state.movement.clone()))
            .collect()
    }

    /// The clips and channels of a model are as they were saved, or as the machine which leads the scenery has them.
    pub(crate) fn show_movement(&mut self, model: InstanceId, movement: Movement) {
        self.state_mut(model).movement = movement;
    }

    fn state_mut(&mut self, model: InstanceId) -> &mut ObjectState {
        Arc::make_mut(Arc::make_mut(&mut self.states).entry(model).or_default())
    }

    /// All models which changed. Another `Arc` whenever something of it changed, and the same one for each model which didn't.
    pub fn states(&self) -> &Arc<States> {
        &self.states
    }

    /// How a model is now; nothing for one which is as the scenery has it.
    pub fn get(&self, model: InstanceId) -> Option<&ObjectState> {
        self.states.get(&model).map(|state| &**state)
    }

    /// What lasts of all the events did, for whoever comes later.
    pub fn standing(&self) -> &Standing {
        &self.standing
    }

    /// The parts the events move are where they are now.
    pub(crate) fn follow(&mut self, events: &Events) {
        self.follow_parts(events.moved_parts());
    }

    /// The same for parts somebody else moves: the scripts.
    pub(crate) fn follow_parts<'a>(&mut self, parts: impl Iterator<Item = MovedPart<'a>>) {
        if self.remote {
            return;
        }
        for part in parts {
            let known = self.states.get(&part.model).and_then(|state| {
                let parts = &state.parts;
                parts.iter().find(|own| own.submodel == *part.submodel)
            });
            let is_there = known.is_some_and(|own| {
                (own.angles, own.shift, own.moving) == (part.angles, part.shift, part.moving)
            });
            if !is_there {
                self.move_part(
                    part.model,
                    PartPose {
                        submodel: part.submodel.clone(),
                        angles: part.angles,
                        shift: part.shift,
                        moving: part.moving,
                    },
                );
            }
        }
    }

    fn move_part(&mut self, model: InstanceId, pose: PartPose) {
        let parts = &mut self.state_mut(model).parts;
        match parts.iter_mut().find(|own| own.submodel == pose.submodel) {
            Some(own) => *own = pose,
            None => parts.push(pose),
        }
    }

    /// The parts of a model are where the machine which leads the scenery has them.
    #[cfg(feature = "net")]
    pub(crate) fn show_parts(&mut self, model: InstanceId, parts: Vec<PartPose>) {
        self.remote = true;
        self.state_mut(model).parts = parts;
    }

    /// As it was when a state was saved. The parts which moved come of the events.
    pub(crate) fn restore(standing: Standing, movements: &BTreeMap<InstanceId, Movement>, now: f64) -> Self {
        let mut objects = Self {
            now,
            ..Self::default()
        };
        for (model, movement) in movements {
            objects.show_movement(*model, movement.clone());
        }
        for effect in standing.effects() {
            objects.show(effect);
        }
        objects.standing = standing;
        objects
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_lasts_comes_back() {
        let mut objects = Objects::default();
        let lamp = InstanceId(4);
        let lights = |first, second| Effect::Lights {
            model: lamp,
            lights: [first, second, None, None, None, None, None, None],
        };
        objects.record(&lights(Some(1.0), None));
        let before = Arc::clone(objects.states());
        objects.record(&lights(None, Some(2.0)));
        objects.record(&Effect::Skin {
            model: lamp,
            slot: 2,
            skin: "red".into(),
        });
        objects.record(&Effect::Visible {
            node: SceneNode::Model(InstanceId(7)),
            visible: false,
        });
        assert!(!Arc::ptr_eq(&before, objects.states()));
        let lamp_then = Arc::clone(&objects.states()[&lamp]);
        objects.record(&Effect::Visible {
            node: SceneNode::Model(InstanceId(8)),
            visible: true,
        });
        assert!(
            Arc::ptr_eq(&lamp_then, &objects.states()[&lamp]),
            "another one changed"
        );
        let state = objects.get(lamp).expect("it changed");
        assert_eq!(state.lights[..2], [Some(1.0), Some(2.0)]);
        assert_eq!(state.skins[1].as_deref(), Some("red"));
        objects.at(12.5);
        let clip = Animation::Clip {
            name: "Up".into(),
            pace: 2.0,
        };
        objects.animate(InstanceId(9), &clip);
        assert_eq!(
            objects.get(InstanceId(9)).expect("it moves").movement.clips[0].at,
            12.5
        );
        let again = Objects::restore(objects.standing().clone(), &objects.movements(), 13.0);
        assert_eq!(again.states(), objects.states());
    }
}
