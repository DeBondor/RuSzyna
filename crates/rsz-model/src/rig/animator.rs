// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp (play_clip, stop_clips, set_channel, apply_clips)
//! Which clips play on one instance of a model, and where its channels are.

use serde::{Deserialize, Serialize};

use super::Rig;
use super::clip::ClipEvent;
use super::pose::Pose;

/// How to play a clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    /// How fast: 1 is as it was made. 0 holds the clip at its start.
    pub speed: f32,
    /// The time of the clip to begin at, s.
    pub from: f32,
    /// How long it takes until the clip has its whole weight, s. Meanwhile what was there shows through.
    pub fade: f32,
    /// How much of the clip there is over what the clips before it do, 0 to 1.
    pub weight: f32,
    /// Which of [`Rig::masks`] keeps it to a part of the model.
    pub mask: Option<usize>,
}

impl Default for Play {
    fn default() -> Self {
        Self {
            speed: 1.0,
            from: 0.0,
            fade: 0.0,
            weight: 1.0,
            mask: None,
        }
    }
}

/// A clip which plays. All the times are those of the simulation, s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Playing {
    /// Its number in the [`Rig`].
    pub clip: usize,
    /// When it was started.
    begun: f64,
    /// When it would have been started to be where it is now.
    start: f64,
    speed: f64,
    /// It stays at this many seconds of playing.
    held: Option<f64>,
    fade: f64,
    /// When it began to go away, and how long that takes.
    leaving: Option<(f64, f64)>,
    weight: f32,
    mask: Option<usize>,
}

impl Playing {
    /// How long it has been playing, in seconds of the clip.
    pub fn elapsed(&self, now: f64) -> f64 {
        self.held.unwrap_or((now - self.start) * self.speed)
    }

    /// How much of it there is, 0 to 1.
    pub fn share(&self, now: f64) -> f32 {
        let part = |since: f64, fade: f64| {
            if fade > 0.0 {
                ((now - since) / fade).clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        let coming = part(self.begun, self.fade) as f32;
        let leaving = self.leaving.filter(|(since, _)| now >= *since);
        let left = leaving.map_or(0.0, |(since, fade)| part(since, fade) as f32);
        self.weight * smooth(coming) * (1.0 - smooth(left))
    }

    fn is_gone(&self, now: f64) -> bool {
        self.leaving.is_some_and(|(since, fade)| now >= since + fade)
    }
}

/// Goes from 0 to 1 without a jerk at either end.
fn smooth(share: f32) -> f32 {
    share * share * (3.0 - 2.0 * share)
}

/// Something a clip did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Happened<'r> {
    /// The number of the clip in the [`Rig`].
    pub clip: usize,
    /// What it was.
    pub event: ClipEvent<'r>,
}

/// Which clips play on one instance of a model, and where its channels are. It is plain data which can be saved and sent, and
/// goes by the time it is given alone: two of them with the same calls and the same time make the same pose.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Animator {
    playing: Vec<Playing>,
    /// The channels which were set, by their numbers.
    channels: Vec<(usize, f32)>,
    begun: bool,
}

impl Animator {
    /// Starts the clips which play on their own, unless a clip was started or stopped already. The original does it when an
    /// instance is drawn for the first time.
    pub fn begin(&mut self, rig: &Rig, now: f64) {
        if std::mem::replace(&mut self.begun, true) {
            return;
        }
        for (clip, _) in rig.clips.iter().enumerate().filter(|(_, clip)| clip.autoplay) {
            self.start(clip, now, Play::default());
        }
    }

    /// Starts a clip over the ones which play already. One which plays the same clip is stopped. Tells whether there is a clip
    /// with that name.
    pub fn play(&mut self, rig: &Rig, name: &str, now: f64, play: Play) -> bool {
        let Some(clip) = rig.clip(name) else {
            return false;
        };
        self.begun = true;
        self.playing.retain(|playing| playing.clip != clip);
        self.start(clip, now, play);
        true
    }

