// SPDX-License-Identifier: MPL-2.0
//! What the events have changed of the world so far, for who comes later.

use std::collections::BTreeMap;

use rsz_core::{InstanceId, TrackId};
use rsz_scenery::{Animation, Name};
use serde::{Deserialize, Serialize};

use crate::ids::{PowerSourceId, SoundId};
use crate::world::{Effect, Play, SceneNode};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum Subject {
    Lights(InstanceId),
    Skin(InstanceId, u8),
    Channel(InstanceId, Name),
    Visible(SceneNode),
    Velocity(TrackId),
    Buckle(TrackId),
    Disconnector(Name),
    Voltage(PowerSourceId),
    Sound(SoundId),
    Friction,
}

/// Keeps the last effect of every kind on everything, but for those which are over at once (a command, a sound played
/// once) and those whose result is a part of another state: the switches, and the parts of models which move
/// ([`Events::moved_parts`](crate::Events::moved_parts)). A world made anew from the scenery is brought up to date by
/// applying [`Standing::effects`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Standing(BTreeMap<Subject, Effect>);

impl Standing {
    /// Takes note of an effect.
    pub fn record(&mut self, effect: &Effect) {
        let subject = match effect {
            Effect::Lights { model, lights } => {
                let subject = Subject::Lights(*model);
                if let Some(Effect::Lights { lights: before, .. }) = self.0.get_mut(&subject) {
                    for (before, now) in before.iter_mut().zip(lights) {
                        *before = now.or(*before);
                    }
                    return;
                }
                subject
            }
            Effect::Skin { model, slot, .. } => Subject::Skin(*model, *slot),
            Effect::Animate {
                model,
                animation: Animation::Channel { name, .. },
            } => Subject::Channel(*model, name.clone()),
            Effect::Visible { node, .. } => Subject::Visible(*node),
            Effect::TrackVelocity { track, .. } => Subject::Velocity(*track),
            Effect::TrackBuckle { track, .. } => Subject::Buckle(*track),
            Effect::Disconnector { name, .. } => Subject::Disconnector(name.clone()),
            Effect::Voltage { source, .. } => Subject::Voltage(*source),
            Effect::Friction(_) => Subject::Friction,
            Effect::Sound {
                sound,
                play: Play::Loop,
            } => Subject::Sound(*sound),
            Effect::Sound { sound, .. } => {
                // whatever it was, it isn't played over and over any more
                self.0.remove(&Subject::Sound(*sound));
                return;
            }
            Effect::Animate { .. }
            | Effect::Switch { .. }
            | Effect::DriverCommand { .. }
            | Effect::VehicleCommand { .. }
            | Effect::Crew { .. }
            | Effect::Timetable { .. }
            | Effect::Message(_) => return,
        };
        self.0.insert(subject, effect.clone());
    }

    /// The effects to apply.
    pub fn effects(&self) -> impl Iterator<Item = &Effect> {
        self.0.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_effect_stands_and_lights_add_up() {
        let mut standing = Standing::default();
        let lights = |first: Option<f32>, second: Option<f32>| Effect::Lights {
            model: InstanceId(3),
            lights: [first, second, None, None, None, None, None, None],
        };
        let sound = |play| Effect::Sound {
            sound: SoundId(1),
            play,
        };
        for effect in [
            lights(Some(1.0), None),
            sound(Play::Loop),
            Effect::Friction(0.5),
            Effect::Message("hello".into()),
            lights(Some(0.0), Some(2.0)),
            lights(None, Some(1.0)),
            Effect::Friction(0.7),
        ] {
            standing.record(&effect);
        }
        let effects: Vec<_> = standing.effects().cloned().collect();
        let both = lights(Some(0.0), Some(1.0));
        assert_eq!(effects, [both, sound(Play::Loop), Effect::Friction(0.7)]);
        standing.record(&sound(Play::Stop));
        assert_eq!(standing.effects().count(), 2);
    }
}
