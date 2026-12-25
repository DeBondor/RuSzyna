// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp (play_clip, stop_clips, set_channel), world/Event.cpp (animation_event::run_clips)
//! What the events did with the clips and the channels of a model of the scenery: which clip was started when and at which pace.
//!
//! The simulation needs no bones for that: names and times are enough, the same on every machine, and [`Movement::animator`] makes of
//! them what moves the model of whoever has it loaded.

use rsz_model::rig::{Animator, Play, Rig};
use rsz_scenery::{Animation, Name};
use serde::{Deserialize, Serialize};

/// A clip an event started. All times are those of the simulation, s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StartedClip {
    /// Its name in the model, in any case.
    pub name: Name,
    /// When it was started.
    pub at: f64,
    /// Its pace: 1 is as it was made.
    pub pace: f64,
    /// When it was stopped where it was.
    pub stopped: Option<f64>,
}

/// The clips and the channels of a model since the start of the drive.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Movement {
    /// The clips the events started, each once, in the order they were started in: the later one wins what two move.
    pub clips: Vec<StartedClip>,
    /// When all clips were stopped for the first time: those which play on their own since the start of the drive stay as they were
    /// then.
    pub stopped: Option<f64>,
    /// The channels which were set, by their names in any case.
    pub channels: Vec<(Name, f64)>,
}

impl Movement {
    /// Whether no event did anything.
    pub fn is_empty(&self) -> bool {
        self.clips.is_empty() && self.stopped.is_none() && self.channels.is_empty()
    }

    /// Does what an event asks for. Whether that was for a clip or a channel.
    pub fn take(&mut self, animation: &Animation, now: f64) -> bool {
        match animation {
            Animation::Clip { pace, .. } if *pace <= 0.0 => {
                for clip in &mut self.clips {
                    clip.stopped.get_or_insert(now);
                }
                self.stopped.get_or_insert(now);
            }
            Animation::Clip { name, pace } => {
                self.clips.retain(|clip| !clip.name.eq_ignore_ascii_case(name));
                self.clips.push(StartedClip {
                    name: name.clone(),
                    at: now,
                    pace: *pace,
                    stopped: None,
                });
            }
            Animation::Channel { name, value } => {
                let mut channels = self.channels.iter_mut();
                match channels.find(|(own, _)| own.eq_ignore_ascii_case(name)) {
                    Some((_, own)) => *own = *value,
                    None => self.channels.push((name.clone(), *value)),
                }
            }
            _ => return false,
        }
        true
    }

    /// What moves a model with this rig. A clip or a channel it doesn't have moves nothing.
    pub fn animator(&self, rig: &Rig) -> Animator {
        let mut animator = Animator::default();
        // the original starts them when the model is drawn for the first time, which is another moment for everybody
        animator.begin(rig, 0.0);
        if let Some(stopped) = self.stopped {
            animator.hold(stopped);
        }
        for clip in &self.clips {
            let play = Play {
                speed: clip.pace as f32,
                ..Play::default()
            };
            if animator.play(rig, &clip.name, clip.at, play)
                && let Some(stopped) = clip.stopped
            {
                animator.hold_one(rig, &clip.name, stopped);
            }
        }
        for (name, value) in &self.channels {
            animator.set_channel(rig, name, *value as f32);
        }
        animator
    }
}