    /// The same, and all the others with the same mask are stopped once this one has its whole weight: from walking to
    /// running. A clip which plays already goes on as it does.
    pub fn play_only(&mut self, rig: &Rig, name: &str, now: f64, play: Play) -> bool {
        let Some(clip) = rig.clip(name) else {
            return false;
        };
        let stays =
            |playing: &Playing| playing.clip == clip && playing.held.is_none() && playing.leaving.is_none();
        if !self.playing.iter().any(stays) {
            self.play(rig, name, now, play);
        }
        for playing in &mut self.playing {
            if playing.clip != clip && playing.mask == play.mask && playing.leaving.is_none() {
                playing.leaving = Some((now + f64::from(play.fade.max(0.0)), 0.0));
            }
        }
        true
    }

    fn start(&mut self, clip: usize, now: f64, play: Play) {
        // it was started as long ago as the beginning takes at that speed
        let ahead = if play.speed > 0.0 {
            f64::from(play.from / play.speed)
        } else {
            0.0
        };
        self.playing.push(Playing {
            clip,
            begun: now,
            start: now - ahead,
            speed: play.speed.into(),
            held: None,
            fade: play.fade.into(),
            leaving: None,
            weight: play.weight.clamp(0.0, 1.0),
            mask: play.mask,
        });
    }

    /// Lets a clip go within `fade` seconds. What it moved goes back to the clips below it, or to its rest.
    pub fn stop(&mut self, rig: &Rig, name: &str, now: f64, fade: f32) {
        let clip = rig.clip(name);
        for playing in &mut self.playing {
            if Some(playing.clip) == clip {
                playing.leaving = Some((now, fade.max(0.0).into()));
            }
        }
        self.begun = true;
    }

    /// Stops all the clips where they are, as the event of the scenery does.
    pub fn hold(&mut self, now: f64) {
        for playing in &mut self.playing {
            playing.held = Some(playing.elapsed(now));
        }
        self.begun = true;
    }

    /// Stops one clip where it was at that time, if it plays: for who puts together again what played before.
    pub fn hold_one(&mut self, rig: &Rig, name: &str, now: f64) {
        let clip = rig.clip(name);
        for playing in &mut self.playing {
            if Some(playing.clip) == clip {
                playing.held = Some(playing.elapsed(now));
            }
        }
    }

    /// Whether some clip changes the pose after `then`: one which goes round, or which wasn't at its end yet.
    pub fn is_moving(&self, rig: &Rig, then: f64) -> bool {
        self.playing.iter().any(|playing| {
            let clip = rig.clips.get(playing.clip);
            playing.held.is_none()
                && playing.speed > 0.0
                && clip.is_some_and(|clip| {
                    clip.duration > 0.0 && (clip.looped || playing.elapsed(then) < f64::from(clip.duration))
                })
        })
    }

    /// Sets a channel. The value is kept within its range. Tells whether there is a channel with that name.
    pub fn set_channel(&mut self, rig: &Rig, name: &str, value: f32) -> bool {
        let Some(channel) = rig.channel(name) else {
            return false;
        };
        let value = rig.channels[channel].clamp(value);
        match self.channels.iter_mut().find(|(set, _)| *set == channel) {
            Some((_, old)) => *old = value,
            None => self.channels.push((channel, value)),
        }
        true
    }

    /// The value of a channel by its number.
    pub fn channel(&self, rig: &Rig, channel: usize) -> Option<f32> {
        let set = self.channels.iter().find(|(set, _)| *set == channel);
        set.map(|(_, value)| *value)
            .or_else(|| rig.channels.get(channel).map(|channel| channel.initial))
    }

    /// The clips which play, in the order they were started in.
    pub fn playing(&self) -> &[Playing] {
        &self.playing
    }

    /// Forgets the clips which are gone. The pose is the same without it, but the list gets longer.
    pub fn tidy(&mut self, now: f64) {
        self.playing.retain(|playing| !playing.is_gone(now));
    }

    /// Does what the clips do, each over the ones before it, and then what the channels do.
    pub fn apply(&self, rig: &Rig, now: f64, pose: &mut Pose) {
        for playing in &self.playing {
            let share = playing.share(now);
            if let Some(clip) = rig.clips.get(playing.clip).filter(|_| share > 0.0) {
                let mask = playing.mask.and_then(|mask| rig.masks.get(mask));
                clip.apply(clip.time(playing.elapsed(now)), share, mask, pose, rig.rest());
            }
        }
        for (number, channel) in rig.channels.iter().enumerate() {
            let value = self.channel(rig, number).unwrap_or(channel.initial);
            channel.apply(value, &rig.clips, pose, rig.rest());
        }
    }

