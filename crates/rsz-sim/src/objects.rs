// SPDX-License-Identifier: MPL-2.0
//! How the models of the scenery are now, where that differs from what the scenery says.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{InstanceId, TrackId, WireId};
use rsz_events::{Effect, Events, MovedPart, SceneNode, Standing};
use rsz_scenery::{Animation, DisconnectorState, Name};
use rsz_track::catenary::Switch;
use serde::{Deserialize, Serialize};

use crate::Simulation;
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

/// The tracks and wires which events have hidden or shown, each with whether it is seen now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// Of tracks.
    pub tracks: BTreeMap<TrackId, bool>,
    /// Of wires, in the order of the scenery.
    pub wires: BTreeMap<WireId, bool>,
}

/// The models which changed, and all else the events did to the scenery which lasts.
#[derive(Clone, Debug, Default)]
pub struct Objects {
    standing: Standing,
    states: Arc<States>,
    shown: Arc<Shown>,
    /// Parts moved by the machine which leads the scenery.
    remote: bool,
    /// The time of the simulation, s: clips started now begin with it.
    now: f64,
    /// Disconnectors with an earthing contact whose lever goes on to closed from open, and not to earthed.
    closing: BTreeSet<Name>,
}

/// A disconnector of the overhead line as it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lever<'s> {
    /// Its name. Events switch it by that.
    pub name: &'s str,
    /// The card of what it is made of.
    pub card: &'s str,
    /// The foot of the pole it is on.
    pub place: DVec3,
    /// How it stands.
    pub state: Switch,
    /// How it stands after the lever was worked.
    pub next: Switch,
}

impl Lever<'_> {
    /// What the lever does.
    pub(crate) fn effect(&self) -> Effect {
        Effect::Disconnector {
            name: self.name.into(),
            state: match self.next {
                Switch::Closed => DisconnectorState::Closed,
                Switch::Open => DisconnectorState::Open,
                Switch::Earthed => DisconnectorState::Earthed,
            },
        }
    }
}

/// Whether the disconnector of a card has an earthing contact: a cradle which goes from closed over open to earthed, and back.
pub fn has_earthing(card: &str) -> bool {
    matches!(card, "0663" | "0664")
}

/// The next state of a disconnector whose lever is worked. `closing`: one with an earthing contact is on its way back.
fn next_state(card: &str, state: Switch, closing: bool) -> Switch {
    match state {
        Switch::Closed => Switch::Open,
        Switch::Open if has_earthing(card) && !closing => Switch::Earthed,
        Switch::Open => Switch::Closed,
        Switch::Earthed if has_earthing(card) => Switch::Open,
        Switch::Earthed => Switch::Closed,
    }
}

impl Simulation {
    /// A disconnector by its place in [`Catenary::disconnectors`](rsz_track::catenary::Catenary::disconnectors).
    pub fn disconnector(&self, index: usize) -> Option<Lever<'_>> {
        let line = self.content().line.as_ref()?;
        let (file, item) = line.disconnectors.get(index)?;
        let state = self.supply()?.switch_state(index)?;
        let on = if item.on.is_empty() {
            &item.from[1]
        } else {
            &item.on
        };
        let held =
            (line.suspensions.iter()).find(|held| held.file == *file && held.entry.head.name == *on)?;
        Some(Lever {
            name: &item.head.name,
            card: &item.card,
            place: held.entry.pole.as_ref()?.at,
            state,
            next: next_state(
                &item.card,
                state,
                self.objects().closing.contains(&*item.head.name),
            ),
        })
    }
}

impl Objects {
    /// The lever of a disconnector which stands so is worked: from either end of its way one with an earthing contact goes to the other.
    pub(crate) fn worked(&mut self, disconnector: &str, state: Switch) {
        match state {
            Switch::Closed => {
                self.closing.remove(disconnector);
            }
            Switch::Earthed => {
                self.closing.insert(disconnector.into());
            }
            Switch::Open => {}
        }
    }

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
            Effect::Visible {
                node: SceneNode::Track(track),
                visible,
            } if self.shown.tracks.get(track) != Some(visible) => {
                Arc::make_mut(&mut self.shown).tracks.insert(*track, *visible);
            }
            Effect::Visible {
                node: SceneNode::Wire(wire),
                visible,
            } if self.shown.wires.get(wire) != Some(visible) => {
                Arc::make_mut(&mut self.shown).wires.insert(*wire, *visible);
            }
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

    /// The tracks and wires which events have hidden or shown. Another `Arc` whenever one of them changed.
    pub fn shown(&self) -> &Arc<Shown> {
        &self.shown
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
    fn a_disconnector_goes_to_earth_and_back() {
        // as `disconnector_next` of the original
        let way = |card: &str, count: usize| {
            let (mut objects, mut state) = (Objects::default(), Switch::Closed);
            let mut passed = Vec::new();
            for _ in 0..count {
                let next = next_state(card, state, objects.closing.contains("od"));
                objects.worked("od", state);
                state = next;
                passed.push(state);
            }
            passed
        };
        use Switch::{Closed, Earthed, Open};
        assert_eq!(way("0655", 4), [Open, Closed, Open, Closed]);
        assert_eq!(way("0663", 6), [Open, Earthed, Open, Closed, Open, Earthed]);
        assert_eq!(way("0664", 2), [Open, Earthed]);
        // one which an event has earthed though it can't be
        assert_eq!(next_state("0655", Earthed, false), Closed);
    }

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
        let hide = |node, visible| Effect::Visible { node, visible };
        objects.record(&hide(SceneNode::Track(TrackId(3)), false));
        objects.record(&hide(SceneNode::Wire(WireId(5)), true));
        let shown = Arc::clone(objects.shown());
        assert_eq!(shown.tracks.get(&TrackId(3)), Some(&false));
        assert_eq!(shown.wires.get(&WireId(5)), Some(&true));
        objects.record(&hide(SceneNode::Track(TrackId(3)), false));
        assert!(Arc::ptr_eq(&shown, objects.shown()), "nothing changed");
        let later = Objects::restore(objects.standing().clone(), &BTreeMap::new(), 0.0);
        assert_eq!(later.shown(), &shown, "whoever comes later sees the same");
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
