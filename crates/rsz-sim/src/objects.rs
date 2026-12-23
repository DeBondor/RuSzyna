// SPDX-License-Identifier: MPL-2.0
//! How the models of the scenery are now, where that differs from what the scenery says.

use std::collections::BTreeMap;
use std::sync::Arc;

use rsz_core::InstanceId;
use rsz_core::glam::{DVec3, Vec3};
use rsz_events::{Effect, Events, SceneNode, Standing};
use rsz_scenery::Name;
use serde::{Deserialize, Serialize};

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
}

/// The models which changed, and all else the events did to the scenery which lasts.
#[derive(Clone, Debug, Default)]
pub struct Objects {
    standing: Standing,
    states: Arc<BTreeMap<InstanceId, ObjectState>>,
    /// Parts moved by the machine which leads the scenery.
    remote: bool,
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

    fn state_mut(&mut self, model: InstanceId) -> &mut ObjectState {
        Arc::make_mut(&mut self.states).entry(model).or_default()
    }

    /// All models which changed. Another `Arc` whenever something of it changed.
    pub fn states(&self) -> &Arc<BTreeMap<InstanceId, ObjectState>> {
        &self.states
    }

    /// How a model is now; nothing for one which is as the scenery has it.
    pub fn get(&self, model: InstanceId) -> Option<&ObjectState> {
        self.states.get(&model)
    }

    /// What lasts of all the events did, for whoever comes later.
    pub fn standing(&self) -> &Standing {
        &self.standing
    }

    /// The parts the events move are where they are now.
    pub(crate) fn follow(&mut self, events: &Events) {
        if self.remote {
            return;
        }
        for part in events.moved_parts() {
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
    pub(crate) fn restore(standing: Standing) -> Self {
        let mut objects = Self::default();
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
        let state = objects.get(lamp).expect("it changed");
        assert_eq!(state.lights[..2], [Some(1.0), Some(2.0)]);
        assert_eq!(state.skins[1].as_deref(), Some("red"));
        let again = Objects::restore(objects.standing().clone());
        assert_eq!(again.states(), objects.states());
    }
}