    /// What the clips did from one time to a later one: see [`Clip::events`](super::Clip::events). A clip which goes backwards
    /// tells nothing.
    pub fn events<'r>(&self, rig: &'r Rig, from: f64, to: f64) -> Vec<Happened<'r>> {
        let mut events = Vec::new();
        for playing in self.playing.iter().filter(|playing| playing.held.is_none()) {
            // not before it was started, nor once it is gone
            let from = from.max(playing.begun);
            let to = playing.leaving.map_or(to, |(since, fade)| to.min(since + fade));
            if let Some(clip) = rig.clips.get(playing.clip).filter(|_| from < to) {
                let told = clip
                    .events(playing.elapsed(from), playing.elapsed(to))
                    .into_iter();
                events.extend(told.map(|event| Happened {
                    clip: playing.clip,
                    event,
                }));
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::Vec3;

    use super::super::{Clip, ClipPart, Local, Marker, Mask, Trs, VectorKeys, VectorTrack};
    use super::*;
    use crate::model::{Kind, Model, Submodel, SubmodelId};
    use crate::rig::{Binding, Channel, Driven};

    const LEG: SubmodelId = SubmodelId(0);
    const ARM: SubmodelId = SubmodelId(1);

    /// Clips of 2 s which move the leg and the arm from 0 to 1, along x, y and z.
    fn rig() -> (Model, Rig) {
        let mut model = Model::default();
        model.add(None, Submodel::new("leg", Kind::Group));
        model.add(None, Submodel::new("arm", Kind::Group));
        let mut rig = Rig::new(&model);
        for (name, axis, looped) in [
            ("walk", Vec3::X, true),
            ("run", Vec3::Y, true),
            ("wave", Vec3::Z, false),
        ] {
            let part = |submodel| {
                let mut part = ClipPart::new(submodel, Trs::IDENTITY);
                part.translation =
                    VectorTrack::new(vec![0.0, 2.0], VectorKeys::Linear(vec![Vec3::ZERO, axis]));
                part
            };
            rig.clips.push(Clip {
                name: name.into(),
                duration: 2.0,
                looped,
                autoplay: name == "walk",
                parts: vec![part(LEG), part(ARM)],
                markers: vec![Marker {
                    name: "half".into(),
                    time: 1.0,
                }],
            });
        }
        (model, rig)
    }

    fn places(animator: &Animator, (model, rig): &(Model, Rig), now: f64) -> [Vec3; 2] {
        let mut pose = Pose::new(model);
        animator.apply(rig, now, &mut pose);
        [LEG, ARM].map(|id| match pose.get(id) {
            Local::Rest => Vec3::ZERO,
            Local::Parts(parts) => parts.translation,
            Local::Matrix(matrix) => matrix.w_axis.truncate(),
        })
    }

    fn near(a: Vec3, b: [f32; 3]) {
        assert!(a.abs_diff_eq(b.into(), 1e-5), "{a} {b:?}");
    }

    #[test]
    fn clips_play_as_in_the_original() {
        let rigged = rig();
        let rig = &rigged.1;
        let mut animator = Animator::default();
        animator.begin(rig, 10.0);
        near(places(&animator, &rigged, 13.0)[0], [0.5, 0.0, 0.0]);
        // the last one started wins at once, at its own pace and from its own time
        let fast = Play {
            speed: 2.0,
            from: 0.5,
            ..Play::default()
        };
        assert!(animator.play(rig, "WAVE", 13.0, fast));
        near(places(&animator, &rigged, 13.0)[0], [0.0, 0.0, 0.25]);
        near(places(&animator, &rigged, 13.5)[0], [0.0, 0.0, 0.75]);
        near(places(&animator, &rigged, 20.0)[0], [0.0, 0.0, 1.0]);
        // held where they are
        animator.hold(13.25);
        near(places(&animator, &rigged, 99.0)[0], [0.0, 0.0, 0.5]);
        assert!(!animator.play(rig, "jump", 13.0, Play::default()));
        // a clip started again is there once
        assert!(animator.play(rig, "wave", 14.0, Play::default()));
        assert_eq!(animator.playing().len(), 2);
        near(places(&animator, &rigged, 15.0)[0], [0.0, 0.0, 0.5]);
        // a clip started before the first look keeps the others from starting on their own
        let mut animator = Animator::default();
        animator.play(rig, "wave", 0.0, Play::default());
        animator.begin(rig, 1.0);
        assert_eq!(animator.playing().len(), 1);
    }

    #[test]
    fn walking_turns_into_running() {
        let rigged = rig();
        let rig = &rigged.1;
        let mut animator = Animator::default();
        animator.begin(rig, 0.0);
        let fade = Play {
            fade: 1.0,
            ..Play::default()
        };
        assert!(animator.play_only(rig, "run", 1.0, fade));
        near(places(&animator, &rigged, 1.0)[0], [0.5, 0.0, 0.0]);
        // half of the one and half of the other
        near(places(&animator, &rigged, 1.5)[0], [0.375, 0.125, 0.0]);
        near(places(&animator, &rigged, 2.5)[0], [0.0, 0.75, 0.0]);
        animator.tidy(1.9);
        assert_eq!(animator.playing().len(), 2);
        animator.tidy(2.0);
        assert_eq!(animator.playing().len(), 1);
        // running goes on without a jump if asked for again
        assert!(animator.play_only(rig, "run", 2.5, fade));
        near(places(&animator, &rigged, 2.5)[0], [0.0, 0.75, 0.0]);
        // and gives way to the rest
        animator.stop(rig, "run", 2.5, 0.5);
        near(places(&animator, &rigged, 2.75)[0], [0.0, 0.875 * 0.5, 0.0]);
        near(places(&animator, &rigged, 3.0)[0], [0.0; 3]);
    }

    #[test]
    fn arm_waves_while_the_legs_walk() {
        let mut rigged = rig();
        let mask = Mask::none(&rigged.0).with(&rigged.0, ARM, 1.0);
        rigged.1.masks.push(mask);
        let mut animator = Animator::default();
        animator.begin(&rigged.1, 0.0);
        let arm = Play {
            mask: Some(0),
            ..Play::default()
        };
        animator.play_only(&rigged.1, "wave", 0.0, arm);
        let [leg, arm] = places(&animator, &rigged, 1.0);
        near(leg, [0.5, 0.0, 0.0]);
        near(arm, [0.0, 0.0, 0.5]);
    }

    #[test]
    fn channels_come_after_the_clips() {
        let mut rigged = rig();
        let run = rigged.1.clip("run").unwrap();
        rigged.1.channels.push(Channel {
            name: "Height".into(),
            range: (0.0, 10.0),
            initial: 2.0,
            bindings: vec![Binding {
                driven: Driven::Clip(run),
                scale: 0.1,
                offset: 0.0,
            }],
        });
        let mut animator = Animator::default();
        animator.begin(&rigged.1, 0.0);
        near(places(&animator, &rigged, 1.0)[0], [0.0, 0.2, 0.0]);
        assert!(animator.set_channel(&rigged.1, "height", 50.0));
        near(places(&animator, &rigged, 1.0)[0], [0.0, 1.0, 0.0]);
        assert!(!animator.set_channel(&rigged.1, "width", 1.0));
        assert_eq!(animator.channel(&rigged.1, 0), Some(10.0));
    }

    #[test]
    fn events_are_those_of_the_clips_while_they_play() {
        let rigged = rig();
        let rig = &rigged.1;
        let mut animator = Animator::default();
        let double = Play {
            speed: 2.0,
            ..Play::default()
        };
        animator.play(rig, "wave", 5.0, double);
        let told = |animator: &Animator, from, to| {
            let events = animator.events(rig, from, to).into_iter();
            events.map(|happened| happened.event).collect::<Vec<_>>()
        };
        assert_eq!(told(&animator, 0.0, 5.4), []);
        assert!(
            matches!(told(&animator, 5.4, 5.6)[..], [ClipEvent::Marker(marker)] if marker.name == "half")
        );
        assert_eq!(told(&animator, 5.9, 6.1), [ClipEvent::Ended]);
        animator.stop(rig, "wave", 5.2, 0.1);
        assert_eq!(told(&animator, 5.0, 9.0), []);
        animator.hold(5.2);
        assert_eq!(told(&animator, 5.0, 9.0), []);
    }
}