/// What an event asks of a model which it doesn't have, in words for the log.
pub(crate) fn missing(rig: &Rig, animation: &Animation) -> Option<String> {
    match animation {
        // that one stops them all, whatever name it gives
        Animation::Clip { pace, .. } if *pace <= 0.0 => None,
        Animation::Clip { name, .. } if rig.clip(name).is_none() => Some(format!("clip {name}")),
        Animation::Channel { name, .. } if rig.channel(name).is_none() => Some(format!("channel {name}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::Vec3;
    use rsz_model::rig::{Binding, Channel, Clip, ClipPart, Driven, Pose, Trs, VectorKeys, VectorTrack};
    use rsz_model::{Kind, Model, Submodel};

    use super::*;

    /// A thing which each of its clips takes 2 m along an axis within 2 s; "turning" plays on its own, over and over.
    fn thing() -> (Model, Rig) {
        let mut model = Model::default();
        let arm = model.add(None, Submodel::new("arm", Kind::Group));
        let mut rig = Rig::new(&model);
        for (name, axis) in [("Turning", Vec3::X), ("Up", Vec3::Y)] {
            let mut part = ClipPart::new(arm, Trs::IDENTITY);
            let keys = VectorKeys::Linear(vec![Vec3::ZERO, axis * 2.0]);
            part.translation = VectorTrack::new(vec![0.0, 2.0], keys);
            rig.clips.push(Clip {
                name: name.into(),
                duration: 2.0,
                looped: name == "Turning",
                autoplay: name == "Turning",
                parts: vec![part],
                markers: Vec::new(),
            });
        }
        rig.release(&mut model);
        (model, rig)
    }

    fn place(movement: &Movement, (model, rig): &(Model, Rig), now: f64) -> Vec3 {
        let mut pose = Pose::new(model);
        movement.animator(rig).apply(rig, now, &mut pose);
        let places = model.pose(&Default::default(), |id| pose.motion(id));
        places[model.find("arm").expect("the arm").index()]
            .w_axis
            .truncate()
    }

    fn clip(name: &str, pace: f64) -> Animation {
        Animation::Clip {
            name: name.into(),
            pace,
        }
    }

    #[test]
    fn clips_start_over_stop_and_win_over_earlier_ones() {
        let thing = thing();
        let mut movement = Movement::default();
        assert_eq!(place(&movement, &thing, 5.5), Vec3::X * 1.5, "on its own");
        assert!(movement.take(&clip("UP", 0.5), 10.0));
        assert_eq!(place(&movement, &thing, 12.0), Vec3::Y, "at half the pace");
        assert_eq!(place(&movement, &thing, 100.0), Vec3::Y * 2.0, "at its end");
        movement.take(&clip("up", 1.0), 100.0);
        assert_eq!(movement.clips.len(), 1);
        assert_eq!(place(&movement, &thing, 100.5), Vec3::Y * 0.5, "over again");
        movement.take(&clip("", 0.0), 101.0);
        movement.take(&clip("", 0.0), 101.5);
        assert_eq!(place(&movement, &thing, 200.0), Vec3::Y, "where it was stopped");
        movement.take(&clip("turning", 1.0), 200.0);
        assert_eq!(
            place(&movement, &thing, 200.5),
            Vec3::X * 0.5,
            "the last one wins"
        );
        movement.take(&clip("nothing", 1.0), 201.0);
        assert_eq!(place(&movement, &thing, 201.5), Vec3::X * 1.5, "no such clip");
        assert_eq!(
            missing(&thing.1, &clip("nothing", 1.0)).as_deref(),
            Some("clip nothing")
        );
        assert_eq!(missing(&thing.1, &clip("nothing", 0.0)), None);
        assert_eq!(missing(&thing.1, &clip("UP", 1.0)), None);
    }

    #[test]
    fn what_plays_on_its_own_can_be_stopped() {
        let thing = thing();
        let mut movement = Movement::default();
        movement.take(&clip("", 0.0), 2.5);
        assert_eq!(place(&movement, &thing, 7.0), Vec3::X * 0.5);
        assert!(!movement.animator(&thing.1).is_moving(&thing.1, 7.0));
        assert!(Movement::default().animator(&thing.1).is_moving(&thing.1, 7.0));
    }

    #[test]
    fn a_channel_is_kept_within_its_range_and_goes_over_the_clips() {
        let mut thing = thing();
        thing.1.channels.push(Channel {
            name: "Height".into(),
            range: (0.0, 10.0),
            initial: 0.0,
            bindings: vec![Binding {
                driven: Driven::Clip(1),
                scale: 0.1,
                offset: 0.0,
            }],
        });
        let mut movement = Movement::default();
        let height = |value| Animation::Channel {
            name: "height".into(),
            value,
        };
        movement.take(&height(5.0), 1.0);
        assert_eq!(place(&movement, &thing, 1.0), Vec3::Y);
        movement.take(&height(50.0), 2.0);
        assert_eq!(movement.channels.len(), 1);
        assert_eq!(place(&movement, &thing, 2.0), Vec3::Y * 2.0);
    }
}
